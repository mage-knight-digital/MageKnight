"""Detect replay vs artifact format and convert replays to full artifacts via mk-cli."""

from __future__ import annotations

import json
import os
import subprocess
from pathlib import Path

from mage_knight_sdk.sim.hero_selection import ALL_HEROES
from mage_knight_sdk.sim.reporting import (
    OUTCOME_ENDED,
    OUTCOME_IN_PROGRESS,
    REPLAY_ARTIFACT_VERSION,
)

from .ndjson_index import cleanup_temp_paths, create_temp_sibling, read_artifact_version

SUCCESSFUL_REPLAY_OUTCOMES = frozenset({OUTCOME_ENDED, OUTCOME_IN_PROGRESS})
VALID_HEROES = frozenset(hero.lower() for hero in ALL_HEROES)


def read_replay_hero(replay_path: Path) -> str | None:
    """Read the top-level hero field from a lightweight replay JSON file."""
    try:
        with open(replay_path, "r", encoding="utf-8") as f:
            data = json.load(f)
    except (OSError, UnicodeDecodeError, json.JSONDecodeError):
        return None
    if not isinstance(data, dict):
        return None
    hero = data.get("hero")
    return hero if isinstance(hero, str) else None


def read_artifact_hero(artifact_path: Path) -> str | None:
    """Stream the hero field from frame 0's gameStarted event, if present."""
    import ijson

    try:
        with open(artifact_path, "rb") as f:
            for frame in ijson.items(f, "messageLog.item", use_float=True):
                if not isinstance(frame, dict):
                    return None
                payload = frame.get("payload")
                if not isinstance(payload, dict):
                    return None
                events = payload.get("events")
                if not isinstance(events, list):
                    return None
                for event in events:
                    if isinstance(event, dict) and event.get("type") == "gameStarted":
                        hero = event.get("hero")
                        return hero if isinstance(hero, str) else None
                return None
    except (OSError, ijson.JSONError):
        return None
    return None


def read_artifact_outcome(artifact_path: Path) -> str | None:
    """Stream run.outcome from an artifact JSON without loading messageLog into memory."""
    import ijson

    try:
        with open(artifact_path, "rb") as f:
            for run_obj in ijson.items(f, "run", use_float=True):
                if isinstance(run_obj, dict):
                    outcome = run_obj.get("outcome")
                    return outcome if isinstance(outcome, str) else None
                return None
    except (OSError, ijson.JSONError):
        return None
    return None


def is_valid_converted_artifact(
    artifact_path: Path, replay_path: Path | None = None
) -> bool:
    """Return True if artifact_path is artifact_version 2 with a successful conversion outcome.

    When replay_path is provided, also requires replay_path to declare a valid hero
    and artifact_path's frame-0 gameStarted hero to match it.
    """
    if (
        read_artifact_version(artifact_path) != REPLAY_ARTIFACT_VERSION
        or read_artifact_outcome(artifact_path) not in SUCCESSFUL_REPLAY_OUTCOMES
    ):
        return False
    if replay_path is not None:
        replay_hero = read_replay_hero(replay_path)
        if replay_hero is None or replay_hero.lower() not in VALID_HEROES:
            return False
        artifact_hero = read_artifact_hero(artifact_path)
        if artifact_hero is None or artifact_hero.lower() != replay_hero.lower():
            return False
    return True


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

    Validates the replay hero before invoking mk-cli, writes to a sibling temporary
    file, and atomically promotes it only when mk-cli exits 0, records a non-failure
    run.outcome, and matches the requested hero. Failed conversions leave any
    existing artifact at artifact_path untouched and clean up temporary files.
    """
    replay_hero = read_replay_hero(replay_path)
    if replay_hero is None or replay_hero.lower() not in VALID_HEROES:
        print(f"  Invalid or unknown hero {replay_hero!r} in replay {replay_path}")
        return False
    expected_hero = replay_hero.lower()

    mk_cli = find_mk_cli()
    if mk_cli is None:
        return False

    tmp_path = create_temp_sibling(artifact_path)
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
        artifact_hero = read_artifact_hero(tmp_path)
        if artifact_hero is None or artifact_hero.lower() != expected_hero:
            print(
                f"  mk-cli hero mismatch: expected {expected_hero!r}, "
                f"got {artifact_hero!r} for {replay_path}"
            )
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
            cleanup_temp_paths(tmp_path)
