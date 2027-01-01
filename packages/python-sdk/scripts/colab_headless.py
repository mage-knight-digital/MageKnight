#!/usr/bin/env python3
"""Headless Mac orchestrator for Google Colab GPU training and evaluation.

Drives the local `colab` CLI (`new`, `exec`, `upload`, `download`, `rm`, `stop`,
`sessions`, `usage`) and pairs with `drive_sync.py` (pure-Python Google Drive v3
API) so Mage Knight RL runs on Colab's fast local SSD (`/content/...`) with:
  - ZERO browser tabs and ZERO Google Drive FUSE mounts
  - ZERO VM-side `rclone` binaries or persisted Drive credentials
  - Automatic ephemeral OAuth token minting (Mac-only) + HTTP 401 -> exit 42 retry
  - Double-forked detached training under `/tmp/mk_train.launch.lock` + VM watchdog
  - Checkpoint-immediate (`--skip-mutable`) + periodic full Drive pushes
  - Hard Compute Unit (`--cu-cap`, `--balance-floor`) and wall-clock guardrails
  - Graceful `SIGTERM` (`--stop-grace-secs 90`) flush + guaranteed `finally:` teardown

Stdlib only — runs directly on stock macOS `python3` without `numpy` or a venv.
"""

from __future__ import annotations

import argparse
import contextlib
import datetime
import importlib.util
import json
import os
import re
import shlex
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from collections.abc import Callable, Sequence
from pathlib import Path
from types import ModuleType
from typing import Any


def _load_sibling_drive_sync() -> ModuleType:
    if "drive_sync" in sys.modules:
        return sys.modules["drive_sync"]
    script_path = Path(__file__).resolve().parent / "drive_sync.py"
    spec = importlib.util.spec_from_file_location("drive_sync", script_path)
    if spec is None or spec.loader is None:
        raise RuntimeError(f"Unable to load sibling drive_sync module from {script_path}")
    module = importlib.util.module_from_spec(spec)
    sys.modules["drive_sync"] = module
    spec.loader.exec_module(module)
    return module


drive_sync = _load_sibling_drive_sync()

DEFAULT_GIT_REPO_URL = "https://github.com/mage-knight-digital/MageKnight.git"
DEFAULT_GIT_REF = "main"
DEFAULT_GPU_TRAIN = "L4"
DEFAULT_GPU_EVAL = "T4"
GPU_CHOICES = ("L4", "A100", "H100", "T4", "G4", "none")

TIER_MIN_RATE_CU_HR: dict[str, float] = {
    "L4": 2.73,
    "T4": 1.32,
    "A100": 11.77,
    "H100": 15.0,
    "G4": 2.73,
    "none": 0.08,
}

REMOTE_REPO_DIR = "/content/MageKnight"
REMOTE_RUNS_ROOT = "/content/mk_runs"
REMOTE_INIT_WEIGHTS_DIR = "/content/mk_init"
REMOTE_INIT_WEIGHTS_PATH = "/content/mk_init/init_weights.pt"
REMOTE_EVAL_ROOT = "/content/mk_evals"
REMOTE_EVAL_CKPT_DIR = "/content/mk_eval_ckpt"
REMOTE_EVAL_CKPT_PATH = "/content/mk_eval_ckpt/policy.pt"

REMOTE_TRAIN_LOG = "/tmp/mk_train.log"
REMOTE_TRAIN_PID = "/tmp/mk_train.pid"
REMOTE_TRAIN_DONE = "/tmp/mk_train.done"
REMOTE_TRAIN_LAUNCH_LOCK = "/tmp/mk_train.launch.lock"

EXEC_OK_SENTINEL = "__MK_COLAB_OK__"
SYNC_RC_PREFIX = "__MK_DRIVE_SYNC_RC__="
POLL_JSON_PREFIX = "__MK_POLL_JSON__="
EVAL_JSON_PREFIX = "__MK_EVAL_JSON__="
LAUNCH_JSON_PREFIX = "__MK_LAUNCH_JSON__="
RESUME_JSON_PREFIX = "__MK_RESUME_JSON__="
AUDIT_JSON_PREFIX = "__MK_AUDIT_JSON__="

DEFAULT_EXEC_TIMEOUT = 120.0
POLL_EXEC_TIMEOUT = 30.0
DRIVE_SYNC_EXEC_TIMEOUT = 300.0
BOOTSTRAP_EXEC_TIMEOUT = 600.0
EVAL_EXEC_TIMEOUT = 3600.0
MAX_CONSECUTIVE_MIDRUN_SYNC_FAILURES = 3
MAX_CONSECUTIVE_POLL_TIMEOUTS = 5


class ColabExecTimeoutError(TimeoutError):
    """Raised when `colab exec` exits non-zero due to a CLI/transport timeout."""


_POLL_TIMEOUT_ERRORS: tuple[type[BaseException], ...] = (
    subprocess.TimeoutExpired,
    ColabExecTimeoutError,
)

_COLAB_CLI_TIMEOUT_PATTERNS: tuple[re.Pattern[str], ...] = (
    re.compile(
        r"TimeoutError:\s*Timeout waiting for .*no message from the kernel for",
        re.IGNORECASE,
    ),
    re.compile(r"\b(?:requests\.exceptions\.)?(?:ReadTimeout|ConnectTimeout)\b"),
    re.compile(r"\bWebSocketTimeoutException\b"),
    re.compile(r"Kernel startup timeout", re.IGNORECASE),
)


def _is_colab_cli_timeout_output(text: str) -> bool:
    """Detect CLI-level `colab exec` timeout failures (e.g. `--timeout` expiry)."""
    tail = "\n".join(text.splitlines()[-25:])
    return any(pat.search(tail) for pat in _COLAB_CLI_TIMEOUT_PATTERNS)

# (canonical_flag, unambiguous_minimum_prefix) for flags owned by colab_headless.py.
_FORBIDDEN_FORWARDED_FLAGS: tuple[tuple[str, str], ...] = (
    ("--checkpoint-dir", "--checkpoint-d"),
    ("--resume", "--res"),
    ("--init-weights", "--in"),
    ("--gcs-bucket", "--gc"),
    ("--allow-unmounted-drive", "--al"),
)

_COLAB_BALANCE_RE = re.compile(r"Current balance:\s*([0-9]+(?:\.[0-9]+)?)\s*compute units")
_COLAB_RATE_RE = re.compile(r"Usage rate:\s*([0-9]+(?:\.[0-9]+)?)\s*/\s*hr")
_COLAB_ACTIVE_RE = re.compile(r"Active assignments:\s*(\d+)")
_RESULT_DIR_RE = re.compile(r"^Result directory:\s*(.+)$", re.MULTILINE)


def utc_now_iso() -> str:
    return datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def default_sdk_dir() -> Path:
    return Path(__file__).resolve().parent.parent


def local_run_dir(run_name: str, *, sdk_dir: Path | None = None) -> Path:
    base = sdk_dir if sdk_dir is not None else default_sdk_dir()
    return base / "training" / "runs" / run_name


def _safe_suite_dir_name(suite: str) -> str:
    raw = suite.strip()
    candidate = Path(raw).stem if ("/" in raw or "\\" in raw or raw.endswith(".json")) else raw
    cleaned = re.sub(r"[^A-Za-z0-9._-]+", "_", candidate).strip("._-")
    if not cleaned or cleaned in (".", ".."):
        raise ValueError(f"Invalid --suite {suite!r}: unable to derive safe directory name")
    return cleaned


def local_eval_suite_dir(suite_id: str, *, sdk_dir: Path | None = None) -> Path:
    base = sdk_dir if sdk_dir is not None else default_sdk_dir()
    return base / "evaluation" / "results" / _safe_suite_dir_name(suite_id)


def active_session_marker_path(state_dir: Path, session_name: str) -> Path:
    """Store one session marker per Colab session so concurrent train & eval never collide."""
    safe_sess = re.sub(r"[^A-Za-z0-9._-]+", "_", session_name.strip()).strip("._-") or "session"
    return state_dir / "active_sessions" / f"{safe_sess}.json"


def _unlink_owned_session_marker(marker_path: Path, session_name: str) -> None:
    """Remove `marker_path` only if it does not belong to a different session."""
    if not marker_path.is_file():
        return
    try:
        data = json.loads(marker_path.read_text(encoding="utf-8"))
        owner = data.get("session_name") if isinstance(data, dict) else None
        if owner and str(owner) != session_name:
            return
    except (OSError, json.JSONDecodeError):
        pass
    marker_path.unlink(missing_ok=True)


def validate_run_name(run_name: str) -> str:
    cleaned = run_name.strip()
    if (
        not cleaned
        or "/" in cleaned
        or "\\" in cleaned
        or cleaned in (".", "..")
        or any(ch.isspace() for ch in cleaned)
    ):
        raise ValueError(
            f"Invalid --run-name {run_name!r}: must be a single clean directory name with no spaces or slashes"
        )
    return cleaned


def default_session_name(name: str, *, prefix: str = "mk") -> str:
    slug = re.sub(r"[^a-z0-9-]+", "-", name.strip().lower()).strip("-")
    slug = re.sub(r"-{2,}", "-", slug) or "session"
    full = f"{prefix}-{slug}"
    return full[:44].rstrip("-")


def parse_drive_file_spec(spec: str) -> tuple[str, str]:
    """Split `<artifact>/<subpath>` (or `<artifact>:<subpath>`) into `(artifact, subpath)`."""
    raw = spec.strip()
    if not raw or raw.startswith("/") or "\\" in raw:
        raise ValueError(f"Invalid Drive file spec {spec!r}: expected clean relative path")
    if ":" in raw:
        art_raw, sub_raw = raw.split(":", 1)
        return drive_sync.validate_artifact_path(art_raw), drive_sync.validate_subpath(sub_raw)

    parts = raw.split("/")
    if any(seg in ("", ".", "..") for seg in parts):
        raise ValueError(f"Unsafe Drive file spec {spec!r}")
    if parts[0] == "runs":
        if len(parts) < 3:
            raise ValueError(
                f"Invalid Drive file spec {spec!r}: expected 'runs/<run_name>/<subpath>'"
            )
        return (
            drive_sync.validate_artifact_path("/".join(parts[:2])),
            drive_sync.validate_subpath("/".join(parts[2:])),
        )
    if parts[0] == "evaluations":
        if len(parts) < 4:
            raise ValueError(
                f"Invalid Drive file spec {spec!r}: expected 'evaluations/<suite>/<eval>/<subpath>'"
            )
        return (
            drive_sync.validate_artifact_path("/".join(parts[:3])),
            drive_sync.validate_subpath("/".join(parts[3:])),
        )
    if len(parts) < 2:
        raise ValueError(
            f"Invalid Drive file spec {spec!r}: expected '<artifact>/<subpath>' or '<artifact>:<subpath>'"
        )
    return (
        drive_sync.validate_artifact_path(parts[0]),
        drive_sync.validate_subpath("/".join(parts[1:])),
    )


def validate_forwarded_extra_args_stdlib(extra_args: Sequence[str]) -> list[str]:
    """Pure-stdlib rejection of forwarded flags that conflict with headless orchestration."""
    cleaned = list(extra_args)
    if cleaned and cleaned[0] == "--":
        cleaned = cleaned[1:]
    for tok in cleaned:
        if not tok.startswith("--") or tok == "--":
            continue
        head = tok.split("=", 1)[0]
        if head in ("--checkpoint", "--checkpoint-"):
            raise ValueError(
                f"Ambiguous forwarded flag {tok!r}: do not override --checkpoint-dir "
                "(managed by colab_headless.py)"
            )
        for full_flag, min_prefix in _FORBIDDEN_FORWARDED_FLAGS:
            if head.startswith(min_prefix) and full_flag.startswith(head):
                raise ValueError(
                    f"Conflicting forwarded flag {tok!r} (matches {full_flag}): "
                    "managed by colab_headless.py; use dedicated orchestrator flags instead."
                )
    return cleaned


def validate_forwarded_extra_args_deep(
    extra_args: Sequence[str],
    *,
    sdk_dir: Path | None = None,
    runner: Callable[..., Any] = subprocess.run,
) -> bool:
    """Optionally validate forwarded flags against `train_rl._build_parser()`.

    Returns True if deep validation ran, or False if skipped because neither the
    current interpreter nor `<sdk_dir>/.venv/bin/python3` has RL deps installed.
    """
    cleaned = validate_forwarded_extra_args_stdlib(extra_args)
    if not cleaned:
        return True

    base_sdk = sdk_dir if sdk_dir is not None else default_sdk_dir()
    colab_train_path = base_sdk / "scripts" / "colab_train.py"

    # Attempt in-process validation first.
    if colab_train_path.is_file():
        try:
            spec = importlib.util.spec_from_file_location("_mk_colab_train_check", colab_train_path)
            if spec is not None and spec.loader is not None:
                mod = importlib.util.module_from_spec(spec)
                spec.loader.exec_module(mod)
                mod.parse_forwarded_train_rl_overrides(cleaned, sdk_dir=base_sdk)
                return True
        except ModuleNotFoundError:
            pass

    # Fall back to the local SDK venv when running on stock macOS python3 without numpy.
    venv_py = base_sdk / ".venv" / "bin" / "python3"
    if venv_py.is_file() and colab_train_path.is_file():
        probe_code = (
            "import importlib.util, json, sys\n"
            "from pathlib import Path\n"
            "cfg = json.loads(sys.argv[1])\n"
            "spec = importlib.util.spec_from_file_location('colab_train', cfg['script'])\n"
            "mod = importlib.util.module_from_spec(spec)\n"
            "spec.loader.exec_module(mod)\n"
            "mod.parse_forwarded_train_rl_overrides(cfg['extra'], sdk_dir=Path(cfg['sdk']))\n"
        )
        payload = json.dumps(
            {"script": str(colab_train_path), "sdk": str(base_sdk), "extra": cleaned}
        )
        proc = runner(
            [str(venv_py), "-c", probe_code, payload],
            capture_output=True,
            text=True,
            check=False,
            timeout=30.0,
        )
        if proc.returncode != 0:
            detail = (proc.stderr or proc.stdout or "").strip()
            raise ValueError(f"Forwarded mage-knight-train-rl flag validation failed: {detail}")
        return True

    print(
        "[preflight] Note: skipping deep train_rl parser check "
        "(numpy/.venv unavailable in stock python3); stdlib conflict guards passed.",
        flush=True,
    )
    return False


def resolve_colab_binary(
    colab_bin: str | None = None,
    *,
    which: Callable[[str], str | None] = shutil.which,
) -> str:
    if colab_bin:
        return colab_bin
    found = which("colab")
    if found:
        return found
    home_local = Path.home() / ".local" / "bin" / "colab"
    if home_local.is_file() and os.access(home_local, os.X_OK):
        return str(home_local)
    raise RuntimeError(
        "`colab` CLI not found on PATH or at ~/.local/bin/colab. "
        "Install the Colab CLI first (see packages/python-sdk/docs/colab-headless-drive.md)."
    )


def strip_colab_banners(text: str) -> str:
    """Strip `[colab]` CLI update notice lines from `colab` command output."""
    kept = [line for line in text.splitlines() if not line.strip().startswith("[colab]")]
    return "\n".join(kept)


def parse_colab_usage(text: str) -> dict[str, Any]:
    cleaned = strip_colab_banners(text)
    bal_m = _COLAB_BALANCE_RE.search(cleaned)
    rate_m = _COLAB_RATE_RE.search(cleaned)
    act_m = _COLAB_ACTIVE_RE.search(cleaned)
    if not (bal_m and rate_m and act_m):
        raise ValueError(f"Unable to parse `colab usage` output:\n{cleaned.strip()}")
    return {
        "balance": float(bal_m.group(1)),
        "rate_cu_hr": float(rate_m.group(1)),
        "active_assignments": int(act_m.group(1)),
    }


def parse_colab_sessions(text: str) -> dict[str, Any]:
    cleaned = strip_colab_banners(text)
    lines = [ln.strip() for ln in cleaned.splitlines() if ln.strip()]
    no_active_banner = any("No active sessions found on server." in ln for ln in lines)

    session_lines: list[str] = []
    unmanaged_lines: list[str] = []
    session_names: list[str] = []

    for ln in lines:
        if "No active sessions found on server." in ln:
            continue
        if ln.lower().startswith("active sessions") or set(ln) <= {"-", "=", "─"}:
            continue
        session_lines.append(ln)
        if "[?]" in ln:
            unmanaged_lines.append(ln)
        # Extract candidate session name from typical `colab sessions` formats:
        #   `[1] mk-c2a (Hardware: L4)`  /  `mk-c2a  L4  ...`  /  `• mk-c2a ...`
        stripped = re.sub(r"^(?:\[[^\]]+\]|[-*•])\s*", "", ln)
        first_tok = stripped.split()[0] if stripped.split() else ""
        first_tok = first_tok.rstrip(":,")
        if first_tok and not first_tok.startswith("("):
            session_names.append(first_tok)

    return {
        "no_active_sessions": no_active_banner and len(session_lines) == 0,
        "sessions": session_lines,
        "session_names": session_names,
        "unmanaged_sessions": unmanaged_lines,
        "raw": cleaned.strip(),
    }


def session_is_active(parsed_sessions: dict[str, Any], session_name: str) -> bool:
    if session_name in parsed_sessions.get("session_names", []):
        return True
    pattern = re.compile(rf"(?:^|[\s\[\(]){re.escape(session_name)}(?:$|[\s\]\),:])")
    return any(pattern.search(line) for line in parsed_sessions.get("sessions", []))


def compute_cu_spent_est(
    *,
    start_balance: float,
    current_balance: float,
    wall_elapsed_s: float,
    observed_rate_cu_hr: float,
    gpu: str,
) -> dict[str, float]:
    tier_min = TIER_MIN_RATE_CU_HR.get(gpu, TIER_MIN_RATE_CU_HR["L4"])
    ledger_delta = max(0.0, float(start_balance) - float(current_balance))
    effective_rate = max(float(observed_rate_cu_hr), float(tier_min))
    wall_est = max(0.0, (float(wall_elapsed_s) / 3600.0) * effective_rate)
    cu_spent_est = max(ledger_delta, wall_est)
    return {
        "ledger_delta": round(ledger_delta, 4),
        "wall_elapsed_s": round(float(wall_elapsed_s), 2),
        "observed_rate_cu_hr": round(float(observed_rate_cu_hr), 4),
        "tier_min_rate_cu_hr": round(float(tier_min), 4),
        "effective_rate_cu_hr": round(effective_rate, 4),
        "wall_est": round(wall_est, 4),
        "cu_spent_est": round(cu_spent_est, 4),
    }


def write_json_atomic(path: Path, payload: Any) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp_path = path.with_name(f".{path.name}.{os.getpid()}.tmp")
    tmp_path.write_text(json.dumps(payload, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    os.replace(tmp_path, path)


def append_jsonl(path: Path, record: dict[str, Any]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with open(path, "a", encoding="utf-8") as fh:
        fh.write(json.dumps(record, sort_keys=True) + "\n")


def render_remote_python_script(code: str, *, config: dict[str, Any] | None = None) -> str:
    """Wrap remote Python with double-JSON-encoded `CONFIG` and end sentinel."""
    parts: list[str] = []
    if config is not None:
        encoded_json = json.dumps(config, sort_keys=True)
        # Double-JSON encoding guarantees safe transport of arbitrary strings/newlines.
        parts.append("import json as _mk_json")
        parts.append(f"CONFIG = _mk_json.loads({json.dumps(encoded_json)})")
    parts.append(code.rstrip())
    parts.append(f"print({json.dumps(EXEC_OK_SENTINEL)}, flush=True)")
    return "\n".join(parts) + "\n"


def extract_prefixed_json(output: str, prefix: str) -> dict[str, Any]:
    for line in reversed(output.splitlines()):
        stripped = line.strip()
        if stripped.startswith(prefix):
            return json.loads(stripped[len(prefix) :])
    raise RuntimeError(f"Expected {prefix}<json> marker in remote output; got:\n{output[-800:]}")


class ColabCLI:
    """Resilient subprocess wrapper around the local `colab` CLI."""

    def __init__(
        self,
        colab_bin: str | None = None,
        *,
        runner: Callable[..., Any] = subprocess.run,
        which: Callable[[str], str | None] = shutil.which,
        sleep_fn: Callable[[float], None] = time.sleep,
    ) -> None:
        self.colab_bin = resolve_colab_binary(colab_bin, which=which)
        self._runner = runner
        self._sleep = sleep_fn

    def _run(
        self,
        args: Sequence[str],
        *,
        timeout: float = 60.0,
        check: bool = True,
    ) -> subprocess.CompletedProcess[str]:
        cmd = [self.colab_bin, *args]
        proc = self._runner(
            cmd,
            capture_output=True,
            text=True,
            stdin=subprocess.DEVNULL,
            timeout=timeout,
            check=False,
        )
        if check and proc.returncode != 0:
            raise RuntimeError(
                f"colab command failed (rc={proc.returncode}): {shlex.join(cmd)}\n"
                f"STDOUT:\n{(proc.stdout or '').strip()}\n"
                f"STDERR:\n{(proc.stderr or '').strip()}"
            )
        return proc

    def usage(self, *, timeout: float = 30.0) -> dict[str, Any]:
        proc = self._run(["usage"], timeout=timeout, check=True)
        return parse_colab_usage((proc.stdout or "") + "\n" + (proc.stderr or ""))

    def sessions(self, *, timeout: float = 30.0) -> dict[str, Any]:
        proc = self._run(["sessions"], timeout=timeout, check=True)
        return parse_colab_sessions((proc.stdout or "") + "\n" + (proc.stderr or ""))

    def new_session(
        self,
        session_name: str,
        *,
        gpu: str = DEFAULT_GPU_TRAIN,
        timeout: float = 240.0,
    ) -> str:
        cmd_args = ["new", "-s", session_name]
        if gpu.strip().lower() != "none":
            cmd_args.extend(["--gpu", gpu])
        proc = self._run(cmd_args, timeout=timeout, check=True)
        return strip_colab_banners(proc.stdout or "")

    def upload(
        self,
        session_name: str,
        local_path: Path,
        remote_path: str,
        *,
        timeout: float = 180.0,
    ) -> None:
        self._run(
            ["upload", "-s", session_name, str(local_path), remote_path],
            timeout=timeout,
            check=True,
        )

    def download(
        self,
        session_name: str,
        remote_path: str,
        local_path: Path,
        *,
        timeout: float = 180.0,
    ) -> None:
        local_path.parent.mkdir(parents=True, exist_ok=True)
        self._run(
            ["download", "-s", session_name, remote_path, str(local_path)],
            timeout=timeout,
            check=True,
        )

    def rm(self, session_name: str, remote_path: str, *, timeout: float = 30.0) -> None:
        with contextlib.suppress(subprocess.TimeoutExpired, OSError):
            self._run(["rm", "-s", session_name, remote_path], timeout=timeout, check=False)

    def stop(self, session_name: str, *, retries: int = 3, timeout: float = 60.0) -> bool:
        last_err = ""
        for attempt in range(1, max(1, retries) + 1):
            try:
                proc = self._run(["stop", "-s", session_name], timeout=timeout, check=False)
                if proc.returncode == 0:
                    return True
                combined = ((proc.stdout or "") + "\n" + (proc.stderr or "")).strip()
                if "not found" in combined.lower() or "no active" in combined.lower():
                    return True
                last_err = combined
            except (subprocess.TimeoutExpired, OSError) as exc:
                last_err = str(exc)
            if attempt < retries:
                self._sleep(2.0 * attempt)
        print(
            f"[teardown] WARNING: `colab stop -s {session_name}` did not cleanly succeed "
            f"after {retries} attempts: {last_err}",
            file=sys.stderr,
            flush=True,
        )
        return False

    def exec_python(
        self,
        session_name: str,
        code: str,
        *,
        config: dict[str, Any] | None = None,
        timeout: float = DEFAULT_EXEC_TIMEOUT,
        max_retries: int = 3,
    ) -> str:
        """Run Python on the Colab VM with sentinel retry on silent stdout drops."""
        rendered = render_remote_python_script(code, config=config)
        fd, tmp_name = tempfile.mkstemp(prefix="mk_colab_exec_", suffix=".py")
        script_path = Path(tmp_name)
        try:
            with os.fdopen(fd, "w", encoding="utf-8") as fh:
                fh.write(rendered)

            last_stdout = ""
            last_stderr = ""
            for attempt in range(1, max(1, max_retries) + 1):
                proc = self._run(
                    [
                        "exec",
                        "-s",
                        session_name,
                        "--timeout",
                        str(timeout),
                        "-f",
                        str(script_path),
                    ],
                    timeout=timeout + 30.0 if timeout > 0 else None,
                    check=False,
                )
                stdout = proc.stdout or ""
                stderr = proc.stderr or ""
                last_stdout = stdout
                last_stderr = stderr
                combined = stdout + "\n" + stderr

                lines = stdout.splitlines()
                saw_sentinel = any(ln.strip() == EXEC_OK_SENTINEL for ln in lines)
                if proc.returncode == 0 and saw_sentinel:
                    cleaned = [ln for ln in lines if ln.strip() != EXEC_OK_SENTINEL]
                    return "\n".join(cleaned)

                # Fail fast on Python tracebacks or explicit non-zero return codes.
                if "Traceback (most recent call last):" in combined or proc.returncode != 0:
                    if proc.returncode != 0 and _is_colab_cli_timeout_output(combined):
                        raise ColabExecTimeoutError(
                            f"Remote `colab exec` timed out in CLI (rc={proc.returncode}):\n"
                            f"STDOUT:\n{stdout.strip()[-2000:]}\nSTDERR:\n{stderr.strip()[-1000:]}"
                        )
                    raise RuntimeError(
                        f"Remote `colab exec` failed (rc={proc.returncode}, sentinel={saw_sentinel}):\n"
                        f"STDOUT:\n{stdout.strip()[-2000:]}\nSTDERR:\n{stderr.strip()[-1000:]}"
                    )

                if attempt < max_retries:
                    print(
                        f"[colab] Silent stdout drop detected on `colab exec` "
                        f"(attempt {attempt}/{max_retries}); retrying...",
                        file=sys.stderr,
                        flush=True,
                    )
                    self._sleep(2.0 * attempt)

            raise RuntimeError(
                f"Remote `colab exec` missing sentinel {EXEC_OK_SENTINEL!r} after "
                f"{max_retries} attempts.\nSTDOUT:\n{last_stdout.strip()[-1000:]}\n"
                f"STDERR:\n{last_stderr.strip()[-500:]}"
            )
        finally:
            script_path.unlink(missing_ok=True)


# ---------------------------------------------------------------------------
# Remote VM Python snippets (all receive double-JSON-encoded `CONFIG`)
# ---------------------------------------------------------------------------

_REMOTE_SCRUB_FILES_CODE = """
import os
for p in CONFIG["paths"]:
    if os.path.exists(p) or os.path.islink(p):
        try:
            size = os.path.getsize(p)
            with open(p, "r+b") as fh:
                fh.seek(0)
                fh.write(b"\\x00" * max(size, 64))
                fh.flush()
                try:
                    os.fsync(fh.fileno())
                except OSError:
                    pass
        except OSError:
            pass
        try:
            os.unlink(p)
        except OSError:
            pass
"""

_REMOTE_AUDIT_RESIDUE_CODE = """
import json, os
from pathlib import Path

paths = [Path(p) for p in CONFIG["paths"]]
paths.append(Path.home() / ".config" / "rclone" / "rclone.conf")
found_files = [str(p) for p in paths if p.exists() or p.is_symlink()]
found_env = sorted(
    k for k in os.environ
    if k.startswith("RCLONE") or k.startswith("GDRIVE") or k.startswith("MK_GDRIVE")
)
print(CONFIG["prefix"] + json.dumps({"files": found_files, "env": found_env}), flush=True)
"""

_REMOTE_GIT_CHECKOUT_CODE = """
import os, subprocess
from pathlib import Path

repo_dir = Path(CONFIG["repo_dir"])
repo_url = CONFIG["repo_url"]
git_ref = CONFIG["git_ref"]
repo_dir.mkdir(parents=True, exist_ok=True)

def run(cmd):
    subprocess.run(cmd, cwd=str(repo_dir), check=True)

if not (repo_dir / ".git").exists():
    run(["git", "init"])
    run(["git", "remote", "add", "origin", repo_url])
else:
    run(["git", "remote", "set-url", "origin", repo_url])

run(["git", "fetch", "--depth", "1", "origin", git_ref])
run(["git", "checkout", "--force", "FETCH_HEAD"])
rev = subprocess.check_output(["git", "rev-parse", "--short", "HEAD"], cwd=str(repo_dir), text=True).strip()
print(f"Checked out {git_ref} -> {rev} in {repo_dir}", flush=True)
"""

_REMOTE_DRIVE_SYNC_WRAPPER_CODE = """
import os, subprocess, sys

cmd = CONFIG["cmd"]
token_path = CONFIG["token_path"]
rc_prefix = CONFIG["rc_prefix"]
rc = 1
try:
    proc = subprocess.Popen(
        cmd,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        bufsize=1,
    )
    assert proc.stdout is not None
    for line in proc.stdout:
        print(line, end="", flush=True)
    rc = int(proc.wait())
finally:
    if os.path.exists(token_path) or os.path.islink(token_path):
        try:
            size = os.path.getsize(token_path)
            with open(token_path, "r+b") as fh:
                fh.seek(0)
                fh.write(b"\\x00" * max(size, 64))
                fh.flush()
                try:
                    os.fsync(fh.fileno())
                except OSError:
                    pass
        except OSError:
            pass
        try:
            os.unlink(token_path)
        except OSError:
            pass
print(f"{rc_prefix}{rc}", flush=True)
"""

_REMOTE_CHECK_RESUME_CODE = """
import importlib.util, json
from pathlib import Path

script = Path(CONFIG["repo_dir"]) / "packages" / "python-sdk" / "scripts" / "colab_train.py"
spec = importlib.util.spec_from_file_location("colab_train", script)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)
run_dir = Path(CONFIG["run_dir"])
latest = mod.find_latest_checkpoint(run_dir)
ckpts = []
for d in (run_dir / "checkpoints", run_dir):
    if d.is_dir():
        for entry in sorted(d.iterdir()):
            if entry.is_file() and entry.name.endswith(".pt") and not entry.name.startswith("."):
                ckpts.append(entry.name)
print(
    CONFIG["prefix"] + json.dumps({
        "latest_checkpoint": str(latest) if latest is not None else None,
        "checkpoints": sorted(set(ckpts)),
    }),
    flush=True,
)
"""

_REMOTE_VERIFY_SHA_CODE = """
import hashlib
from pathlib import Path

p = Path(CONFIG["path"])
h = hashlib.sha256()
with open(p, "rb") as fh:
    while True:
        chunk = fh.read(4 * 1024 * 1024)
        if not chunk:
            break
        h.update(chunk)
actual = h.hexdigest()
if actual != CONFIG["expected_sha256"]:
    raise RuntimeError(f"Remote SHA-256 mismatch for {p}: expected={CONFIG['expected_sha256']} actual={actual}")
print(f"Verified remote SHA-256 for {p}: {actual[:12]}...", flush=True)
"""

_REMOTE_DETACHED_LAUNCH_CODE = """
import fcntl, json, os, signal, subprocess, sys, time
from pathlib import Path

lock_path = Path(CONFIG["launch_lock"])
pid_path = Path(CONFIG["pid_path"])
done_path = Path(CONFIG["done_path"])
log_path = Path(CONFIG["log_path"])
cmd = CONFIG["cmd"]
cwd = CONFIG["cwd"]
max_wall_secs = float(CONFIG["max_wall_secs"])
stop_grace_secs = float(CONFIG["stop_grace_secs"])
prefix = CONFIG["prefix"]

def is_pid_alive(pid):
    proc_stat = Path(f"/proc/{pid}/stat")
    if Path("/proc").is_dir():
        try:
            stat_text = proc_stat.read_text(encoding="utf-8")
        except OSError:
            return False
        rparen = stat_text.rfind(")")
        if rparen == -1:
            return False
        fields = stat_text[rparen + 2:].split()
        return bool(fields) and fields[0] != "Z"
    try:
        os.kill(pid, 0)
        return True
    except ProcessLookupError:
        return False
    except PermissionError:
        return True

def write_atomic(path, payload):
    tmp = path.with_name(f".{path.name}.{os.getpid()}.tmp")
    tmp.write_text(json.dumps(payload), encoding="utf-8")
    os.replace(tmp, path)

lock_path.parent.mkdir(parents=True, exist_ok=True)
with open(lock_path, "a+", encoding="utf-8") as lock_fh:
    fcntl.flock(lock_fh.fileno(), fcntl.LOCK_EX)
    try:
        already_running_info = None
        if pid_path.is_file():
            try:
                existing = json.loads(pid_path.read_text(encoding="utf-8"))
                ex_pid = int(existing["pid"])
                if is_pid_alive(ex_pid):
                    already_running_info = {
                        "already_running": True,
                        "pid": ex_pid,
                        "pgid": int(existing.get("pgid", ex_pid)),
                    }
            except (ValueError, KeyError, OSError):
                pass

        if already_running_info is not None:
            print(prefix + json.dumps(already_running_info), flush=True)
        else:
            done_path.unlink(missing_ok=True)
            pid_path.unlink(missing_ok=True)
            log_path.parent.mkdir(parents=True, exist_ok=True)
            log_path.write_text("", encoding="utf-8")

            r_fd, w_fd = os.pipe()
            first_pid = os.fork()
            if first_pid > 0:
                os.close(w_fd)
                os.waitpid(first_pid, 0)
                chunks = []
                with os.fdopen(r_fd, "r", encoding="utf-8") as r_fh:
                    chunks.append(r_fh.read())
                info = json.loads("".join(chunks))
                print(prefix + json.dumps(info), flush=True)
            else:
                os.close(r_fd)
                lock_fh.close()
                os.setsid()
                second_pid = os.fork()
                if second_pid > 0:
                    os.close(w_fd)
                    os._exit(0)
                # Grandchild supervisor reparented to PID 1.
                devnull_fd = os.open(os.devnull, os.O_RDWR)
                try:
                    os.dup2(devnull_fd, 0)
                    os.dup2(devnull_fd, 1)
                    os.dup2(devnull_fd, 2)
                finally:
                    if devnull_fd > 2:
                        os.close(devnull_fd)
                try:
                    env = dict(os.environ)
                    env["PYTHONUNBUFFERED"] = "1"
                    with open(log_path, "ab", buffering=0) as log_fh:
                        proc = subprocess.Popen(
                            cmd,
                            cwd=cwd,
                            stdin=subprocess.DEVNULL,
                            stdout=log_fh,
                            stderr=subprocess.STDOUT,
                            start_new_session=True,
                            env=env,
                        )
                        pgid = os.getpgid(proc.pid)
                        write_atomic(pid_path, {"pid": proc.pid, "pgid": pgid, "started_at": time.time()})
                        with os.fdopen(w_fd, "w", encoding="utf-8") as w_fh:
                            w_fh.write(json.dumps({"already_running": False, "pid": proc.pid, "pgid": pgid}))
                            w_fh.flush()

                        def pgid_alive(pg):
                            try:
                                os.killpg(pg, 0)
                                return True
                            except ProcessLookupError:
                                return False
                            except PermissionError:
                                return True

                        t0 = time.monotonic()
                        reason = "completed"
                        while proc.poll() is None:
                            if max_wall_secs > 0 and (time.monotonic() - t0) >= max_wall_secs:
                                reason = "vm_watchdog_wall_cap"
                                log_fh.write(
                                    f"\\n[vm-watchdog] Wall-clock cap ({max_wall_secs:.0f}s) reached; "
                                    f"sending SIGTERM to colab_train.py PID {proc.pid}\\n".encode("utf-8")
                                )
                                try:
                                    os.kill(proc.pid, signal.SIGTERM)
                                except ProcessLookupError:
                                    break
                                deadline = time.monotonic() + stop_grace_secs
                                while proc.poll() is None and time.monotonic() < deadline:
                                    time.sleep(0.5)
                                if proc.poll() is None or pgid_alive(pgid):
                                    try:
                                        os.killpg(pgid, signal.SIGTERM)
                                    except ProcessLookupError:
                                        pass
                                    esc_deadline = time.monotonic() + 10.0
                                    while (proc.poll() is None or pgid_alive(pgid)) and time.monotonic() < esc_deadline:
                                        time.sleep(0.5)
                                if proc.poll() is None or pgid_alive(pgid):
                                    try:
                                        os.killpg(pgid, signal.SIGKILL)
                                    except ProcessLookupError:
                                        pass
                                break
                            time.sleep(0.5)

                        rc = int(proc.wait())
                        if pgid_alive(pgid):
                            try:
                                os.killpg(pgid, signal.SIGTERM)
                            except ProcessLookupError:
                                pass
                            drain_deadline = time.monotonic() + 5.0
                            while pgid_alive(pgid) and time.monotonic() < drain_deadline:
                                time.sleep(0.25)
                            if pgid_alive(pgid):
                                try:
                                    os.killpg(pgid, signal.SIGKILL)
                                except ProcessLookupError:
                                    pass
                        write_atomic(done_path, {"returncode": rc, "finished_at": time.time(), "reason": reason})
                except BaseException as exc:
                    try:
                        write_atomic(done_path, {"returncode": 1, "finished_at": time.time(), "reason": f"supervisor_error: {exc}"})
                    except OSError:
                        pass
                finally:
                    os._exit(0)
    finally:
        fcntl.flock(lock_fh.fileno(), fcntl.LOCK_UN)
"""

_REMOTE_POLL_PROBE_CODE = """
import json
from pathlib import Path

log_path = Path(CONFIG["log_path"])
pid_path = Path(CONFIG["pid_path"])
done_path = Path(CONFIG["done_path"])
run_dir = Path(CONFIG["run_dir"])
offset = int(CONFIG["log_offset"])
max_bytes = int(CONFIG["max_bytes"])

log_chunk = ""
new_offset = offset
if log_path.is_file():
    size = log_path.stat().st_size
    if offset > size:
        offset = 0
    with open(log_path, "rb") as fh:
        fh.seek(offset)
        raw = fh.read(max_bytes)
    new_offset = offset + len(raw)
    log_chunk = raw.decode("utf-8", errors="replace")

pid = None
pgid = None
alive = False
if pid_path.is_file():
    try:
        pinfo = json.loads(pid_path.read_text(encoding="utf-8"))
        pid = int(pinfo["pid"])
        pgid = int(pinfo.get("pgid", pid))
        stat_text = Path(f"/proc/{pid}/stat").read_text(encoding="utf-8")
        rparen = stat_text.rfind(")")
        if rparen != -1:
            fields = stat_text[rparen + 2:].split()
            alive = bool(fields) and fields[0] != "Z"
    except (ValueError, KeyError, OSError):
        alive = False

done = None
if done_path.is_file():
    try:
        done = json.loads(done_path.read_text(encoding="utf-8"))
    except (ValueError, OSError):
        done = None

ckpts = set()
for d in (run_dir / "checkpoints", run_dir):
    if d.is_dir():
        for entry in d.iterdir():
            if (
                entry.is_file()
                and entry.name.endswith(".pt")
                and not entry.name.startswith(".")
                and not entry.name.endswith(".tmp")
            ):
                ckpts.add(entry.name)

print(
    CONFIG["prefix"] + json.dumps({
        "log_offset": new_offset,
        "log_chunk": log_chunk,
        "pid": pid,
        "pgid": pgid,
        "alive": alive,
        "done": done,
        "checkpoints": sorted(ckpts),
    }),
    flush=True,
)
"""

_REMOTE_GRACEFUL_STOP_CODE = """
import json, os, signal, time
from pathlib import Path

pid = int(CONFIG["pid"])
pgid = int(CONFIG["pgid"])
done_path = Path(CONFIG["done_path"])
grace_secs = float(CONFIG["grace_secs"])

def is_alive(p):
    if done_path.is_file():
        return False
    if Path("/proc").is_dir():
        try:
            txt = Path(f"/proc/{p}/stat").read_text(encoding="utf-8")
        except OSError:
            return False
        rp = txt.rfind(")")
        if rp == -1:
            return False
        fields = txt[rp + 2:].split()
        return bool(fields) and fields[0] != "Z"
    try:
        os.kill(p, 0)
        return True
    except ProcessLookupError:
        return False
    except PermissionError:
        return True

def pgid_alive(pg):
    try:
        os.killpg(pg, 0)
        return True
    except ProcessLookupError:
        return False
    except PermissionError:
        return True

if is_alive(pid):
    print(f"[stop] Sending SIGTERM to colab_train.py PID {pid} (grace={grace_secs:.0f}s)...", flush=True)
    try:
        os.kill(pid, signal.SIGTERM)
    except ProcessLookupError:
        pass
    deadline = time.monotonic() + grace_secs
    while is_alive(pid) and time.monotonic() < deadline:
        time.sleep(0.5)

if is_alive(pid) or pgid_alive(pgid):
    print(f"[stop] Escalating SIGTERM to -pgid {pgid}...", flush=True)
    try:
        os.killpg(pgid, signal.SIGTERM)
    except ProcessLookupError:
        pass
    esc_deadline = time.monotonic() + 10.0
    while (is_alive(pid) or pgid_alive(pgid)) and time.monotonic() < esc_deadline:
        time.sleep(0.5)

if is_alive(pid) or pgid_alive(pgid):
    print(f"[stop] Escalating SIGKILL to -pgid {pgid}...", flush=True)
    try:
        os.killpg(pgid, signal.SIGKILL)
    except ProcessLookupError:
        pass
    time.sleep(0.5)

print(
    f"[stop] Remote stop complete (alive={is_alive(pid)}, pgid_alive={pgid_alive(pgid)}, done={done_path.is_file()})",
    flush=True,
)
"""

_REMOTE_EVAL_BOOTSTRAP_CODE = """
import importlib.util
from pathlib import Path

repo_dir = Path(CONFIG["repo_dir"])
sdk_dir = repo_dir / "packages" / "python-sdk"
script = sdk_dir / "scripts" / "colab_train.py"
spec = importlib.util.spec_from_file_location("colab_train", script)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)
wheel_url = CONFIG["wheel_url"] or mod.build_wheel_url()
mod.install_dependencies(wheel_url, sdk_dir)
mod.run_preflight_version_check()
print("Eval VM bootstrap & version preflight OK", flush=True)
"""

_REMOTE_RUN_EVAL_CODE = """
import importlib.util, json, re, shutil, subprocess, sys
from pathlib import Path

repo_dir = Path(CONFIG["repo_dir"])
sdk_dir = repo_dir / "packages" / "python-sdk"
suite = CONFIG["suite"]
output_root = Path(CONFIG["output_root"])
checkpoint = CONFIG.get("checkpoint")
run_dir = CONFIG.get("run_dir")
eval_name = CONFIG.get("eval_name")
buckets = CONFIG.get("buckets") or []
device_req = CONFIG.get("device", "auto")

if not checkpoint:
    script = sdk_dir / "scripts" / "colab_train.py"
    spec = importlib.util.spec_from_file_location("colab_train", script)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    found = mod.find_latest_eval_checkpoint(Path(run_dir))
    if found is None:
        raise RuntimeError(f"No evaluation checkpoint found in {run_dir}")
    checkpoint = str(found)

device = device_req
if device == "auto":
    try:
        import torch
        device = "cuda" if torch.cuda.is_available() else "cpu"
    except Exception:
        device = "cpu"

before_dirs = (
    {p.relative_to(output_root) for p in output_root.glob("*/*") if p.is_dir()}
    if output_root.is_dir()
    else set()
)

eval_bin = shutil.which("mage-knight-evaluate")
cmd = [eval_bin] if eval_bin else [sys.executable, "-m", "mage_knight_sdk.cli.evaluate"]
cmd.extend([
    "run",
    "--suite", suite,
    "--checkpoint", checkpoint,
    "--device", device,
    "--output-root", str(output_root),
])
if eval_name:
    cmd.extend(["--name", eval_name])
for b in buckets:
    cmd.extend(["--bucket", b])

print("Running eval command:", " ".join(cmd), flush=True)
proc = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, bufsize=1)
assert proc.stdout is not None
out_lines = []
for line in proc.stdout:
    print(line, end="", flush=True)
    out_lines.append(line)
rc = int(proc.wait())
if rc != 0:
    raise RuntimeError(f"mage-knight-evaluate exited with status {rc}")

full_out = "".join(out_lines)
m = re.search(r"^Result directory:\\s*(.+)$", full_out, re.MULTILINE)
result_dir = None
if m:
    result_dir = Path(m.group(1).strip())
else:
    after_dirs = (
        {p.relative_to(output_root) for p in output_root.glob("*/*") if p.is_dir()}
        if output_root.is_dir()
        else set()
    )
    created = sorted(after_dirs - before_dirs)
    if len(created) == 1:
        result_dir = output_root / created[0]
    elif created:
        result_dir = max((output_root / d for d in created), key=lambda p: p.stat().st_mtime_ns)

if result_dir is None or not result_dir.is_dir():
    raise RuntimeError(f"Could not determine evaluation result directory under {output_root}")

for req_name in ("manifest.json", "summary.json", "cases.ndjson"):
    fp = result_dir / req_name
    if not fp.is_file() or fp.stat().st_size == 0:
        raise RuntimeError(f"Evaluation output missing or empty required artifact: {fp}")

suite_id = result_dir.parent.name
eval_dir_name = result_dir.name
print(
    CONFIG["prefix"] + json.dumps({
        "checkpoint": checkpoint,
        "device": device,
        "result_dir": str(result_dir),
        "suite_id": suite_id,
        "eval_dir_name": eval_dir_name,
    }),
    flush=True,
)
"""


# ---------------------------------------------------------------------------
# Shared orchestration helpers
# ---------------------------------------------------------------------------


class _MacStopInterrupt(BaseException):
    """Raised on local SIGTERM so finally: teardown runs deterministically."""


def _mint_vm_drive_token(
    rclone_remote: str,
    token_extractor: Callable[[str], tuple[dict[str, str], str]] = drive_sync.extract_local_ephemeral_token,
    *,
    verify_grant_remote: bool | None = None,
) -> dict[str, str]:
    """Mint an ephemeral Drive token and verify both scope=drive.file and issued token grant/TTL."""
    tok, scope = token_extractor(rclone_remote)
    use_remote_tokeninfo = (
        verify_grant_remote
        if verify_grant_remote is not None
        else (token_extractor is drive_sync.extract_local_ephemeral_token)
    )
    try:
        drive_sync.assert_vm_drive_scope(scope, remote=rclone_remote)
        drive_sync.verify_ephemeral_token_grant(tok, verify_remote=use_remote_tokeninfo)
    except BaseException:
        tok["access_token"] = ""
        tok.clear()
        raise
    return tok


def _check_remaining_session_budget(
    *,
    wall_start_mono: float,
    max_wall_hours: float,
    cu_cap: float,
    balance_floor: float,
    gpu: str,
    start_balance: float,
    latest_usage: dict[str, Any],
) -> tuple[float | None, str | None, dict[str, float]]:
    """Return `(remaining_timeout_secs, exhaustion_reason, cu_est)` across the full session."""
    wall_elapsed_s = max(0.0, time.monotonic() - wall_start_mono)
    cu_est = compute_cu_spent_est(
        start_balance=start_balance,
        current_balance=float(latest_usage["balance"]),
        wall_elapsed_s=wall_elapsed_s,
        observed_rate_cu_hr=float(latest_usage["rate_cu_hr"]),
        gpu=gpu,
    )
    balance_headroom = float(latest_usage["balance"]) - float(balance_floor)
    if balance_headroom <= 0.0:
        return (
            None,
            f"balance_floor_reached ({latest_usage['balance']:.2f} <= {balance_floor:.2f})",
            cu_est,
        )
    remaining_wall_s = float(max_wall_hours) * 3600.0 - wall_elapsed_s
    if remaining_wall_s <= 0.0:
        return (
            None,
            f"max_wall_hours_reached ({wall_elapsed_s / 3600.0:.2f}h >= {max_wall_hours:.2f}h)",
            cu_est,
        )
    remaining_cap_cu = float(cu_cap) - cu_est["cu_spent_est"]
    if remaining_cap_cu <= 0.0:
        return (
            None,
            f"cu_cap_reached ({cu_est['cu_spent_est']:.2f} >= {cu_cap:.2f})",
            cu_est,
        )
    effective_remaining_cu = min(remaining_cap_cu, balance_headroom)
    remaining_cu_wall_s = (effective_remaining_cu / max(cu_est["effective_rate_cu_hr"], 1e-6)) * 3600.0
    return min(remaining_wall_s, remaining_cu_wall_s), None, cu_est


def sync_vm_drive(
    colab: ColabCLI,
    *,
    session_name: str,
    mode: str,
    artifact: str,
    remote_path: str,
    remote_prefix: str,
    rclone_remote: str,
    subpath: str | None = None,
    expected_sha256: str | None = None,
    skip_mutable: bool = False,
    allow_missing: bool = False,
    exec_timeout: float = DRIVE_SYNC_EXEC_TIMEOUT,
    token_extractor: Callable[[str], tuple[dict[str, str], str]] = drive_sync.extract_local_ephemeral_token,
) -> None:
    """Mint a fresh Mac token, upload to VM, run `drive_sync.py`, scrub in `finally:`, retry 1x on 42."""
    if mode not in ("vm-pull", "vm-push"):
        raise ValueError(f"Unsupported VM Drive sync mode: {mode!r}")

    cmd = [
        "python3",
        drive_sync.REMOTE_SCRIPT_PATH,
        mode,
        "--artifact",
        artifact,
        "--remote-prefix",
        remote_prefix,
        "--token-file",
        drive_sync.REMOTE_TOKEN_TMP,
    ]
    if mode == "vm-push":
        cmd.extend(["--src", remote_path])
        if skip_mutable:
            cmd.append("--skip-mutable")
    else:
        cmd.extend(["--dest", remote_path])
        if subpath:
            cmd.extend(["--subpath", subpath])
        if expected_sha256:
            cmd.extend(["--expected-sha256", expected_sha256])
        if allow_missing:
            cmd.append("--allow-missing")

    for auth_attempt in range(2):
        ephemeral_tok = _mint_vm_drive_token(rclone_remote, token_extractor=token_extractor)
        with tempfile.TemporaryDirectory(prefix="mk_drive_tok_") as tmpdir:
            local_tok_path = Path(tmpdir) / "ephemeral_token.json"
            drive_sync.write_ephemeral_token_file(local_tok_path, ephemeral_tok)
            ephemeral_tok["access_token"] = ""
            ephemeral_tok.clear()

            remote_finally_ran = False
            try:
                colab.upload(session_name, local_tok_path, drive_sync.REMOTE_TOKEN_TMP)
                drive_sync.scrub_and_unlink(local_tok_path)
                output = colab.exec_python(
                    session_name,
                    _REMOTE_DRIVE_SYNC_WRAPPER_CODE,
                    config={
                        "cmd": cmd,
                        "token_path": drive_sync.REMOTE_TOKEN_TMP,
                        "rc_prefix": SYNC_RC_PREFIX,
                    },
                    timeout=exec_timeout,
                    max_retries=1,
                )
                remote_finally_ran = True
            finally:
                drive_sync.scrub_and_unlink(local_tok_path)
                if not remote_finally_ran:
                    # Ensure no remote token file lingers if upload or exec failed/interrupted.
                    with contextlib.suppress(BaseException):
                        colab.exec_python(
                            session_name,
                            _REMOTE_SCRUB_FILES_CODE,
                            config={"paths": [drive_sync.REMOTE_TOKEN_TMP]},
                            timeout=30.0,
                            max_retries=1,
                        )
                    with contextlib.suppress(BaseException):
                        colab.rm(session_name, drive_sync.REMOTE_TOKEN_TMP)

        sync_rc: int | None = None
        for line in reversed(output.splitlines()):
            stripped = line.strip()
            if stripped.startswith(SYNC_RC_PREFIX):
                sync_rc = int(stripped[len(SYNC_RC_PREFIX) :])
                break
        if sync_rc is None:
            raise RuntimeError(f"VM Drive {mode} output missing {SYNC_RC_PREFIX} status line")
        if sync_rc == 0:
            return
        if sync_rc == drive_sync.EXIT_AUTH_EXPIRED and auth_attempt == 0:
            print(
                f"[drive] VM Drive {mode} returned HTTP 401 (exit {drive_sync.EXIT_AUTH_EXPIRED}); "
                "re-minting fresh token and retrying once...",
                flush=True,
            )
            continue
        raise RuntimeError(f"VM Drive {mode} failed for {artifact} (exit {sync_rc})")


def _scrub_and_audit_remote_vm(colab: ColabCLI, session_name: str) -> None:
    """Best-effort scrub of VM temp files + zero-credential-residue audit before teardown."""
    with contextlib.suppress(Exception):
        colab.exec_python(
            session_name,
            _REMOTE_SCRUB_FILES_CODE,
            config={"paths": [drive_sync.REMOTE_TOKEN_TMP, drive_sync.REMOTE_SCRIPT_PATH]},
            timeout=30.0,
            max_retries=1,
        )
    colab.rm(session_name, drive_sync.REMOTE_TOKEN_TMP)
    colab.rm(session_name, drive_sync.REMOTE_SCRIPT_PATH)
    with contextlib.suppress(Exception):
        out = colab.exec_python(
            session_name,
            _REMOTE_AUDIT_RESIDUE_CODE,
            config={"paths": [drive_sync.REMOTE_TOKEN_TMP], "prefix": AUDIT_JSON_PREFIX},
            timeout=30.0,
            max_retries=1,
        )
        audit = extract_prefixed_json(out, AUDIT_JSON_PREFIX)
        if audit.get("files") or audit.get("env"):
            print(
                f"[teardown] WARNING: residual VM credential check flagged: {audit}",
                file=sys.stderr,
                flush=True,
            )


def _start_caffeinate(enabled: bool) -> subprocess.Popen[bytes] | None:
    if not enabled:
        return None
    caf_bin = shutil.which("caffeinate")
    if not caf_bin:
        print("[caffeinate] Warning: `caffeinate` binary not found; continuing without it.", flush=True)
        return None
    print(f"[caffeinate] Keeping Mac awake while PID {os.getpid()} runs (`caffeinate -i -w`).", flush=True)
    return subprocess.Popen(
        [caf_bin, "-i", "-w", str(os.getpid())],
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )


def _stop_caffeinate(proc: subprocess.Popen[bytes] | None) -> None:
    if proc is None:
        return
    if proc.poll() is None:
        proc.terminate()
        try:
            proc.wait(timeout=5.0)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()


def _bootstrap_vm_repo_and_sync(
    colab: ColabCLI,
    *,
    session_name: str,
    git_ref: str,
    git_repo_url: str,
    sdk_dir: Path,
    timeout: float = BOOTSTRAP_EXEC_TIMEOUT,
) -> None:
    print(f"[bootstrap] Checking out {git_ref} in {REMOTE_REPO_DIR}...", flush=True)
    colab.exec_python(
        session_name,
        _REMOTE_GIT_CHECKOUT_CODE,
        config={
            "repo_dir": REMOTE_REPO_DIR,
            "repo_url": git_repo_url,
            "git_ref": git_ref,
        },
        timeout=timeout,
    )
    drive_sync_local = sdk_dir / "scripts" / "drive_sync.py"
    colab.upload(session_name, drive_sync_local, drive_sync.REMOTE_SCRIPT_PATH)


def _build_remote_colab_train_cmd(
    args: argparse.Namespace,
    *,
    remote_run_dir: str,
    forwarded_extra: Sequence[str],
    init_weights_remote: str | None = None,
) -> list[str]:
    cmd = [
        "python3",
        f"{REMOTE_REPO_DIR}/packages/python-sdk/scripts/colab_train.py",
        "--run-name",
        args.run_name,
        "--checkpoint-dir",
        remote_run_dir,
    ]
    if args.wheel_url:
        cmd.extend(["--wheel-url", args.wheel_url])
    if args.curriculum_plan:
        cmd.extend(["--curriculum-plan", args.curriculum_plan])
    elif args.curriculum:
        cmd.extend(["--curriculum", args.curriculum])
    if args.scenario_id:
        cmd.extend(["--scenario-id", args.scenario_id])
    if args.hero:
        cmd.extend(["--hero", args.hero])
    if args.num_envs is not None:
        cmd.extend(["--num-envs", str(args.num_envs)])
    if args.rollout_steps is not None:
        cmd.extend(["--rollout-steps", str(args.rollout_steps)])
    if args.checkpoint_every is not None:
        cmd.extend(["--checkpoint-every", str(args.checkpoint_every)])
    if args.no_auto_resume:
        cmd.append("--no-auto-resume")

    extra: list[str] = list(forwarded_extra)
    if args.episodes is not None:
        extra.extend(["--episodes", str(args.episodes)])
    if init_weights_remote is not None:
        extra.extend(["--init-weights", init_weights_remote])
    if extra:
        cmd.append("--")
        cmd.extend(extra)
    return cmd


def _pull_drive_to_mac(
    *,
    artifact: str,
    dest: Path,
    remote_prefix: str,
    rclone_remote: str,
    token_extractor: Callable[[str], tuple[dict[str, str], str]] = drive_sync.extract_local_ephemeral_token,
) -> None:
    ephemeral_tok, _scope = token_extractor(rclone_remote)
    client = drive_sync.DriveV3Client(ephemeral_tok["access_token"])
    try:
        drive_sync.sync_pull(
            client,
            remote_prefix=remote_prefix,
            artifact=artifact,
            dest=dest,
        )
    finally:
        client.close()
        ephemeral_tok["access_token"] = ""
        ephemeral_tok.clear()


def _interruptible_sleep(
    seconds: float,
    should_stop: Callable[[], bool],
    sleep_fn: Callable[[float], None] = time.sleep,
) -> None:
    """Sleep in <=1s increments when using real `time.sleep` so Ctrl-C wakes immediately."""
    if sleep_fn is not time.sleep:
        if not should_stop():
            sleep_fn(seconds)
        return
    deadline = time.monotonic() + max(0.0, float(seconds))
    while not should_stop():
        remaining = deadline - time.monotonic()
        if remaining <= 0.0:
            break
        sleep_fn(min(1.0, remaining))


def _teardown_session(
    colab: ColabCLI,
    *,
    session_name: str,
    active_session_file: Path,
    keep_session: bool,
    session_may_exist: bool,
) -> dict[str, Any]:
    """Guaranteed teardown helper: scrub VM, stop session (3x), verify gone, clear marker."""
    teardown_info: dict[str, Any] = {
        "kept": keep_session,
        "stopped": False,
        "verified_gone": False,
        "still_active": None,
        "failed": False,
    }
    if not session_may_exist:
        _unlink_owned_session_marker(active_session_file, session_name)
        return teardown_info
    if keep_session:
        print(
            f"[teardown] --keep-session set; leaving Colab session {session_name!r} running "
            f"(tracked in {active_session_file}).",
            flush=True,
        )
        return teardown_info

    # Scrub must never prevent `colab.stop()` from running even on signals/errors.
    with contextlib.suppress(BaseException):
        _scrub_and_audit_remote_vm(colab, session_name)

    stopped = colab.stop(session_name, retries=3)
    teardown_info["stopped"] = stopped

    still_active: bool | None = None
    try:
        sess_info = colab.sessions()
        still_active = session_is_active(sess_info, session_name)
        teardown_info["still_active"] = still_active
        teardown_info["verified_gone"] = not still_active
        teardown_info["remaining_sessions"] = sess_info.get("sessions", [])
        if still_active:
            print(
                f"[teardown] WARNING: session {session_name!r} STILL appears in `colab sessions`! "
                f"Run `colab stop -s {session_name}` manually.",
                file=sys.stderr,
                flush=True,
            )
        else:
            _unlink_owned_session_marker(active_session_file, session_name)
        if sess_info.get("unmanaged_sessions"):
            print(
                f"[teardown] WARNING: unmanaged server-side assignment(s) detected: "
                f"{sess_info['unmanaged_sessions']}",
                file=sys.stderr,
                flush=True,
            )
    except Exception as exc:
        print(f"[teardown] WARNING: unable to verify `colab sessions`: {exc}", file=sys.stderr, flush=True)
        if stopped:
            _unlink_owned_session_marker(active_session_file, session_name)

    teardown_info["failed"] = (still_active is True) or (
        not stopped and not teardown_info["verified_gone"]
    )
    if teardown_info["failed"]:
        print(
            f"[teardown] ERROR: teardown failed for {session_name!r} "
            f"(stopped={stopped}, still_active={still_active}); preserving {active_session_file}.",
            file=sys.stderr,
            flush=True,
        )

    with contextlib.suppress(Exception):
        final_usage = colab.usage()
        teardown_info["final_usage"] = final_usage
        print(
            f"[teardown] Final Colab usage: balance={final_usage['balance']:.2f} CU, "
            f"rate={final_usage['rate_cu_hr']:.2f}/hr, active={final_usage['active_assignments']}",
            flush=True,
        )
    return teardown_info


# ---------------------------------------------------------------------------
# Subcommand: train
# ---------------------------------------------------------------------------


def cmd_train(
    args: argparse.Namespace,
    extra_args: Sequence[str],
    *,
    sdk_dir: Path | None = None,
    colab_factory: Callable[[], ColabCLI] = ColabCLI,
    token_extractor: Callable[[str], tuple[dict[str, str], str]] = drive_sync.extract_local_ephemeral_token,
    pull_to_mac_fn: Callable[..., None] = _pull_drive_to_mac,
    sleep_fn: Callable[[float], None] = time.sleep,
) -> int:
    base_sdk = sdk_dir if sdk_dir is not None else default_sdk_dir()
    run_name = validate_run_name(args.run_name)
    args.run_name = run_name
    session_name = args.session_name or default_session_name(run_name)
    drive_sync.validate_remote_prefix(args.remote_prefix)
    run_artifact = drive_sync.validate_artifact_path(f"runs/{run_name}")
    remote_run_dir = f"{REMOTE_RUNS_ROOT}/{run_name}"

    if args.cu_cap <= 0:
        raise ValueError("--cu-cap must be > 0")
    if args.max_wall_hours <= 0:
        raise ValueError("--max-wall-hours must be > 0")
    if args.poll_interval_secs <= 0:
        raise ValueError("--poll-interval-secs must be > 0")
    if args.sync_interval_secs <= 0:
        raise ValueError("--sync-interval-secs must be > 0")
    if args.stop_grace_secs < 0:
        raise ValueError("--stop-grace-secs must be >= 0")
    if args.no_drive and args.pull_to_mac:
        raise ValueError(
            "--pull-to-mac for `train` requires Google Drive (omit --no-drive)."
        )

    forwarded_extra = validate_forwarded_extra_args_stdlib(extra_args)
    validate_forwarded_extra_args_deep(forwarded_extra, sdk_dir=base_sdk)

    init_drive_spec: tuple[str, str] | None = None
    init_local_path: Path | None = None
    init_local_sha: str | None = None
    expected_init_sha = args.init_weights_sha256.strip().lower() if args.init_weights_sha256 else None
    if expected_init_sha and len(expected_init_sha) != 64:
        raise ValueError("--init-weights-sha256 must be a 64-char hex digest")

    if args.init_weights_drive:
        if args.no_drive:
            raise ValueError("--init-weights-drive cannot be combined with --no-drive")
        init_drive_spec = parse_drive_file_spec(args.init_weights_drive)
    elif args.init_weights_local:
        init_local_path = Path(args.init_weights_local).expanduser().resolve()
        if not init_local_path.is_file():
            raise FileNotFoundError(f"--init-weights-local file not found: {init_local_path}")
        _sz, init_local_sha = drive_sync.sha256_file(init_local_path)
        if expected_init_sha and init_local_sha != expected_init_sha:
            raise ValueError(
                f"--init-weights-local SHA-256 mismatch: expected={expected_init_sha} actual={init_local_sha}"
            )

    colab = colab_factory()
    start_usage = colab.usage()
    sess_before = colab.sessions()

    if start_usage["balance"] < args.balance_floor:
        raise RuntimeError(
            f"Colab CU balance ({start_usage['balance']:.2f}) is below --balance-floor "
            f"({args.balance_floor:.2f}); aborting before provisioning GPU."
        )
    if session_is_active(sess_before, session_name):
        raise RuntimeError(
            f"Colab session {session_name!r} is already active on server. "
            f"Stop it first (`colab_headless.py stop --session-name {session_name}`) or choose another --session-name."
        )
    if not args.no_drive:
        preflight_tok = _mint_vm_drive_token(args.rclone_remote, token_extractor=token_extractor)
        preflight_tok["access_token"] = ""
        preflight_tok.clear()

    preview_cmd = _build_remote_colab_train_cmd(
        args,
        remote_run_dir=remote_run_dir,
        forwarded_extra=forwarded_extra,
        init_weights_remote=(
            REMOTE_INIT_WEIGHTS_PATH if (init_drive_spec or init_local_path) else None
        ),
    )

    run_dir = local_run_dir(run_name, sdk_dir=base_sdk)
    if args.dry_run:
        plan = {
            "mode": "train",
            "dry_run": True,
            "run_name": run_name,
            "session_name": session_name,
            "gpu": args.gpu,
            "git_ref": args.git_ref,
            "remote_run_dir": remote_run_dir,
            "local_run_dir": str(run_dir),
            "drive_enabled": not args.no_drive,
            "drive_artifact": f"{args.remote_prefix}/{run_artifact}",
            "init_weights_drive": init_drive_spec,
            "init_weights_local": str(init_local_path) if init_local_path else None,
            "cu_balance": start_usage["balance"],
            "cu_cap": args.cu_cap,
            "balance_floor": args.balance_floor,
            "max_wall_hours": args.max_wall_hours,
            "sync_interval_secs": args.sync_interval_secs,
            "stop_grace_secs": args.stop_grace_secs,
            "eval_suite": args.eval_suite,
            "remote_command": shlex.join(preview_cmd),
        }
        print(json.dumps(plan, indent=2, sort_keys=True), flush=True)
        return 0

    run_dir.mkdir(parents=True, exist_ok=True)
    active_session_file = active_session_marker_path(run_dir, session_name)
    cu_ledger_path = run_dir / "colab_cu_ledger.jsonl"
    summary_path = run_dir / "headless_run_summary.json"
    remote_log_local = run_dir / "remote_train.log"
    pending_mac_pulls: list[tuple[str, Path]] = []

    caf_proc = _start_caffeinate(bool(args.caffeinate))
    session_may_exist = False
    training_launched = False
    final_push_attempted = False
    remote_pid: int | None = None
    remote_pgid: int | None = None
    wall_start_mono = time.monotonic()
    start_balance = float(start_usage["balance"])
    latest_usage = dict(start_usage)
    exit_code = 0
    stop_reason = "completed"
    final_push_error: str | None = None
    eval_result_summary: dict[str, Any] | None = None
    train_rc: int | None = None

    mac_stop_requested = False
    prev_sigint = signal.getsignal(signal.SIGINT)
    prev_sigterm = signal.getsignal(signal.SIGTERM)

    def _handle_sigterm_interrupt(_signum: int, _frame: Any) -> None:
        nonlocal mac_stop_requested
        mac_stop_requested = True
        raise _MacStopInterrupt("SIGTERM received")

    def _handle_poll_stop(_signum: int, _frame: Any) -> None:
        nonlocal mac_stop_requested
        mac_stop_requested = True

    def _handle_teardown_defer(_signum: int, _frame: Any) -> None:
        print(
            "[teardown] Signal received during VM teardown — finishing `colab stop` before exiting...",
            file=sys.stderr,
            flush=True,
        )

    def _graceful_stop_vm(pid: int, pgid: int) -> None:
        out = colab.exec_python(
            session_name,
            _REMOTE_GRACEFUL_STOP_CODE,
            config={
                "pid": pid,
                "pgid": pgid,
                "done_path": REMOTE_TRAIN_DONE,
                "grace_secs": float(args.stop_grace_secs),
            },
            timeout=float(args.stop_grace_secs) + 45.0,
            max_retries=1,
        )
        if out.strip():
            print(out.strip(), flush=True)

    # Phase A (provisioning/bootstrap/pull/launch): SIGTERM raises immediately so finally: runs.
    signal.signal(signal.SIGTERM, _handle_sigterm_interrupt)

    try:
        # Persist active_session.json BEFORE calling `colab new` so orphans are always tracked.
        write_json_atomic(
            active_session_file,
            {
                "mode": "train",
                "run_name": run_name,
                "session_name": session_name,
                "gpu": args.gpu,
                "started_at": utc_now_iso(),
                "start_balance": start_balance,
                "pid": os.getpid(),
            },
        )
        print(f"[session] Creating Colab session {session_name!r} (gpu={args.gpu})...", flush=True)
        # Conservative: assume session may exist until `colab sessions` confirms it does not.
        session_may_exist = True
        try:
            colab.new_session(session_name, gpu=args.gpu)
        except Exception:
            try:
                if not session_is_active(colab.sessions(), session_name):
                    session_may_exist = False
            except Exception:
                session_may_exist = True
            raise

        wall_start_mono = time.monotonic()
        append_jsonl(
            cu_ledger_path,
            {
                "utc": utc_now_iso(),
                "event": "session_created",
                "session_name": session_name,
                "gpu": args.gpu,
                "balance": start_balance,
                "rate_cu_hr": start_usage["rate_cu_hr"],
                "active_assignments": start_usage["active_assignments"],
            },
        )

        _bootstrap_vm_repo_and_sync(
            colab,
            session_name=session_name,
            git_ref=args.git_ref,
            git_repo_url=args.git_repo_url,
            sdk_dir=base_sdk,
        )

        if not args.no_drive:
            print(f"[drive] Pulling existing run state {args.remote_prefix}/{run_artifact} -> {remote_run_dir}...", flush=True)
            sync_vm_drive(
                colab,
                session_name=session_name,
                mode="vm-pull",
                artifact=run_artifact,
                remote_path=remote_run_dir,
                remote_prefix=args.remote_prefix,
                rclone_remote=args.rclone_remote,
                allow_missing=True,
                token_extractor=token_extractor,
            )

        # Inspect existing checkpoints on VM to decide whether to stage --init-weights-*.
        resume_out = colab.exec_python(
            session_name,
            _REMOTE_CHECK_RESUME_CODE,
            config={
                "repo_dir": REMOTE_REPO_DIR,
                "run_dir": remote_run_dir,
                "prefix": RESUME_JSON_PREFIX,
            },
        )
        resume_info = extract_prefixed_json(resume_out, RESUME_JSON_PREFIX)
        known_checkpoints: set[str] = set(resume_info.get("checkpoints", []))
        will_resume = (not args.no_auto_resume) and (resume_info.get("latest_checkpoint") is not None)

        staged_init_weights: str | None = None
        if init_drive_spec is not None or init_local_path is not None:
            if will_resume:
                print(
                    f"[init-weights] Existing checkpoint found ({resume_info['latest_checkpoint']}); "
                    "skipping --init-weights staging to preserve resume state.",
                    flush=True,
                )
            elif init_drive_spec is not None:
                init_art, init_sub = init_drive_spec
                print(
                    f"[init-weights] Pulling {args.remote_prefix}/{init_art}/{init_sub} "
                    f"-> {REMOTE_INIT_WEIGHTS_PATH}...",
                    flush=True,
                )
                sync_vm_drive(
                    colab,
                    session_name=session_name,
                    mode="vm-pull",
                    artifact=init_art,
                    remote_path=REMOTE_INIT_WEIGHTS_PATH,
                    remote_prefix=args.remote_prefix,
                    rclone_remote=args.rclone_remote,
                    subpath=init_sub,
                    expected_sha256=expected_init_sha,
                    token_extractor=token_extractor,
                )
                staged_init_weights = REMOTE_INIT_WEIGHTS_PATH
            elif init_local_path is not None:
                assert init_local_sha is not None
                print(
                    f"[init-weights] Uploading local {init_local_path} -> {REMOTE_INIT_WEIGHTS_PATH}...",
                    flush=True,
                )
                colab.exec_python(
                    session_name,
                    "from pathlib import Path\nPath(CONFIG['dir']).mkdir(parents=True, exist_ok=True)",
                    config={"dir": REMOTE_INIT_WEIGHTS_DIR},
                )
                colab.upload(session_name, init_local_path, REMOTE_INIT_WEIGHTS_PATH)
                colab.exec_python(
                    session_name,
                    _REMOTE_VERIFY_SHA_CODE,
                    config={"path": REMOTE_INIT_WEIGHTS_PATH, "expected_sha256": init_local_sha},
                )
                staged_init_weights = REMOTE_INIT_WEIGHTS_PATH

        with contextlib.suppress(Exception):
            latest_usage = colab.usage()
        launch_rem_s, launch_exhausted, _launch_cu = _check_remaining_session_budget(
            wall_start_mono=wall_start_mono,
            max_wall_hours=float(args.max_wall_hours),
            cu_cap=float(args.cu_cap),
            balance_floor=float(args.balance_floor),
            gpu=args.gpu,
            start_balance=start_balance,
            latest_usage=latest_usage,
        )
        if launch_exhausted is not None or launch_rem_s is None or launch_rem_s <= 0.0:
            raise RuntimeError(
                f"Training session budget exhausted during setup: {launch_exhausted or 'timeout'}"
            )

        train_cmd = _build_remote_colab_train_cmd(
            args,
            remote_run_dir=remote_run_dir,
            forwarded_extra=forwarded_extra,
            init_weights_remote=staged_init_weights,
        )
        print(f"[train] Launching detached training: {shlex.join(train_cmd)}", flush=True)
        launch_out = colab.exec_python(
            session_name,
            _REMOTE_DETACHED_LAUNCH_CODE,
            config={
                "launch_lock": REMOTE_TRAIN_LAUNCH_LOCK,
                "pid_path": REMOTE_TRAIN_PID,
                "done_path": REMOTE_TRAIN_DONE,
                "log_path": REMOTE_TRAIN_LOG,
                "cmd": train_cmd,
                "cwd": REMOTE_REPO_DIR,
                "max_wall_secs": float(launch_rem_s),
                "stop_grace_secs": float(args.stop_grace_secs),
                "prefix": LAUNCH_JSON_PREFIX,
            },
        )
        launch_info = extract_prefixed_json(launch_out, LAUNCH_JSON_PREFIX)
        remote_pid = int(launch_info["pid"])
        remote_pgid = int(launch_info.get("pgid", remote_pid))
        training_launched = True
        print(
            f"[train] Detached colab_train.py running (pid={remote_pid}, pgid={remote_pgid}, "
            f"already_running={launch_info.get('already_running', False)}).",
            flush=True,
        )

        # Phase B (poll loop): trap SIGINT/SIGTERM into graceful VM flush + final Drive push.
        signal.signal(signal.SIGINT, _handle_poll_stop)
        signal.signal(signal.SIGTERM, _handle_poll_stop)

        # Main poll + Drive sync + budget enforcement loop.
        log_offset = 0
        last_full_sync_mono = time.monotonic()
        consecutive_sync_failures = 0
        consecutive_poll_timeouts = 0

        def _tail_remote_log(cur_offset: int) -> tuple[int, dict[str, Any]]:
            out = colab.exec_python(
                session_name,
                _REMOTE_POLL_PROBE_CODE,
                config={
                    "log_path": REMOTE_TRAIN_LOG,
                    "pid_path": REMOTE_TRAIN_PID,
                    "done_path": REMOTE_TRAIN_DONE,
                    "run_dir": remote_run_dir,
                    "log_offset": cur_offset,
                    "max_bytes": 262_144,
                    "prefix": POLL_JSON_PREFIX,
                },
                timeout=POLL_EXEC_TIMEOUT,
            )
            probe = extract_prefixed_json(out, POLL_JSON_PREFIX)
            chunk = str(probe.get("log_chunk") or "")
            if chunk:
                print(chunk, end="", flush=True)
                with open(remote_log_local, "a", encoding="utf-8") as log_fh:
                    log_fh.write(chunk)
            return int(probe.get("log_offset", cur_offset)), probe

        while True:
            probe: dict[str, Any] | None = None
            poll_timeout_exc: BaseException | None = None
            try:
                log_offset, probe = _tail_remote_log(log_offset)
                consecutive_poll_timeouts = 0
            except _POLL_TIMEOUT_ERRORS as exc:
                consecutive_poll_timeouts += 1
                poll_timeout_exc = exc
                print(
                    f"[poll] WARNING: remote status poll timed out "
                    f"({consecutive_poll_timeouts}/{MAX_CONSECUTIVE_POLL_TIMEOUTS}): {exc}",
                    file=sys.stderr,
                    flush=True,
                )

            if probe is not None and probe.get("pid") is not None:
                remote_pid = int(probe["pid"])
                remote_pgid = int(probe.get("pgid", remote_pid))

            with contextlib.suppress(Exception):
                latest_usage = colab.usage()

            wall_elapsed_s = time.monotonic() - wall_start_mono
            cu_est = compute_cu_spent_est(
                start_balance=start_balance,
                current_balance=float(latest_usage["balance"]),
                wall_elapsed_s=wall_elapsed_s,
                observed_rate_cu_hr=float(latest_usage["rate_cu_hr"]),
                gpu=args.gpu,
            )
            append_jsonl(
                cu_ledger_path,
                {
                    "utc": utc_now_iso(),
                    "event": "poll_timeout" if probe is None else "poll",
                    "session_name": session_name,
                    "gpu": args.gpu,
                    "balance": latest_usage["balance"],
                    "active_assignments": latest_usage["active_assignments"],
                    **cu_est,
                },
            )

            if poll_timeout_exc is not None and consecutive_poll_timeouts >= MAX_CONSECUTIVE_POLL_TIMEOUTS:
                raise poll_timeout_exc

            if probe is not None:
                done_info = probe.get("done")
                is_alive = bool(probe.get("alive"))
                if done_info is None and not is_alive:
                    # Supervisor may take a brief moment after process exit to write `.done`.
                    for _recheck in range(3):
                        _interruptible_sleep(2.0, lambda: mac_stop_requested, sleep_fn=sleep_fn)
                        try:
                            log_offset, recheck_probe = _tail_remote_log(log_offset)
                        except _POLL_TIMEOUT_ERRORS:
                            continue
                        done_info = recheck_probe.get("done")
                        is_alive = bool(recheck_probe.get("alive"))
                        if done_info is not None or is_alive:
                            probe = recheck_probe
                            break
                if done_info is not None:
                    train_rc = int(done_info.get("returncode", 0))
                    stop_reason = str(done_info.get("reason", "completed"))
                    print(f"[train] Remote training exited (rc={train_rc}, reason={stop_reason}).", flush=True)
                    break
                if not is_alive:
                    stop_reason = "remote_process_exited_without_done"
                    print("[train] WARNING: Remote training process no longer alive.", file=sys.stderr, flush=True)
                    train_rc = 1
                    break

            # Enforce hard Mac-side stop conditions (Ctrl-C, CU cap, balance floor, wall cap).
            budget_trigger: str | None = None
            if mac_stop_requested:
                budget_trigger = "mac_signal"
            elif cu_est["cu_spent_est"] >= args.cu_cap:
                budget_trigger = f"cu_cap_reached ({cu_est['cu_spent_est']:.2f} >= {args.cu_cap:.2f})"
            elif float(latest_usage["balance"]) < args.balance_floor:
                budget_trigger = (
                    f"balance_floor_reached ({latest_usage['balance']:.2f} < {args.balance_floor:.2f})"
                )
            elif wall_elapsed_s >= float(args.max_wall_hours) * 3600.0:
                budget_trigger = f"max_wall_hours_reached ({wall_elapsed_s / 3600.0:.2f}h)"

            if budget_trigger is not None:
                stop_reason = budget_trigger
                print(f"[budget] Triggering graceful VM stop: {budget_trigger}", flush=True)
                _graceful_stop_vm(remote_pid, remote_pgid)
                post_done: Any = None
                for _wait_done in range(4):
                    if _wait_done > 0:
                        _interruptible_sleep(2.0, lambda: False, sleep_fn=sleep_fn)
                    try:
                        log_offset, post_probe = _tail_remote_log(log_offset)
                    except _POLL_TIMEOUT_ERRORS:
                        continue
                    post_done = post_probe.get("done")
                    if isinstance(post_done, dict):
                        break
                if isinstance(post_done, dict) and "returncode" in post_done:
                    train_rc = int(post_done["returncode"])
                else:
                    # Never fabricate 143 when completion / flush was not confirmed by `.done`.
                    stop_reason = f"{budget_trigger}:unconfirmed_flush"
                    train_rc = 1
                break

            if probe is None:
                # Transient poll timeout with budget still intact: brief pause before retrying probe.
                _interruptible_sleep(
                    min(float(args.poll_interval_secs), 10.0),
                    lambda: mac_stop_requested,
                    sleep_fn=sleep_fn,
                )
                continue

            # Mid-run Drive syncs: full periodic push vs checkpoint-immediate --skip-mutable push.
            if not args.no_drive:
                remote_ckpts = set(probe.get("checkpoints", []))
                new_ckpts = sorted(remote_ckpts - known_checkpoints)
                due_full = (time.monotonic() - last_full_sync_mono) >= float(args.sync_interval_secs)
                if due_full or new_ckpts:
                    skip_mut = not due_full
                    sync_kind = "full" if due_full else f"checkpoint-immediate ({', '.join(new_ckpts)})"
                    try:
                        print(f"[drive] Starting {sync_kind} push...", flush=True)
                        sync_vm_drive(
                            colab,
                            session_name=session_name,
                            mode="vm-push",
                            artifact=run_artifact,
                            remote_path=remote_run_dir,
                            remote_prefix=args.remote_prefix,
                            rclone_remote=args.rclone_remote,
                            skip_mutable=skip_mut,
                            token_extractor=token_extractor,
                        )
                        consecutive_sync_failures = 0
                        known_checkpoints.update(remote_ckpts)
                        if due_full:
                            last_full_sync_mono = time.monotonic()
                    except Exception as exc:
                        consecutive_sync_failures += 1
                        print(
                            f"[drive] WARNING: mid-run {sync_kind} push failed "
                            f"({consecutive_sync_failures}/{MAX_CONSECUTIVE_MIDRUN_SYNC_FAILURES}): {exc}",
                            file=sys.stderr,
                            flush=True,
                        )
                        if consecutive_sync_failures >= MAX_CONSECUTIVE_MIDRUN_SYNC_FAILURES:
                            stop_reason = "midrun_sync_failure_abort"
                            print(
                                "[drive] ERROR: 3 consecutive mid-run Drive sync failures — "
                                "stopping training gracefully to avoid unbacked CU burn.",
                                file=sys.stderr,
                                flush=True,
                            )
                            _graceful_stop_vm(remote_pid, remote_pgid)
                            with contextlib.suppress(*_POLL_TIMEOUT_ERRORS):
                                log_offset, _ = _tail_remote_log(log_offset)
                            exit_code = 1
                            break

            _interruptible_sleep(
                float(args.poll_interval_secs),
                lambda: mac_stop_requested,
                sleep_fn=sleep_fn,
            )

        # Drain any trailing log output after loop exit.
        with contextlib.suppress(Exception):
            log_offset, _ = _tail_remote_log(log_offset)

        # Final full Drive push (non-zero exit if this fails; finally: still tears down VM).
        if not args.no_drive:
            final_push_attempted = True
            try:
                print(f"[drive] Running final full push for {run_artifact}...", flush=True)
                sync_vm_drive(
                    colab,
                    session_name=session_name,
                    mode="vm-push",
                    artifact=run_artifact,
                    remote_path=remote_run_dir,
                    remote_prefix=args.remote_prefix,
                    rclone_remote=args.rclone_remote,
                    skip_mutable=False,
                    token_extractor=token_extractor,
                )
            except Exception as exc:
                final_push_error = str(exc)
                print(f"[drive] ERROR: final Drive push FAILED: {exc}", file=sys.stderr, flush=True)
                exit_code = 1

        # Phase C (post-train eval & Mac pull): restore cancellable signals so Ctrl-C/SIGTERM
        # interrupts long eval runs cleanly into finally: teardown.
        signal.signal(signal.SIGINT, prev_sigint)
        signal.signal(signal.SIGTERM, _handle_sigterm_interrupt)

        # Optional post-train GPU evaluation on the same VM before teardown.
        if args.eval_suite and exit_code == 0 and final_push_error is None:
            if stop_reason != "completed" or train_rc != 0 or mac_stop_requested:
                print(
                    f"[eval] Skipping post-train evaluation because training did not complete cleanly "
                    f"(stop_reason={stop_reason}, train_rc={train_rc}, mac_stop={mac_stop_requested}).",
                    flush=True,
                )
            else:
                with contextlib.suppress(Exception):
                    latest_usage = colab.usage()
                rem_budget_s, budget_exhausted, _cu_now = _check_remaining_session_budget(
                    wall_start_mono=wall_start_mono,
                    max_wall_hours=float(args.max_wall_hours),
                    cu_cap=float(args.cu_cap),
                    balance_floor=float(args.balance_floor),
                    gpu=args.gpu,
                    start_balance=start_balance,
                    latest_usage=latest_usage,
                )
                if budget_exhausted is not None or rem_budget_s is None or rem_budget_s <= 1.0:
                    print(
                        f"[eval] Skipping post-train evaluation — remaining session budget exhausted "
                        f"({budget_exhausted or 'remaining_secs <= 1s'}).",
                        flush=True,
                    )
                else:
                    eval_timeout = min(EVAL_EXEC_TIMEOUT, rem_budget_s)
                    print(
                        f"[eval] Running post-train evaluation suite {args.eval_suite!r} "
                        f"(budget timeout={eval_timeout:.0f}s)...",
                        flush=True,
                    )
                    eval_out = colab.exec_python(
                        session_name,
                        _REMOTE_RUN_EVAL_CODE,
                        config={
                            "repo_dir": REMOTE_REPO_DIR,
                            "suite": args.eval_suite,
                            "output_root": REMOTE_EVAL_ROOT,
                            "run_dir": remote_run_dir,
                            "eval_name": f"{run_name}-post-train",
                            "buckets": list(args.eval_buckets or []),
                            "device": "cpu" if args.gpu.lower() == "none" else "auto",
                            "prefix": EVAL_JSON_PREFIX,
                        },
                        timeout=eval_timeout,
                        max_retries=1,
                    )
                    eval_info = extract_prefixed_json(eval_out, EVAL_JSON_PREFIX)
                    eval_artifact = drive_sync.validate_artifact_path(
                        f"evaluations/{eval_info['suite_id']}/{eval_info['eval_dir_name']}"
                    )
                    mac_eval_dst = (
                        local_eval_suite_dir(eval_info["suite_id"], sdk_dir=base_sdk)
                        / eval_info["eval_dir_name"]
                    )
                    if not args.no_drive:
                        sync_vm_drive(
                            colab,
                            session_name=session_name,
                            mode="vm-push",
                            artifact=eval_artifact,
                            remote_path=eval_info["result_dir"],
                            remote_prefix=args.remote_prefix,
                            rclone_remote=args.rclone_remote,
                            skip_mutable=False,
                            token_extractor=token_extractor,
                        )
                        if args.pull_to_mac and not mac_stop_requested:
                            pending_mac_pulls.append((eval_artifact, mac_eval_dst))
                    elif args.pull_to_mac and not mac_stop_requested:
                        mac_eval_dst.mkdir(parents=True, exist_ok=True)
                        for fname in ("manifest.json", "summary.json", "cases.ndjson"):
                            colab.download(
                                session_name,
                                f"{eval_info['result_dir']}/{fname}",
                                mac_eval_dst / fname,
                            )
                    eval_result_summary = {**eval_info, "drive_artifact": eval_artifact}

        # Defer Drive-backed Mac downloads until AFTER finally: stops the paid Colab VM.
        if args.pull_to_mac and not args.no_drive and final_push_error is None and not mac_stop_requested:
            pending_mac_pulls.append((run_artifact, run_dir))

        # Preserve non-zero training exit codes (unless graceful budget/signal/watchdog stop).
        graceful_reasons = (
            "mac_signal",
            "vm_watchdog_wall_cap",
        )
        is_graceful_cap = (
            stop_reason in graceful_reasons
            or stop_reason.startswith("cu_cap_reached")
            or stop_reason.startswith("balance_floor_reached")
            or stop_reason.startswith("max_wall_hours_reached")
        )
        if exit_code == 0 and train_rc is not None and train_rc != 0 and not (is_graceful_cap and train_rc == 143):
            exit_code = train_rc
    except BaseException as exc:
        exit_code = 143 if isinstance(exc, _MacStopInterrupt) else 1
        stop_reason = f"exception:{type(exc).__name__}"
        # Best-effort checkpoint preservation if an orchestration error occurred after launch.
        if training_launched and session_may_exist and not final_push_attempted:
            signal.signal(signal.SIGINT, _handle_teardown_defer)
            signal.signal(signal.SIGTERM, _handle_teardown_defer)
            print(
                f"[recovery] Orchestration interrupted ({type(exc).__name__}); "
                "attempting bounded graceful stop and final Drive push before teardown...",
                file=sys.stderr,
                flush=True,
            )
            if remote_pid is not None and remote_pgid is not None:
                with contextlib.suppress(BaseException):
                    _graceful_stop_vm(remote_pid, remote_pgid)
            if not args.no_drive:
                final_push_attempted = True
                try:
                    sync_vm_drive(
                        colab,
                        session_name=session_name,
                        mode="vm-push",
                        artifact=run_artifact,
                        remote_path=remote_run_dir,
                        remote_prefix=args.remote_prefix,
                        rclone_remote=args.rclone_remote,
                        skip_mutable=False,
                        token_extractor=token_extractor,
                    )
                except BaseException as push_exc:
                    final_push_error = str(push_exc)
                    print(
                        f"[recovery] WARNING: best-effort final Drive push failed: {push_exc}",
                        file=sys.stderr,
                        flush=True,
                    )
        raise
    finally:
        # Phase D: keep shutdown-safe signal shield installed until teardown finishes.
        signal.signal(signal.SIGINT, _handle_teardown_defer)
        signal.signal(signal.SIGTERM, _handle_teardown_defer)
        try:
            teardown = _teardown_session(
                colab,
                session_name=session_name,
                active_session_file=active_session_file,
                keep_session=bool(args.keep_session),
                session_may_exist=session_may_exist,
            )
            if teardown.get("failed") and exit_code == 0:
                exit_code = 1
                if stop_reason == "completed":
                    stop_reason = "teardown_failed"
            _stop_caffeinate(caf_proc)

            final_usage = teardown.get("final_usage") or latest_usage
            final_cu = compute_cu_spent_est(
                start_balance=start_balance,
                current_balance=float(final_usage["balance"]),
                wall_elapsed_s=time.monotonic() - wall_start_mono,
                observed_rate_cu_hr=float(final_usage["rate_cu_hr"]),
                gpu=args.gpu,
            )
            append_jsonl(
                cu_ledger_path,
                {
                    "utc": utc_now_iso(),
                    "event": "session_finished",
                    "session_name": session_name,
                    "gpu": args.gpu,
                    "stop_reason": stop_reason,
                    "exit_code": exit_code,
                    "balance": final_usage["balance"],
                    "active_assignments": final_usage["active_assignments"],
                    **final_cu,
                },
            )
            write_json_atomic(
                summary_path,
                {
                    "mode": "train",
                    "run_name": run_name,
                    "session_name": session_name,
                    "gpu": args.gpu,
                    "git_ref": args.git_ref,
                    "finished_at": utc_now_iso(),
                    "stop_reason": stop_reason,
                    "train_returncode": train_rc,
                    "exit_code": exit_code,
                    "final_push_error": final_push_error,
                    "cu": final_cu,
                    "cu_accounting_note": (
                        "ledger_delta is account-wide across all concurrent Colab sessions; "
                        "cu_spent_est uses max(ledger_delta, wall_hr * max(observed_rate, tier_min_rate))."
                    ),
                    "eval": eval_result_summary,
                    "teardown": teardown,
                },
            )
        finally:
            signal.signal(signal.SIGINT, prev_sigint)
            signal.signal(signal.SIGTERM, prev_sigterm)

    # Perform Drive-backed Mac pulls AFTER the paid Colab VM is already stopped.
    for pull_art, pull_dst in pending_mac_pulls:
        print(f"[drive] Pulling {pull_art} -> {pull_dst} (VM already stopped)...", flush=True)
        pull_to_mac_fn(
            artifact=pull_art,
            dest=pull_dst,
            remote_prefix=args.remote_prefix,
            rclone_remote=args.rclone_remote,
            token_extractor=token_extractor,
        )

    return exit_code


# ---------------------------------------------------------------------------
# Subcommand: eval
# ---------------------------------------------------------------------------


def cmd_eval(
    args: argparse.Namespace,
    *,
    sdk_dir: Path | None = None,
    colab_factory: Callable[[], ColabCLI] = ColabCLI,
    token_extractor: Callable[[str], tuple[dict[str, str], str]] = drive_sync.extract_local_ephemeral_token,
    pull_to_mac_fn: Callable[..., None] = _pull_drive_to_mac,
) -> int:
    base_sdk = sdk_dir if sdk_dir is not None else default_sdk_dir()
    drive_sync.validate_remote_prefix(args.remote_prefix)
    if args.cu_cap <= 0:
        raise ValueError("--cu-cap must be > 0")
    if args.max_wall_hours <= 0:
        raise ValueError("--max-wall-hours must be > 0")

    ckpt_drive_spec: tuple[str, str] | None = None
    ckpt_local_path: Path | None = None
    ckpt_local_sha: str | None = None
    run_name_clean: str | None = None
    source_desc = ""

    if args.checkpoint_name and not args.run_name:
        raise ValueError("--checkpoint-name is only valid when --run-name is specified")

    if args.checkpoint_drive:
        if args.no_drive:
            raise ValueError("--checkpoint-drive cannot be combined with --no-drive")
        ckpt_drive_spec = parse_drive_file_spec(args.checkpoint_drive)
        source_desc = f"drive:{args.checkpoint_drive}"
        default_sess_base = f"eval-{Path(ckpt_drive_spec[1]).stem}"
    elif args.run_name:
        if args.no_drive:
            raise ValueError("--run-name requires Google Drive (omit --no-drive or pass --checkpoint-local)")
        run_name_clean = validate_run_name(args.run_name)
        if args.checkpoint_name:
            sub = drive_sync.validate_subpath(
                args.checkpoint_name
                if "/" in args.checkpoint_name
                else f"checkpoints/{args.checkpoint_name}"
            )
            ckpt_drive_spec = (drive_sync.validate_artifact_path(f"runs/{run_name_clean}"), sub)
        source_desc = f"run:{run_name_clean}"
        default_sess_base = f"eval-{run_name_clean}"
    elif args.checkpoint_local:
        ckpt_local_path = Path(args.checkpoint_local).expanduser().resolve()
        if not ckpt_local_path.is_file():
            raise FileNotFoundError(f"--checkpoint-local file not found: {ckpt_local_path}")
        _sz, ckpt_local_sha = drive_sync.sha256_file(ckpt_local_path)
        source_desc = f"local:{ckpt_local_path}"
        default_sess_base = f"eval-{ckpt_local_path.stem}"
    else:
        raise ValueError("One of --checkpoint-drive, --run-name, or --checkpoint-local is required")

    session_name = args.session_name or default_session_name(default_sess_base)
    colab = colab_factory()
    start_usage = colab.usage()
    sess_before = colab.sessions()

    if start_usage["balance"] < args.balance_floor:
        raise RuntimeError(
            f"Colab CU balance ({start_usage['balance']:.2f}) is below --balance-floor "
            f"({args.balance_floor:.2f}); aborting before provisioning VM."
        )
    if session_is_active(sess_before, session_name):
        raise RuntimeError(
            f"Colab session {session_name!r} is already active on server."
        )
    if not args.no_drive:
        preflight_tok = _mint_vm_drive_token(args.rclone_remote, token_extractor=token_extractor)
        preflight_tok["access_token"] = ""
        preflight_tok.clear()

    tier_min_rate = TIER_MIN_RATE_CU_HR.get(args.gpu, TIER_MIN_RATE_CU_HR["L4"])
    effective_rate_start = max(float(start_usage["rate_cu_hr"]), tier_min_rate)
    balance_headroom = max(0.0, float(start_usage["balance"]) - float(args.balance_floor))
    effective_cu_budget = min(float(args.cu_cap), balance_headroom)
    cu_cap_wall_secs = (effective_cu_budget / effective_rate_start) * 3600.0
    effective_eval_timeout = min(EVAL_EXEC_TIMEOUT, float(args.max_wall_hours) * 3600.0, cu_cap_wall_secs)

    if args.dry_run:
        plan = {
            "mode": "eval",
            "dry_run": True,
            "suite": args.suite,
            "checkpoint_source": source_desc,
            "eval_name": args.eval_name,
            "buckets": list(args.bucket or []),
            "session_name": session_name,
            "gpu": args.gpu,
            "git_ref": args.git_ref,
            "drive_enabled": not args.no_drive,
            "pull_to_mac": bool(args.pull_to_mac),
            "cu_balance": start_usage["balance"],
            "cu_cap": args.cu_cap,
            "balance_floor": args.balance_floor,
            "max_wall_hours": args.max_wall_hours,
            "effective_timeout_secs": round(effective_eval_timeout, 2),
        }
        print(json.dumps(plan, indent=2, sort_keys=True), flush=True)
        return 0

    state_dir = (
        local_run_dir(run_name_clean, sdk_dir=base_sdk)
        if run_name_clean is not None
        else local_eval_suite_dir(args.suite, sdk_dir=base_sdk)
    )
    state_dir.mkdir(parents=True, exist_ok=True)
    active_session_file = active_session_marker_path(state_dir, session_name)
    cu_ledger_path = state_dir / "colab_cu_ledger.jsonl"
    pending_eval_mac_pull: tuple[str, Path] | None = None

    caf_proc = _start_caffeinate(bool(args.caffeinate))
    session_may_exist = False
    wall_start_mono = time.monotonic()
    start_balance = float(start_usage["balance"])
    latest_usage = dict(start_usage)
    eval_exit_code = 0
    eval_stop_reason = "completed"

    prev_sigint = signal.getsignal(signal.SIGINT)
    prev_sigterm = signal.getsignal(signal.SIGTERM)

    def _handle_eval_sigterm(_signum: int, _frame: Any) -> None:
        raise _MacStopInterrupt("SIGTERM received during eval")

    def _handle_eval_teardown_defer(_signum: int, _frame: Any) -> None:
        print(
            "[teardown] Signal received during eval teardown — finishing `colab stop` before exiting...",
            file=sys.stderr,
            flush=True,
        )

    def _require_eval_budget(phase_label: str, *, cap_secs: float) -> float:
        nonlocal latest_usage
        with contextlib.suppress(Exception):
            latest_usage = colab.usage()
        rem_s, exhausted, _cu = _check_remaining_session_budget(
            wall_start_mono=wall_start_mono,
            max_wall_hours=float(args.max_wall_hours),
            cu_cap=float(args.cu_cap),
            balance_floor=float(args.balance_floor),
            gpu=args.gpu,
            start_balance=start_balance,
            latest_usage=latest_usage,
        )
        if exhausted is not None or rem_s is None or rem_s <= 0.0:
            raise RuntimeError(
                f"Eval session budget exhausted before {phase_label}: {exhausted or 'timeout'}"
            )
        return min(cap_secs, rem_s)

    signal.signal(signal.SIGTERM, _handle_eval_sigterm)

    try:
        write_json_atomic(
            active_session_file,
            {
                "mode": "eval",
                "suite": args.suite,
                "run_name": run_name_clean,
                "session_name": session_name,
                "gpu": args.gpu,
                "started_at": utc_now_iso(),
                "start_balance": start_balance,
                "pid": os.getpid(),
            },
        )
        print(f"[session] Creating Colab eval session {session_name!r} (gpu={args.gpu})...", flush=True)
        session_may_exist = True
        try:
            colab.new_session(session_name, gpu=args.gpu)
        except Exception:
            try:
                if not session_is_active(colab.sessions(), session_name):
                    session_may_exist = False
            except Exception:
                session_may_exist = True
            raise

        wall_start_mono = time.monotonic()
        boot_timeout = _require_eval_budget("bootstrap", cap_secs=BOOTSTRAP_EXEC_TIMEOUT)
        _bootstrap_vm_repo_and_sync(
            colab,
            session_name=session_name,
            git_ref=args.git_ref,
            git_repo_url=args.git_repo_url,
            sdk_dir=base_sdk,
            timeout=boot_timeout,
        )
        install_timeout = _require_eval_budget("install", cap_secs=BOOTSTRAP_EXEC_TIMEOUT)
        print("[eval] Installing wheel + SDK and running version preflight...", flush=True)
        colab.exec_python(
            session_name,
            _REMOTE_EVAL_BOOTSTRAP_CODE,
            config={"repo_dir": REMOTE_REPO_DIR, "wheel_url": args.wheel_url},
            timeout=install_timeout,
        )

        # Stage checkpoint onto VM.
        eval_ckpt_arg: str | None = None
        eval_run_dir_arg: str | None = None
        if ckpt_drive_spec is not None:
            art, sub = ckpt_drive_spec
            pull_timeout = _require_eval_budget("checkpoint pull", cap_secs=DRIVE_SYNC_EXEC_TIMEOUT)
            sync_vm_drive(
                colab,
                session_name=session_name,
                mode="vm-pull",
                artifact=art,
                remote_path=REMOTE_EVAL_CKPT_PATH,
                remote_prefix=args.remote_prefix,
                rclone_remote=args.rclone_remote,
                subpath=sub,
                exec_timeout=pull_timeout,
                token_extractor=token_extractor,
            )
            eval_ckpt_arg = REMOTE_EVAL_CKPT_PATH
        elif run_name_clean is not None:
            remote_eval_run = f"{REMOTE_EVAL_CKPT_DIR}/{run_name_clean}"
            pull_timeout = _require_eval_budget("checkpoints pull", cap_secs=DRIVE_SYNC_EXEC_TIMEOUT)
            sync_vm_drive(
                colab,
                session_name=session_name,
                mode="vm-pull",
                artifact=f"runs/{run_name_clean}",
                remote_path=f"{remote_eval_run}/checkpoints",
                remote_prefix=args.remote_prefix,
                rclone_remote=args.rclone_remote,
                subpath="checkpoints",
                exec_timeout=pull_timeout,
                token_extractor=token_extractor,
            )
            eval_run_dir_arg = remote_eval_run
        elif ckpt_local_path is not None:
            assert ckpt_local_sha is not None
            _require_eval_budget("local checkpoint upload", cap_secs=DRIVE_SYNC_EXEC_TIMEOUT)
            colab.exec_python(
                session_name,
                "from pathlib import Path\nPath(CONFIG['dir']).mkdir(parents=True, exist_ok=True)",
                config={"dir": REMOTE_EVAL_CKPT_DIR},
            )
            colab.upload(session_name, ckpt_local_path, REMOTE_EVAL_CKPT_PATH)
            colab.exec_python(
                session_name,
                _REMOTE_VERIFY_SHA_CODE,
                config={"path": REMOTE_EVAL_CKPT_PATH, "expected_sha256": ckpt_local_sha},
            )
            eval_ckpt_arg = REMOTE_EVAL_CKPT_PATH

        run_eval_timeout = _require_eval_budget("evaluation run", cap_secs=EVAL_EXEC_TIMEOUT)
        eval_out = colab.exec_python(
            session_name,
            _REMOTE_RUN_EVAL_CODE,
            config={
                "repo_dir": REMOTE_REPO_DIR,
                "suite": args.suite,
                "output_root": REMOTE_EVAL_ROOT,
                "checkpoint": eval_ckpt_arg,
                "run_dir": eval_run_dir_arg,
                "eval_name": args.eval_name,
                "buckets": list(args.bucket or []),
                "device": "cpu" if args.gpu.lower() == "none" else "auto",
                "prefix": EVAL_JSON_PREFIX,
            },
            timeout=run_eval_timeout,
            max_retries=1,
        )
        eval_info = extract_prefixed_json(eval_out, EVAL_JSON_PREFIX)
        eval_artifact = drive_sync.validate_artifact_path(
            f"evaluations/{eval_info['suite_id']}/{eval_info['eval_dir_name']}"
        )
        mac_eval_dst = (
            local_eval_suite_dir(eval_info["suite_id"], sdk_dir=base_sdk)
            / eval_info["eval_dir_name"]
        )

        if not args.no_drive:
            push_timeout = _require_eval_budget("result push", cap_secs=DRIVE_SYNC_EXEC_TIMEOUT)
            sync_vm_drive(
                colab,
                session_name=session_name,
                mode="vm-push",
                artifact=eval_artifact,
                remote_path=eval_info["result_dir"],
                remote_prefix=args.remote_prefix,
                rclone_remote=args.rclone_remote,
                skip_mutable=False,
                exec_timeout=push_timeout,
                token_extractor=token_extractor,
            )
            if args.pull_to_mac:
                pending_eval_mac_pull = (eval_artifact, mac_eval_dst)
        elif args.pull_to_mac:
            mac_eval_dst.mkdir(parents=True, exist_ok=True)
            for fname in ("manifest.json", "summary.json", "cases.ndjson"):
                colab.download(
                    session_name,
                    f"{eval_info['result_dir']}/{fname}",
                    mac_eval_dst / fname,
                )

        print(
            f"[eval] Complete: suite={eval_info['suite_id']} dir={eval_info['eval_dir_name']} "
            f"drive={args.remote_prefix}/{eval_artifact}",
            flush=True,
        )
    except BaseException as exc:
        eval_exit_code = 143 if isinstance(exc, _MacStopInterrupt) else 1
        eval_stop_reason = f"exception:{type(exc).__name__}"
        raise
    finally:
        signal.signal(signal.SIGINT, _handle_eval_teardown_defer)
        signal.signal(signal.SIGTERM, _handle_eval_teardown_defer)
        try:
            teardown = _teardown_session(
                colab,
                session_name=session_name,
                active_session_file=active_session_file,
                keep_session=bool(args.keep_session),
                session_may_exist=session_may_exist,
            )
            if teardown.get("failed") and eval_exit_code == 0:
                eval_exit_code = 1
                if eval_stop_reason == "completed":
                    eval_stop_reason = "teardown_failed"
            _stop_caffeinate(caf_proc)
            final_usage = teardown.get("final_usage") or latest_usage
            final_cu = compute_cu_spent_est(
                start_balance=start_balance,
                current_balance=float(final_usage["balance"]),
                wall_elapsed_s=time.monotonic() - wall_start_mono,
                observed_rate_cu_hr=float(final_usage["rate_cu_hr"]),
                gpu=args.gpu,
            )
            append_jsonl(
                cu_ledger_path,
                {
                    "utc": utc_now_iso(),
                    "event": "eval_finished",
                    "session_name": session_name,
                    "suite": args.suite,
                    "gpu": args.gpu,
                    "stop_reason": eval_stop_reason,
                    "exit_code": eval_exit_code,
                    "balance": final_usage["balance"],
                    **final_cu,
                },
            )
        finally:
            signal.signal(signal.SIGINT, prev_sigint)
            signal.signal(signal.SIGTERM, prev_sigterm)

    if pending_eval_mac_pull is not None:
        pull_art, pull_dst = pending_eval_mac_pull
        print(f"[drive] Pulling {pull_art} -> {pull_dst} (VM already stopped)...", flush=True)
        pull_to_mac_fn(
            artifact=pull_art,
            dest=pull_dst,
            remote_prefix=args.remote_prefix,
            rclone_remote=args.rclone_remote,
            token_extractor=token_extractor,
        )

    return eval_exit_code


# ---------------------------------------------------------------------------
# Subcommands: status & stop
# ---------------------------------------------------------------------------


def _discover_local_active_sessions(sdk_dir: Path) -> list[tuple[Path, dict[str, Any]]]:
    found: list[tuple[Path, dict[str, Any]]] = []
    seen: set[Path] = set()
    for root in (sdk_dir / "training" / "runs", sdk_dir / "evaluation" / "results"):
        if not root.is_dir():
            continue
        for pattern in ("*/active_sessions/*.json", "*/active_session.json"):
            for marker in sorted(root.glob(pattern)):
                if marker in seen:
                    continue
                seen.add(marker)
                try:
                    data = json.loads(marker.read_text(encoding="utf-8"))
                    if isinstance(data, dict):
                        found.append((marker, data))
                except (OSError, json.JSONDecodeError):
                    found.append((marker, {"corrupt": True}))
    return found


def cmd_status(
    args: argparse.Namespace,
    *,
    sdk_dir: Path | None = None,
    colab_factory: Callable[[], ColabCLI] = ColabCLI,
) -> int:
    base_sdk = sdk_dir if sdk_dir is not None else default_sdk_dir()
    colab = colab_factory()
    usage = colab.usage()
    sessions = colab.sessions()

    print(
        f"Colab Usage: balance={usage['balance']:.2f} CU | "
        f"rate={usage['rate_cu_hr']:.2f}/hr | active_assignments={usage['active_assignments']}",
        flush=True,
    )
    if sessions["no_active_sessions"]:
        print("Active Sessions: none", flush=True)
    else:
        print("Active Sessions:", flush=True)
        for line in sessions["sessions"]:
            print(f"  {line}", flush=True)

    if sessions["unmanaged_sessions"]:
        print(
            "WARNING: Unmanaged server-side [?] assignment(s) detected! "
            "Inspect `colab sessions` / Colab UI to avoid unexpected CU burn.",
            file=sys.stderr,
            flush=True,
        )

    local_markers = _discover_local_active_sessions(base_sdk)
    if local_markers:
        print("Local Tracked Sessions (active_session.json):", flush=True)
        for marker, data in local_markers:
            sname = str(data.get("session_name") or "<unknown>")
            live = session_is_active(sessions, sname) if sname != "<unknown>" else False
            state_label = "ACTIVE" if live else "ORPHANED/STALE (not on server)"
            print(f"  {marker}: session={sname} gpu={data.get('gpu')} [{state_label}]", flush=True)

    if args.run_name:
        run_name = validate_run_name(args.run_name)
        ledger = local_run_dir(run_name, sdk_dir=base_sdk) / "colab_cu_ledger.jsonl"
        if ledger.is_file():
            lines = [ln for ln in ledger.read_text(encoding="utf-8").splitlines() if ln.strip()]
            if lines:
                print(f"Latest CU Ledger ({run_name}): {lines[-1]}", flush=True)
        else:
            print(f"No CU ledger found for run {run_name!r} at {ledger}", flush=True)
    return 0


def cmd_stop(
    args: argparse.Namespace,
    *,
    sdk_dir: Path | None = None,
    colab_factory: Callable[[], ColabCLI] = ColabCLI,
) -> int:
    base_sdk = sdk_dir if sdk_dir is not None else default_sdk_dir()
    session_name = args.session_name
    marker_paths: list[Path] = []

    if args.run_name:
        run_name = validate_run_name(args.run_name)
        run_root = local_run_dir(run_name, sdk_dir=base_sdk)
        run_markers: list[tuple[Path, str]] = []
        for pattern in ("active_sessions/*.json", "active_session.json"):
            for marker in sorted(run_root.glob(pattern)):
                with contextlib.suppress(OSError, json.JSONDecodeError):
                    data = json.loads(marker.read_text(encoding="utf-8"))
                    if isinstance(data, dict) and data.get("session_name"):
                        run_markers.append((marker, str(data["session_name"])))
        if not session_name:
            unique_sessions = sorted({sname for _, sname in run_markers})
            if len(unique_sessions) > 1:
                raise ValueError(
                    f"Multiple tracked sessions exist for run {run_name!r}: {unique_sessions}. "
                    "Pass --session-name explicitly to avoid stopping the wrong VM."
                )
            if len(unique_sessions) == 1:
                session_name = unique_sessions[0]
            else:
                session_name = default_session_name(run_name)

    if not session_name:
        raise ValueError("Provide --session-name or --run-name to stop a Colab session.")

    for marker, data in _discover_local_active_sessions(base_sdk):
        if data.get("session_name") == session_name and marker not in marker_paths:
            marker_paths.append(marker)

    colab = colab_factory()
    # Best-effort remote token scrub before stopping.
    _scrub_and_audit_remote_vm(colab, session_name)
    stopped = colab.stop(session_name, retries=3)
    sessions = colab.sessions()
    still_active = session_is_active(sessions, session_name)
    final_usage = colab.usage()

    print(
        f"[stop] session={session_name} stopped={stopped} still_active={still_active} | "
        f"balance={final_usage['balance']:.2f} CU, rate={final_usage['rate_cu_hr']:.2f}/hr, "
        f"active_assignments={final_usage['active_assignments']}",
        flush=True,
    )
    if still_active:
        print(
            f"error: session {session_name!r} is still listed in `colab sessions` after 3 stop attempts.",
            file=sys.stderr,
            flush=True,
        )
        return 1

    for marker in marker_paths:
        _unlink_owned_session_marker(marker, session_name)
    return 0


# ---------------------------------------------------------------------------
# CLI parser & entrypoint
# ---------------------------------------------------------------------------


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description=(
            "Headless Mac orchestrator for Google Colab GPU training & evaluation "
            "using pure-Python Google Drive v3 sync (zero FUSE, zero VM rclone)."
        )
    )
    sub = parser.add_subparsers(dest="command", required=True)

    # train
    p_train = sub.add_parser("train", help="Run headless Colab GPU training with Drive sync & CU guardrails")
    p_train.add_argument("--run-name", required=True, help="Unique run directory name under runs/<run_name>")
    p_train.add_argument("--gpu", choices=GPU_CHOICES, default=DEFAULT_GPU_TRAIN, help=f"Colab GPU tier or 'none' for CPU (default: {DEFAULT_GPU_TRAIN})")
    p_train.add_argument("--session-name", default=None, help="Colab CLI session name (default: mk-<sanitized-run-name>)")
    p_train.add_argument("--git-ref", default=DEFAULT_GIT_REF, help=f"Branch, tag, or commit SHA to fetch on VM (default: {DEFAULT_GIT_REF})")
    p_train.add_argument("--git-repo-url", default=DEFAULT_GIT_REPO_URL, help=argparse.SUPPRESS)
    p_train.add_argument("--wheel-url", default=None, help="Optional override URL for prebuilt mk_python wheel")

    curr_grp = p_train.add_mutually_exclusive_group()
    curr_grp.add_argument("--curriculum", default=None, help="Built-in curriculum name (forwarded to colab_train.py)")
    curr_grp.add_argument("--curriculum-plan", default=None, help="Adaptive curriculum plan JSON path")

    p_train.add_argument("--scenario-id", default=None, help="Solo scenario ID (e.g. first_reconnaissance, solo_conquest)")
    p_train.add_argument("--hero", default=None, help="Hero name or 'random'")
    p_train.add_argument("--num-envs", type=int, default=None, help="Parallel PyVecEnv count")
    p_train.add_argument("--rollout-steps", type=int, default=None, help="Fixed rollout horizon T")
    p_train.add_argument("--checkpoint-every", type=int, default=None, help="Save checkpoint every N episodes")
    p_train.add_argument("--episodes", type=int, default=None, help="Optional episode override forwarded to train_rl.py")
    p_train.add_argument("--no-auto-resume", action="store_true", help="Disable auto-resume from existing checkpoints")

    init_grp = p_train.add_mutually_exclusive_group()
    init_grp.add_argument("--init-weights-drive", default=None, help="Drive path for cross-stage transfer (e.g. runs/c2a/checkpoints/policy_final.pt)")
    init_grp.add_argument("--init-weights-local", default=None, help="Local Mac checkpoint path to upload for --init-weights")
    p_train.add_argument("--init-weights-sha256", default=None, help="Optional 64-hex SHA-256 pin for --init-weights-{drive,local}")

    p_train.add_argument("--remote-prefix", default=drive_sync.DEFAULT_REMOTE_PREFIX, help=f"Drive root folder (default: {drive_sync.DEFAULT_REMOTE_PREFIX})")
    p_train.add_argument("--rclone-remote", default=drive_sync.DEFAULT_RCLONE_REMOTE, help=f"Local Mac rclone remote (default: {drive_sync.DEFAULT_RCLONE_REMOTE})")
    p_train.add_argument("--no-drive", action="store_true", help="Disable Google Drive pull/push")
    p_train.add_argument("--sync-interval-secs", type=float, default=600.0, help="Full Drive push interval in seconds (default: 600)")
    p_train.add_argument("--poll-interval-secs", type=float, default=30.0, help="Training poll interval in seconds (default: 30)")
    p_train.add_argument("--cu-cap", type=float, default=30.0, help="Hard per-run Colab CU spend cap (default: 30.0)")
    p_train.add_argument("--balance-floor", type=float, default=100.0, help="Minimum Colab account CU balance floor (default: 100.0)")
    p_train.add_argument("--max-wall-hours", type=float, default=4.0, help="Hard wall-clock limit in hours (default: 4.0)")
    p_train.add_argument("--stop-grace-secs", type=float, default=90.0, help="SIGTERM checkpoint-flush grace window in seconds (default: 90)")
    p_train.add_argument("--eval-suite", default=None, help="Optional post-train frozen evaluation suite (e.g. mk-solo-skill-v1)")
    p_train.add_argument("--eval-buckets", nargs="+", default=None, help="Optional bucket filter for post-train evaluation")
    p_train.add_argument("--pull-to-mac", action="store_true", help="Pull run (and post-train eval) from Drive to Mac after push")
    p_train.add_argument("--caffeinate", action="store_true", help="Run macOS `caffeinate -i -w` while orchestrator is active")
    p_train.add_argument("--keep-session", action="store_true", help="Do not stop the Colab VM in finally: (debugging only)")
    p_train.add_argument("--dry-run", action="store_true", help="Run $0 preflight and print execution plan without calling colab new")

    # eval
    p_eval = sub.add_parser("eval", help="Run standalone frozen GPU/CPU evaluation on Colab and push to Drive")
    p_eval.add_argument("--suite", required=True, help="Frozen evaluation suite ID or JSON path (e.g. mk-solo-skill-v1)")
    ckpt_grp = p_eval.add_mutually_exclusive_group(required=True)
    ckpt_grp.add_argument("--checkpoint-drive", default=None, help="Drive path to checkpoint (e.g. runs/c2a/checkpoints/policy_final.pt)")
    ckpt_grp.add_argument("--run-name", default=None, help="Drive run name to evaluate (uses --checkpoint-name or latest eval checkpoint)")
    ckpt_grp.add_argument("--checkpoint-local", default=None, help="Local Mac checkpoint path to upload")
    p_eval.add_argument("--checkpoint-name", default=None, help="Optional checkpoint filename under runs/<run_name>/checkpoints/")
    p_eval.add_argument("--eval-name", default=None, help="Optional evaluation run name override")
    p_eval.add_argument("--bucket", action="append", default=[], help="Optional evaluation bucket filter (repeatable)")
    p_eval.add_argument("--gpu", choices=GPU_CHOICES, default=DEFAULT_GPU_EVAL, help=f"Colab GPU tier or 'none' for CPU (default: {DEFAULT_GPU_EVAL})")
    p_eval.add_argument("--session-name", default=None, help="Colab CLI session name")
    p_eval.add_argument("--git-ref", default=DEFAULT_GIT_REF, help=f"Branch, tag, or commit SHA to fetch on VM (default: {DEFAULT_GIT_REF})")
    p_eval.add_argument("--git-repo-url", default=DEFAULT_GIT_REPO_URL, help=argparse.SUPPRESS)
    p_eval.add_argument("--wheel-url", default=None, help="Optional override URL for prebuilt mk_python wheel")
    p_eval.add_argument("--cu-cap", type=float, default=10.0, help="Hard CU spend cap for eval (default: 10.0)")
    p_eval.add_argument("--balance-floor", type=float, default=100.0, help="Minimum Colab CU balance floor (default: 100.0)")
    p_eval.add_argument("--max-wall-hours", type=float, default=1.0, help="Hard wall-clock limit in hours (default: 1.0)")
    p_eval.add_argument("--remote-prefix", default=drive_sync.DEFAULT_REMOTE_PREFIX, help=f"Drive root folder (default: {drive_sync.DEFAULT_REMOTE_PREFIX})")
    p_eval.add_argument("--rclone-remote", default=drive_sync.DEFAULT_RCLONE_REMOTE, help=f"Local Mac rclone remote (default: {drive_sync.DEFAULT_RCLONE_REMOTE})")
    p_eval.add_argument("--no-drive", action="store_true", help="Disable Google Drive sync")
    p_eval.add_argument("--pull-to-mac", action="store_true", help="Pull evaluation results to Mac canonical evaluation/results directory")
    p_eval.add_argument("--caffeinate", action="store_true", help="Run macOS `caffeinate -i -w` while orchestrator is active")
    p_eval.add_argument("--keep-session", action="store_true", help="Do not stop the Colab VM in finally:")
    p_eval.add_argument("--dry-run", action="store_true", help="Run $0 preflight and print eval plan without calling colab new")

    # status
    p_status = sub.add_parser("status", help="Inspect Colab usage, active sessions, orphans, and optional CU ledger")
    p_status.add_argument("--run-name", default=None, help="Optional run name to display latest CU ledger entry")

    # stop
    p_stop = sub.add_parser("stop", help="Stop a Colab session cleanly, verify teardown, and clear active_session.json")
    p_stop.add_argument("--session-name", default=None, help="Colab session name to stop")
    p_stop.add_argument("--run-name", default=None, help="Resolve session name from runs/<run_name>/active_session.json")

    return parser


def main(argv: Sequence[str] | None = None) -> int:
    parser = build_parser()
    raw_argv = list(argv) if argv is not None else sys.argv[1:]

    # Preserve `-- <extra train_rl.py flags>` explicitly for `train`.
    extra_args: list[str] = []
    if "--" in raw_argv:
        sep_idx = raw_argv.index("--")
        extra_args = raw_argv[sep_idx + 1 :]
        raw_argv = raw_argv[:sep_idx]

    args = parser.parse_args(raw_argv)
    if extra_args and args.command != "train":
        print(f"error: extra forwarded args (`-- ...`) are only supported by `train`, not `{args.command}`", file=sys.stderr)
        return 2

    try:
        if args.command == "train":
            return cmd_train(args, extra_args)
        if args.command == "eval":
            return cmd_eval(args)
        if args.command == "status":
            return cmd_status(args)
        if args.command == "stop":
            return cmd_stop(args)
        print(f"error: unknown command {args.command!r}", file=sys.stderr)
        return 2
    except _MacStopInterrupt as exc:
        print(f"interrupted: {exc}", file=sys.stderr, flush=True)
        return 143
    except (ValueError, FileNotFoundError, RuntimeError) as exc:
        print(f"error: {exc}", file=sys.stderr, flush=True)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
