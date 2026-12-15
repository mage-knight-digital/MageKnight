"""Detect replay vs artifact format and convert replays to full artifacts via mk-cli."""

from __future__ import annotations

import json
import os
import re
import subprocess
import tempfile
from pathlib import Path

from mage_knight_sdk.sim.reporting import OUTCOME_ENDED

OUTCOME_IN_PROGRESS = "in_progress"
OUTCOME_STUCK = "stuck"
OUTCOME_ERROR = "error"
SUCCESSFUL_REPLAY_OUTCOMES = frozenset({OUTCOME_ENDED, OUTCOME_IN_PROGRESS})

_RUN_OBJECT_PREFIX_RE = re.compile(
    r'\s*\{\s*(?:"artifact_version"\s*:\s*\d+\s*,\s*)?"run"\s*:\s*'
)


def read_artifact_outcome(artifact_path: Path) -> str | None:
    """Return run.outcome from an artifact JSON without loading messageLog into memory."""
    try:
        with open(artifact_path, "r", encoding="utf-8") as f:
            head = f.read(4096)
    except (OSError, UnicodeDecodeError):
        return None

    match = _RUN_OBJECT_PREFIX_RE.match(head)
    if match is not None:
        try:
            run_obj, _ = json.JSONDecoder().raw_decode(head, match.end())
        except json.JSONDecodeError:
            run_obj = None
        if isinstance(run_obj, dict):
            outcome = run_obj.get("outcome")
            return outcome if isinstance(outcome, str) else None

    try:
        import ijson
    except ImportError:
        try:
            with open(artifact_path, "r", encoding="utf-8") as f:
                data = json.load(f)
        except (OSError, json.JSONDecodeError):
            return None
        run_obj = data.get("run") if isinstance(data, dict) else None
        outcome = run_obj.get("outcome") if isinstance(run_obj, dict) else None
        return outcome if isinstance(outcome, str) else None

    try:
        with open(artifact_path, "rb") as f:
            for run_obj in ijson.items(f, "run"):
                if isinstance(run_obj, dict):
                    outcome = run_obj.get("outcome")
                    return outcome if isinstance(outcome, str) else None
    except (OSError, ijson.JSONError):
        return None
    return None


def is_valid_converted_artifact(artifact_path: Path) -> bool:
    """Return True if artifact_path exists and records a successful replay conversion outcome."""
    return read_artifact_outcome(artifact_path) in SUCCESSFUL_REPLAY_OUTCOMES


def detect_format(json_path: Path) -> str:
    """Read first 4KB of a JSON file and classify its format.

    Returns:
        "replay"           – has 'actions', no 'messageLog' (lightweight eval replay)
        "artifact"         – has 'actionTrace' (old full artifact)
        "artifact_no_trace" – has 'messageLog' but no 'actionTrace' (mk-cli artifact)
        "unknown"          – none of the above
    """
    with open(json_path, "r", encoding="utf-8") as f:
        head = f.read(4096)

    has_actions = '"actions"' in head
    has_action_trace = '"actionTrace"' in head
    has_message_log = '"messageLog"' in head

    if has_action_trace:
        return "artifact"
    if has_message_log:
        return "artifact_no_trace"
    if has_actions and not has_message_log:
        return "replay"
    return "unknown"


def find_mk_cli() -> Path | None:
    """Walk up from this package to monorepo root, look for mk-cli binary."""
    # viewer/ -> mage_knight_sdk/ -> src/ -> python-sdk/ -> packages/ -> MageKnight/
    d = Path(__file__).resolve().parent
    for _ in range(10):
        candidate_release = d / "packages" / "engine-rs" / "target" / "release" / "mk-cli"
        candidate_debug = d / "packages" / "engine-rs" / "target" / "debug" / "mk-cli"
        if candidate_release.is_file():
            return candidate_release
        if candidate_debug.is_file():
            return candidate_debug
        parent = d.parent
        if parent == d:
            break
        d = parent
    return None


def convert_replay_to_artifact(replay_path: Path, artifact_path: Path) -> bool:
    """Run mk-cli --replay <replay> --to-artifact <artifact>. Returns True on success.

    Writes to a sibling temporary file and atomically promotes it only when mk-cli
    exits 0 and records a non-failure run.outcome. Failed conversions leave no file
    at artifact_path or in its directory.
    """
    mk_cli = find_mk_cli()
    if mk_cli is None:
        return False

    artifact_path.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp_name = tempfile.mkstemp(
        dir=artifact_path.parent,
        prefix=f".{artifact_path.name}.",
        suffix=".tmp",
    )
    os.close(fd)
    tmp_path = Path(tmp_name)
    promoted = False

    try:
        result = subprocess.run(
            [str(mk_cli), "--replay", str(replay_path), "--to-artifact", str(tmp_path)],
            capture_output=True,
            text=True,
            timeout=120,
        )
        if result.returncode != 0:
            print(f"  mk-cli failed (exit {result.returncode}): {result.stderr.strip()}")
            return False
        if not tmp_path.is_file():
            return False
        outcome = read_artifact_outcome(tmp_path)
        if outcome not in SUCCESSFUL_REPLAY_OUTCOMES:
            print(f"  mk-cli produced non-success outcome {outcome!r} for {replay_path}")
            return False
        os.replace(tmp_path, artifact_path)
        promoted = True
        return True
    except subprocess.TimeoutExpired:
        print("  mk-cli timed out (120s)")
        return False
    except FileNotFoundError:
        print(f"  mk-cli not found at {mk_cli}")
        return False
    except OSError as exc:
        print(f"  mk-cli conversion failed: {exc}")
        return False
    finally:
        if not promoted:
            tmp_path.unlink(missing_ok=True)
            artifact_path.unlink(missing_ok=True)
