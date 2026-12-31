#!/usr/bin/env python3
"""Google Colab / cloud GPU launcher for Mage Knight RL training.

Installs the prebuilt Linux x86_64 abi3 `mk_python` wheel from the rolling
`mk-python-latest` GitHub pre-release, installs `mage-knight-sdk` with
`--no-deps` to preserve Colab's preinstalled CUDA PyTorch/NumPy/TensorBoard
stack, runs version-drift preflight checks, auto-configures `--bf16` based on
native GPU capability (auto-enabled on L4/A100/H100, cleanly disabled on
T4/CPU), discovers the latest valid `policy_ep_*.pt` checkpoint for preemption
recovery, optionally syncs with GCS, and invokes `mage-knight-train-rl` directly.
"""

from __future__ import annotations

import argparse
import contextlib
import importlib
import os
import re
import shlex
import shutil
import signal
import subprocess
import sys
import tomllib
from collections.abc import Callable, Sequence
from pathlib import Path
from typing import Any

DEFAULT_REPO = "mage-knight-digital/MageKnight"
DEFAULT_RELEASE_TAG = "mk-python-latest"
DEFAULT_WHEEL_VERSION = "0.1.0"
WHEEL_PLATFORM_TAG = "cp311-abi3-manylinux_2_28_x86_64"

DEFAULT_DRIVE_MOUNT = Path("/content/drive/MyDrive")
DEFAULT_DRIVE_RUNS_SUBPATH = Path("mage-knight-rl") / "runs"

DEFAULT_SCENARIO_ID = "first_reconnaissance"
DEFAULT_CURRICULUM = "default"
DEFAULT_HERO = "random"
DEFAULT_NUM_ENVS = 64
DEFAULT_ROLLOUT_STEPS = 128
DEFAULT_CHECKPOINT_EVERY = 250
DEFAULT_TARGET_KL = 0.02

_CHECKPOINT_EPISODE_RE = re.compile(r"^policy_ep_(\d+)\.pt$")
_CHECKPOINT_PHASE_RE = re.compile(r"^policy_phase_(\d+)_.+\.pt$")
_GCS_TMP_EXCLUDE_REGEX = r".*\.tmp$"


def default_sdk_dir() -> Path:
    """Return the local `packages/python-sdk` directory containing this script."""
    return Path(__file__).resolve().parent.parent


def resolve_wheel_version(repo_root: Path | None = None) -> str:
    """Read `mk_python` version from `packages/engine-rs/pyproject.toml` if present."""
    root = repo_root if repo_root is not None else default_sdk_dir().parent.parent
    pyproject_path = root / "packages" / "engine-rs" / "pyproject.toml"
    if pyproject_path.is_file():
        try:
            data = tomllib.loads(pyproject_path.read_text(encoding="utf-8"))
            version = data.get("project", {}).get("version")
            if isinstance(version, str) and version.strip():
                return version.strip()
        except (OSError, tomllib.TOMLDecodeError):
            pass
    return DEFAULT_WHEEL_VERSION


def build_wheel_url(
    *,
    repo: str = DEFAULT_REPO,
    tag: str = DEFAULT_RELEASE_TAG,
    version: str | None = None,
) -> str:
    """Build the deterministic rolling GitHub release URL for the Linux x86_64 abi3 wheel."""
    wheel_version = version if version is not None else resolve_wheel_version()
    filename = f"mk_python-{wheel_version}-{WHEEL_PLATFORM_TAG}.whl"
    return f"https://github.com/{repo}/releases/download/{tag}/{filename}"


def install_dependencies(
    wheel_url: str,
    sdk_dir: Path,
    *,
    python_executable: str = sys.executable,
    runner: Callable[..., Any] = subprocess.run,
) -> None:
    """Install the prebuilt `mk_python` wheel and `mage-knight-sdk` without touching Colab deps."""
    # WHY: `--no-cache-dir --force-reinstall --no-deps` guarantees a rolling `mk-python-latest`
    # wheel with an unchanged version string always replaces a stale cached install without
    # modifying Colab's pre-tuned CUDA PyTorch, NumPy, or TensorBoard packages.
    wheel_cmd = [
        python_executable,
        "-m",
        "pip",
        "install",
        "--no-cache-dir",
        "--force-reinstall",
        "--no-deps",
        wheel_url,
    ]
    sdk_cmd = [
        python_executable,
        "-m",
        "pip",
        "install",
        "--no-deps",
        str(sdk_dir),
    ]
    print(f"Installing mk_python wheel: {wheel_url}", flush=True)
    runner(wheel_cmd, check=True)
    print(f"Installing mage-knight-sdk (--no-deps): {sdk_dir}", flush=True)
    runner(sdk_cmd, check=True)
    # Invalidate FileFinder/PathFinder caches so newly installed packages are importable
    # immediately in this same Python process.
    importlib.invalidate_caches()


def run_preflight_version_check() -> None:
    """Verify `mk_python` and RL SDK are importable and match encoding/vocabulary versions."""
    try:
        importlib.import_module("mk_python")
    except ImportError as exc:
        raise RuntimeError(
            "mk_python native extension is not installed. Re-run without --skip-install "
            f"to install from {build_wheel_url()}, or build from source with:\n"
            "  cd packages/engine-rs && maturin develop --release"
        ) from exc

    try:
        from mage_knight_sdk.sim.rl.policy_gradient import verify_mk_python_versions
    except ImportError as exc:
        missing = getattr(exc, "name", None) or str(exc)
        raise RuntimeError(
            f"Missing required RL dependency ({missing}). Ensure PyTorch/NumPy are available "
            "and re-run without --skip-install (or run `pip install --no-deps ./packages/python-sdk`)."
        ) from exc

    try:
        verify_mk_python_versions()
    except ValueError as exc:
        raise RuntimeError(
            f"mk_python wheel / SDK version drift detected: {exc}\n"
            "Hint: re-run without --skip-install to pull the latest mk-python-latest wheel, "
            "or rebuild from source if you are on an unreleased engine branch:\n"
            "  cd packages/engine-rs && maturin develop --release"
        ) from exc


def _describe_cuda_device(torch_module: Any, device_index: int) -> str:
    name = "CUDA GPU"
    capability = ""
    get_name = getattr(torch_module.cuda, "get_device_name", None)
    if callable(get_name):
        try:
            name = str(get_name(device_index))
        except Exception:
            pass
    get_cap = getattr(torch_module.cuda, "get_device_capability", None)
    if callable(get_cap):
        try:
            major, minor = get_cap(device_index)
            capability = f", sm_{major}{minor}"
        except Exception:
            pass
    return f"{name}{capability}"


def _cuda_device_index(device: str) -> int:
    if ":" in device:
        _, _, raw_index = device.partition(":")
        if raw_index.isdigit():
            return int(raw_index)
    return 0


def _is_native_cuda_bf16_supported(torch_module: Any, device: str) -> bool:
    """Check native (non-emulated) CUDA bfloat16 support on the target device."""
    device_ctx: Any = contextlib.nullcontext()
    if device.startswith("cuda:") and hasattr(torch_module.cuda, "device"):
        cuda_dev = (
            torch_module.device(device)
            if hasattr(torch_module, "device")
            else _cuda_device_index(device)
        )
        device_ctx = torch_module.cuda.device(cuda_dev)
    with device_ctx:
        # WHY: PyTorch >= 2.3 defaults `including_emulation=True`, which returns True on
        # Turing (T4 / sm_75) even though it lacks native bfloat16 Tensor Cores.
        try:
            return bool(torch_module.cuda.is_bf16_supported(including_emulation=False))
        except TypeError:
            get_cap = getattr(torch_module.cuda, "get_device_capability", None)
            if callable(get_cap):
                try:
                    major, _ = get_cap(_cuda_device_index(device))
                    if int(major) < 8:
                        return False
                except Exception:
                    pass
            return bool(torch_module.cuda.is_bf16_supported())


def detect_bf16_setting(
    requested_bf16: bool | None,
    *,
    device: str = "auto",
    torch_module: Any | None = None,
) -> tuple[bool, str]:
    """Resolve effective bf16 mode and a human-readable status notice.

    Auto-enables `--bf16` on native-bf16 CUDA GPUs (L4/A100/H100, sm_80+), cleanly
    disables it (forwarding `--no-bf16`) on non-native CUDA GPUs such as Colab T4
    (`sm_75`) or CPU, and respects explicit `--bf16` / `--no-bf16` overrides.
    """
    if torch_module is None:
        try:
            import torch as torch_module
        except ImportError as exc:
            raise RuntimeError(
                "PyTorch is not installed. Run on a PyTorch/Colab runtime or install `.[rl]` extras."
            ) from exc

    normalized_device = device.strip().lower()
    cuda_available = bool(torch_module.cuda.is_available())
    is_cuda_target = normalized_device.startswith("cuda") or (
        normalized_device == "auto" and cuda_available
    )

    if requested_bf16 is False:
        return False, "bf16 explicitly disabled via --no-bf16."

    if not is_cuda_target:
        if requested_bf16 is True:
            return (
                True,
                f"bf16 explicitly requested via --bf16 (device={device!r}, non-CUDA).",
            )
        return (
            False,
            f"No CUDA GPU active (device={device!r}) — disabling bf16 (forwarding --no-bf16).",
        )

    if not cuda_available:
        if requested_bf16 is True:
            return (
                True,
                f"WARNING: --bf16 explicitly forced with device={device!r}, but CUDA is unavailable.",
            )
        return (
            False,
            f"CUDA requested (device={device!r}) but unavailable — disabling bf16 (forwarding --no-bf16).",
        )

    gpu_desc = _describe_cuda_device(torch_module, _cuda_device_index(normalized_device))
    bf16_supported = _is_native_cuda_bf16_supported(torch_module, normalized_device)

    if requested_bf16 is True:
        if bf16_supported:
            return True, f"CUDA GPU ({gpu_desc}): native bfloat16 supported — bf16 enabled (--bf16)."
        return (
            True,
            f"WARNING: CUDA GPU ({gpu_desc}) does not support native bfloat16, "
            "but --bf16 was explicitly forced; forwarding --bf16 to mage-knight-train-rl.",
        )

    if bf16_supported:
        return (
            True,
            f"CUDA GPU ({gpu_desc}): native bfloat16 supported — auto-enabling --bf16.",
        )
    return (
        False,
        f"CUDA GPU ({gpu_desc}): native bfloat16 not supported (e.g. T4/sm_75) — "
        "disabling bf16 (forwarding --no-bf16). Pass --bf16 to force.",
    )


def _read_checkpoint_progress(path: Path) -> tuple[int, int, int, str] | None:
    """Return `(episode, phase_index, phase_episodes_done, timestamp)` or None if unreadable."""
    try:
        import torch

        payload = torch.load(path, map_location="cpu", weights_only=True)
    except Exception:
        return None
    if not isinstance(payload, dict):
        return None
    meta = payload.get("metadata")
    if not isinstance(meta, dict):
        return None
    episode = meta.get("episode")
    if isinstance(episode, bool) or not isinstance(episode, int):
        return None
    raw_phase_idx = meta.get("phase_index")
    phase_idx = (
        raw_phase_idx
        if isinstance(raw_phase_idx, int) and not isinstance(raw_phase_idx, bool)
        else -1
    )
    raw_phase_done = meta.get("phase_episodes_done")
    phase_done = (
        raw_phase_done
        if isinstance(raw_phase_done, int) and not isinstance(raw_phase_done, bool)
        else -1
    )
    timestamp = str(meta.get("timestamp") or "")
    return episode, phase_idx, phase_done, timestamp


def _read_checkpoint_episode(path: Path) -> int | None:
    """Return `metadata["episode"]` from a `.pt` checkpoint, or None if unreadable."""
    progress = _read_checkpoint_progress(path)
    return progress[0] if progress is not None else None


def _checkpoint_episode(path: Path) -> int | None:
    """Extract episode number from filename (`policy_ep_*.pt`) or checkpoint metadata."""
    ep_match = _CHECKPOINT_EPISODE_RE.fullmatch(path.name)
    if ep_match is not None:
        return int(ep_match.group(1))
    return _read_checkpoint_episode(path)


def find_latest_checkpoint(run_dir: Path) -> Path | None:
    """Return the latest valid checkpoint under `run_dir/checkpoints` (or `run_dir`).

    Prefers the highest-episode `policy_ep_*.pt`, falling back to the latest
    `policy_phase_*.pt` when no episode checkpoint exists or the phase-boundary
    checkpoint is at least as advanced in episode count (falling back to
    strictly newer mtime only when checkpoint metadata cannot be read).
    Strictly ignores orphan `.tmp` / `.pt.tmp` temp files left behind by
    interrupted atomic saves.
    """
    candidates_dirs = [run_dir / "checkpoints", run_dir]
    for search_dir in candidates_dirs:
        if not search_dir.is_dir():
            continue
        best_ep: tuple[int, str, Path] | None = None
        best_phase: tuple[int, int, str, Path] | None = None
        for entry in search_dir.iterdir():
            if not entry.is_file():
                continue
            ep_match = _CHECKPOINT_EPISODE_RE.fullmatch(entry.name)
            if ep_match is not None:
                episode = int(ep_match.group(1))
                key = (episode, entry.name, entry)
                if best_ep is None or (episode, entry.name) > (best_ep[0], best_ep[1]):
                    best_ep = key
                continue
            phase_match = _CHECKPOINT_PHASE_RE.fullmatch(entry.name)
            if phase_match is not None:
                phase_idx = int(phase_match.group(1))
                mtime_ns = entry.stat().st_mtime_ns
                key_phase = (phase_idx, mtime_ns, entry.name, entry)
                if best_phase is None or (phase_idx, mtime_ns, entry.name) > (
                    best_phase[0], best_phase[1], best_phase[2],
                ):
                    best_phase = key_phase
        if best_ep is not None and best_phase is not None:
            # WHY: Comparing checkpoint episode metadata protects auto-resume against
            # non-mtime-preserving copies (Drive "Make a copy", cp -r) where
            # alphabetical ordering makes older `policy_phase_*` newer than `policy_ep_*`,
            # as well as 1-second GCS mtime truncation ties.
            phase_progress = _read_checkpoint_progress(best_phase[3])
            if phase_progress is not None:
                phase_ep = phase_progress[0]
                if phase_ep > best_ep[0]:
                    return best_phase[3]
                if phase_ep < best_ep[0]:
                    return best_ep[2]
                # Equal episode count: prefer an episode checkpoint with newer phase progress
                # (e.g., an optimizer-only SIGTERM flush immediately after a phase transition).
                ep_progress = _read_checkpoint_progress(best_ep[2])
                if ep_progress is not None:
                    ep_key = (ep_progress[1], ep_progress[2], ep_progress[3])
                    phase_key = (phase_progress[1], phase_progress[2], phase_progress[3])
                    if ep_key > phase_key:
                        return best_ep[2]
                return best_phase[3]
            if best_phase[1] > best_ep[2].stat().st_mtime_ns:
                return best_phase[3]
            return best_ep[2]
        if best_ep is not None:
            return best_ep[2]
        if best_phase is not None:
            return best_phase[3]
    return None


def find_latest_eval_checkpoint(run_dir: Path) -> Path | None:
    """Return the newest checkpoint for evaluation, including `policy_final.pt`.

    Avoids selecting a stale `policy_final.pt` when a completed run was resumed
    with an expanded episode budget and produced newer `policy_ep_*` or
    `policy_phase_*` checkpoints.
    """
    latest = find_latest_checkpoint(run_dir)
    final_ckpt: Path | None = None
    for candidate in (run_dir / "checkpoints" / "policy_final.pt", run_dir / "policy_final.pt"):
        if candidate.is_file():
            final_ckpt = candidate
            break
    if final_ckpt is None:
        return latest
    if latest is None:
        return final_ckpt
    final_ep = _checkpoint_episode(final_ckpt)
    latest_ep = _checkpoint_episode(latest)
    if final_ep is not None and latest_ep is not None:
        return final_ckpt if final_ep >= latest_ep else latest
    return final_ckpt if final_ckpt.stat().st_mtime_ns >= latest.stat().st_mtime_ns else latest


def _load_train_rl_module(sdk_dir: Path | None = None) -> Any:
    """Import `mage_knight_sdk.cli.train_rl`, falling back to local `<sdk_dir>/src` before install."""
    try:
        return importlib.import_module("mage_knight_sdk.cli.train_rl")
    except ModuleNotFoundError as exc:
        if exc.name != "mage_knight_sdk" and not (exc.name or "").startswith("mage_knight_sdk."):
            raise
        src_dir = (sdk_dir if sdk_dir is not None else default_sdk_dir()) / "src"
        if not src_dir.is_dir():
            raise
        src_str = str(src_dir)
        inserted = src_str not in sys.path
        if inserted:
            sys.path.insert(0, src_str)
        try:
            return importlib.import_module("mage_knight_sdk.cli.train_rl")
        finally:
            if inserted and src_str in sys.path:
                sys.path.remove(src_str)


def parse_forwarded_train_rl_overrides(
    extra_args: Sequence[str],
    *,
    sdk_dir: Path | None = None,
) -> dict[str, Any]:
    """Parse forwarded `extra_args` with `train_rl._build_parser()` (single source of truth).

    Using `argparse.SUPPRESS` on the trainer's own parser ensures abbreviations
    (e.g. `--checkpoint-d`), mutually exclusive groups, and option types match
    `mage-knight-train-rl` identically, returning only options explicitly present
    in `extra_args`.
    """
    forwarded = list(extra_args)
    if forwarded and forwarded[0] == "--":
        forwarded = forwarded[1:]
    if not forwarded:
        return {}

    train_rl_mod = _load_train_rl_module(sdk_dir)
    trainer_parser = train_rl_mod._build_parser()
    # Set every option's default to SUPPRESS so the parsed Namespace records ONLY flags
    # actually supplied in `forwarded`.
    for action in trainer_parser._actions:
        if action.dest != "help":
            action.default = argparse.SUPPRESS

    try:
        parsed = trainer_parser.parse_args(forwarded)
    except SystemExit as exc:
        raise ValueError(
            f"Invalid forwarded mage-knight-train-rl arguments: {shlex.join(forwarded)}"
        ) from exc
    return vars(parsed)


def normalize_path(raw_path: str | Path) -> Path:
    """Expand `~` and resolve symlinks/`..` consistently even for non-existent paths."""
    return Path(raw_path).expanduser().resolve()


def resolve_checkpoint_dir(
    checkpoint_dir: str | None,
    run_name: str,
    *,
    resume_path: str | Path | None = None,
    allow_unmounted_drive: bool = False,
    drive_mount: Path = DEFAULT_DRIVE_MOUNT,
    sdk_dir: Path | None = None,
) -> Path:
    """Resolve the persistent run directory and guard against unmounted Google Drive paths.

    Resolution priority matches `train_rl._resolve_run_dir`:
    explicit `--checkpoint-dir` > `--resume` (walking up from `checkpoints/`) > default Drive run.
    """
    if checkpoint_dir is not None:
        normalized_target = normalize_path(checkpoint_dir)
    elif resume_path is not None:
        normalized_resume = normalize_path(resume_path)
        train_rl_mod = _load_train_rl_module(sdk_dir)
        normalized_target = normalize_path(
            train_rl_mod._resolve_run_dir(None, str(normalized_resume)),
        )
    else:
        cleaned_name = run_name.strip()
        if not cleaned_name or "/" in cleaned_name or "\\" in cleaned_name or cleaned_name in {".", ".."}:
            raise ValueError(f"Invalid --run-name {run_name!r}: must be a single directory name")
        normalized_target = normalize_path(drive_mount / DEFAULT_DRIVE_RUNS_SUBPATH / cleaned_name)

    normalized_drive_mount = normalize_path(drive_mount)
    normalized_drive_root = normalized_drive_mount.parent
    is_under_drive = (
        normalized_target == normalized_drive_root
        or normalized_drive_root in normalized_target.parents
    )
    # Check actual mount status (not just directory existence) so a leftover local folder
    # from a previous `--allow-unmounted-drive` run cannot silently bypass the guard.
    drive_is_mounted = normalized_drive_mount.is_dir() and (
        os.path.ismount(normalized_drive_mount)
        or os.path.ismount(normalized_drive_root)
    )
    if is_under_drive and not allow_unmounted_drive and not drive_is_mounted:
        raise RuntimeError(
            f"Google Drive does not appear to be mounted at {drive_mount}.\n"
            "Mount Drive first in a Colab cell:\n"
            "  from google.colab import drive\n"
            "  drive.mount('/content/drive')\n"
            "Or pass --checkpoint-dir <local_path> (or --allow-unmounted-drive)."
        )
    return normalized_target


def validate_gcs_uri(gcs_bucket: str) -> str:
    """Validate and normalize a `gs://bucket[/prefix]` URI."""
    uri = gcs_bucket.strip().rstrip("/")
    if not uri.startswith("gs://") or len(uri) <= len("gs://"):
        raise ValueError(
            f"Invalid --gcs-bucket {gcs_bucket!r}: expected a gs://bucket[/prefix] URI"
        )
    return uri


def resolve_gcs_tool(which: Callable[[str], str | None] = shutil.which) -> str:
    """Return `'gcloud'` or `'gsutil'` for GCS sync, raising if neither is installed."""
    if which("gcloud"):
        return "gcloud"
    if which("gsutil"):
        return "gsutil"
    raise RuntimeError(
        "--gcs-bucket requires either `gcloud` (`gcloud storage rsync`) or `gsutil` on PATH."
    )


def sync_from_gcs(
    gcs_bucket: str,
    local_dir: Path,
    *,
    tool: str | None = None,
    runner: Callable[..., Any] = subprocess.run,
) -> bool:
    """Pull existing checkpoints/logs from GCS into `local_dir` before auto-resume discovery.

    Preserves newer local Drive artifacts via `--skip-if-dest-has-newer-mtime` / `-u`
    so a stale GCS backup cannot overwrite newer local logs or checkpoints after a
    preemption that occurred before the final GCS push.

    Returns True if objects were synced, or False if the remote prefix does not exist yet.
    """
    uri = validate_gcs_uri(gcs_bucket)
    gcs_tool = tool if tool is not None else resolve_gcs_tool()
    local_dir.mkdir(parents=True, exist_ok=True)

    ls_cmd = (
        ["gcloud", "storage", "ls", uri]
        if gcs_tool == "gcloud"
        else ["gsutil", "ls", uri]
    )
    probe = runner(ls_cmd, check=False, capture_output=True, text=True)
    if probe.returncode != 0:
        stderr_lower = (probe.stderr or "").lower()
        if "matched no objects" in stderr_lower or "not found" in stderr_lower:
            print(f"GCS prefix {uri} has no existing objects yet — starting fresh.", flush=True)
            return False
        raise RuntimeError(
            f"Failed to probe GCS prefix {uri} via {gcs_tool} (exit {probe.returncode}): "
            f"{(probe.stderr or '').strip()}"
        )

    rsync_cmd = (
        [
            "gcloud", "storage", "rsync",
            "--recursive",
            "--skip-if-dest-has-newer-mtime",
            f"--exclude={_GCS_TMP_EXCLUDE_REGEX}",
            uri,
            str(local_dir),
        ]
        if gcs_tool == "gcloud"
        else ["gsutil", "-m", "rsync", "-r", "-u", "-x", _GCS_TMP_EXCLUDE_REGEX, uri, str(local_dir)]
    )
    print(f"Syncing existing artifacts from {uri} -> {local_dir}", flush=True)
    runner(rsync_cmd, check=True)
    return True


def sync_to_gcs(
    local_dir: Path,
    gcs_bucket: str,
    *,
    tool: str | None = None,
    runner: Callable[..., Any] = subprocess.run,
) -> None:
    """Push checkpoints/logs from `local_dir` to GCS, excluding orphan `.tmp` files."""
    uri = validate_gcs_uri(gcs_bucket)
    gcs_tool = tool if tool is not None else resolve_gcs_tool()
    if not local_dir.exists():
        return
    rsync_cmd = (
        ["gcloud", "storage", "rsync", "--recursive", f"--exclude={_GCS_TMP_EXCLUDE_REGEX}", str(local_dir), uri]
        if gcs_tool == "gcloud"
        else ["gsutil", "-m", "rsync", "-r", "-x", _GCS_TMP_EXCLUDE_REGEX, str(local_dir), uri]
    )
    print(f"Syncing artifacts from {local_dir} -> {uri}", flush=True)
    runner(rsync_cmd, check=True)


def resolve_train_rl_command(
    *,
    python_executable: str = sys.executable,
    which: Callable[[str], str | None] = shutil.which,
) -> list[str]:
    """Resolve the `mage-knight-train-rl` CLI entrypoint."""
    sibling = Path(python_executable).parent / "mage-knight-train-rl"
    if sibling.is_file():
        return [str(sibling)]
    found = which("mage-knight-train-rl")
    if found:
        return [found]
    return [python_executable, "-m", "mage_knight_sdk.cli.train_rl"]


def _strip_forwarded_option(
    forwarded: Sequence[str],
    option_name: str,
    *,
    sdk_dir: Path | None = None,
) -> list[str]:
    """Remove *option_name* (and its value, including unambiguous prefixes) from *forwarded*."""
    train_rl_mod = _load_train_rl_module(sdk_dir)
    trainer_parser = train_rl_mod._build_parser()
    other_opts = [
        opt
        for opt in trainer_parser._option_string_actions
        if opt.startswith("--") and opt != option_name
    ]

    def _matches(flag: str) -> bool:
        return (
            flag.startswith("--")
            and option_name.startswith(flag)
            and not any(other.startswith(flag) for other in other_opts)
        )

    cleaned: list[str] = []
    i = 0
    while i < len(forwarded):
        tok = forwarded[i]
        head, eq, _ = tok.partition("=")
        if _matches(head):
            i += 1 if eq else 2
            continue
        cleaned.append(tok)
        i += 1
    return cleaned


def build_train_rl_args(
    *,
    checkpoint_dir: Path,
    use_bf16: bool,
    scenario_id: str = DEFAULT_SCENARIO_ID,
    hero: str = DEFAULT_HERO,
    curriculum: str | None = DEFAULT_CURRICULUM,
    curriculum_plan: str | None = None,
    num_envs: int = DEFAULT_NUM_ENVS,
    rollout_steps: int = DEFAULT_ROLLOUT_STEPS,
    checkpoint_every: int = DEFAULT_CHECKPOINT_EVERY,
    device: str = "auto",
    use_ppo: bool = True,
    resume_path: Path | None = None,
    extra_args: Sequence[str] = (),
    extra_overrides: dict[str, Any] | None = None,
    sdk_dir: Path | None = None,
) -> list[str]:
    """Build the CLI argument list forwarded directly to `mage-knight-train-rl`.

    Launcher-resolved `--checkpoint-dir`, `--resume`, and `--bf16`/`--no-bf16`
    are appended last so normalized paths (with `~` expanded) and effective GPU
    gating always match what `colab_train.py` used for Drive checks, checkpoint
    discovery, and GCS sync — even when `extra_args` supplied raw or abbreviated
    options.
    """
    forwarded_extra = list(extra_args)
    if forwarded_extra and forwarded_extra[0] == "--":
        forwarded_extra = forwarded_extra[1:]

    overrides = (
        extra_overrides
        if extra_overrides is not None
        else parse_forwarded_train_rl_overrides(forwarded_extra, sdk_dir=sdk_dir)
    )
    if resume_path is not None and "init_weights" in overrides:
        # WHY: Auto-resume after preemption must not emit both --init-weights and
        # --resume (mutually exclusive in train_rl.py). Existing run checkpoints win.
        forwarded_extra = _strip_forwarded_option(
            forwarded_extra, "--init-weights", sdk_dir=sdk_dir,
        )

    args: list[str] = []
    if use_ppo and "ppo" not in overrides:
        args.append("--ppo")

    extra_has_curriculum = "curriculum" in overrides or "curriculum_plan" in overrides
    use_curriculum = False
    if curriculum_plan is not None:
        if not extra_has_curriculum:
            args.extend(["--curriculum-plan", curriculum_plan])
        use_curriculum = True
    elif curriculum is not None and curriculum.strip().lower() not in {"", "none"}:
        if not extra_has_curriculum:
            args.extend(["--curriculum", curriculum])
        use_curriculum = True
    elif extra_has_curriculum:
        use_curriculum = True

    if "scenario_id" not in overrides:
        args.extend(["--scenario-id", scenario_id])
    if "hero" not in overrides:
        args.extend(["--hero", hero])

    # train_rl.py requires --curriculum / --curriculum-plan whenever --num-envs or
    # --rollout-steps are passed.
    if use_curriculum:
        if "num_envs" not in overrides:
            args.extend(["--num-envs", str(num_envs)])
        if "rollout_steps" not in overrides:
            args.extend(["--rollout-steps", str(rollout_steps)])

    if "checkpoint_every" not in overrides:
        args.extend(["--checkpoint-every", str(checkpoint_every)])
    if "device" not in overrides:
        args.extend(["--device", device])

    # Default Colab launches to pure-neural training with KL early stopping unless
    # the caller explicitly overrides these flags in forwarded extra_args.
    if "combat_oracle" not in overrides:
        args.append("--no-combat-oracle")
    if "commerce_oracle" not in overrides:
        args.append("--no-commerce-oracle")
    if "target_kl" not in overrides:
        args.extend(["--target-kl", str(DEFAULT_TARGET_KL)])

    args.extend(forwarded_extra)

    # Append canonical launcher-resolved options last (argparse last-wins) so raw or
    # abbreviated flags in `forwarded_extra` (e.g. `--checkpoint-d ~/run`) cannot diverge
    # from the normalized directory/checkpoint used for discovery and GCS sync.
    args.extend(["--checkpoint-dir", str(normalize_path(checkpoint_dir))])
    args.append("--bf16" if use_bf16 else "--no-bf16")
    if resume_path is not None:
        args.extend(["--resume", str(normalize_path(resume_path))])
    return args


def _run_training_process(train_cmd: list[str]) -> int:
    """Execute `train_cmd`, forwarding SIGTERM so `finally:` GCS sync runs on preemption."""
    env = {**os.environ, "PYTHONUNBUFFERED": "1"}
    proc = subprocess.Popen(train_cmd, env=env)
    received_sigterm = False
    previous_handler = signal.getsignal(signal.SIGTERM)

    def _handle_sigterm(_signum: int, _frame: Any) -> None:
        nonlocal received_sigterm
        received_sigterm = True
        if proc.poll() is None:
            proc.terminate()

    signal.signal(signal.SIGTERM, _handle_sigterm)
    try:
        returncode = int(proc.wait())
        if received_sigterm and returncode in (0, 143, -signal.SIGTERM):
            return 143
        return returncode
    except KeyboardInterrupt:
        if proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=10)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait()
        raise
    finally:
        signal.signal(signal.SIGTERM, previous_handler)


def _build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description=(
            "Install prebuilt mk_python wheel + mage-knight-sdk (--no-deps) and launch "
            "mage-knight-train-rl with Colab GPU bf16 gating and Drive/GCS auto-resume."
        ),
    )
    parser.add_argument(
        "--wheel-url",
        default=None,
        help="URL or local path to the prebuilt mk_python wheel (default: rolling mk-python-latest release)",
    )
    parser.add_argument(
        "--sdk-dir",
        default=None,
        help="Path to packages/python-sdk for --no-deps install (default: auto-detected from script location)",
    )
    parser.add_argument(
        "--skip-install",
        action="store_true",
        help="Skip pip installing mk_python and mage-knight-sdk",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="Run preflight, GPU/bf16 detection, and auto-resume discovery without executing training",
    )

    parser.add_argument(
        "--run-name",
        default="default",
        help="Run folder name under /content/drive/MyDrive/mage-knight-rl/runs/ (ignored when --checkpoint-dir is set)",
    )
    parser.add_argument(
        "--checkpoint-dir",
        default=None,
        help="Persistent run directory for checkpoints, NDJSON logs, and TensorBoard events",
    )
    parser.add_argument(
        "--allow-unmounted-drive",
        action="store_true",
        help="Allow writing under /content/drive even when /content/drive/MyDrive is not mounted",
    )
    parser.add_argument(
        "--gcs-bucket",
        default=None,
        help="Optional GCS URI (gs://bucket/prefix) to pull before resume and push on exit",
    )
    parser.add_argument(
        "--resume",
        default=None,
        help="Explicit checkpoint path to resume from (overrides auto-resume discovery)",
    )
    parser.add_argument(
        "--no-auto-resume",
        action="store_true",
        help="Disable automatic discovery of the latest policy_ep_*.pt checkpoint",
    )

    parser.add_argument(
        "--device",
        default="auto",
        help="Torch device forwarded to mage-knight-train-rl (default: auto)",
    )
    parser.add_argument(
        "--bf16",
        action=argparse.BooleanOptionalAction,
        default=None,
        help=(
            "Override bfloat16 mixed precision: omit to auto-enable on L4/A100/H100 "
            "and auto-disable on T4/CPU; pass --bf16 to force or --no-bf16 to disable"
        ),
    )

    curriculum_group = parser.add_mutually_exclusive_group()
    curriculum_group.add_argument(
        "--curriculum",
        default=None,
        help=f"Built-in curriculum name (default: {DEFAULT_CURRICULUM}; pass 'none' to disable)",
    )
    curriculum_group.add_argument(
        "--curriculum-plan",
        default=None,
        help="Path to an adaptive curriculum JSON plan",
    )

    parser.add_argument(
        "--scenario-id",
        default=DEFAULT_SCENARIO_ID,
        help=f"Solo scenario ID forwarded to mage-knight-train-rl (default: {DEFAULT_SCENARIO_ID})",
    )
    parser.add_argument(
        "--hero",
        default=DEFAULT_HERO,
        help=f"Hero name or 'random' (default: {DEFAULT_HERO})",
    )
    parser.add_argument(
        "--num-envs",
        type=int,
        default=DEFAULT_NUM_ENVS,
        help=f"Parallel PyVecEnv environments (default: {DEFAULT_NUM_ENVS})",
    )
    parser.add_argument(
        "--rollout-steps",
        type=int,
        default=DEFAULT_ROLLOUT_STEPS,
        help=f"Fixed rollout horizon T per PPO update (default: {DEFAULT_ROLLOUT_STEPS})",
    )
    parser.add_argument(
        "--checkpoint-every",
        type=int,
        default=DEFAULT_CHECKPOINT_EVERY,
        help=f"Save checkpoint every N episodes (default: {DEFAULT_CHECKPOINT_EVERY})",
    )
    parser.add_argument(
        "--ppo",
        action=argparse.BooleanOptionalAction,
        default=True,
        help="Forward --ppo to mage-knight-train-rl (default: enabled)",
    )
    return parser


def main(argv: Sequence[str] | None = None) -> int:
    parser = _build_parser()
    args, extra_args = parser.parse_known_args(argv)
    if extra_args and extra_args[0] == "--":
        extra_args = extra_args[1:]

    if args.num_envs < 1:
        print("error: --num-envs must be >= 1", file=sys.stderr)
        return 2
    if args.rollout_steps < 1:
        print("error: --rollout-steps must be >= 1", file=sys.stderr)
        return 2
    if args.checkpoint_every < 0:
        print("error: --checkpoint-every must be >= 0", file=sys.stderr)
        return 2

    sdk_dir = Path(args.sdk_dir) if args.sdk_dir is not None else default_sdk_dir()
    wheel_url = args.wheel_url if args.wheel_url is not None else build_wheel_url()

    # Parse forwarded extra args with train_rl's own parser (single source of truth)
    # so abbreviations and overrides match mage-knight-train-rl identically.
    try:
        extra_overrides = parse_forwarded_train_rl_overrides(extra_args, sdk_dir=sdk_dir)
    except (ValueError, ImportError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2

    effective_checkpoint_dir_arg = extra_overrides.get("checkpoint_dir", args.checkpoint_dir)
    effective_explicit_resume = extra_overrides.get("resume", args.resume)
    effective_device = str(extra_overrides.get("device", args.device))
    effective_bf16_request = extra_overrides.get("bf16", args.bf16)

    if effective_explicit_resume is not None and "init_weights" in extra_overrides:
        print("error: --resume cannot be combined with --init-weights", file=sys.stderr)
        return 2

    try:
        checkpoint_dir = resolve_checkpoint_dir(
            effective_checkpoint_dir_arg,
            args.run_name,
            resume_path=effective_explicit_resume,
            allow_unmounted_drive=args.allow_unmounted_drive,
            sdk_dir=sdk_dir,
        )
        if args.gcs_bucket is not None:
            validate_gcs_uri(args.gcs_bucket)
            resolve_gcs_tool()
    except (ValueError, RuntimeError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2

    if not args.skip_install and not args.dry_run:
        try:
            install_dependencies(wheel_url, sdk_dir)
        except subprocess.CalledProcessError as exc:
            print(f"error: dependency installation failed (exit {exc.returncode})", file=sys.stderr)
            return exc.returncode or 1

    try:
        run_preflight_version_check()
    except RuntimeError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2

    if args.gcs_bucket is not None and not args.dry_run:
        try:
            sync_from_gcs(args.gcs_bucket, checkpoint_dir)
        except (RuntimeError, subprocess.CalledProcessError) as exc:
            print(f"error: GCS pull failed: {exc}", file=sys.stderr)
            return 1

    try:
        use_bf16, bf16_notice = detect_bf16_setting(
            effective_bf16_request, device=effective_device,
        )
    except RuntimeError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2
    print(bf16_notice, flush=True)

    resume_path: Path | None = None
    if effective_explicit_resume is not None:
        resume_path = normalize_path(effective_explicit_resume)
        print(f"Using explicit --resume checkpoint: {resume_path}", flush=True)
    elif not args.no_auto_resume:
        resume_path = find_latest_checkpoint(checkpoint_dir)
        if resume_path is not None:
            print(f"Auto-resuming from latest checkpoint: {resume_path}", flush=True)
            if "init_weights" in extra_overrides:
                print(
                    f"Existing run checkpoint takes precedence; ignoring --init-weights "
                    f"({extra_overrides['init_weights']})",
                    flush=True,
                )
        else:
            print(
                f"No existing policy_ep_*.pt or policy_phase_*.pt checkpoints found in {checkpoint_dir}; starting fresh.",
                flush=True,
            )

    effective_curriculum = args.curriculum
    if effective_curriculum is None and args.curriculum_plan is None:
        effective_curriculum = DEFAULT_CURRICULUM

    train_cmd = resolve_train_rl_command() + build_train_rl_args(
        checkpoint_dir=checkpoint_dir,
        use_bf16=use_bf16,
        scenario_id=args.scenario_id,
        hero=args.hero,
        curriculum=effective_curriculum,
        curriculum_plan=args.curriculum_plan,
        num_envs=args.num_envs,
        rollout_steps=args.rollout_steps,
        checkpoint_every=args.checkpoint_every,
        device=effective_device,
        use_ppo=args.ppo,
        resume_path=resume_path,
        extra_args=extra_args,
        extra_overrides=extra_overrides,
        sdk_dir=sdk_dir,
    )
    print(f"Command: {shlex.join(train_cmd)}", flush=True)

    if args.dry_run:
        return 0

    checkpoint_dir.mkdir(parents=True, exist_ok=True)
    exit_code = 0
    try:
        exit_code = _run_training_process(train_cmd)
    except KeyboardInterrupt:
        print("Training interrupted by user.", file=sys.stderr, flush=True)
        exit_code = 130
    finally:
        if args.gcs_bucket is not None:
            try:
                sync_to_gcs(checkpoint_dir, args.gcs_bucket)
            except (RuntimeError, subprocess.CalledProcessError) as exc:
                print(f"error: GCS push failed: {exc}", file=sys.stderr, flush=True)
                if exit_code == 0:
                    exit_code = 1
    return exit_code


if __name__ == "__main__":
    raise SystemExit(main())
