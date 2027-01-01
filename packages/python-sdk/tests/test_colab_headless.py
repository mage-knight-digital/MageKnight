"""Stdlib-only unit & integration tests for packages/python-sdk/scripts/colab_headless.py.

All `colab` CLI and `rclone` calls are mocked/local — zero live Colab sessions and zero CU spend.
"""

from __future__ import annotations

import contextlib
import hashlib
import importlib.util
import io
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from types import ModuleType
from typing import Any


def _load_colab_headless_module() -> ModuleType:
    script_path = Path(__file__).resolve().parent.parent / "scripts" / "colab_headless.py"
    spec = importlib.util.spec_from_file_location("colab_headless", script_path)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules["colab_headless"] = module
    spec.loader.exec_module(module)
    return module


ch = _load_colab_headless_module()

SAMPLE_USAGE_WITH_BANNER = """
[colab] A new version of Colab CLI (0.9.9) is available!
[colab] Run 'colab update' to upgrade.
Current balance: 3500.50 compute units
Usage rate: 2.73/hr
Active assignments: 0
"""

SAMPLE_SESSIONS_EMPTY_WITH_BANNER = """
[colab] A new version of Colab CLI (0.9.9) is available!
No active sessions found on server.
"""

SAMPLE_SESSIONS_WITH_ACTIVE_AND_UNMANAGED = """
[colab] To silence this check set COLAB_NO_UPDATE_CHECK=1
[1] mk-c2a-skill (Hardware: L4, Endpoint: m-s-aaa)
[?] m-s-orphan999 (Hardware: T4, unmanaged server assignment)
"""


def _fake_token_extractor(_remote: str) -> tuple[dict[str, str], str]:
    import datetime as _dt

    exp = (_dt.datetime.now(_dt.timezone.utc) + _dt.timedelta(minutes=50)).strftime(
        "%Y-%m-%dT%H:%M:%SZ"
    )
    return (
        {
            "access_token": "tok_ephemeral_test_123",
            "token_type": "Bearer",
            "expiry": exp,
        },
        "drive.file",
    )


def _extract_config_from_exec_file(script_path: str) -> tuple[str, dict[str, Any]]:
    text = Path(script_path).read_text(encoding="utf-8")
    cfg: dict[str, Any] = {}
    for line in text.splitlines():
        if line.startswith("CONFIG = _mk_json.loads("):
            inner_literal = line[len("CONFIG = _mk_json.loads(") : -1]
            cfg = json.loads(json.loads(inner_literal))
            break
    return text, cfg


class TestParsersPreflightAndHelpers(unittest.TestCase):
    def test_parse_colab_usage_and_sessions_strips_banners_and_detects_unmanaged(self) -> None:
        usage = ch.parse_colab_usage(SAMPLE_USAGE_WITH_BANNER)
        self.assertAlmostEqual(usage["balance"], 3500.50)
        self.assertAlmostEqual(usage["rate_cu_hr"], 2.73)
        self.assertEqual(usage["active_assignments"], 0)

        empty = ch.parse_colab_sessions(SAMPLE_SESSIONS_EMPTY_WITH_BANNER)
        self.assertTrue(empty["no_active_sessions"])
        self.assertEqual(empty["sessions"], [])
        self.assertFalse(ch.session_is_active(empty, "mk-c2a-skill"))

        active = ch.parse_colab_sessions(SAMPLE_SESSIONS_WITH_ACTIVE_AND_UNMANAGED)
        self.assertFalse(active["no_active_sessions"])
        self.assertTrue(ch.session_is_active(active, "mk-c2a-skill"))
        self.assertFalse(ch.session_is_active(active, "mk-other"))
        self.assertEqual(len(active["unmanaged_sessions"]), 1)
        self.assertIn("[?]", active["unmanaged_sessions"][0])

    def test_stdlib_preflight_rejects_conflicting_forwarded_flags(self) -> None:
        bad_cases = [
            ["--checkpoint-dir", "/tmp/x"],
            ["--checkpoint-dir=/tmp/x"],
            ["--checkpoint-d", "/tmp/x"],
            ["--checkpoint", "/tmp/x"],
            ["--resume", "/tmp/ckpt.pt"],
            ["--res=/tmp/ckpt.pt"],
            ["--init-weights", "/tmp/w.pt"],
            ["--in", "/tmp/w.pt"],
            ["--gcs-bucket", "gs://b/p"],
            ["--gc=gs://b/p"],
            ["--allow-unmounted-drive"],
            ["--al"],
        ]
        for flags in bad_cases:
            with self.subTest(flags=flags), self.assertRaises(ValueError):
                ch.validate_forwarded_extra_args_stdlib(flags)

        allowed = ["--", "--checkpoint-every", "250", "--episodes", "5000", "--reward-norm", "none", "--lr-decay"]
        cleaned = ch.validate_forwarded_extra_args_stdlib(allowed)
        self.assertEqual(cleaned, allowed[1:])

    def test_deep_forwarded_flag_validation_venv_fallback_and_unavailable_note(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            sdk = Path(tmpdir) / "sdk"
            (sdk / "scripts").mkdir(parents=True)
            # Simulate script that raises ModuleNotFoundError (e.g. numpy missing in stock python3).
            (sdk / "scripts" / "colab_train.py").write_text(
                "def parse_forwarded_train_rl_overrides(*_a, **_kw):\n"
                "    raise ModuleNotFoundError('numpy')\n",
                encoding="utf-8",
            )

            # Without .venv, emits a clear note and returns False cleanly.
            out_buf = io.StringIO()
            with contextlib.redirect_stdout(out_buf):
                ran = ch.validate_forwarded_extra_args_deep(["--lr-decay"], sdk_dir=sdk)
            self.assertFalse(ran)
            self.assertIn("skipping deep train_rl parser check", out_buf.getvalue())

            # With .venv present, shells out and raises ValueError on non-zero exit.
            venv_py = sdk / ".venv" / "bin" / "python3"
            venv_py.parent.mkdir(parents=True)
            venv_py.write_text("#!/bin/sh\n", encoding="utf-8")

            def fail_runner(cmd: list[str], **_kw: Any) -> subprocess.CompletedProcess[str]:
                self.assertEqual(cmd[0], str(venv_py))
                return subprocess.CompletedProcess(cmd, 1, "", "Invalid forwarded args: --bogus")

            with self.assertRaises(ValueError) as ctx:
                ch.validate_forwarded_extra_args_deep(["--bogus"], sdk_dir=sdk, runner=fail_runner)
            self.assertIn("--bogus", str(ctx.exception))

            def ok_runner(cmd: list[str], **_kw: Any) -> subprocess.CompletedProcess[str]:
                return subprocess.CompletedProcess(cmd, 0, "", "")

            self.assertTrue(ch.validate_forwarded_extra_args_deep(["--lr-decay"], sdk_dir=sdk, runner=ok_runner))

    def test_parse_drive_file_spec_and_cu_tier_floors(self) -> None:
        self.assertEqual(
            ch.parse_drive_file_spec("runs/c2a-v1/checkpoints/policy_final.pt"),
            ("runs/c2a-v1", "checkpoints/policy_final.pt"),
        )
        self.assertEqual(
            ch.parse_drive_file_spec("evaluations/mk-solo-skill-v1/eval-01/summary.json"),
            ("evaluations/mk-solo-skill-v1/eval-01", "summary.json"),
        )
        self.assertEqual(
            ch.parse_drive_file_spec("runs/c2a-v1:checkpoints/policy_ep_000500.pt"),
            ("runs/c2a-v1", "checkpoints/policy_ep_000500.pt"),
        )
        for bad in ("", "/runs/a/b", "runs/onlyrun", "runs/a/../b", "evaluations/only/two"):
            with self.assertRaises(ValueError, msg=bad):
                ch.parse_drive_file_spec(bad)

        # Tier floor bounds cu_spent_est when ledger hasn't updated yet (ledger_delta == 0).
        est_l4 = ch.compute_cu_spent_est(
            start_balance=1000.0,
            current_balance=1000.0,
            wall_elapsed_s=3600.0,
            observed_rate_cu_hr=0.0,
            gpu="L4",
        )
        self.assertAlmostEqual(est_l4["cu_spent_est"], 2.73)

        est_none = ch.compute_cu_spent_est(
            start_balance=1000.0,
            current_balance=995.0,
            wall_elapsed_s=1800.0,
            observed_rate_cu_hr=0.0,
            gpu="none",
        )
        self.assertAlmostEqual(est_none["cu_spent_est"], 5.0)
        self.assertAlmostEqual(est_none["tier_min_rate_cu_hr"], 0.08)

    def test_colab_new_gpu_none_omits_gpu_flag_and_exec_sentinel_retries(self) -> None:
        recorded_cmds: list[list[str]] = []
        exec_calls = 0

        def fake_runner(cmd: list[str], **_kw: Any) -> subprocess.CompletedProcess[str]:
            nonlocal exec_calls
            recorded_cmds.append(list(cmd))
            if cmd[1] == "new":
                return subprocess.CompletedProcess(cmd, 0, "created\n", "")
            if cmd[1] == "exec":
                exec_calls += 1
                # First call simulates silent stdout drop (rc=0, missing sentinel).
                if exec_calls == 1:
                    return subprocess.CompletedProcess(cmd, 0, "", "")
                return subprocess.CompletedProcess(
                    cmd, 0, f"hello\n{ch.EXEC_OK_SENTINEL}\n", "",
                )
            raise AssertionError(f"unexpected cmd {cmd}")

        cli = ch.ColabCLI(colab_bin="/fake/colab", runner=fake_runner, sleep_fn=lambda _: None)
        cli.new_session("cpu-sess", gpu="none")
        cli.new_session("gpu-sess", gpu="L4")
        self.assertEqual(recorded_cmds[0], ["/fake/colab", "new", "-s", "cpu-sess"])
        self.assertEqual(recorded_cmds[1], ["/fake/colab", "new", "-s", "gpu-sess", "--gpu", "L4"])

        err_buf = io.StringIO()
        with contextlib.redirect_stderr(err_buf):
            out = cli.exec_python("cpu-sess", "print('hello')", config={"k": "v'\"\n"})
        self.assertEqual(out, "hello")
        self.assertEqual(exec_calls, 2)
        self.assertIn("Silent stdout drop", err_buf.getvalue())

        # Fail fast on remote Traceback (do NOT retry 3x).
        tb_calls = 0

        def tb_runner(cmd: list[str], **_kw: Any) -> subprocess.CompletedProcess[str]:
            nonlocal tb_calls
            tb_calls += 1
            return subprocess.CompletedProcess(
                cmd, 0, "Traceback (most recent call last):\n  ValueError: boom\n", "",
            )

        cli_tb = ch.ColabCLI(colab_bin="/fake/colab", runner=tb_runner, sleep_fn=lambda _: None)
        with self.assertRaises(RuntimeError) as ctx:
            cli_tb.exec_python("cpu-sess", "raise ValueError('boom')")
        self.assertEqual(tb_calls, 1)
        self.assertIn("Traceback", str(ctx.exception))

    def test_sync_vm_drive_retries_once_on_42_uses_300s_timeout_never_env_and_scrubs_on_error(self) -> None:
        recorded: list[tuple[list[str], dict[str, Any]]] = []
        sync_attempts = 0

        def runner_42(cmd: list[str], **_kw: Any) -> subprocess.CompletedProcess[str]:
            nonlocal sync_attempts
            self.assertNotIn("--env", cmd)
            cfg: dict[str, Any] = {}
            if cmd[1] == "exec":
                f_idx = cmd.index("-f") + 1
                _src, cfg = _extract_config_from_exec_file(cmd[f_idx])
                recorded.append((list(cmd), cfg))
                if "rc_prefix" in cfg:
                    sync_attempts += 1
                    self.assertIn("300.0", cmd)
                    rc_val = 42 if sync_attempts == 1 else 0
                    return subprocess.CompletedProcess(
                        cmd, 0, f"{ch.SYNC_RC_PREFIX}{rc_val}\n{ch.EXEC_OK_SENTINEL}\n", "",
                    )
                return subprocess.CompletedProcess(cmd, 0, f"{ch.EXEC_OK_SENTINEL}\n", "")
            recorded.append((list(cmd), cfg))
            return subprocess.CompletedProcess(cmd, 0, "", "")

        mint_count = 0

        def counting_extractor(remote: str) -> tuple[dict[str, str], str]:
            nonlocal mint_count
            mint_count += 1
            return _fake_token_extractor(remote)

        cli = ch.ColabCLI(colab_bin="/fake/colab", runner=runner_42, sleep_fn=lambda _: None)
        with contextlib.redirect_stdout(io.StringIO()):
            ch.sync_vm_drive(
                cli,
                session_name="s1",
                mode="vm-push",
                artifact="runs/r1",
                remote_path="/content/mk_runs/r1",
                remote_prefix="mage-knight-rl",
                rclone_remote="gdrive",
                skip_mutable=True,
                token_extractor=counting_extractor,
            )
        self.assertEqual(sync_attempts, 2)
        self.assertEqual(mint_count, 2)

        # Verify Mac-side finally: scrubs remote token if exec raises mid-sync!
        scrub_seen = False
        rm_seen = False

        def failing_sync_runner(cmd: list[str], **_kw: Any) -> subprocess.CompletedProcess[str]:
            nonlocal scrub_seen, rm_seen
            if cmd[1] == "upload":
                return subprocess.CompletedProcess(cmd, 0, "", "")
            if cmd[1] == "exec":
                f_idx = cmd.index("-f") + 1
                _src, cfg = _extract_config_from_exec_file(cmd[f_idx])
                if "rc_prefix" in cfg:
                    return subprocess.CompletedProcess(cmd, 1, "", "network drop")
                if cfg.get("paths") == [ch.drive_sync.REMOTE_TOKEN_TMP]:
                    scrub_seen = True
                    return subprocess.CompletedProcess(cmd, 0, f"{ch.EXEC_OK_SENTINEL}\n", "")
            if cmd[1] == "rm" and ch.drive_sync.REMOTE_TOKEN_TMP in cmd:
                rm_seen = True
                return subprocess.CompletedProcess(cmd, 0, "", "")
            return subprocess.CompletedProcess(cmd, 0, "", "")

        cli_fail = ch.ColabCLI(colab_bin="/fake/colab", runner=failing_sync_runner, sleep_fn=lambda _: None)
        with self.assertRaises(RuntimeError):
            ch.sync_vm_drive(
                cli_fail,
                session_name="s1",
                mode="vm-push",
                artifact="runs/r1",
                remote_path="/content/mk_runs/r1",
                remote_prefix="mage-knight-rl",
                rclone_remote="gdrive",
                token_extractor=_fake_token_extractor,
            )
        self.assertTrue(scrub_seen, "Mac finally: must scrub remote token file on failure")
        self.assertTrue(rm_seen, "Mac finally: must attempt colab rm on remote token file on failure")

    def test_remote_detached_launcher_script_contracts(self) -> None:
        rendered = ch.render_remote_python_script(
            ch._REMOTE_DETACHED_LAUNCH_CODE,
            config={
                "launch_lock": ch.REMOTE_TRAIN_LAUNCH_LOCK,
                "pid_path": ch.REMOTE_TRAIN_PID,
                "done_path": ch.REMOTE_TRAIN_DONE,
                "log_path": ch.REMOTE_TRAIN_LOG,
                "cmd": ["python3", "colab_train.py"],
                "cwd": ch.REMOTE_REPO_DIR,
                "max_wall_secs": 3600.0,
                "stop_grace_secs": 90.0,
                "prefix": ch.LAUNCH_JSON_PREFIX,
            },
        )
        self.assertIn("fcntl.flock", rendered)
        self.assertEqual(rendered.count("os.fork()"), 2)
        self.assertIn("os.waitpid(first_pid, 0)", rendered)
        self.assertIn("os.setsid()", rendered)
        self.assertIn('fields[0] != "Z"', rendered)
        self.assertIn("os.replace(tmp, path)", rendered)
        self.assertIn("os.devnull", rendered)
        self.assertIn("os.dup2", rendered)
        self.assertIn("os.killpg(pg, 0)", rendered)
        # Never exit early before reaching EXEC_OK_SENTINEL in the parent process.
        self.assertNotIn("raise SystemExit", rendered)
        self.assertTrue(rendered.rstrip().endswith(f'print("{ch.EXEC_OK_SENTINEL}", flush=True)'))


class _MockColabHarness:
    """Stateful fake `colab` CLI driver for end-to-end orchestration tests."""

    def __init__(
        self,
        *,
        initial_balance: float = 3500.0,
        rate_cu_hr: float = 2.73,
        preexisting_sessions: list[str] | None = None,
        resume_checkpoint: str | None = None,
        polls: list[dict[str, Any]] | None = None,
        usage_sequence: list[tuple[float, float, int]] | None = None,
        fail_sync_attempts: set[int] | None = None,
        new_raises: Exception | None = None,
        materialize_after_new_error: bool = False,
        sessions_raises_after_new: bool = False,
        stop_fails: bool = False,
        poll_raises_on_idx: int | None = None,
        poll_timeout_indices: set[int] | None = None,
        poll_cli_timeout_indices: set[int] | None = None,
    ) -> None:
        self.balance = initial_balance
        self.rate_cu_hr = rate_cu_hr
        self.active_sessions: list[str] = list(preexisting_sessions or [])
        self.resume_checkpoint = resume_checkpoint
        self.polls = list(polls or [])
        self.usage_sequence = list(usage_sequence or [])
        self.fail_sync_attempts = set(fail_sync_attempts or set())
        self.new_raises = new_raises
        self.materialize_after_new_error = materialize_after_new_error
        self.sessions_raises_after_new = sessions_raises_after_new
        self.stop_fails = stop_fails
        self.poll_raises_on_idx = poll_raises_on_idx
        self.poll_timeout_indices = set(poll_timeout_indices or set())
        self.poll_cli_timeout_indices = set(poll_cli_timeout_indices or set())
        self._new_attempted = False

        self.cmds: list[list[str]] = []
        self.exec_configs: list[tuple[str, dict[str, Any]]] = []
        self.sync_calls: list[list[str]] = []
        self.stop_calls: list[str] = []
        self.graceful_stop_configs: list[dict[str, Any]] = []
        self.launched_cmd: list[str] | None = None
        self.git_checkout_config: dict[str, Any] | None = None
        self.eval_bootstrap_ran = False
        self.eval_run_config: dict[str, Any] | None = None
        self._poll_idx = 0
        self._usage_idx = 0
        self._sync_idx = 0

    def make_cli(self) -> Any:
        return ch.ColabCLI(colab_bin="/fake/colab", runner=self._run, sleep_fn=lambda _: None)

    def _run(self, cmd: list[str], **_kw: Any) -> subprocess.CompletedProcess[str]:
        self.cmds.append(list(cmd))
        sub = cmd[1]

        if sub == "usage":
            if self._usage_idx < len(self.usage_sequence):
                bal, rate, act = self.usage_sequence[self._usage_idx]
                self._usage_idx += 1
            else:
                bal, rate, act = self.balance, self.rate_cu_hr, len(self.active_sessions)
            out = (
                "[colab] A new version of Colab CLI is available!\n"
                f"Current balance: {bal:.2f} compute units\n"
                f"Usage rate: {rate:.2f}/hr\n"
                f"Active assignments: {act}\n"
            )
            return subprocess.CompletedProcess(cmd, 0, out, "")

        if sub == "sessions":
            if self.sessions_raises_after_new and self._new_attempted:
                raise RuntimeError("transient sessions API failure")
            if not self.active_sessions:
                return subprocess.CompletedProcess(cmd, 0, SAMPLE_SESSIONS_EMPTY_WITH_BANNER, "")
            lines = [f"[{i + 1}] {s} (Hardware: L4)" for i, s in enumerate(self.active_sessions)]
            return subprocess.CompletedProcess(cmd, 0, "\n".join(lines) + "\n", "")

        if sub == "new":
            self._new_attempted = True
            sess = cmd[cmd.index("-s") + 1]
            if self.new_raises is not None:
                if self.materialize_after_new_error and sess not in self.active_sessions:
                    self.active_sessions.append(sess)
                raise self.new_raises
            if sess not in self.active_sessions:
                self.active_sessions.append(sess)
            return subprocess.CompletedProcess(cmd, 0, f"Created {sess}\n", "")

        if sub == "stop":
            sess = cmd[cmd.index("-s") + 1]
            self.stop_calls.append(sess)
            if self.stop_fails:
                return subprocess.CompletedProcess(cmd, 1, "", "stop failed")
            if sess in self.active_sessions:
                self.active_sessions.remove(sess)
            return subprocess.CompletedProcess(cmd, 0, f"Stopped {sess}\n", "")

        if sub in ("upload", "download", "rm"):
            return subprocess.CompletedProcess(cmd, 0, "", "")

        if sub == "exec":
            script_text, cfg = _extract_config_from_exec_file(cmd[cmd.index("-f") + 1])
            self.exec_configs.append((script_text, cfg))

            if "git_ref" in cfg and "repo_url" in cfg:
                self.git_checkout_config = cfg
                return subprocess.CompletedProcess(cmd, 0, f"Checked out\n{ch.EXEC_OK_SENTINEL}\n", "")

            if "rc_prefix" in cfg:
                self._sync_idx += 1
                self.sync_calls.append(list(cfg["cmd"]))
                rc_val = 1 if self._sync_idx in self.fail_sync_attempts else 0
                return subprocess.CompletedProcess(
                    cmd, 0, f"{ch.SYNC_RC_PREFIX}{rc_val}\n{ch.EXEC_OK_SENTINEL}\n", "",
                )

            if cfg.get("prefix") == ch.RESUME_JSON_PREFIX:
                ckpts = [Path(self.resume_checkpoint).name] if self.resume_checkpoint else []
                payload = {"latest_checkpoint": self.resume_checkpoint, "checkpoints": ckpts}
                return subprocess.CompletedProcess(
                    cmd, 0, f"{ch.RESUME_JSON_PREFIX}{json.dumps(payload)}\n{ch.EXEC_OK_SENTINEL}\n", "",
                )

            if cfg.get("prefix") == ch.LAUNCH_JSON_PREFIX:
                self.launched_cmd = list(cfg["cmd"])
                payload = {"already_running": False, "pid": 4242, "pgid": 4242}
                return subprocess.CompletedProcess(
                    cmd, 0, f"{ch.LAUNCH_JSON_PREFIX}{json.dumps(payload)}\n{ch.EXEC_OK_SENTINEL}\n", "",
                )

            if cfg.get("prefix") == ch.POLL_JSON_PREFIX:
                if self.poll_raises_on_idx is not None and self._poll_idx == self.poll_raises_on_idx:
                    self._poll_idx += 1
                    raise RuntimeError("transient poll transport drop")
                if self._poll_idx in self.poll_timeout_indices:
                    self._poll_idx += 1
                    raise subprocess.TimeoutExpired(cmd, timeout=60.0)
                if self._poll_idx in self.poll_cli_timeout_indices:
                    self._poll_idx += 1
                    return subprocess.CompletedProcess(
                        cmd,
                        1,
                        "",
                        "Traceback (most recent call last):\n"
                        "  File \"colab_cli/runtime.py\", line 310, in _execute_streaming\n"
                        "TimeoutError: Timeout waiting for execute_reply: no message from "
                        "the kernel for 30s. Use --timeout to allow a longer wait.\n",
                    )
                if self._poll_idx < len(self.polls):
                    poll_payload = self.polls[self._poll_idx]
                    self._poll_idx += 1
                else:
                    poll_payload = {
                        "log_offset": cfg["log_offset"],
                        "log_chunk": "",
                        "pid": 4242,
                        "pgid": 4242,
                        "alive": False,
                        "done": {"returncode": 0, "reason": "completed"},
                        "checkpoints": [],
                    }
                return subprocess.CompletedProcess(
                    cmd, 0, f"{ch.POLL_JSON_PREFIX}{json.dumps(poll_payload)}\n{ch.EXEC_OK_SENTINEL}\n", "",
                )

            if "grace_secs" in cfg and "pgid" in cfg:
                self.graceful_stop_configs.append(cfg)
                return subprocess.CompletedProcess(cmd, 0, f"[stop] ok\n{ch.EXEC_OK_SENTINEL}\n", "")

            if "install_dependencies" in script_text and "run_preflight_version_check" in script_text:
                self.eval_bootstrap_ran = True
                return subprocess.CompletedProcess(cmd, 0, f"Eval bootstrap OK\n{ch.EXEC_OK_SENTINEL}\n", "")

            if cfg.get("prefix") == ch.EVAL_JSON_PREFIX:
                self.eval_run_config = cfg
                payload = {
                    "checkpoint": cfg.get("checkpoint") or "/content/mk_runs/r/checkpoints/policy_final.pt",
                    "device": "cuda",
                    "result_dir": f"/content/mk_evals/{cfg['suite']}/eval-20261231",
                    "suite_id": cfg["suite"],
                    "eval_dir_name": "eval-20261231",
                }
                return subprocess.CompletedProcess(
                    cmd, 0, f"{ch.EVAL_JSON_PREFIX}{json.dumps(payload)}\n{ch.EXEC_OK_SENTINEL}\n", "",
                )

            if cfg.get("prefix") == ch.AUDIT_JSON_PREFIX:
                return subprocess.CompletedProcess(
                    cmd, 0, f'{ch.AUDIT_JSON_PREFIX}{{"files": [], "env": []}}\n{ch.EXEC_OK_SENTINEL}\n', "",
                )

            return subprocess.CompletedProcess(cmd, 0, f"{ch.EXEC_OK_SENTINEL}\n", "")

        raise AssertionError(f"unexpected colab subcommand: {cmd}")


class TestOrchestratorFlows(unittest.TestCase):
    def _parse_train(self, argv: list[str]) -> tuple[Any, list[str]]:
        extra: list[str] = []
        raw = list(argv)
        if "--" in raw:
            idx = raw.index("--")
            extra = raw[idx + 1 :]
            raw = raw[:idx]
        return ch.build_parser().parse_args(raw), extra

    def test_preflight_blocks_low_balance_and_session_collision_and_dry_run_makes_no_new(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            sdk = Path(tmpdir) / "sdk"
            (sdk / "scripts").mkdir(parents=True)

            # Low balance aborts before colab new.
            low_harness = _MockColabHarness(initial_balance=50.0)
            args, extra = self._parse_train(["train", "--run-name", "r1", "--balance-floor", "100", "--no-drive"])
            with self.assertRaises(RuntimeError) as ctx:
                ch.cmd_train(args, extra, sdk_dir=sdk, colab_factory=low_harness.make_cli)
            self.assertIn("balance-floor", str(ctx.exception))
            self.assertFalse(any(c[1] == "new" for c in low_harness.cmds))

            # Active session collision aborts before colab new.
            coll_harness = _MockColabHarness(preexisting_sessions=["mk-r1"])
            args2, extra2 = self._parse_train(["train", "--run-name", "r1", "--no-drive"])
            with self.assertRaises(RuntimeError) as ctx2:
                ch.cmd_train(args2, extra2, sdk_dir=sdk, colab_factory=coll_harness.make_cli)
            self.assertIn("already active", str(ctx2.exception))
            self.assertFalse(any(c[1] == "new" for c in coll_harness.cmds))

            # --dry-run prints plan and never calls colab new.
            dry_harness = _MockColabHarness()
            args3, extra3 = self._parse_train([
                "train", "--run-name", "c2a-dry", "--gpu", "L4",
                "--curriculum", "pure_neural_skill", "--no-drive", "--dry-run",
            ])
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                rc = ch.cmd_train(args3, extra3, sdk_dir=sdk, colab_factory=dry_harness.make_cli)
            self.assertEqual(rc, 0)
            plan = json.loads(buf.getvalue())
            self.assertTrue(plan["dry_run"])
            self.assertEqual(plan["session_name"], "mk-c2a-dry")
            self.assertFalse(any(c[1] == "new" for c in dry_harness.cmds))

    def test_train_happy_path_init_weights_checkpoint_sync_post_eval_pull_and_teardown(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            sdk = Path(tmpdir) / "sdk"
            (sdk / "scripts").mkdir(parents=True)
            (sdk / "scripts" / "drive_sync.py").write_text("# stub\n", encoding="utf-8")

            harness = _MockColabHarness(
                polls=[
                    {
                        "log_offset": 12,
                        "log_chunk": "ep=0001 ok\n",
                        "pid": 4242,
                        "pgid": 4242,
                        "alive": True,
                        "done": None,
                        "checkpoints": ["policy_ep_000250.pt"],
                    },
                    {
                        "log_offset": 24,
                        "log_chunk": "ep=0500 ok\n",
                        "pid": 4242,
                        "pgid": 4242,
                        "alive": False,
                        "done": {"returncode": 0, "reason": "completed"},
                        "checkpoints": ["policy_ep_000250.pt", "policy_final.pt"],
                    },
                ],
            )

            pulled_to_mac: list[tuple[str, Path]] = []
            stop_seen_before_pull: list[bool] = []

            def fake_pull_mac(*, artifact: str, dest: Path, **_kw: Any) -> None:
                stop_seen_before_pull.append(bool(harness.stop_calls))
                pulled_to_mac.append((artifact, dest))

            init_sha = "a" * 64
            args, extra = self._parse_train([
                "train",
                "--run-name", "c2c-mixed-v1",
                "--gpu", "L4",
                "--git-ref", "deadbeef1234",
                "--curriculum", "solo_conquest_mixed",
                "--scenario-id", "solo_conquest",
                "--init-weights-drive", "runs/c2a-skill-v1/checkpoints/policy_final.pt",
                "--init-weights-sha256", init_sha,
                "--eval-suite", "mk-solo-skill-v1",
                "--pull-to-mac",
                "--poll-interval-secs", "1",
                "--sync-interval-secs", "600",
            ])

            with contextlib.redirect_stdout(io.StringIO()):
                rc = ch.cmd_train(
                    args,
                    extra,
                    sdk_dir=sdk,
                    colab_factory=harness.make_cli,
                    token_extractor=_fake_token_extractor,
                    pull_to_mac_fn=fake_pull_mac,
                    sleep_fn=lambda _: None,
                )

            self.assertEqual(rc, 0)
            assert harness.git_checkout_config is not None
            self.assertEqual(harness.git_checkout_config["git_ref"], "deadbeef1234")
            assert harness.launched_cmd is not None
            self.assertIn("--init-weights", harness.launched_cmd)
            self.assertIn(ch.REMOTE_INIT_WEIGHTS_PATH, harness.launched_cmd)

            # Verify Drive sync call sequence:
            # 1) initial vm-pull (runs/c2c-mixed-v1, --allow-missing)
            # 2) --init-weights-drive vm-pull --subpath checkpoints/policy_final.pt --expected-sha256
            # 3) checkpoint-immediate vm-push --skip-mutable
            # 4) final full vm-push (no --skip-mutable)
            # 5) post-train eval vm-push (evaluations/mk-solo-skill-v1/eval-20261231)
            self.assertEqual(len(harness.sync_calls), 5)
            self.assertEqual(harness.sync_calls[0][2], "vm-pull")
            self.assertIn("--allow-missing", harness.sync_calls[0])
            self.assertEqual(harness.sync_calls[1][2], "vm-pull")
            self.assertIn("--subpath", harness.sync_calls[1])
            self.assertIn("checkpoints/policy_final.pt", harness.sync_calls[1])
            self.assertIn(init_sha, harness.sync_calls[1])
            self.assertEqual(harness.sync_calls[2][2], "vm-push")
            self.assertIn("--skip-mutable", harness.sync_calls[2])
            self.assertEqual(harness.sync_calls[3][2], "vm-push")
            self.assertNotIn("--skip-mutable", harness.sync_calls[3])
            self.assertEqual(harness.sync_calls[4][2], "vm-push")
            self.assertIn("evaluations/mk-solo-skill-v1/eval-20261231", harness.sync_calls[4])

            # Pull-to-mac pulled both eval and run to canonical paths.
            run_dir = sdk / "training" / "runs" / "c2c-mixed-v1"
            eval_dir = sdk / "evaluation" / "results" / "mk-solo-skill-v1" / "eval-20261231"
            self.assertEqual(
                pulled_to_mac,
                [
                    ("evaluations/mk-solo-skill-v1/eval-20261231", eval_dir),
                    ("runs/c2c-mixed-v1", run_dir),
                ],
            )
            self.assertEqual(harness.stop_calls, ["mk-c2c-mixed-v1"])
            self.assertEqual(
                stop_seen_before_pull,
                [True, True],
                "Drive-backed --pull-to-mac must run AFTER paid Colab VM is stopped",
            )
            self.assertFalse(ch.active_session_marker_path(run_dir, "mk-c2c-mixed-v1").exists())
            self.assertTrue((run_dir / "remote_train.log").is_file())
            self.assertIn("ep=0001 ok", (run_dir / "remote_train.log").read_text(encoding="utf-8"))
            summary = json.loads((run_dir / "headless_run_summary.json").read_text(encoding="utf-8"))
            self.assertEqual(summary["exit_code"], 0)
            self.assertTrue(summary["teardown"]["verified_gone"])
            self.assertTrue((run_dir / "colab_cu_ledger.jsonl").is_file())

    def test_train_skips_init_weights_when_resuming_existing_checkpoint(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            sdk = Path(tmpdir) / "sdk"
            (sdk / "scripts").mkdir(parents=True)
            (sdk / "scripts" / "drive_sync.py").write_text("# stub\n", encoding="utf-8")

            harness = _MockColabHarness(
                resume_checkpoint="/content/mk_runs/c2c-resumed/checkpoints/policy_ep_000500.pt",
                polls=[
                    {
                        "log_offset": 0,
                        "log_chunk": "",
                        "pid": 4242,
                        "pgid": 4242,
                        "alive": False,
                        "done": {"returncode": 0, "reason": "completed"},
                        "checkpoints": ["policy_ep_000500.pt"],
                    },
                ],
            )
            args, extra = self._parse_train([
                "train",
                "--run-name", "c2c-resumed",
                "--init-weights-drive", "runs/c2a/checkpoints/policy_final.pt",
            ])
            with contextlib.redirect_stdout(io.StringIO()):
                rc = ch.cmd_train(
                    args,
                    extra,
                    sdk_dir=sdk,
                    colab_factory=harness.make_cli,
                    token_extractor=_fake_token_extractor,
                    sleep_fn=lambda _: None,
                )
            self.assertEqual(rc, 0)
            assert harness.launched_cmd is not None
            self.assertNotIn("--init-weights", harness.launched_cmd)
            # Only initial vm-pull + final vm-push (NO --subpath init-weights pull).
            self.assertEqual(len(harness.sync_calls), 2)
            self.assertNotIn("--subpath", harness.sync_calls[0])

    def test_train_periodic_sync_interval_triggers_full_push_with_mutable_files(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            sdk = Path(tmpdir) / "sdk"
            (sdk / "scripts").mkdir(parents=True)
            (sdk / "scripts" / "drive_sync.py").write_text("# stub\n", encoding="utf-8")

            import time as _time

            alive_poll = {
                "log_offset": 0,
                "log_chunk": "",
                "pid": 4242,
                "pgid": 4242,
                "alive": True,
                "done": None,
                "checkpoints": [],
            }
            harness = _MockColabHarness(
                polls=[
                    alive_poll,
                    alive_poll,
                    {
                        "log_offset": 0,
                        "log_chunk": "",
                        "pid": 4242,
                        "pgid": 4242,
                        "alive": False,
                        "done": {"returncode": 0, "reason": "completed"},
                        "checkpoints": [],
                    },
                ],
            )
            args, extra = self._parse_train([
                "train",
                "--run-name", "periodic-sync",
                "--sync-interval-secs", "0.001",
                "--poll-interval-secs", "0.01",
            ])
            with contextlib.redirect_stdout(io.StringIO()):
                rc = ch.cmd_train(
                    args,
                    extra,
                    sdk_dir=sdk,
                    colab_factory=harness.make_cli,
                    token_extractor=_fake_token_extractor,
                    sleep_fn=lambda _: _time.sleep(0.005),
                )
            self.assertEqual(rc, 0)
            # Sync 1: initial vm-pull, >=1 periodic full vm-push (no --skip-mutable),
            # plus final full vm-push (no --skip-mutable).
            self.assertGreaterEqual(len(harness.sync_calls), 3)
            self.assertEqual(harness.sync_calls[0][2], "vm-pull")
            for push_cmd in harness.sync_calls[1:]:
                self.assertEqual(push_cmd[2], "vm-push")
                self.assertNotIn("--skip-mutable", push_cmd)

    def test_train_cu_cap_sends_graceful_sigterm_flushes_and_skips_post_eval(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            sdk = Path(tmpdir) / "sdk"
            (sdk / "scripts").mkdir(parents=True)
            (sdk / "scripts" / "drive_sync.py").write_text("# stub\n", encoding="utf-8")

            harness = _MockColabHarness(
                initial_balance=3500.0,
                # Usage 0 (preflight), 1 (pre-launch), 2 (poll: delta=35 >= cu_cap 30), 3 (teardown)
                usage_sequence=[
                    (3500.0, 2.73, 0),
                    (3500.0, 2.73, 1),
                    (3465.0, 2.73, 1),
                    (3465.0, 0.0, 0),
                ],
                polls=[
                    {
                        "log_offset": 0,
                        "log_chunk": "training...\n",
                        "pid": 4242,
                        "pgid": 4242,
                        "alive": True,
                        "done": None,
                        "checkpoints": [],
                    },
                    {
                        "log_offset": 12,
                        "log_chunk": "SIGTERM flush checkpoint\n",
                        "pid": 4242,
                        "pgid": 4242,
                        "alive": False,
                        "done": {"returncode": 143, "reason": "completed"},
                        "checkpoints": ["policy_ep_000120.pt"],
                    },
                ],
            )
            args, extra = self._parse_train([
                "train",
                "--run-name", "c2a-cap",
                "--cu-cap", "30",
                "--stop-grace-secs", "90",
                "--eval-suite", "mk-solo-skill-v1",
            ])
            with contextlib.redirect_stdout(io.StringIO()):
                rc = ch.cmd_train(
                    args,
                    extra,
                    sdk_dir=sdk,
                    colab_factory=harness.make_cli,
                    token_extractor=_fake_token_extractor,
                    sleep_fn=lambda _: None,
                )
            self.assertEqual(rc, 0)
            self.assertEqual(len(harness.graceful_stop_configs), 1)
            self.assertEqual(harness.graceful_stop_configs[0]["pid"], 4242)
            self.assertEqual(harness.graceful_stop_configs[0]["grace_secs"], 90.0)
            self.assertIsNone(harness.eval_run_config, "post-train eval must be skipped on CU cap stop")
            self.assertEqual(harness.stop_calls, ["mk-c2a-cap"])

    def test_midrun_3x_sync_abort_and_final_push_failure_still_teardown(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            sdk = Path(tmpdir) / "sdk"
            (sdk / "scripts").mkdir(parents=True)
            (sdk / "scripts" / "drive_sync.py").write_text("# stub\n", encoding="utf-8")

            # Sync 1 = initial vm-pull (OK), Syncs 2,3,4 = 3 consecutive mid-run failures -> abort!
            # Sync 5 = final push (OK).
            alive_poll = {
                "log_offset": 0,
                "log_chunk": "",
                "pid": 4242,
                "pgid": 4242,
                "alive": True,
                "done": None,
                "checkpoints": ["policy_ep_000100.pt"],
            }
            harness = _MockColabHarness(
                polls=[alive_poll, alive_poll, alive_poll, alive_poll],
                fail_sync_attempts={2, 3, 4},
            )
            args, extra = self._parse_train(["train", "--run-name", "sync-abort", "--poll-interval-secs", "1"])
            with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
                rc = ch.cmd_train(
                    args,
                    extra,
                    sdk_dir=sdk,
                    colab_factory=harness.make_cli,
                    token_extractor=_fake_token_extractor,
                    sleep_fn=lambda _: None,
                )
            self.assertEqual(rc, 1)
            self.assertEqual(len(harness.graceful_stop_configs), 1)
            self.assertEqual(harness.stop_calls, ["mk-sync-abort"])

            # Final push failure exits non-zero while still completing finally: teardown.
            harness2 = _MockColabHarness(
                polls=[
                    {
                        "log_offset": 0,
                        "log_chunk": "",
                        "pid": 4242,
                        "pgid": 4242,
                        "alive": False,
                        "done": {"returncode": 0, "reason": "completed"},
                        "checkpoints": [],
                    }
                ],
                fail_sync_attempts={2},  # Sync 1 = initial pull, Sync 2 = final push
            )
            args2, extra2 = self._parse_train(["train", "--run-name", "final-push-fail"])
            with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
                rc2 = ch.cmd_train(
                    args2,
                    extra2,
                    sdk_dir=sdk,
                    colab_factory=harness2.make_cli,
                    token_extractor=_fake_token_extractor,
                    sleep_fn=lambda _: None,
                )
            self.assertEqual(rc2, 1)
            self.assertEqual(harness2.stop_calls, ["mk-final-push-fail"])
            summary = json.loads(
                (sdk / "training" / "runs" / "final-push-fail" / "headless_run_summary.json").read_text(
                    encoding="utf-8"
                )
            )
            self.assertIsNotNone(summary["final_push_error"])

    def test_colab_new_timeout_orphan_detection_triggers_teardown(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            sdk = Path(tmpdir) / "sdk"
            (sdk / "scripts").mkdir(parents=True)
            harness = _MockColabHarness(
                new_raises=subprocess.TimeoutExpired(["colab", "new"], 240.0),
                materialize_after_new_error=True,
            )
            args, extra = self._parse_train(["train", "--run-name", "orphan-test", "--no-drive"])
            with contextlib.redirect_stdout(io.StringIO()), self.assertRaises(subprocess.TimeoutExpired):
                ch.cmd_train(
                    args,
                    extra,
                    sdk_dir=sdk,
                    colab_factory=harness.make_cli,
                    sleep_fn=lambda _: None,
                )
            self.assertEqual(harness.stop_calls, ["mk-orphan-test"])
            self.assertFalse(
                ch.active_session_marker_path(
                    sdk / "training" / "runs" / "orphan-test", "mk-orphan-test",
                ).exists()
            )
            summary = json.loads(
                (sdk / "training" / "runs" / "orphan-test" / "headless_run_summary.json").read_text(
                    encoding="utf-8"
                )
            )
            self.assertEqual(summary["exit_code"], 1)
            self.assertEqual(summary["stop_reason"], "exception:TimeoutExpired")

    def test_standalone_eval_bootstraps_pushes_pulls_and_tears_down(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            sdk = Path(tmpdir) / "sdk"
            (sdk / "scripts").mkdir(parents=True)
            (sdk / "scripts" / "drive_sync.py").write_text("# stub\n", encoding="utf-8")

            harness = _MockColabHarness()
            pulled: list[tuple[str, Path]] = []

            def fake_pull(*, artifact: str, dest: Path, **_kw: Any) -> None:
                pulled.append((artifact, dest))

            args = ch.build_parser().parse_args([
                "eval",
                "--suite", "mk-solo-skill-v1",
                "--checkpoint-drive", "runs/c2a/checkpoints/policy_final.pt",
                "--gpu", "T4",
                "--bucket", "solo_conquest",
                "--pull-to-mac",
            ])
            with contextlib.redirect_stdout(io.StringIO()):
                rc = ch.cmd_eval(
                    args,
                    sdk_dir=sdk,
                    colab_factory=harness.make_cli,
                    token_extractor=_fake_token_extractor,
                    pull_to_mac_fn=fake_pull,
                )
            self.assertEqual(rc, 0)
            self.assertTrue(harness.eval_bootstrap_ran)
            assert harness.eval_run_config is not None
            self.assertEqual(harness.eval_run_config["suite"], "mk-solo-skill-v1")
            self.assertEqual(harness.eval_run_config["buckets"], ["solo_conquest"])
            # Eval command snippet must never pass combat/commerce oracles.
            self.assertNotIn("--combat-oracle", ch._REMOTE_RUN_EVAL_CODE)
            self.assertNotIn("--commerce-oracle", ch._REMOTE_RUN_EVAL_CODE)
            self.assertEqual(len(harness.sync_calls), 2)
            self.assertEqual(harness.sync_calls[0][2], "vm-pull")
            self.assertEqual(harness.sync_calls[1][2], "vm-push")
            self.assertEqual(
                pulled,
                [
                    (
                        "evaluations/mk-solo-skill-v1/eval-20261231",
                        sdk / "evaluation" / "results" / "mk-solo-skill-v1" / "eval-20261231",
                    )
                ],
            )
            self.assertEqual(len(harness.stop_calls), 1)

            # Also verify `eval --run-name` (without --checkpoint-name) pulls checkpoints subdir
            # and passes run_dir so remote resolves `find_latest_eval_checkpoint`.
            harness_run = _MockColabHarness()
            args_run = ch.build_parser().parse_args([
                "eval",
                "--suite", "mk-solo-skill-v1",
                "--run-name", "c2c-solo",
                "--gpu", "none",
            ])
            with contextlib.redirect_stdout(io.StringIO()):
                rc_run = ch.cmd_eval(
                    args_run,
                    sdk_dir=sdk,
                    colab_factory=harness_run.make_cli,
                    token_extractor=_fake_token_extractor,
                )
            self.assertEqual(rc_run, 0)
            self.assertTrue(any(c == ["/fake/colab", "new", "-s", "mk-eval-c2c-solo"] for c in harness_run.cmds))
            assert harness_run.eval_run_config is not None
            self.assertIsNone(harness_run.eval_run_config["checkpoint"])
            self.assertEqual(harness_run.eval_run_config["device"], "cpu")
            self.assertIn("c2c-solo", harness_run.eval_run_config["run_dir"])

    def test_status_and_stop_subcommands(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            sdk = Path(tmpdir) / "sdk"
            run_dir = sdk / "training" / "runs" / "c2a-live"
            run_dir.mkdir(parents=True)
            marker = run_dir / "active_session.json"
            marker.write_text(
                json.dumps({"session_name": "mk-c2a-live", "gpu": "L4", "run_name": "c2a-live"}),
                encoding="utf-8",
            )
            (run_dir / "colab_cu_ledger.jsonl").write_text(
                json.dumps({"event": "poll", "cu_spent_est": 4.2}) + "\n",
                encoding="utf-8",
            )

            harness = _MockColabHarness(preexisting_sessions=["mk-c2a-live"])
            status_args = ch.build_parser().parse_args(["status", "--run-name", "c2a-live"])
            out_buf = io.StringIO()
            with contextlib.redirect_stdout(out_buf):
                rc = ch.cmd_status(status_args, sdk_dir=sdk, colab_factory=harness.make_cli)
            self.assertEqual(rc, 0)
            self.assertIn("mk-c2a-live", out_buf.getvalue())
            self.assertIn("ACTIVE", out_buf.getvalue())
            self.assertIn("4.2", out_buf.getvalue())

            stop_args = ch.build_parser().parse_args(["stop", "--run-name", "c2a-live"])
            with contextlib.redirect_stdout(io.StringIO()):
                rc_stop = ch.cmd_stop(stop_args, sdk_dir=sdk, colab_factory=harness.make_cli)
            self.assertEqual(rc_stop, 0)
            self.assertEqual(harness.stop_calls, ["mk-c2a-live"])
            self.assertFalse(marker.exists())

    def test_local_init_weights_sha256_mismatch_fails_preflight(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            sdk = Path(tmpdir) / "sdk"
            (sdk / "scripts").mkdir(parents=True)
            local_w = Path(tmpdir) / "weights.pt"
            local_w.write_bytes(b"real-weights")
            real_sha = hashlib.sha256(b"real-weights").hexdigest()

            harness = _MockColabHarness()
            args_bad, extra_bad = self._parse_train([
                "train",
                "--run-name", "sha-check",
                "--init-weights-local", str(local_w),
                "--init-weights-sha256", "0" * 64,
                "--no-drive",
                "--dry-run",
            ])
            with self.assertRaises(ValueError) as ctx:
                ch.cmd_train(args_bad, extra_bad, sdk_dir=sdk, colab_factory=harness.make_cli)
            self.assertIn("SHA-256 mismatch", str(ctx.exception))

            args_ok, extra_ok = self._parse_train([
                "train",
                "--run-name", "sha-check",
                "--init-weights-local", str(local_w),
                "--init-weights-sha256", real_sha,
                "--no-drive",
                "--dry-run",
            ])
            with contextlib.redirect_stdout(io.StringIO()):
                rc = ch.cmd_train(args_ok, extra_ok, sdk_dir=sdk, colab_factory=harness.make_cli)
            self.assertEqual(rc, 0)

    def test_eval_preflight_rejects_run_name_with_no_drive_and_enforces_cu_cap_and_safe_suite_dir(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            sdk = Path(tmpdir) / "sdk"
            (sdk / "scripts").mkdir(parents=True)
            harness = _MockColabHarness()

            # --run-name + --no-drive must fail fast BEFORE colab new.
            args_bad = ch.build_parser().parse_args([
                "eval", "--suite", "mk-solo-skill-v1", "--run-name", "c2a", "--no-drive",
            ])
            with self.assertRaises(ValueError) as ctx:
                ch.cmd_eval(args_bad, sdk_dir=sdk, colab_factory=harness.make_cli)
            self.assertIn("requires Google Drive", str(ctx.exception))
            self.assertFalse(any(c[1] == "new" for c in harness.cmds))

            # Custom suite path must not escape sdk/evaluation/results.
            safe_dir = ch.local_eval_suite_dir("/tmp/custom_suite.json", sdk_dir=sdk)
            self.assertTrue(safe_dir.resolve().is_relative_to((sdk / "evaluation" / "results").resolve()))
            self.assertEqual(safe_dir.name, "custom_suite")

            # --cu-cap bounds effective_timeout_secs for high-rate GPUs (e.g. A100 @ 11.77 CU/hr).
            local_ckpt = Path(tmpdir) / "ckpt.pt"
            local_ckpt.write_bytes(b"weights")
            args_cap = ch.build_parser().parse_args([
                "eval",
                "--suite", "mk-solo-skill-v1",
                "--checkpoint-local", str(local_ckpt),
                "--gpu", "A100",
                "--cu-cap", "2.0",
                "--max-wall-hours", "2.0",
                "--no-drive",
                "--dry-run",
            ])
            out_buf = io.StringIO()
            with contextlib.redirect_stdout(out_buf):
                rc = ch.cmd_eval(args_cap, sdk_dir=sdk, colab_factory=harness.make_cli)
            self.assertEqual(rc, 0)
            plan = json.loads(out_buf.getvalue())
            expected_cap_secs = round((2.0 / ch.TIER_MIN_RATE_CU_HR["A100"]) * 3600.0, 2)
            self.assertAlmostEqual(plan["effective_timeout_secs"], expected_cap_secs, places=1)
            self.assertLess(plan["effective_timeout_secs"], 7200.0)

    def test_interruptible_sleep_wakes_immediately_when_stop_requested(self) -> None:
        import time as _time

        t0 = _time.monotonic()
        ch._interruptible_sleep(30.0, lambda: True, sleep_fn=_time.sleep)
        self.assertLess(_time.monotonic() - t0, 0.5)

    def test_broad_drive_scope_rejected_before_vm_creation_and_token_upload(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            sdk = Path(tmpdir) / "sdk"
            (sdk / "scripts").mkdir(parents=True)
            harness = _MockColabHarness()

            def broad_scope_extractor(_remote: str) -> tuple[dict[str, str], str]:
                return (
                    {"access_token": "tok_broad", "token_type": "Bearer", "expiry": "2099-01-01T00:00:00Z"},
                    "drive",
                )

            args, extra = self._parse_train(["train", "--run-name", "scope-test"])
            with self.assertRaises(RuntimeError) as ctx:
                ch.cmd_train(
                    args,
                    extra,
                    sdk_dir=sdk,
                    colab_factory=harness.make_cli,
                    token_extractor=broad_scope_extractor,
                )
            self.assertIn("drive.file", str(ctx.exception))
            self.assertFalse(any(c[1] == "new" for c in harness.cmds))

            cli = harness.make_cli()
            with self.assertRaises(RuntimeError):
                ch.sync_vm_drive(
                    cli,
                    session_name="s1",
                    mode="vm-push",
                    artifact="runs/r1",
                    remote_path="/content/mk_runs/r1",
                    remote_prefix="mage-knight-rl",
                    rclone_remote="gdrive",
                    token_extractor=broad_scope_extractor,
                )
            self.assertFalse(any(c[1] == "upload" for c in harness.cmds))

    def test_supervisor_done_race_recheck_and_watchdog_143_sync_succeed(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            sdk = Path(tmpdir) / "sdk"
            (sdk / "scripts").mkdir(parents=True)
            (sdk / "scripts" / "drive_sync.py").write_text("# stub\n", encoding="utf-8")

            # Poll 1: process just exited (alive=False, done=None); recheck poll 2 sees done=143 watchdog.
            harness = _MockColabHarness(
                polls=[
                    {
                        "log_offset": 0,
                        "log_chunk": "",
                        "pid": 4242,
                        "pgid": 4242,
                        "alive": False,
                        "done": None,
                        "checkpoints": [],
                    },
                    {
                        "log_offset": 10,
                        "log_chunk": "flushed\n",
                        "pid": 4242,
                        "pgid": 4242,
                        "alive": False,
                        "done": {"returncode": 143, "reason": "vm_watchdog_wall_cap"},
                        "checkpoints": ["policy_ep_000080.pt"],
                    },
                ],
            )
            args, extra = self._parse_train(["train", "--run-name", "watchdog-race"])
            with contextlib.redirect_stdout(io.StringIO()):
                rc = ch.cmd_train(
                    args,
                    extra,
                    sdk_dir=sdk,
                    colab_factory=harness.make_cli,
                    token_extractor=_fake_token_extractor,
                    sleep_fn=lambda _: None,
                )
            self.assertEqual(rc, 0)
            # Initial vm-pull + final full vm-push must have executed cleanly.
            self.assertEqual(len(harness.sync_calls), 2)
            self.assertEqual(harness.sync_calls[1][2], "vm-push")

    def test_mid_poll_exception_attempts_graceful_stop_and_final_push_before_teardown(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            sdk = Path(tmpdir) / "sdk"
            (sdk / "scripts").mkdir(parents=True)
            (sdk / "scripts" / "drive_sync.py").write_text("# stub\n", encoding="utf-8")

            harness = _MockColabHarness(poll_raises_on_idx=0)
            args, extra = self._parse_train(["train", "--run-name", "poll-boom"])
            with (
                contextlib.redirect_stdout(io.StringIO()),
                contextlib.redirect_stderr(io.StringIO()),
                self.assertRaises(RuntimeError) as ctx,
            ):
                ch.cmd_train(
                    args,
                    extra,
                    sdk_dir=sdk,
                    colab_factory=harness.make_cli,
                    token_extractor=_fake_token_extractor,
                    sleep_fn=lambda _: None,
                )
            self.assertIn("transient poll transport drop", str(ctx.exception))
            self.assertEqual(len(harness.graceful_stop_configs), 1)
            self.assertEqual(len(harness.sync_calls), 2)
            self.assertEqual(harness.sync_calls[1][2], "vm-push")
            self.assertEqual(harness.stop_calls, ["mk-poll-boom"])

    def test_teardown_failure_returns_nonzero_and_preserves_active_session_marker(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            sdk = Path(tmpdir) / "sdk"
            (sdk / "scripts").mkdir(parents=True)
            (sdk / "scripts" / "drive_sync.py").write_text("# stub\n", encoding="utf-8")

            harness = _MockColabHarness(
                stop_fails=True,
                polls=[
                    {
                        "log_offset": 0,
                        "log_chunk": "",
                        "pid": 4242,
                        "pgid": 4242,
                        "alive": False,
                        "done": {"returncode": 0, "reason": "completed"},
                        "checkpoints": [],
                    }
                ],
            )
            args, extra = self._parse_train(["train", "--run-name", "stuck-vm", "--no-drive"])
            with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
                rc = ch.cmd_train(
                    args,
                    extra,
                    sdk_dir=sdk,
                    colab_factory=harness.make_cli,
                    sleep_fn=lambda _: None,
                )
            self.assertEqual(rc, 1)
            run_dir = sdk / "training" / "runs" / "stuck-vm"
            self.assertTrue(ch.active_session_marker_path(run_dir, "mk-stuck-vm").is_file())
            summary = json.loads((run_dir / "headless_run_summary.json").read_text(encoding="utf-8"))
            self.assertEqual(summary["exit_code"], 1)
            self.assertTrue(summary["teardown"]["failed"])

    def test_uncertain_new_session_failure_when_sessions_check_also_fails_still_attempts_stop(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            sdk = Path(tmpdir) / "sdk"
            (sdk / "scripts").mkdir(parents=True)
            harness = _MockColabHarness(
                new_raises=RuntimeError("503 during new"),
                sessions_raises_after_new=True,
            )
            args, extra = self._parse_train(["train", "--run-name", "uncertain-new", "--no-drive"])
            with (
                contextlib.redirect_stdout(io.StringIO()),
                contextlib.redirect_stderr(io.StringIO()),
                self.assertRaises(RuntimeError),
            ):
                ch.cmd_train(
                    args,
                    extra,
                    sdk_dir=sdk,
                    colab_factory=harness.make_cli,
                    sleep_fn=lambda _: None,
                )
            self.assertEqual(harness.stop_calls, ["mk-uncertain-new"])

    def test_post_train_eval_skipped_when_remaining_budget_exhausted_and_eval_enforces_balance_floor(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            sdk = Path(tmpdir) / "sdk"
            (sdk / "scripts").mkdir(parents=True)
            (sdk / "scripts" / "drive_sync.py").write_text("# stub\n", encoding="utf-8")

            # Training finishes cleanly, then post-train usage check shows balance < floor -> skip eval!
            harness = _MockColabHarness(
                initial_balance=3500.0,
                usage_sequence=[
                    (3500.0, 2.73, 0),  # preflight
                    (3500.0, 2.73, 1),  # pre-launch
                    (3499.0, 2.73, 1),  # poll
                    (50.0, 2.73, 1),    # pre-post-eval usage check (< floor 100)
                    (50.0, 0.0, 0),     # teardown
                ],
                polls=[
                    {
                        "log_offset": 0,
                        "log_chunk": "",
                        "pid": 4242,
                        "pgid": 4242,
                        "alive": False,
                        "done": {"returncode": 0, "reason": "completed"},
                        "checkpoints": [],
                    }
                ],
            )
            args, extra = self._parse_train([
                "train", "--run-name", "skip-post-eval", "--no-drive",
                "--eval-suite", "mk-solo-skill-v1", "--balance-floor", "100",
            ])
            with contextlib.redirect_stdout(io.StringIO()):
                rc = ch.cmd_train(
                    args,
                    extra,
                    sdk_dir=sdk,
                    colab_factory=harness.make_cli,
                    sleep_fn=lambda _: None,
                )
            self.assertEqual(rc, 0)
            self.assertIsNone(harness.eval_run_config)

            # Standalone eval: balance drops below floor during bootstrap -> fails closed before eval!
            local_ckpt = Path(tmpdir) / "ckpt.pt"
            local_ckpt.write_bytes(b"weights")
            eval_harness = _MockColabHarness(
                initial_balance=3500.0,
                usage_sequence=[
                    (3500.0, 1.32, 0),  # preflight
                    (50.0, 1.32, 1),    # bootstrap budget check (< floor 100)
                    (50.0, 0.0, 0),     # teardown
                ],
            )
            eval_args = ch.build_parser().parse_args([
                "eval", "--suite", "mk-solo-skill-v1", "--checkpoint-local", str(local_ckpt),
                "--balance-floor", "100", "--no-drive",
            ])
            with (
                contextlib.redirect_stdout(io.StringIO()),
                self.assertRaises(RuntimeError) as ctx,
            ):
                ch.cmd_eval(eval_args, sdk_dir=sdk, colab_factory=eval_harness.make_cli)
            self.assertIn("budget exhausted", str(ctx.exception).lower())
            self.assertIsNone(eval_harness.eval_run_config)
            self.assertEqual(len(eval_harness.stop_calls), 1)

    def test_cmd_eval_handles_sigterm_teardown_and_restores_handler(self) -> None:
        import os as _os
        import signal as _signal

        with tempfile.TemporaryDirectory() as tmpdir:
            sdk = Path(tmpdir) / "sdk"
            (sdk / "scripts").mkdir(parents=True)
            (sdk / "scripts" / "drive_sync.py").write_text("# stub\n", encoding="utf-8")
            local_ckpt = Path(tmpdir) / "ckpt.pt"
            local_ckpt.write_bytes(b"weights")

            harness = _MockColabHarness()
            orig_run = harness._run

            def sigterm_during_bootstrap(cmd: list[str], **kw: Any) -> subprocess.CompletedProcess[str]:
                if cmd[1] == "exec":
                    _os.kill(_os.getpid(), _signal.SIGTERM)
                return orig_run(cmd, **kw)

            def make_sigterm_cli() -> Any:
                return ch.ColabCLI(
                    colab_bin="/fake/colab",
                    runner=sigterm_during_bootstrap,
                    sleep_fn=lambda _: None,
                )

            def sentinel(_s: int, _f: Any) -> None:
                pass

            prev = _signal.getsignal(_signal.SIGTERM)
            _signal.signal(_signal.SIGTERM, sentinel)
            try:
                args = ch.build_parser().parse_args([
                    "eval", "--suite", "mk-solo-skill-v1", "--checkpoint-local", str(local_ckpt), "--no-drive",
                ])
                err_buf = io.StringIO()
                with (
                    contextlib.redirect_stdout(io.StringIO()),
                    contextlib.redirect_stderr(err_buf),
                    self.assertRaises(ch._MacStopInterrupt),
                ):
                    ch.cmd_eval(args, sdk_dir=sdk, colab_factory=make_sigterm_cli)
                self.assertEqual(len(harness.stop_calls), 1, "SIGTERM during eval must still run colab stop")
                self.assertIn("Signal received during eval teardown", err_buf.getvalue())
                self.assertIs(_signal.getsignal(_signal.SIGTERM), sentinel)
            finally:
                _signal.signal(_signal.SIGTERM, prev)

    def test_concurrent_train_and_eval_markers_do_not_collide_and_stop_rejects_ambiguity(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            sdk = Path(tmpdir) / "sdk"
            (sdk / "scripts").mkdir(parents=True)
            (sdk / "scripts" / "drive_sync.py").write_text("# stub\n", encoding="utf-8")

            # Seed an active training session marker for run `shared-run`.
            run_dir = sdk / "training" / "runs" / "shared-run"
            train_marker = ch.active_session_marker_path(run_dir, "mk-shared-run")
            ch.write_json_atomic(
                train_marker,
                {"mode": "train", "run_name": "shared-run", "session_name": "mk-shared-run", "gpu": "L4"},
            )

            # Running standalone eval on the same run_name must NOT overwrite or delete train_marker!
            eval_harness = _MockColabHarness(preexisting_sessions=["mk-shared-run"])
            eval_args = ch.build_parser().parse_args([
                "eval", "--suite", "mk-solo-skill-v1", "--run-name", "shared-run", "--gpu", "T4",
            ])
            with contextlib.redirect_stdout(io.StringIO()):
                rc = ch.cmd_eval(
                    eval_args,
                    sdk_dir=sdk,
                    colab_factory=eval_harness.make_cli,
                    token_extractor=_fake_token_extractor,
                )
            self.assertEqual(rc, 0)
            self.assertTrue(train_marker.is_file(), "eval teardown must not delete training marker")
            self.assertFalse(ch.active_session_marker_path(run_dir, "mk-eval-shared-run").exists())

            # When two markers exist for the same run, `stop --run-name` must refuse ambiguity.
            eval_marker = ch.active_session_marker_path(run_dir, "mk-eval-shared-run")
            ch.write_json_atomic(
                eval_marker,
                {"mode": "eval", "run_name": "shared-run", "session_name": "mk-eval-shared-run", "gpu": "T4"},
            )
            stop_args = ch.build_parser().parse_args(["stop", "--run-name", "shared-run"])
            with self.assertRaises(ValueError) as ctx:
                ch.cmd_stop(stop_args, sdk_dir=sdk, colab_factory=eval_harness.make_cli)
            self.assertIn("Multiple tracked sessions", str(ctx.exception))

    def test_failed_train_skips_post_eval_unconfirmed_flush_fails_and_no_drive_pull_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            sdk = Path(tmpdir) / "sdk"
            (sdk / "scripts").mkdir(parents=True)
            (sdk / "scripts" / "drive_sync.py").write_text("# stub\n", encoding="utf-8")

            # train --no-drive --pull-to-mac rejected in preflight before colab new.
            h_nodrive = _MockColabHarness()
            args_nd, extra_nd = self._parse_train([
                "train", "--run-name", "nd", "--no-drive", "--pull-to-mac",
            ])
            with self.assertRaises(ValueError) as ctx_nd:
                ch.cmd_train(args_nd, extra_nd, sdk_dir=sdk, colab_factory=h_nodrive.make_cli)
            self.assertIn("requires Google Drive", str(ctx_nd.exception))
            self.assertFalse(any(c[1] == "new" for c in h_nodrive.cmds))

            # Non-zero train_rc with reason="completed" MUST skip post-train eval and return 1.
            h_fail = _MockColabHarness(
                polls=[
                    {
                        "log_offset": 0,
                        "log_chunk": "crash\n",
                        "pid": 4242,
                        "pgid": 4242,
                        "alive": False,
                        "done": {"returncode": 1, "reason": "completed"},
                        "checkpoints": [],
                    }
                ],
            )
            args_f, extra_f = self._parse_train([
                "train", "--run-name", "failed-train", "--no-drive", "--eval-suite", "mk-solo-skill-v1",
            ])
            with contextlib.redirect_stdout(io.StringIO()):
                rc_f = ch.cmd_train(
                    args_f, extra_f, sdk_dir=sdk, colab_factory=h_fail.make_cli, sleep_fn=lambda _: None,
                )
            self.assertEqual(rc_f, 1)
            self.assertIsNone(h_fail.eval_run_config)

            # Budget stop without `.done` confirmation MUST NOT fabricate 143 -> returns 1!
            h_unconf = _MockColabHarness(
                initial_balance=3500.0,
                usage_sequence=[
                    (3500.0, 2.73, 0),
                    (3500.0, 2.73, 1),
                    (3460.0, 2.73, 1),
                    (3460.0, 0.0, 0),
                ],
                polls=[
                    {
                        "log_offset": 0,
                        "log_chunk": "",
                        "pid": 4242,
                        "pgid": 4242,
                        "alive": True,
                        "done": None,
                        "checkpoints": [],
                    }
                ]
                + [
                    {
                        "log_offset": 0,
                        "log_chunk": "",
                        "pid": 4242,
                        "pgid": 4242,
                        "alive": False,
                        "done": None,
                        "checkpoints": [],
                    }
                ]
                * 5,
            )
            args_u, extra_u = self._parse_train([
                "train", "--run-name", "unconfirmed-flush", "--cu-cap", "30", "--no-drive",
            ])
            with contextlib.redirect_stdout(io.StringIO()):
                rc_u = ch.cmd_train(
                    args_u, extra_u, sdk_dir=sdk, colab_factory=h_unconf.make_cli, sleep_fn=lambda _: None,
                )
            self.assertEqual(rc_u, 1)
            summary = json.loads(
                (sdk / "training" / "runs" / "unconfirmed-flush" / "headless_run_summary.json").read_text(
                    encoding="utf-8"
                )
            )
            self.assertIn("unconfirmed_flush", summary["stop_reason"])

    def test_real_subprocess_detached_launcher_lock_sigterm_and_done_publication(self) -> None:
        import time as _time

        with tempfile.TemporaryDirectory() as tmpdir:
            td = Path(tmpdir)
            lock_path = td / "launch.lock"
            pid_path = td / "train.pid"
            done_path = td / "train.done"
            log_path = td / "train.log"
            flushed_marker = td / "flushed.txt"

            child_script = td / "child_train.py"
            child_script.write_text(
                "import pathlib, signal, sys, time\n"
                f"marker = pathlib.Path({str(flushed_marker)!r})\n"
                "def _on_term(_s, _f):\n"
                "    marker.write_text('flushed-ok', encoding='utf-8')\n"
                "    print('CHILD_FLUSHED', flush=True)\n"
                "    sys.exit(143)\n"
                "signal.signal(signal.SIGTERM, _on_term)\n"
                "print('CHILD_STARTED', flush=True)\n"
                "time.sleep(30)\n",
                encoding="utf-8",
            )

            launch_cfg = {
                "launch_lock": str(lock_path),
                "pid_path": str(pid_path),
                "done_path": str(done_path),
                "log_path": str(log_path),
                "cmd": [sys.executable, str(child_script)],
                "cwd": str(td),
                "max_wall_secs": 30.0,
                "stop_grace_secs": 10.0,
                "prefix": ch.LAUNCH_JSON_PREFIX,
            }
            rendered_launch = ch.render_remote_python_script(
                ch._REMOTE_DETACHED_LAUNCH_CODE, config=launch_cfg,
            )

            # Launch must return promptly even though detached child runs for 30s (proves /dev/null dup2!).
            proc1 = subprocess.run(
                [sys.executable, "-c", rendered_launch],
                capture_output=True,
                text=True,
                timeout=10.0,
                check=True,
            )
            self.assertIn(ch.EXEC_OK_SENTINEL, proc1.stdout)
            info1 = ch.extract_prefixed_json(proc1.stdout, ch.LAUNCH_JSON_PREFIX)
            self.assertFalse(info1["already_running"])
            pid = int(info1["pid"])
            pgid = int(info1["pgid"])

            # Wait briefly for child to install SIGTERM handler and log CHILD_STARTED.
            deadline = _time.monotonic() + 5.0
            while _time.monotonic() < deadline and "CHILD_STARTED" not in log_path.read_text(encoding="utf-8"):
                _time.sleep(0.05)
            self.assertIn("CHILD_STARTED", log_path.read_text(encoding="utf-8"))

            # Second launch attempt while running MUST report already_running=True (flock idempotency!).
            proc2 = subprocess.run(
                [sys.executable, "-c", rendered_launch],
                capture_output=True,
                text=True,
                timeout=10.0,
                check=True,
            )
            info2 = ch.extract_prefixed_json(proc2.stdout, ch.LAUNCH_JSON_PREFIX)
            self.assertTrue(info2["already_running"])
            self.assertEqual(info2["pid"], pid)

            # Graceful stop sends SIGTERM -> child flushes marker & exits 143 -> supervisor writes .done!
            rendered_stop = ch.render_remote_python_script(
                ch._REMOTE_GRACEFUL_STOP_CODE,
                config={
                    "pid": pid,
                    "pgid": pgid,
                    "done_path": str(done_path),
                    "grace_secs": 10.0,
                },
            )
            stop_proc = subprocess.run(
                [sys.executable, "-c", rendered_stop],
                capture_output=True,
                text=True,
                timeout=15.0,
                check=True,
            )
            self.assertIn(ch.EXEC_OK_SENTINEL, stop_proc.stdout)

            # Wait briefly for supervisor to publish .done.
            deadline_done = _time.monotonic() + 5.0
            while _time.monotonic() < deadline_done and not done_path.is_file():
                _time.sleep(0.05)
            self.assertTrue(done_path.is_file())
            done_payload = json.loads(done_path.read_text(encoding="utf-8"))
            self.assertEqual(done_payload["returncode"], 143)
            self.assertEqual(flushed_marker.read_text(encoding="utf-8"), "flushed-ok")


    def test_transient_poll_timeouts_recover_without_aborting_healthy_run(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            sdk = Path(tmpdir) / "sdk"
            (sdk / "scripts").mkdir(parents=True)
            (sdk / "scripts" / "drive_sync.py").write_text("# stub\n", encoding="utf-8")

            # Mix local subprocess.TimeoutExpired (idx 0, 3) and CLI-level
            # `colab exec --timeout` rc=1 expiry (idx 1, 4), with a healthy alive poll
            # (idx 2) resetting the streak, then clean completion -> must succeed with rc=0.
            harness = _MockColabHarness(
                poll_timeout_indices={0, 3},
                poll_cli_timeout_indices={1, 4},
                polls=[
                    {},  # idx 0 -> timeout
                    {},  # idx 1 -> timeout
                    {
                        "log_offset": 12,
                        "log_chunk": "ep=100 alive\n",
                        "pid": 4242,
                        "pgid": 4242,
                        "alive": True,
                        "done": None,
                        "checkpoints": ["policy_ep_000100.pt"],
                    },  # idx 2 -> healthy
                    {},  # idx 3 -> timeout
                    {},  # idx 4 -> timeout
                    {
                        "log_offset": 24,
                        "log_chunk": "ep=200 done\n",
                        "pid": 4242,
                        "pgid": 4242,
                        "alive": False,
                        "done": {"returncode": 0, "reason": "completed"},
                        "checkpoints": ["policy_ep_000100.pt", "policy_final.pt"],
                    },  # idx 5 -> completed
                ],
            )
            args, extra = self._parse_train(["train", "--run-name", "poll-timeout-recover"])
            with (
                contextlib.redirect_stdout(io.StringIO()),
                contextlib.redirect_stderr(io.StringIO()),
            ):
                rc = ch.cmd_train(
                    args,
                    extra,
                    sdk_dir=sdk,
                    colab_factory=harness.make_cli,
                    token_extractor=_fake_token_extractor,
                    sleep_fn=lambda _: None,
                )
            self.assertEqual(rc, 0)
            self.assertEqual(harness.graceful_stop_configs, [])
            self.assertEqual(harness.stop_calls, ["mk-poll-timeout-recover"])
            # Poll exec calls must use the shorter POLL_EXEC_TIMEOUT (30s).
            poll_exec_cmds = [
                cmd for cmd in harness.cmds
                if len(cmd) >= 6 and cmd[1] == "exec" and "--timeout" in cmd
                and cmd[cmd.index("--timeout") + 1] == str(ch.POLL_EXEC_TIMEOUT)
            ]
            self.assertGreaterEqual(len(poll_exec_cmds), 6)

    def test_poll_timeout_still_enforces_cu_cap_and_aborts_after_max_consecutive(self) -> None:
        # Case 1: CU cap hit during a transient poll timeout must still trigger graceful stop immediately.
        with tempfile.TemporaryDirectory() as tmpdir:
            sdk = Path(tmpdir) / "sdk"
            (sdk / "scripts").mkdir(parents=True)
            (sdk / "scripts" / "drive_sync.py").write_text("# stub\n", encoding="utf-8")

            harness = _MockColabHarness(
                initial_balance=3500.0,
                usage_sequence=[
                    (3500.0, 2.73, 0),  # preflight usage
                    (3500.0, 2.73, 1),  # start_usage
                    (3465.0, 2.73, 1),  # poll 0 usage (35 CU delta >= 30 CU cap!)
                    (3465.0, 0.0, 0),   # final teardown usage
                ],
                poll_timeout_indices={0, 1},  # poll 0 times out; first post-stop tail also times out
                polls=[
                    {},  # idx 0 -> timeout (CU cap still triggers!)
                    {},  # idx 1 -> post-stop tail attempt 0 times out
                    {
                        "log_offset": 0,
                        "log_chunk": "",
                        "pid": 4242,
                        "pgid": 4242,
                        "alive": False,
                        "done": {"returncode": 143, "reason": "sigterm"},
                        "checkpoints": ["policy_ep_000500.pt"],
                    },  # idx 2 -> post-stop tail attempt 1 confirms flush
                ],
            )
            args, extra = self._parse_train(["train", "--run-name", "poll-timeout-budget", "--cu-cap", "30"])
            with (
                contextlib.redirect_stdout(io.StringIO()),
                contextlib.redirect_stderr(io.StringIO()),
            ):
                rc = ch.cmd_train(
                    args,
                    extra,
                    sdk_dir=sdk,
                    colab_factory=harness.make_cli,
                    token_extractor=_fake_token_extractor,
                    sleep_fn=lambda _: None,
                )
            self.assertEqual(rc, 0)
            self.assertEqual(len(harness.graceful_stop_configs), 1)
            self.assertEqual(harness.stop_calls, ["mk-poll-timeout-budget"])

        # Case 2: MAX_CONSECUTIVE_POLL_TIMEOUTS consecutive timeouts must abort cleanly via recovery.
        with tempfile.TemporaryDirectory() as tmpdir:
            sdk = Path(tmpdir) / "sdk"
            (sdk / "scripts").mkdir(parents=True)
            (sdk / "scripts" / "drive_sync.py").write_text("# stub\n", encoding="utf-8")

            limit = ch.MAX_CONSECUTIVE_POLL_TIMEOUTS
            harness = _MockColabHarness(
                poll_timeout_indices=set(range(limit)),
                polls=[{} for _ in range(limit)],
            )
            args, extra = self._parse_train(["train", "--run-name", "poll-timeout-abort"])
            with (
                contextlib.redirect_stdout(io.StringIO()),
                contextlib.redirect_stderr(io.StringIO()),
                self.assertRaises(subprocess.TimeoutExpired),
            ):
                ch.cmd_train(
                    args,
                    extra,
                    sdk_dir=sdk,
                    colab_factory=harness.make_cli,
                    token_extractor=_fake_token_extractor,
                    sleep_fn=lambda _: None,
                )
            self.assertEqual(len(harness.graceful_stop_configs), 1)
            self.assertEqual(len(harness.sync_calls), 2)
            self.assertEqual(harness.sync_calls[1][2], "vm-push")
            self.assertEqual(harness.stop_calls, ["mk-poll-timeout-abort"])
            ledger_path = sdk / "training" / "runs" / "poll-timeout-abort" / "colab_cu_ledger.jsonl"
            ledger_events = [
                json.loads(line)["event"]
                for line in ledger_path.read_text(encoding="utf-8").splitlines()
                if line.strip()
            ]
            self.assertEqual(ledger_events.count("poll_timeout"), limit)

        # Case 3: MAX_CONSECUTIVE_POLL_TIMEOUTS consecutive CLI rc=1 timeouts also abort cleanly
        # with ColabExecTimeoutError and record all five poll_timeout events.
        with tempfile.TemporaryDirectory() as tmpdir:
            sdk = Path(tmpdir) / "sdk"
            (sdk / "scripts").mkdir(parents=True)
            (sdk / "scripts" / "drive_sync.py").write_text("# stub\n", encoding="utf-8")

            limit = ch.MAX_CONSECUTIVE_POLL_TIMEOUTS
            harness = _MockColabHarness(
                poll_cli_timeout_indices=set(range(limit)),
                polls=[{} for _ in range(limit)],
            )
            args, extra = self._parse_train(["train", "--run-name", "poll-cli-timeout-abort"])
            with (
                contextlib.redirect_stdout(io.StringIO()),
                contextlib.redirect_stderr(io.StringIO()),
                self.assertRaises(ch.ColabExecTimeoutError),
            ):
                ch.cmd_train(
                    args,
                    extra,
                    sdk_dir=sdk,
                    colab_factory=harness.make_cli,
                    token_extractor=_fake_token_extractor,
                    sleep_fn=lambda _: None,
                )
            self.assertEqual(len(harness.graceful_stop_configs), 1)
            self.assertEqual(harness.stop_calls, ["mk-poll-cli-timeout-abort"])
            ledger_path = sdk / "training" / "runs" / "poll-cli-timeout-abort" / "colab_cu_ledger.jsonl"
            ledger_events = [
                json.loads(line)["event"]
                for line in ledger_path.read_text(encoding="utf-8").splitlines()
                if line.strip()
            ]
            self.assertEqual(ledger_events.count("poll_timeout"), limit)


if __name__ == "__main__":
    unittest.main()
