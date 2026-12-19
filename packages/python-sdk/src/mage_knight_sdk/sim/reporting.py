from __future__ import annotations

import json
from dataclasses import dataclass, asdict
from datetime import UTC, datetime
from pathlib import Path
from typing import Any


REPLAY_ARTIFACT_VERSION = 2

OUTCOME_ENDED = "ended"
OUTCOME_IN_PROGRESS = "in_progress"
OUTCOME_MAX_STEPS = "max_steps"
OUTCOME_INVARIANT_FAILURE = "invariant_failure"


@dataclass(frozen=True)
class ActionTraceEntry:
    step: int
    player_id: str
    action: str | dict[str, Any]
    source: str
    mode: str
    current_player_id: str


@dataclass(frozen=True)
class MessageLogEntry:
    player_id: str
    message_type: str
    payload: dict[str, Any]


@dataclass(frozen=True)
class RunResult:
    run_index: int
    seed: int
    outcome: str
    steps: int
    game_id: str
    reason: str | None = None
    timeout_debug: dict[str, Any] | None = None
    failure_artifact_path: str | None = None


@dataclass(frozen=True)
class RunSummary:
    total_runs: int
    ended: int
    max_steps: int
    invariant_failure: int


def summarize(results: list[RunResult]) -> RunSummary:
    counts = {
        OUTCOME_ENDED: 0,
        OUTCOME_MAX_STEPS: 0,
        OUTCOME_INVARIANT_FAILURE: 0,
    }
    for result in results:
        counts[result.outcome] = counts.get(result.outcome, 0) + 1

    return RunSummary(
        total_runs=len(results),
        ended=counts[OUTCOME_ENDED],
        max_steps=counts[OUTCOME_MAX_STEPS],
        invariant_failure=counts[OUTCOME_INVARIANT_FAILURE],
    )


def _extract_fame_from_state(state: dict[str, Any]) -> dict[str, int]:
    """Extract {player_id: fame} from game state."""
    out: dict[str, int] = {}
    for p in state.get("players") or []:
        if isinstance(p, dict):
            pid = p.get("id")
            fame = p.get("fame")
            if pid is not None and isinstance(fame, (int, float)):
                out[str(pid)] = int(fame)
    return out


def _last_state_from_messages(message_log: list[MessageLogEntry]) -> dict[str, Any] | None:
    """Get the last state from message log (from last state_update)."""
    for entry in reversed(message_log):
        payload = getattr(entry, "payload", None) or {}
        if isinstance(payload, dict) and "state" in payload:
            state = payload.get("state")
            if isinstance(state, dict):
                return state
    return None


def build_run_summary_record(
    run_result: RunResult,
    message_log: list[MessageLogEntry],
    *,
    git_sha: str | None = None,
) -> dict[str, Any]:
    """
    Build a summary record dict for a single run.

    Args:
        run_result: Result metadata from the run
        message_log: Messages received during the run
        git_sha: Optional git commit hash to tag the record with

    Returns:
        Summary record dict (ready for NDJSON serialization)
    """
    state = _last_state_from_messages(message_log)
    fame_by_player = _extract_fame_from_state(state) if state else {}
    max_fame = max(fame_by_player.values(), default=0)
    record = {
        "seed": run_result.seed,
        "run_index": run_result.run_index,
        "outcome": run_result.outcome,
        "steps": run_result.steps,
        "game_id": run_result.game_id,
        "fame_by_player": fame_by_player,
        "max_fame": max_fame,
    }
    if run_result.reason is not None:
        record["reason"] = run_result.reason
    if git_sha is not None:
        record["git_sha"] = git_sha
    return record


def write_run_summary(
    output_dir: str,
    run_result: RunResult,
    message_log: list[MessageLogEntry],
    *,
    git_sha: str | None = None,
) -> None:
    """Append one NDJSON line for every run (all outcomes). Enables fame analysis across all runs."""
    record = build_run_summary_record(run_result, message_log, git_sha=git_sha)
    target = Path(output_dir) / "run_summary.ndjson"
    target.parent.mkdir(parents=True, exist_ok=True)
    with open(target, "a", encoding="utf-8") as f:
        f.write(json.dumps(record, sort_keys=True) + "\n")


def build_state_update_frame(
    player_id: str,
    events: list[dict[str, Any]],
    state: dict[str, Any],
    *,
    legal_actions: list[str | dict[str, Any]] | None = None,
    chosen_action_index: int | None = None,
    chosen_action: str | dict[str, Any] | None = None,
    policy_info: dict[str, Any] | None = None,
) -> dict[str, Any]:
    """Build a canonical v2 state_update frame dict."""
    payload: dict[str, Any] = {"events": events, "state": state}
    if legal_actions is not None:
        payload["legal_actions"] = legal_actions
    if chosen_action_index is not None:
        payload["chosen_action_index"] = chosen_action_index
    if chosen_action is not None:
        payload["chosen_action"] = chosen_action
    frame: dict[str, Any] = {
        "player_id": player_id,
        "message_type": "state_update",
        "payload": payload,
    }
    if policy_info is not None:
        frame["policy_info"] = policy_info
    return frame


def build_replay_artifact(
    run: dict[str, Any],
    message_log: list[dict[str, Any]],
    *,
    action_trace: list[dict[str, Any]] | None = None,
    timeout_debug: dict[str, Any] | None = None,
    extra: dict[str, Any] | None = None,
) -> dict[str, Any]:
    """Build a canonical v2 replay artifact envelope with artifact_version first."""
    artifact: dict[str, Any] = {
        "artifact_version": REPLAY_ARTIFACT_VERSION,
        "run": run,
        "messageLog": message_log,
    }
    if action_trace is not None:
        artifact["actionTrace"] = action_trace
    if timeout_debug is not None:
        artifact["timeoutDebug"] = timeout_debug
    if extra:
        for key, value in extra.items():
            if key in ("artifact_version", "run", "messageLog"):
                raise ValueError(f"Cannot override reserved artifact key {key!r}")
            artifact[key] = value
    return artifact


def write_failure_artifact(
    output_dir: str,
    run_result: RunResult,
    action_trace: list[ActionTraceEntry],
    message_log: list[MessageLogEntry],
) -> str:
    timestamp = datetime.now(UTC).strftime("%Y%m%dT%H%M%SZ")
    target_dir = Path(output_dir)
    target_dir.mkdir(parents=True, exist_ok=True)

    path = target_dir / f"run_{run_result.run_index}_seed_{run_result.seed}_{timestamp}.json"
    payload = build_replay_artifact(
        asdict(run_result),
        [asdict(entry) for entry in message_log],
        action_trace=[asdict(entry) for entry in action_trace],
        timeout_debug=run_result.timeout_debug,
    )
    path.write_text(json.dumps(payload, indent=2, sort_keys=True), encoding="utf-8")
    return str(path)
