"""Unit and integration tests for the Google Colab GPU training runner and launcher notebook."""

from __future__ import annotations

import contextlib
import importlib.util
import io
import json
import os
import signal
import subprocess
import tempfile
import tomllib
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
    native_bf16: bool = False,
    emulated_bf16: bool | None = None,
    gpu_name: str = "Tesla T4",
    capability: tuple[int, int] = (7, 5),
    devices: dict[int, tuple[str, tuple[int, int], bool, bool]] | None = None,
    selected_devices: list[object] | None = None,
) -> SimpleNamespace:
    """Create a fake `torch` module supporting per-device CUDA context switching."""
    emul = native_bf16 if emulated_bf16 is None else emulated_bf16
    per_device = devices or {0: (gpu_name, capability, native_bf16, emul)}
    active_idx = 0

    def _parse_idx(dev: object) -> int:
        if isinstance(dev, int):
            return dev
        text = str(dev)
        if ":" in text:
            _, _, tail = text.partition(":")
            digits = "".join(ch for ch in tail if ch.isdigit())
            if digits:
                return int(digits)
        return 0

    @contextlib.contextmanager
    def device_ctx(dev: object):
        nonlocal active_idx
        prev = active_idx
        active_idx = _parse_idx(dev)
        if selected_devices is not None:
            selected_devices.append(dev)
        try:
            yield
        finally:
            active_idx = prev

    def is_bf16_supported(*, including_emulation: bool = True) -> bool:
        _, _, dev_native, dev_emul = per_device[active_idx]
        return dev_emul if including_emulation else dev_native

    cuda = SimpleNamespace(
        is_available=lambda: cuda_available,
        is_bf16_supported=is_bf16_supported,
        get_device_name=lambda idx=0: per_device[idx][0],
        get_device_capability=lambda idx=0: per_device[idx][1],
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

    def test_falls_back_to_policy_phase_when_absent_or_newer_than_policy_ep(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            run_dir = Path(tmpdir) / "phase_fallback"
            ckpt_dir = run_dir / "checkpoints"
            ckpt_dir.mkdir(parents=True)

            # 1. Phase checkpoint only (no policy_ep_*.pt yet) -> returns phase checkpoint.
            phase0 = ckpt_dir / "policy_phase_0_warmup.pt"
            phase0.write_bytes(b"phase0")
            (ckpt_dir / "policy_phase_9_corrupt.pt.tmp").write_bytes(b"orphan")
            self.assertEqual(colab_train.find_latest_checkpoint(run_dir), phase0)

            # 2. policy_ep_*.pt newer than phase0 -> prefers policy_ep_*.pt.
            ep10 = ckpt_dir / "policy_ep_000010.pt"
            ep10.write_bytes(b"ep10")
            os.utime(phase0, ns=(1_000_000_000, 1_000_000_000))
            os.utime(ep10, ns=(2_000_000_000, 2_000_000_000))
            self.assertEqual(colab_train.find_latest_checkpoint(run_dir), ep10)

            # 3. Newer phase1 checkpoint saved after ep10 -> prefers phase1 checkpoint.
            phase1 = ckpt_dir / "policy_phase_1_city.pt"
            phase1.write_bytes(b"phase1")
            os.utime(phase1, ns=(3_000_000_000, 3_000_000_000))
            self.assertEqual(colab_train.find_latest_checkpoint(run_dir), phase1)

    def test_checkpoint_discovery_resists_scrambled_mtimes_and_1s_ties(self) -> None:
        """F1 regression: real checkpoint metadata episode & phase_idx beat scrambled mtimes."""
        import torch

        with tempfile.TemporaryDirectory() as tmpdir:
            run_dir = Path(tmpdir) / "scrambled_run"
            ckpt_dir = run_dir / "checkpoints"
            ckpt_dir.mkdir(parents=True)

            phase0 = ckpt_dir / "policy_phase_0_solo_conquest_1.pt"
            phase1 = ckpt_dir / "policy_phase_1_refresher.pt"
            ep40k = ckpt_dir / "policy_ep_040000.pt"
            torch.save({"metadata": {"episode": 25000}}, phase0)
            torch.save({"metadata": {"episode": 27500}}, phase1)
            torch.save({"metadata": {"episode": 40000}}, ep40k)

            # Scramble mtimes so older phase0 looks newest (e.g. Drive/GCS rsync copy order).
            os.utime(ep40k, ns=(1_000_000_000, 1_000_000_000))
            os.utime(phase1, ns=(2_000_000_000, 2_000_000_000))
            os.utime(phase0, ns=(9_000_000_000, 9_000_000_000))

            # Must pick ep40k (episode 40000 > phase1 27500 > phase0 25000), never rolling back.
            self.assertEqual(colab_train.find_latest_checkpoint(run_dir), ep40k)

            # Without ep40k, higher phase_idx (phase1) must beat newer-mtime phase0.
            ep40k.unlink()
            self.assertEqual(colab_train.find_latest_checkpoint(run_dir), phase1)

            # 1-second Drive FUSE tie: phase1 (ep 27500) beats ep25000 even at identical mtime.
            ep25k = ckpt_dir / "policy_ep_025000.pt"
            torch.save({"metadata": {"episode": 25000}}, ep25k)
            os.utime(ep25k, ns=(5_000_000_000, 5_000_000_000))
            os.utime(phase1, ns=(5_000_000_000, 5_000_000_000))
            self.assertEqual(colab_train.find_latest_checkpoint(run_dir), phase1)


class TestBf16GpuGating(unittest.TestCase):
    """GPU capability gating must enable native bf16 on L4/A100/H100 and protect T4/CPU."""

    def test_auto_enables_bf16_on_l4_a100_h100(self) -> None:
        for gpu_name, cap in (
            ("NVIDIA L4", (8, 9)),
            ("NVIDIA A100-SXM4-40GB", (8, 0)),
            ("NVIDIA H100 80GB HBM3", (9, 0)),
        ):
            torch_mock = _fake_torch(
                cuda_available=True,
                native_bf16=True,
                gpu_name=gpu_name,
                capability=cap,
            )
            use_bf16, notice = colab_train.detect_bf16_setting(None, torch_module=torch_mock)
            self.assertTrue(use_bf16, gpu_name)
            self.assertIn(gpu_name, notice)
            self.assertIn("auto-enabling --bf16", notice)

    def test_auto_disables_bf16_on_t4_even_when_emulated_bf16_is_true_unless_forced(self) -> None:
        # PyTorch >= 2.3 returns True on T4 (sm_75) when including_emulation=True,
        # and False when including_emulation=False.
        t4_torch = _fake_torch(
            cuda_available=True,
            native_bf16=False,
            emulated_bf16=True,
            gpu_name="Tesla T4",
            capability=(7, 5),
        )
        self.assertTrue(t4_torch.cuda.is_bf16_supported())
        self.assertFalse(t4_torch.cuda.is_bf16_supported(including_emulation=False))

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
            native_bf16=True,
            gpu_name="NVIDIA L4",
            capability=(8, 9),
        )
        disabled, notice = colab_train.detect_bf16_setting(False, torch_module=l4_torch)
        self.assertFalse(disabled)
        self.assertIn("--no-bf16", notice)

        cpu_torch = _fake_torch(cuda_available=False, native_bf16=False)
        cpu_bf16, cpu_notice = colab_train.detect_bf16_setting(None, torch_module=cpu_torch)
        self.assertFalse(cpu_bf16)
        self.assertIn("No CUDA GPU active", cpu_notice)

        explicit_cpu_bf16, _ = colab_train.detect_bf16_setting(
            None, device="cpu", torch_module=l4_torch,
        )
        self.assertFalse(explicit_cpu_bf16)

    def test_explicit_cuda_index_queries_capability_inside_selected_device_context(self) -> None:
        # Device 0 (T4) lacks native bf16 while Device 1 (L4) supports native bf16.
        # Querying outside cuda:1's context returns False and fails this test.
        selected: list[object] = []
        heterogeneous_torch = _fake_torch(
            cuda_available=True,
            devices={
                0: ("Tesla T4", (7, 5), False, True),
                1: ("NVIDIA L4", (8, 9), True, True),
            },
            selected_devices=selected,
        )
        bf16_dev0, notice_dev0 = colab_train.detect_bf16_setting(
            None, device="cuda:0", torch_module=heterogeneous_torch,
        )
        self.assertFalse(bf16_dev0)
        self.assertIn("Tesla T4", notice_dev0)

        bf16_dev1, notice_dev1 = colab_train.detect_bf16_setting(
            None, device="cuda:1", torch_module=heterogeneous_torch,
        )
        self.assertTrue(bf16_dev1)
        self.assertIn("NVIDIA L4", notice_dev1)
        self.assertEqual(selected, ["torch.device(cuda:0)", "torch.device(cuda:1)"])


class TestCliArgForwardingAndMain(unittest.TestCase):
    """CLI forwarding must produce valid train_rl.py flags and honor overrides."""

    def test_forwarded_args_parse_cleanly_in_train_rl_parser(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            run_dir = (Path(tmpdir) / "run_solo").resolve()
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
            self.assertFalse(parsed.commerce_oracle)
            self.assertAlmostEqual(parsed.target_kl, 0.02)

    def test_pure_neural_defaults_applied_and_overridable_in_extra_args(self) -> None:
        # Defaults disable both oracles and enable target_kl=0.02.
        default_forwarded = colab_train.build_train_rl_args(
            checkpoint_dir=Path("/tmp/mk-pure"),
            use_bf16=True,
            scenario_id="solo_conquest",
            curriculum="solo_conquest_mixed",
        )
        self.assertIn("--no-combat-oracle", default_forwarded)
        self.assertIn("--no-commerce-oracle", default_forwarded)
        self.assertIn("--target-kl", default_forwarded)
        parsed_default = build_train_rl_parser().parse_args(default_forwarded)
        self.assertFalse(parsed_default.combat_oracle)
        self.assertFalse(parsed_default.commerce_oracle)
        self.assertAlmostEqual(parsed_default.target_kl, 0.02)

        # Explicit overrides in extra_args take precedence.
        override_forwarded = colab_train.build_train_rl_args(
            checkpoint_dir=Path("/tmp/mk-override"),
            use_bf16=False,
            extra_args=["--combat-oracle", "--commerce-oracle", "--target-kl", "0.05"],
        )
        self.assertNotIn("--no-combat-oracle", override_forwarded)
        self.assertNotIn("--no-commerce-oracle", override_forwarded)
        parsed_override = build_train_rl_parser().parse_args(override_forwarded)
        self.assertTrue(parsed_override.combat_oracle)
        self.assertTrue(parsed_override.commerce_oracle)
        self.assertAlmostEqual(parsed_override.target_kl, 0.05)

        # Auto-resume strips --init-weights (and all unambiguous argparse prefixes) on Stage 2 reconnect.
        for prefix_args in (
            ["--init-weights", "/tmp/mk-stage1/checkpoints/policy_final.pt"],
            ["--init", "/tmp/mk-stage1/checkpoints/policy_final.pt"],
            ["--ini", "/tmp/mk-stage1/checkpoints/policy_final.pt"],
            ["--in", "/tmp/mk-stage1/checkpoints/policy_final.pt"],
            ["--i", "/tmp/mk-stage1/checkpoints/policy_final.pt"],
            ["--init=/tmp/mk-stage1/checkpoints/policy_final.pt"],
        ):
            with self.subTest(prefix_args=prefix_args):
                resumed_stage2 = colab_train.build_train_rl_args(
                    checkpoint_dir=Path("/tmp/mk-stage2"),
                    use_bf16=True,
                    resume_path=Path("/tmp/mk-stage2/checkpoints/policy_ep_000100.pt"),
                    extra_args=[*prefix_args, "--learning-rate", "1e-4"],
                )
                parsed_stage2 = build_train_rl_parser().parse_args(resumed_stage2)
                self.assertIsNone(parsed_stage2.init_weights)
                self.assertEqual(
                    parsed_stage2.resume,
                    str(Path("/tmp/mk-stage2/checkpoints/policy_ep_000100.pt").resolve()),
                )
                self.assertAlmostEqual(parsed_stage2.learning_rate, 1e-4)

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

    def test_main_discovers_checkpoint_pulled_from_gcs_and_invokes_train_rl(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            # Local directory starts completely empty: auto-resume MUST run AFTER GCS pull.
            run_dir = (Path(tmpdir) / "drive_run").resolve()

            def fake_pull(_uri: str, dest: Path) -> bool:
                ckpt_dir = dest / "checkpoints"
                ckpt_dir.mkdir(parents=True, exist_ok=True)
                (ckpt_dir / "policy_ep_000010.pt").write_bytes(b"ep10")
                (ckpt_dir / "policy_ep_000040.pt").write_bytes(b"ep40")
                (ckpt_dir / ".policy_ep_000099.pt.xyz.tmp").write_bytes(b"orphan")
                return True

            l4_torch = _fake_torch(
                cuda_available=True,
                native_bf16=True,
                gpu_name="NVIDIA L4",
                capability=(8, 9),
            )
            recorded_cmds: list[list[str]] = []

            def fake_run_process(cmd: list[str]) -> int:
                recorded_cmds.append(list(cmd))
                return 0

            orig_detect = colab_train.detect_bf16_setting
            with (
                patch.object(colab_train, "install_dependencies") as mock_install,
                patch.object(colab_train, "run_preflight_version_check") as mock_preflight,
                patch.object(colab_train, "resolve_gcs_tool", return_value="gcloud"),
                patch.object(colab_train, "sync_from_gcs", side_effect=fake_pull) as mock_pull,
                patch.object(colab_train, "sync_to_gcs") as mock_push,
                patch.object(colab_train, "resolve_train_rl_command", return_value=["mage-knight-train-rl"]),
                patch.object(
                    colab_train,
                    "detect_bf16_setting",
                    side_effect=lambda req, device="auto": orig_detect(req, device=device, torch_module=l4_torch),
                ),
                patch.object(colab_train, "_run_training_process", side_effect=fake_run_process),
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
            self.assertEqual(parsed.resume, str(run_dir / "checkpoints" / "policy_ep_000040.pt"))
            self.assertEqual(parsed.episodes, 200)

    def test_explicit_tilde_resume_expands_derives_run_dir_and_overrides_default_drive(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            fake_home = Path(tmpdir).resolve()
            run_dir = fake_home / "runA"
            ckpt_dir = run_dir / "checkpoints"
            ckpt_dir.mkdir(parents=True)
            (ckpt_dir / "policy_ep_000100.pt").write_bytes(b"ep100")
            explicit_ckpt = ckpt_dir / "policy_ep_000010.pt"
            explicit_ckpt.write_bytes(b"ep10")

            t4_torch = _fake_torch(
                cuda_available=True, native_bf16=False, emulated_bf16=True,
                gpu_name="Tesla T4", capability=(7, 5),
            )
            recorded_cmds: list[list[str]] = []

            orig_detect = colab_train.detect_bf16_setting
            with (
                patch.dict(os.environ, {"HOME": str(fake_home)}),
                patch.object(colab_train, "run_preflight_version_check"),
                patch.object(colab_train, "resolve_train_rl_command", return_value=["mage-knight-train-rl"]),
                patch.object(
                    colab_train,
                    "detect_bf16_setting",
                    side_effect=lambda req, device="auto": orig_detect(req, device=device, torch_module=t4_torch),
                ),
                patch.object(colab_train, "_run_training_process", side_effect=lambda cmd: recorded_cmds.append(cmd) or 0),
            ):
                rc = colab_train.main([
                    "--skip-install",
                    "--resume", "~/runA/checkpoints/policy_ep_000010.pt",
                ])

            self.assertEqual(rc, 0)
            parsed = build_train_rl_parser().parse_args(recorded_cmds[0][1:])
            self.assertEqual(parsed.checkpoint_dir, str(run_dir))
            self.assertEqual(parsed.resume, str(explicit_ckpt))
            self.assertFalse(parsed.bf16)

    def test_forwarded_abbreviated_and_tilde_options_after_double_dash_align_end_to_end(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            fake_home = Path(tmpdir).resolve()
            dir_a = fake_home / "dirA"
            dir_b = fake_home / "dirB"
            (dir_a / "checkpoints").mkdir(parents=True)
            (dir_b / "checkpoints").mkdir(parents=True)
            (dir_a / "checkpoints" / "policy_ep_000010.pt").write_bytes(b"a10")
            (dir_b / "checkpoints" / "policy_ep_000077.pt").write_bytes(b"b77")

            l4_torch = _fake_torch(
                cuda_available=True, native_bf16=True, gpu_name="NVIDIA L4", capability=(8, 9),
            )
            recorded_cmds: list[list[str]] = []
            orig_detect = colab_train.detect_bf16_setting

            with (
                patch.dict(os.environ, {"HOME": str(fake_home)}),
                patch.object(colab_train, "run_preflight_version_check"),
                patch.object(colab_train, "resolve_gcs_tool", return_value="gcloud"),
                patch.object(colab_train, "sync_from_gcs", return_value=True) as mock_pull,
                patch.object(colab_train, "sync_to_gcs") as mock_push,
                patch.object(colab_train, "resolve_train_rl_command", return_value=["mage-knight-train-rl"]),
                patch.object(
                    colab_train,
                    "detect_bf16_setting",
                    side_effect=lambda req, device="auto": orig_detect(req, device=device, torch_module=l4_torch),
                ),
                patch.object(colab_train, "_run_training_process", side_effect=lambda cmd: recorded_cmds.append(cmd) or 0),
            ):
                # Uses argparse abbreviation (`--checkpoint-d`) AND `~` expansion after `--`.
                rc = colab_train.main([
                    "--skip-install",
                    "--checkpoint-dir", str(dir_a),
                    "--gcs-bucket", "gs://mk-bucket/runB",
                    "--",
                    "--checkpoint-d", "~/dirB",
                    "--no-bf16",
                ])

            self.assertEqual(rc, 0)
            mock_pull.assert_called_once_with("gs://mk-bucket/runB", dir_b)
            mock_push.assert_called_once_with(dir_b, "gs://mk-bucket/runB")
            parsed = build_train_rl_parser().parse_args(recorded_cmds[0][1:])
            self.assertEqual(parsed.checkpoint_dir, str(dir_b))
            self.assertEqual(parsed.resume, str(dir_b / "checkpoints" / "policy_ep_000077.pt"))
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
            FEATURE_ENCODING_VERSION_V2=CHECKPOINT_ENCODING_VERSION - 1,
            FEATURE_VOCABULARY_VERSION=CHECKPOINT_VOCABULARY_VERSION,
        )
        with patch.dict("sys.modules", {"mk_python": stale_ext}):
            with self.assertRaisesRegex(
                RuntimeError,
                r"(?s)version drift detected.*FEATURE_ENCODING_VERSION_V2.*maturin develop --release",
            ):
                colab_train.run_preflight_version_check()

    def test_preflight_catches_missing_rl_dependency_cleanly(self) -> None:
        with patch.dict("sys.modules", {"mage_knight_sdk.sim.rl.policy_gradient": None}):
            with self.assertRaisesRegex(RuntimeError, "Missing required RL dependency"):
                colab_train.run_preflight_version_check()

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

    def test_real_end_to_end_curriculum_auto_resume_ignores_orphan_tmp(self) -> None:
        """Prove default-curriculum PPO saves and resumes policy_ep_*.pt end-to-end."""
        with tempfile.TemporaryDirectory() as tmpdir:
            run_dir = Path(tmpdir) / "e2e_resume"
            common_args = [
                "--skip-install",
                "--checkpoint-dir", str(run_dir),
                "--scenario-id", "solo_conquest",
                "--hero", "random",
                "--num-envs", "2",
                "--rollout-steps", "4",
                "--checkpoint-every", "2",
                "--",
                "--episodes", "2",
                "--max-steps", "2",
                "--embedding-dim", "8",
                "--d-model", "32",
                "--n-heads", "2",
                "--n-layers", "1",
                "--ffn-mult", "2",
            ]
            # Run 1: fresh start creates policy_ep_000004.pt.
            self.assertEqual(colab_train.main(common_args), 0)
            first_ckpt = run_dir / "checkpoints" / "policy_ep_000004.pt"
            self.assertTrue(first_ckpt.is_file())

            # Plant higher-numbered orphan temp files that must be ignored on reconnect.
            (run_dir / "checkpoints" / ".policy_ep_000099.pt.interrupted.tmp").write_bytes(b"corrupt")
            (run_dir / "checkpoints" / "policy_ep_000150.pt.tmp").write_bytes(b"corrupt")

            # Run 2: auto-resumes from episode 4 (phase checkpoint newer than ep 4) with target 8 episodes.
            run2_args = [
                "8" if idx > 0 and common_args[idx - 1] == "--episodes" else arg
                for idx, arg in enumerate(common_args)
            ]
            stdout = io.StringIO()
            with contextlib.redirect_stdout(stdout):
                rc2 = colab_train.main(run2_args)
            self.assertEqual(rc2, 0)
            self.assertIn("Auto-resuming from latest checkpoint:", stdout.getvalue())
            self.assertIn("policy_phase_0_full_game.pt", stdout.getvalue())
            self.assertTrue((run_dir / "checkpoints" / "policy_ep_000008.pt").is_file())

    def test_colab_auto_resume_mid_phase_1_three_phase_curriculum_monotonic_lr(self) -> None:
        """Edge Case 1 end-to-end: colab_train.py auto-resume skips Phase 0 and decays LR monotonically."""
        from mage_knight_sdk.cli import train_rl
        from mage_knight_sdk.sim.rl.policy_gradient import ReinforcePolicy

        with tempfile.TemporaryDirectory() as tmpdir:
            root = Path(tmpdir).resolve()
            run_dir = root / "three_phase_colab"
            plan_path = root / "three_phase_plan.json"
            rcfg = {"fame_delta_scale": 0.0, "game_score_delta_scale": 1.0}
            plan_path.write_text(
                json.dumps({
                    "schema_version": 1,
                    "plan_type": "adaptive_curriculum",
                    "source_suite_id": "test-3phase",
                    "source_suite_hash": "hash",
                    "target_success_band": [0.4, 0.7],
                    "requirements": {"combat_oracle": False, "commerce_oracle": False},
                    "phases": [
                        {
                            "name": "phase_zero",
                            "hero": "random",
                            "scenario_id": "solo_conquest",
                            "episodes": 4,
                            "max_steps": 2,
                            "early_term_fame_step": 0,
                            "scenario": {"type": "CombatDrill", "enemy_tokens": ["diggers_1"], "is_fortified": False},
                            "reward_config": rcfg,
                        },
                        {
                            "name": "phase_one",
                            "hero": "random",
                            "scenario_id": "solo_conquest",
                            "episodes": 8,
                            "max_steps": 2,
                            "early_term_fame_step": 0,
                            "scenario": {"type": "CombatDrill", "enemy_tokens": ["prowlers_1"], "is_fortified": False},
                            "reward_config": rcfg,
                        },
                        {
                            "name": "phase_two",
                            "hero": "random",
                            "scenario_id": "solo_conquest",
                            "episodes": 4,
                            "max_steps": 2,
                            "early_term_fame_step": 0,
                            "scenario": {"type": "CombatDrill", "enemy_tokens": ["diggers_1"], "is_fortified": False},
                            "reward_config": rcfg,
                        },
                    ],
                }),
                encoding="utf-8",
            )

            # Simulate Run 1 getting preempted mid-Phase 1 right after saving policy_ep_000008.pt.
            orig_save = ReinforcePolicy.save_checkpoint

            class _Preempt(Exception):
                pass

            def stop_at_ep8(self: ReinforcePolicy, path: str | Path, *a: Any, **kw: Any) -> None:
                orig_save(self, path, *a, **kw)
                if Path(path).name == "policy_ep_000008.pt":
                    raise _Preempt()

            with patch.object(ReinforcePolicy, "save_checkpoint", stop_at_ep8):
                with self.assertRaises(_Preempt):
                    train_rl.main([
                        "--ppo",
                        "--curriculum-plan", str(plan_path),
                        "--hero", "random",
                        "--num-envs", "2",
                        "--rollout-steps", "4",
                        "--checkpoint-every", "4",
                        "--ppo-epochs", "1",
                        "--mini-batch-size", "8",
                        "--learning-rate", "1e-3",
                        "--lr-decay",
                        "--device", "cpu",
                        "--embedding-dim", "8",
                        "--d-model", "32",
                        "--n-heads", "2",
                        "--n-layers", "1",
                        "--ffn-mult", "2",
                        "--checkpoint-dir", str(run_dir),
                    ])

            # Ensure Phase 1 periodic ep 8 checkpoint is strictly newer than Phase 0 boundary checkpoint.
            ep8_ckpt = run_dir / "checkpoints" / "policy_ep_000008.pt"
            self.assertTrue(ep8_ckpt.is_file())
            lines_before = len((run_dir / "training_log.ndjson").read_text(encoding="utf-8").splitlines())

            # Run 2 via colab_train.py auto-resume (spawns real mage-knight-train-rl subprocess).
            stdout = io.StringIO()
            with contextlib.redirect_stdout(stdout):
                rc = colab_train.main([
                    "--skip-install",
                    "--checkpoint-dir", str(run_dir),
                    "--curriculum-plan", str(plan_path),
                    "--hero", "random",
                    "--num-envs", "2",
                    "--rollout-steps", "4",
                    "--checkpoint-every", "4",
                    "--device", "cpu",
                    "--",
                    "--ppo-epochs", "1",
                    "--mini-batch-size", "8",
                    "--learning-rate", "1e-3",
                    "--lr-decay",
                    "--embedding-dim", "8",
                    "--d-model", "32",
                    "--n-heads", "2",
                    "--n-layers", "1",
                    "--ffn-mult", "2",
                ])
            self.assertEqual(rc, 0)
            self.assertIn("Auto-resuming from latest checkpoint:", stdout.getvalue())
            self.assertIn("policy_ep_000008.pt", stdout.getvalue())

            records = [
                json.loads(line)
                for line in (run_dir / "training_log.ndjson").read_text(encoding="utf-8").splitlines()
            ]
            resumed = records[lines_before:]
            self.assertNotIn("phase_zero", [r["phase"] for r in resumed])
            self.assertEqual([r["phase"] for r in resumed].count("phase_one"), 4)
            self.assertEqual([r["phase"] for r in resumed].count("phase_two"), 4)
            self.assertEqual(len(records), 16)

            lrs = [float(r["optimization"]["learning_rate"]) for r in records]
            self.assertGreater(lrs[0], 0.0)
            for earlier, later in zip(lrs, lrs[1:]):
                self.assertLessEqual(later, earlier + 1e-12, msg=f"LR jumped upward: {lrs}")
            self.assertLess(lrs[lines_before], lrs[lines_before - 1])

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
            extra_args=["--curriculum-p", "/tmp/extra_plan.json"],
        )
        parsed_extra = build_train_rl_parser().parse_args(forwarded_extra)
        self.assertIsNone(parsed_extra.curriculum)
        self.assertEqual(parsed_extra.curriculum_plan, "/tmp/extra_plan.json")

    def test_wheel_version_reads_pyproject_and_install_invalidates_caches(self) -> None:
        # Independently read packages/engine-rs/pyproject.toml rather than calling the SUT.
        repo_root = Path(__file__).resolve().parent.parent.parent.parent
        pyproject_data = tomllib.loads(
            (repo_root / "packages" / "engine-rs" / "pyproject.toml").read_text(encoding="utf-8"),
        )
        expected_version = pyproject_data["project"]["version"]
        self.assertEqual(colab_train.resolve_wheel_version(), expected_version)

        # Verify custom version parsing and missing-file fallback.
        with tempfile.TemporaryDirectory() as tmpdir:
            fake_repo = Path(tmpdir)
            self.assertEqual(
                colab_train.resolve_wheel_version(repo_root=fake_repo),
                colab_train.DEFAULT_WHEEL_VERSION,
            )
            fake_pyproject = fake_repo / "packages" / "engine-rs" / "pyproject.toml"
            fake_pyproject.parent.mkdir(parents=True)
            fake_pyproject.write_text('[project]\nname = "mk_python"\nversion = "9.8.7"\n', encoding="utf-8")
            self.assertEqual(colab_train.resolve_wheel_version(repo_root=fake_repo), "9.8.7")

        runner = MagicMock()
        wheel_url = colab_train.build_wheel_url()
        self.assertEqual(
            wheel_url,
            f"https://github.com/mage-knight-digital/MageKnight/releases/download/mk-python-latest/mk_python-{expected_version}-cp311-abi3-manylinux_2_28_x86_64.whl",
        )
        sdk_dir = Path("/content/MageKnight/packages/python-sdk")
        with patch.object(colab_train.importlib, "invalidate_caches") as mock_invalidate:
            colab_train.install_dependencies(
                wheel_url, sdk_dir, python_executable="/usr/bin/python3", runner=runner,
            )
        self.assertEqual(runner.call_count, 2)
        mock_invalidate.assert_called_once()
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

    def test_unmounted_drive_guard_normalizes_relative_and_dotdot_paths(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            root = Path(tmpdir).resolve()
            fake_mount = root / "drive" / "MyDrive"
            with self.assertRaisesRegex(RuntimeError, "drive.mount"):
                colab_train.resolve_checkpoint_dir(
                    None, "solo-v1", drive_mount=fake_mount,
                )

            # Relative path inside drive root from parent cwd must still trigger the guard.
            prev_cwd = os.getcwd()
            try:
                os.chdir(root)
                with self.assertRaisesRegex(RuntimeError, "drive.mount"):
                    colab_train.resolve_checkpoint_dir(
                        "drive/MyDrive/run1", "solo-v1", drive_mount=fake_mount,
                    )
            finally:
                os.chdir(prev_cwd)

            # Path that traverses out of drive root via `..` must NOT false-positive.
            escaped = colab_train.resolve_checkpoint_dir(
                str(root / "drive" / "foo" / ".." / ".." / "local_run"),
                "solo-v1",
                drive_mount=fake_mount,
            )
            self.assertEqual(escaped, root / "local_run")

            allowed = colab_train.resolve_checkpoint_dir(
                None, "solo-v1", allow_unmounted_drive=True, drive_mount=fake_mount,
            )
            self.assertEqual(allowed, fake_mount / "mage-knight-rl" / "runs" / "solo-v1")

            # An ordinary local directory (e.g. left over from --allow-unmounted-drive) must
            # still be rejected when Drive is not actually mounted.
            fake_mount.mkdir(parents=True)
            with self.assertRaisesRegex(RuntimeError, "drive.mount"):
                colab_train.resolve_checkpoint_dir(
                    None, "solo-v1", drive_mount=fake_mount,
                )

            with patch.object(
                colab_train.os.path,
                "ismount",
                side_effect=lambda p: Path(p) == fake_mount.parent,
            ):
                mounted = colab_train.resolve_checkpoint_dir(
                    None, "solo-v1", drive_mount=fake_mount,
                )
            self.assertEqual(mounted, fake_mount / "mage-knight-rl" / "runs" / "solo-v1")

    def test_gcs_sync_preserves_newer_local_files_handles_empty_prefix_and_excludes_tmp(self) -> None:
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

            for tool, expected_pull in (
                (
                    "gcloud",
                    [
                        "gcloud", "storage", "rsync",
                        "--recursive",
                        "--skip-if-dest-has-newer-mtime",
                        r"--exclude=.*\.tmp$",
                        "gs://my-bucket/prefix",
                        str(local_dir),
                    ],
                ),
                (
                    "gsutil",
                    [
                        "gsutil", "-m", "rsync", "-r", "-u", "-x", r".*\.tmp$",
                        "gs://my-bucket/prefix",
                        str(local_dir),
                    ],
                ),
            ):
                pull_cmds: list[list[str]] = []

                def fake_pull_ok(cmd: list[str], **_kwargs: Any) -> subprocess.CompletedProcess[str]:
                    pull_cmds.append(list(cmd))
                    return subprocess.CompletedProcess(cmd, 0, stdout="", stderr="")

                self.assertTrue(
                    colab_train.sync_from_gcs(
                        "gs://my-bucket/prefix/", local_dir, tool=tool, runner=fake_pull_ok,
                    )
                )
                self.assertEqual(pull_cmds[-1], expected_pull)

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

    def test_gcs_sync_reaps_child_on_sigterm_and_keyboard_interrupt_and_fails_on_auth_error(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            local_dir = (Path(tmpdir) / "run").resolve()

            def fake_runner_auth_error(cmd: list[str], **_kwargs: Any) -> subprocess.CompletedProcess[str]:
                return subprocess.CompletedProcess(
                    cmd, 1, stdout="", stderr="ERROR: (gcloud.storage.ls) HTTPError 403: Access denied.",
                )

            with self.assertRaisesRegex(RuntimeError, "403"):
                colab_train.sync_from_gcs(
                    "gs://private-bucket/run", local_dir, tool="gcloud", runner=fake_runner_auth_error,
                )

            l4_torch = _fake_torch(cuda_available=True, native_bf16=True, gpu_name="NVIDIA L4", capability=(8, 9))
            orig_detect = colab_train.detect_bf16_setting

            # 1. Verify SIGTERM terminates child and runs final GCS push.
            class _SigtermProc:
                def __init__(self, *_args: Any, **_kwargs: Any) -> None:
                    self.terminated = False

                def poll(self) -> int | None:
                    return -signal.SIGTERM if self.terminated else None

                def terminate(self) -> None:
                    self.terminated = True

                def wait(self, timeout: float | None = None) -> int:
                    os.kill(os.getpid(), signal.SIGTERM)
                    return -signal.SIGTERM

            sigterm_procs: list[_SigtermProc] = []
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
                patch.object(colab_train.subprocess, "Popen", side_effect=lambda *a, **kw: sigterm_procs.append(_SigtermProc(*a, **kw)) or sigterm_procs[-1]),
            ):
                rc = colab_train.main([
                    "--skip-install",
                    "--checkpoint-dir", str(local_dir),
                    "--gcs-bucket", "gs://my-bucket/run",
                ])
            self.assertEqual(rc, 143)
            self.assertTrue(sigterm_procs[0].terminated)
            mock_push.assert_called_once_with(local_dir, "gs://my-bucket/run")

            # 2. Verify KeyboardInterrupt inside real _run_training_process terminates, kills on
            #    timeout, reaps the child BEFORE sync_to_gcs runs, and returns 130.
            events: list[str] = []

            class _StubbornInterruptProc:
                def __init__(self, *_args: Any, **_kwargs: Any) -> None:
                    self.wait_calls = 0
                    self.reaped = False

                def poll(self) -> int | None:
                    return 0 if self.reaped else None

                def terminate(self) -> None:
                    events.append("terminate")

                def kill(self) -> None:
                    events.append("kill")

                def wait(self, timeout: float | None = None) -> int:
                    self.wait_calls += 1
                    if self.wait_calls == 1:
                        raise KeyboardInterrupt
                    if self.wait_calls == 2:
                        events.append("wait_after_terminate_timeout")
                        raise subprocess.TimeoutExpired(cmd="train", timeout=timeout or 10)
                    events.append("reaped")
                    self.reaped = True
                    return -signal.SIGKILL

            with (
                patch.object(colab_train, "run_preflight_version_check"),
                patch.object(colab_train, "resolve_gcs_tool", return_value="gcloud"),
                patch.object(colab_train, "sync_from_gcs", return_value=False),
                patch.object(colab_train, "sync_to_gcs", side_effect=lambda *_a, **_kw: events.append("gcs_push")),
                patch.object(colab_train, "resolve_train_rl_command", return_value=["mage-knight-train-rl"]),
                patch.object(
                    colab_train,
                    "detect_bf16_setting",
                    side_effect=lambda req, device="auto": orig_detect(req, device=device, torch_module=l4_torch),
                ),
                patch.object(colab_train.subprocess, "Popen", side_effect=_StubbornInterruptProc),
            ):
                rc_kb = colab_train.main([
                    "--skip-install",
                    "--checkpoint-dir", str(local_dir),
                    "--gcs-bucket", "gs://my-bucket/run",
                ])
            self.assertEqual(rc_kb, 130)
            self.assertEqual(
                events,
                ["terminate", "wait_after_terminate_timeout", "kill", "reaped", "gcs_push"],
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
        self.assertIn("solo_conquest_mixed", combined)
        self.assertIn("mage-knight-evaluate", combined)
        self.assertIn('EVAL_DEVICE = "cuda"', combined)
        self.assertIn("tensorboard", combined)
        self.assertIn("PYTHONUNBUFFERED", combined)
        # Thin launcher invariant: notebook must not duplicate PPO training loops.
        self.assertNotIn("optimize_ppo", combined)
        self.assertNotIn("ReinforcePolicy", combined)

    def test_notebook_shutdown_drains_large_child_output_without_deadlock(self) -> None:
        """Execute the real notebook run-training cell and prove SIGTERM drains >1 MiB without deadlock."""
        nb_path = Path(__file__).resolve().parent.parent / "notebooks" / "colab_train.ipynb"
        payload = json.loads(nb_path.read_text(encoding="utf-8"))
        run_cells = [cell for cell in payload["cells"] if cell.get("id") == "run-training"]
        self.assertEqual(len(run_cells), 1)
        run_cell_source = "".join(run_cells[0]["source"])

        with tempfile.TemporaryDirectory() as tmpdir:
            fake_repo = Path(tmpdir)
            fake_script = fake_repo / "packages" / "python-sdk" / "scripts" / "colab_train.py"
            fake_script.parent.mkdir(parents=True)
            fake_script.write_text(
                "import signal, sys, time\n"
                "def on_term(_s, _f):\n"
                "    for _ in range(1024):\n"
                "        sys.stdout.write('x' * 1024 + '\\n')\n"
                "    sys.stdout.flush()\n"
                "    sys.exit(0)\n"
                "signal.signal(signal.SIGTERM, on_term)\n"
                "print('READY', flush=True)\n"
                "time.sleep(30)\n",
                encoding="utf-8",
            )

            drained_bytes = 0
            interrupted = False

            def cell_print(*args: Any, **_kwargs: Any) -> None:
                nonlocal drained_bytes, interrupted
                text = " ".join(str(a) for a in args)
                if not interrupted and text.strip() == "READY":
                    interrupted = True
                    raise KeyboardInterrupt
                if interrupted:
                    drained_bytes += len(text)

            exec_globals: dict[str, Any] = {
                "__builtins__": __builtins__,
                "REPO_DIR": str(fake_repo),
                "print": cell_print,
            }
            with self.assertRaises(KeyboardInterrupt):
                exec(compile(run_cell_source, str(nb_path), "exec"), exec_globals)

        self.assertTrue(interrupted)
        self.assertGreaterEqual(drained_bytes, 1024 * 1024)


if __name__ == "__main__":
    unittest.main()
