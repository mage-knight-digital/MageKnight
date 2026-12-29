"""Unit tests for the Google Colab GPU training runner and launcher notebook."""

from __future__ import annotations

import contextlib
import importlib.util
import io
import json
import subprocess
import tempfile
from pathlib import Path
from types import ModuleType, SimpleNamespace
from typing import Any
import unittest
from unittest.mock import MagicMock, patch

from mage_knight_sdk.cli.train_rl import _build_parser as build_train_rl_parser


def _load_colab_train_module() -> ModuleType:
    script_path = Path(__file__).resolve().parent.parent / "scripts" / "colab_train.py"
    spec = importlib.util.spec_from_file_location("colab_train", script_path)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


colab_train = _load_colab_train_module()


def _fake_torch(
    *,
    cuda_available: bool,
    bf16_supported: bool,
    gpu_name: str = "Tesla T4",
    capability: tuple[int, int] = (7, 5),
    selected_devices: list[object] | None = None,
) -> SimpleNamespace:
    @contextlib.contextmanager
    def device_ctx(dev: object):
        if selected_devices is not None:
            selected_devices.append(dev)
        yield

    cuda = SimpleNamespace(
        is_available=lambda: cuda_available,
        is_bf16_supported=lambda: bf16_supported,
        get_device_name=lambda _idx=0: gpu_name,
        get_device_capability=lambda _idx=0: capability,
        device=device_ctx,
    )
    return SimpleNamespace(cuda=cuda, device=lambda spec: f"torch.device({spec})")


class TestCheckpointDiscovery(unittest.TestCase):
    """Auto-resume must sort numerically by episode and ignore orphan temp files."""

    def test_selects_highest_numeric_episode_and_ignores_orphan_tmp_files(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            run_dir = Path(tmpdir) / "run1"
            ckpt_dir = run_dir / "checkpoints"
            ckpt_dir.mkdir(parents=True)

            # Mix unpadded + padded numeric episodes so lexicographical sorting would fail (9 > 100).
            (ckpt_dir / "policy_ep_9.pt").write_bytes(b"ep9")
            (ckpt_dir / "policy_ep_000025.pt").write_bytes(b"ep25")
            (ckpt_dir / "policy_ep_000100.pt").write_bytes(b"ep100")

            # Orphan atomic-save temp files and non-episode files with higher numbers must be ignored.
            (ckpt_dir / ".policy_ep_000200.pt.abcd1234.tmp").write_bytes(b"partial")
            (ckpt_dir / "policy_ep_000300.pt.tmp").write_bytes(b"partial")
            (ckpt_dir / "policy_ep_000400.tmp").write_bytes(b"partial")
            (ckpt_dir / "policy_final.pt").write_bytes(b"final")
            (ckpt_dir / "policy_ep_999999.pt").mkdir()  # directory, not a file

            found = colab_train.find_latest_checkpoint(run_dir)
            self.assertEqual(found, ckpt_dir / "policy_ep_000100.pt")

    def test_falls_back_to_flat_directory_and_handles_empty_or_missing_dir(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            root = Path(tmpdir)
            self.assertIsNone(colab_train.find_latest_checkpoint(root / "does_not_exist"))

            empty_dir = root / "empty"
            empty_dir.mkdir()
            (empty_dir / "policy_ep_000050.pt.tmp").write_bytes(b"orphan")
            self.assertIsNone(colab_train.find_latest_checkpoint(empty_dir))

            flat_dir = root / "flat_checkpoints"
            flat_dir.mkdir()
            (flat_dir / "policy_ep_000010.pt").write_bytes(b"ep10")
            (flat_dir / "policy_ep_000002.pt").write_bytes(b"ep2")
            self.assertEqual(
                colab_train.find_latest_checkpoint(flat_dir),
                flat_dir / "policy_ep_000010.pt",
            )


class TestBf16GpuGating(unittest.TestCase):
    """GPU capability gating must enable bf16 on L4/A100/H100 and protect T4/CPU."""

    def test_auto_enables_bf16_on_l4_a100_h100(self) -> None:
        for gpu_name, cap in (
            ("NVIDIA L4", (8, 9)),
            ("NVIDIA A100-SXM4-40GB", (8, 0)),
            ("NVIDIA H100 80GB HBM3", (9, 0)),
        ):
            torch_mock = _fake_torch(
                cuda_available=True,
                bf16_supported=True,
                gpu_name=gpu_name,
                capability=cap,
            )
            use_bf16, notice = colab_train.detect_bf16_setting(None, torch_module=torch_mock)
            self.assertTrue(use_bf16, gpu_name)
            self.assertIn(gpu_name, notice)
            self.assertIn("auto-enabling --bf16", notice)

    def test_auto_disables_bf16_with_notice_on_t4_unless_forced(self) -> None:
        t4_torch = _fake_torch(
            cuda_available=True,
            bf16_supported=False,
            gpu_name="Tesla T4",
            capability=(7, 5),
        )
        use_bf16, notice = colab_train.detect_bf16_setting(None, torch_module=t4_torch)
        self.assertFalse(use_bf16)
        self.assertIn("Tesla T4", notice)
        self.assertIn("sm_75", notice)
        self.assertIn("--no-bf16", notice)

        forced_bf16, forced_notice = colab_train.detect_bf16_setting(
            True, torch_module=t4_torch,
        )
        self.assertTrue(forced_bf16)
        self.assertIn("WARNING", forced_notice)
        self.assertIn("--bf16", forced_notice)

    def test_explicit_no_bf16_and_cpu_disable_bf16(self) -> None:
        l4_torch = _fake_torch(
            cuda_available=True,
            bf16_supported=True,
            gpu_name="NVIDIA L4",
            capability=(8, 9),
        )
        disabled, notice = colab_train.detect_bf16_setting(False, torch_module=l4_torch)
        self.assertFalse(disabled)
        self.assertIn("--no-bf16", notice)

        cpu_torch = _fake_torch(cuda_available=False, bf16_supported=False)
        cpu_bf16, cpu_notice = colab_train.detect_bf16_setting(None, torch_module=cpu_torch)
        self.assertFalse(cpu_bf16)
        self.assertIn("No CUDA GPU active", cpu_notice)

        explicit_cpu_bf16, _ = colab_train.detect_bf16_setting(
            None, device="cpu", torch_module=l4_torch,
        )
        self.assertFalse(explicit_cpu_bf16)

    def test_explicit_cuda_index_scopes_capability_check(self) -> None:
        selected: list[object] = []
        torch_mock = _fake_torch(
            cuda_available=True,
            bf16_supported=True,
            gpu_name="NVIDIA L4",
            capability=(8, 9),
            selected_devices=selected,
        )
        use_bf16, _ = colab_train.detect_bf16_setting(
            None, device="cuda:1", torch_module=torch_mock,
        )
        self.assertTrue(use_bf16)
        self.assertEqual(selected, ["torch.device(cuda:1)"])


class TestCliArgForwardingAndMain(unittest.TestCase):
    """CLI forwarding must produce valid train_rl.py flags and honor overrides."""

    def test_forwarded_args_parse_cleanly_in_train_rl_parser(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            run_dir = Path(tmpdir) / "run_solo"
            ckpt = run_dir / "checkpoints" / "policy_ep_000050.pt"
            forwarded = colab_train.build_train_rl_args(
                checkpoint_dir=run_dir,
                use_bf16=True,
                scenario_id="solo_conquest",
                hero="random",
                curriculum="default",
                num_envs=64,
                rollout_steps=128,
                checkpoint_every=250,
                resume_path=ckpt,
                extra_args=["--", "--episodes", "500", "--no-combat-oracle"],
            )
            parsed = build_train_rl_parser().parse_args(forwarded)
            self.assertTrue(parsed.ppo)
            self.assertEqual(parsed.curriculum, "default")
            self.assertEqual(parsed.scenario_id, "solo_conquest")
            self.assertEqual(parsed.hero, "random")
            self.assertEqual(parsed.num_envs, 64)
            self.assertEqual(parsed.rollout_steps, 128)
            self.assertEqual(parsed.checkpoint_dir, str(run_dir))
            self.assertEqual(parsed.checkpoint_every, 250)
            self.assertTrue(parsed.bf16)
            self.assertEqual(parsed.resume, str(ckpt))
            self.assertEqual(parsed.episodes, 500)
            self.assertFalse(parsed.combat_oracle)

    def test_curriculum_none_omits_vectorized_only_flags(self) -> None:
        forwarded = colab_train.build_train_rl_args(
            checkpoint_dir=Path("/tmp/mk-test"),
            use_bf16=False,
            curriculum="none",
        )
        self.assertNotIn("--curriculum", forwarded)
        self.assertNotIn("--num-envs", forwarded)
        self.assertNotIn("--rollout-steps", forwarded)
        self.assertIn("--no-bf16", forwarded)

    def test_main_auto_resumes_and_invokes_train_rl_with_bf16_and_gcs_sync(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            run_dir = Path(tmpdir) / "drive_run"
            ckpt_dir = run_dir / "checkpoints"
            ckpt_dir.mkdir(parents=True)
            (ckpt_dir / "policy_ep_000010.pt").write_bytes(b"ep10")
            (ckpt_dir / "policy_ep_000040.pt").write_bytes(b"ep40")
            (ckpt_dir / ".policy_ep_000099.pt.xyz.tmp").write_bytes(b"orphan")

            l4_torch = _fake_torch(
                cuda_available=True,
                bf16_supported=True,
                gpu_name="NVIDIA L4",
                capability=(8, 9),
            )
            recorded_cmds: list[list[str]] = []

            def fake_run(cmd: list[str], **_kwargs: Any) -> subprocess.CompletedProcess[str]:
                recorded_cmds.append(list(cmd))
                return subprocess.CompletedProcess(cmd, 0, stdout="", stderr="")

            orig_detect = colab_train.detect_bf16_setting
            with (
                patch.object(colab_train, "install_dependencies") as mock_install,
                patch.object(colab_train, "run_preflight_version_check") as mock_preflight,
                patch.object(colab_train, "resolve_gcs_tool", return_value="gcloud"),
                patch.object(colab_train, "sync_from_gcs", return_value=True) as mock_pull,
                patch.object(colab_train, "sync_to_gcs") as mock_push,
                patch.object(colab_train, "resolve_train_rl_command", return_value=["mage-knight-train-rl"]),
                patch.object(
                    colab_train,
                    "detect_bf16_setting",
                    side_effect=lambda req, device="auto": orig_detect(req, device=device, torch_module=l4_torch),
                ),
                patch.object(colab_train.subprocess, "run", side_effect=fake_run),
            ):
                rc = colab_train.main([
                    "--checkpoint-dir", str(run_dir),
                    "--scenario-id", "solo_conquest",
                    "--num-envs", "32",
                    "--rollout-steps", "64",
                    "--gcs-bucket", "gs://mk-bucket/run1",
                    "--",
                    "--episodes", "200",
                ])

            self.assertEqual(rc, 0)
            mock_install.assert_called_once()
            mock_preflight.assert_called_once()
            mock_pull.assert_called_once_with("gs://mk-bucket/run1", run_dir)
            mock_push.assert_called_once_with(run_dir, "gs://mk-bucket/run1")
            self.assertEqual(len(recorded_cmds), 1)
            cmd = recorded_cmds[0]
            self.assertEqual(cmd[0], "mage-knight-train-rl")
            parsed = build_train_rl_parser().parse_args(cmd[1:])
            self.assertTrue(parsed.bf16)
            self.assertEqual(parsed.scenario_id, "solo_conquest")
            self.assertEqual(parsed.num_envs, 32)
            self.assertEqual(parsed.rollout_steps, 64)
            self.assertEqual(parsed.resume, str(ckpt_dir / "policy_ep_000040.pt"))
            self.assertEqual(parsed.episodes, 200)

    def test_explicit_resume_takes_precedence_over_auto_discovery(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            run_dir = Path(tmpdir) / "run"
            ckpt_dir = run_dir / "checkpoints"
            ckpt_dir.mkdir(parents=True)
            (ckpt_dir / "policy_ep_000100.pt").write_bytes(b"ep100")
            explicit_ckpt = ckpt_dir / "policy_ep_000010.pt"
            explicit_ckpt.write_bytes(b"ep10")

            t4_torch = _fake_torch(
                cuda_available=True, bf16_supported=False, gpu_name="Tesla T4", capability=(7, 5),
            )
            recorded_cmds: list[list[str]] = []

            def fake_run(cmd: list[str], **_kwargs: Any) -> subprocess.CompletedProcess[str]:
                recorded_cmds.append(list(cmd))
                return subprocess.CompletedProcess(cmd, 0)

            orig_detect = colab_train.detect_bf16_setting
            with (
                patch.object(colab_train, "run_preflight_version_check"),
                patch.object(colab_train, "resolve_train_rl_command", return_value=["mage-knight-train-rl"]),
                patch.object(
                    colab_train,
                    "detect_bf16_setting",
                    side_effect=lambda req, device="auto": orig_detect(req, device=device, torch_module=t4_torch),
                ),
                patch.object(colab_train.subprocess, "run", side_effect=fake_run),
            ):
                rc = colab_train.main([
                    "--skip-install",
                    "--checkpoint-dir", str(run_dir),
                    "--resume", str(explicit_ckpt),
                ])

            self.assertEqual(rc, 0)
            parsed = build_train_rl_parser().parse_args(recorded_cmds[0][1:])
            self.assertEqual(parsed.resume, str(explicit_ckpt))
            self.assertFalse(parsed.bf16)


class TestPreflightAndStorageHelpers(unittest.TestCase):
    """Preflight version drift, wheel install flags, Drive mount guard, and GCS sync."""

    def test_preflight_surfaces_actionable_hint_on_version_drift(self) -> None:
        from mage_knight_sdk.sim.rl.policy_gradient import (
            CHECKPOINT_ENCODING_VERSION,
            CHECKPOINT_VOCABULARY_VERSION,
        )

        # Exercise the real verify_mk_python_versions() check against a stale wheel stub.
        stale_ext = SimpleNamespace(
            FEATURE_ENCODING_VERSION=CHECKPOINT_ENCODING_VERSION - 1,
            FEATURE_VOCABULARY_VERSION=CHECKPOINT_VOCABULARY_VERSION,
        )
        with patch.dict("sys.modules", {"mk_python": stale_ext}):
            with self.assertRaisesRegex(
                RuntimeError,
                r"(?s)version drift detected.*FEATURE_ENCODING_VERSION.*maturin develop --release",
            ):
                colab_train.run_preflight_version_check()

    def test_dry_run_against_real_mk_python_extension_succeeds(self) -> None:
        stdout = io.StringIO()
        with tempfile.TemporaryDirectory() as tmpdir:
            run_dir = Path(tmpdir) / "dry_run"
            ckpt_dir = run_dir / "checkpoints"
            ckpt_dir.mkdir(parents=True)
            (ckpt_dir / "policy_ep_000012.pt").write_bytes(b"ep12")
            (ckpt_dir / "policy_ep_000099.pt.tmp").write_bytes(b"orphan")
            with contextlib.redirect_stdout(stdout):
                rc = colab_train.main([
                    "--skip-install",
                    "--dry-run",
                    "--checkpoint-dir", str(run_dir),
                    "--scenario-id", "solo_conquest",
                    "--num-envs", "8",
                    "--rollout-steps", "32",
                ])
        self.assertEqual(rc, 0)
        output = stdout.getvalue()
        self.assertIn("Auto-resuming from latest checkpoint:", output)
        self.assertIn("policy_ep_000012.pt", output)
        self.assertNotIn("policy_ep_000099.pt.tmp", output)
        self.assertIn("--scenario-id solo_conquest", output)

    def test_curriculum_plan_does_not_conflict_with_default_curriculum(self) -> None:
        forwarded = colab_train.build_train_rl_args(
            checkpoint_dir=Path("/tmp/mk-plan"),
            use_bf16=True,
            curriculum=None,
            curriculum_plan="/tmp/plan.json",
        )
        parsed = build_train_rl_parser().parse_args(forwarded)
        self.assertIsNone(parsed.curriculum)
        self.assertEqual(parsed.curriculum_plan, "/tmp/plan.json")
        self.assertEqual(parsed.num_envs, colab_train.DEFAULT_NUM_ENVS)

        forwarded_extra = colab_train.build_train_rl_args(
            checkpoint_dir=Path("/tmp/mk-plan"),
            use_bf16=True,
            curriculum="default",
            extra_args=["--curriculum-plan", "/tmp/extra_plan.json"],
        )
        parsed_extra = build_train_rl_parser().parse_args(forwarded_extra)
        self.assertIsNone(parsed_extra.curriculum)
        self.assertEqual(parsed_extra.curriculum_plan, "/tmp/extra_plan.json")

    def test_gcs_sync_pushes_on_keyboard_interrupt_and_fails_on_auth_error(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            local_dir = Path(tmpdir) / "run"

            def fake_runner_auth_error(cmd: list[str], **_kwargs: Any) -> subprocess.CompletedProcess[str]:
                return subprocess.CompletedProcess(
                    cmd, 1, stdout="", stderr="ERROR: (gcloud.storage.ls) HTTPError 403: Access denied.",
                )

            with self.assertRaisesRegex(RuntimeError, "403"):
                colab_train.sync_from_gcs(
                    "gs://private-bucket/run", local_dir, tool="gcloud", runner=fake_runner_auth_error,
                )

            l4_torch = _fake_torch(cuda_available=True, bf16_supported=True, gpu_name="NVIDIA L4", capability=(8, 9))
            orig_detect = colab_train.detect_bf16_setting
            with (
                patch.object(colab_train, "run_preflight_version_check"),
                patch.object(colab_train, "resolve_gcs_tool", return_value="gcloud"),
                patch.object(colab_train, "sync_from_gcs", return_value=False),
                patch.object(colab_train, "sync_to_gcs") as mock_push,
                patch.object(colab_train, "resolve_train_rl_command", return_value=["mage-knight-train-rl"]),
                patch.object(
                    colab_train,
                    "detect_bf16_setting",
                    side_effect=lambda req, device="auto": orig_detect(req, device=device, torch_module=l4_torch),
                ),
                patch.object(colab_train.subprocess, "run", side_effect=KeyboardInterrupt),
            ):
                rc = colab_train.main([
                    "--skip-install",
                    "--checkpoint-dir", str(local_dir),
                    "--gcs-bucket", "gs://my-bucket/run",
                ])
            self.assertEqual(rc, 130)
            mock_push.assert_called_once_with(local_dir, "gs://my-bucket/run")

    def test_main_exits_2_on_preflight_drift(self) -> None:
        stderr = io.StringIO()
        with (
            tempfile.TemporaryDirectory() as tmpdir,
            patch.object(
                colab_train,
                "run_preflight_version_check",
                side_effect=RuntimeError("mk_python wheel / SDK version drift detected"),
            ),
            contextlib.redirect_stderr(stderr),
        ):
            rc = colab_train.main(["--skip-install", "--checkpoint-dir", tmpdir])
        self.assertEqual(rc, 2)
        self.assertIn("version drift detected", stderr.getvalue())

    def test_install_dependencies_uses_rolling_wheel_force_reinstall_and_no_deps_sdk(self) -> None:
        runner = MagicMock()
        wheel_url = colab_train.build_wheel_url()
        self.assertTrue(
            wheel_url.endswith(
                f"/releases/download/mk-python-latest/mk_python-{colab_train.resolve_wheel_version()}-cp311-abi3-manylinux_2_28_x86_64.whl"
            )
        )
        sdk_dir = Path("/content/MageKnight/packages/python-sdk")
        colab_train.install_dependencies(
            wheel_url, sdk_dir, python_executable="/usr/bin/python3", runner=runner,
        )
        self.assertEqual(runner.call_count, 2)
        wheel_cmd = runner.call_args_list[0].args[0]
        sdk_cmd = runner.call_args_list[1].args[0]
        self.assertEqual(
            wheel_cmd,
            ["/usr/bin/python3", "-m", "pip", "install", "--no-cache-dir", "--force-reinstall", "--no-deps", wheel_url],
        )
        self.assertEqual(
            sdk_cmd,
            ["/usr/bin/python3", "-m", "pip", "install", "--no-deps", str(sdk_dir)],
        )

    def test_unmounted_drive_guard_raises_unless_mounted_or_overridden(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            fake_mount = Path(tmpdir) / "drive" / "MyDrive"
            with self.assertRaisesRegex(RuntimeError, "drive.mount"):
                colab_train.resolve_checkpoint_dir(
                    None, "solo-v1", drive_mount=fake_mount,
                )

            allowed = colab_train.resolve_checkpoint_dir(
                None, "solo-v1", allow_unmounted_drive=True, drive_mount=fake_mount,
            )
            self.assertEqual(allowed, fake_mount / "mage-knight-rl" / "runs" / "solo-v1")

            fake_mount.mkdir(parents=True)
            mounted = colab_train.resolve_checkpoint_dir(
                None, "solo-v1", drive_mount=fake_mount,
            )
            self.assertEqual(mounted, fake_mount / "mage-knight-rl" / "runs" / "solo-v1")

    def test_gcs_sync_handles_empty_prefix_and_excludes_tmp_files(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            local_dir = Path(tmpdir) / "run"

            def fake_runner_empty(cmd: list[str], **_kwargs: Any) -> subprocess.CompletedProcess[str]:
                return subprocess.CompletedProcess(
                    cmd, 1, stdout="", stderr="ERROR: One or more URLs matched no objects.",
                )

            synced = colab_train.sync_from_gcs(
                "gs://my-bucket/prefix/", local_dir, tool="gcloud", runner=fake_runner_empty,
            )
            self.assertFalse(synced)

            push_cmds: list[list[str]] = []

            def fake_runner_push(cmd: list[str], **_kwargs: Any) -> subprocess.CompletedProcess[str]:
                push_cmds.append(list(cmd))
                return subprocess.CompletedProcess(cmd, 0, stdout="", stderr="")

            colab_train.sync_to_gcs(
                local_dir, "gs://my-bucket/prefix/", tool="gsutil", runner=fake_runner_push,
            )
            self.assertEqual(
                push_cmds,
                [["gsutil", "-m", "rsync", "-r", "-x", r".*\.tmp$", str(local_dir), "gs://my-bucket/prefix"]],
            )


class TestColabNotebookStructure(unittest.TestCase):
    """Launcher notebook must be valid nbformat v4 and delegate to colab_train.py."""

    def test_notebook_is_valid_nbformat_v4_and_thin_launcher(self) -> None:
        nb_path = Path(__file__).resolve().parent.parent / "notebooks" / "colab_train.ipynb"
        self.assertTrue(nb_path.is_file(), f"Missing notebook at {nb_path}")
        payload = json.loads(nb_path.read_text(encoding="utf-8"))

        self.assertEqual(payload.get("nbformat"), 4)
        self.assertIsInstance(payload.get("nbformat_minor"), int)
        self.assertIsInstance(payload.get("metadata"), dict)
        cells = payload.get("cells")
        self.assertIsInstance(cells, list)
        self.assertGreaterEqual(len(cells), 4)

        all_sources: list[str] = []
        for idx, cell in enumerate(cells):
            self.assertIn(cell.get("cell_type"), ("markdown", "code"), f"cell {idx}")
            self.assertIsInstance(cell.get("metadata"), dict, f"cell {idx}")
            self.assertIsInstance(cell.get("source"), list, f"cell {idx}")
            if cell["cell_type"] == "code":
                self.assertIn("execution_count", cell, f"cell {idx}")
                self.assertIn("outputs", cell, f"cell {idx}")
            all_sources.append("".join(cell["source"]))

        combined = "\n".join(all_sources)
        self.assertIn("drive.mount", combined)
        self.assertIn("colab_train.py", combined)
        self.assertIn("tensorboard", combined)
        # Thin launcher invariant: notebook must not duplicate PPO training loops.
        self.assertNotIn("optimize_ppo", combined)
        self.assertNotIn("ReinforcePolicy", combined)


if __name__ == "__main__":
    unittest.main()
