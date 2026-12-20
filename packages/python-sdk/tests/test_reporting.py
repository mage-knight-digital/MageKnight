"""Tests for reporting module."""
from __future__ import annotations

import json
import tempfile
import unittest
from pathlib import Path

from mage_knight_sdk.sim.reporting import (
    OUTCOME_ENDED,
    OUTCOME_INVARIANT_FAILURE,
    OUTCOME_MAX_STEPS,
    REPLAY_ARTIFACT_VERSION,
    ActionTraceEntry,
    MessageLogEntry,
    RunResult,
    RunSummary,
    build_replay_artifact,
    build_run_summary_record,
    build_state_update_frame,
    summarize,
    write_failure_artifact,
    write_run_summary,
)


class ReportingTest(unittest.TestCase):
    """Test reporting functions."""

    def test_build_run_summary_record_basic(self) -> None:
        """Test building summary record without state."""
        result = RunResult(
            run_index=0,
            seed=42,
            outcome="ended",
            steps=100,
            game_id="test-game",
            reason=None,
        )
        messages: list[MessageLogEntry] = []

        record = build_run_summary_record(result, messages)

        self.assertEqual(record["seed"], 42)
        self.assertEqual(record["run_index"], 0)
        self.assertEqual(record["outcome"], "ended")
        self.assertEqual(record["steps"], 100)
        self.assertEqual(record["game_id"], "test-game")
        self.assertEqual(record["fame_by_player"], {})
        self.assertEqual(record["max_fame"], 0)
        self.assertNotIn("reason", record)

    def test_build_run_summary_record_with_reason(self) -> None:
        """Test building summary record with failure reason."""
        result = RunResult(
            run_index=1,
            seed=43,
            outcome="max_steps",
            steps=10000,
            game_id="test-game-2",
            reason="Reached max steps without terminal state",
        )
        messages: list[MessageLogEntry] = []

        record = build_run_summary_record(result, messages)

        self.assertEqual(record["reason"], "Reached max steps without terminal state")

    def test_build_run_summary_record_with_fame(self) -> None:
        """Test building summary record with fame from state."""
        result = RunResult(
            run_index=0,
            seed=44,
            outcome="ended",
            steps=200,
            game_id="test-game-3",
        )
        messages = [
            MessageLogEntry(
                player_id="player1",
                message_type="state_update",
                payload={
                    "state": {
                        "players": [
                            {"id": "player1", "fame": 15},
                            {"id": "player2", "fame": 20},
                        ]
                    }
                },
            )
        ]

        record = build_run_summary_record(result, messages)

        self.assertEqual(record["fame_by_player"], {"player1": 15, "player2": 20})
        self.assertEqual(record["max_fame"], 20)

    def test_write_run_summary_creates_file(self) -> None:
        """Test that write_run_summary creates NDJSON file."""
        with tempfile.TemporaryDirectory() as tmpdir:
            result = RunResult(
                run_index=0,
                seed=45,
                outcome="ended",
                steps=50,
                game_id="test-game-4",
            )
            messages: list[MessageLogEntry] = []

            write_run_summary(tmpdir, result, messages)

            output_file = Path(tmpdir) / "run_summary.ndjson"
            self.assertTrue(output_file.exists())

            lines = output_file.read_text(encoding="utf-8").strip().split("\n")
            self.assertEqual(len(lines), 1)

            record = json.loads(lines[0])
            self.assertEqual(record["seed"], 45)

    def test_write_run_summary_appends_to_existing(self) -> None:
        """Test that write_run_summary appends to existing file."""
        with tempfile.TemporaryDirectory() as tmpdir:
            result1 = RunResult(
                run_index=0,
                seed=46,
                outcome="ended",
                steps=50,
                game_id="test-game-5",
            )
            result2 = RunResult(
                run_index=1,
                seed=47,
                outcome="ended",
                steps=60,
                game_id="test-game-6",
            )
            messages: list[MessageLogEntry] = []

            write_run_summary(tmpdir, result1, messages)
            write_run_summary(tmpdir, result2, messages)

            output_file = Path(tmpdir) / "run_summary.ndjson"
            lines = output_file.read_text(encoding="utf-8").strip().split("\n")
            self.assertEqual(len(lines), 2)

            records = [json.loads(line) for line in lines]
            self.assertEqual(records[0]["seed"], 46)
            self.assertEqual(records[1]["seed"], 47)

    def test_summarize_counts_outcomes(self) -> None:
        """Test that summarize aggregates native runner outcomes."""
        results = [
            RunResult(run_index=0, seed=1, outcome=OUTCOME_ENDED, steps=10, game_id="g1"),
            RunResult(run_index=1, seed=2, outcome=OUTCOME_MAX_STEPS, steps=100, game_id="g2"),
            RunResult(run_index=2, seed=3, outcome=OUTCOME_ENDED, steps=20, game_id="g3"),
            RunResult(
                run_index=3,
                seed=4,
                outcome=OUTCOME_INVARIANT_FAILURE,
                steps=5,
                game_id="g4",
                reason="boom",
            ),
        ]

        summary = summarize(results)

        self.assertEqual(
            summary,
            RunSummary(total_runs=4, ended=2, max_steps=1, invariant_failure=1),
        )

    def test_build_state_update_frame_and_replay_artifact_v2(self) -> None:
        """Test centralized v2 frame and envelope builders and ActionTraceEntry unit variants."""
        frame = build_state_update_frame(
            "player_0",
            [{"type": "turnEnded", "player_id": "player_0"}],
            {"round": 1},
            legal_actions=["EndTurn"],
            chosen_action_index=0,
            chosen_action="EndTurn",
            policy_info={"chosen_index": 0, "chosen_action": "EndTurn", "entropy": 0.0, "actions": []},
        )
        self.assertEqual(frame["player_id"], "player_0")
        self.assertEqual(frame["message_type"], "state_update")
        self.assertEqual(frame["payload"]["chosen_action"], "EndTurn")
        self.assertEqual(frame["policy_info"]["entropy"], 0.0)

        artifact = build_replay_artifact(
            {"seed": 42, "outcome": OUTCOME_ENDED, "steps": 1},
            [frame],
            extra={"hero": "arythea"},
        )
        self.assertEqual(artifact["artifact_version"], REPLAY_ARTIFACT_VERSION)
        self.assertEqual(list(artifact.keys())[:3], ["artifact_version", "run", "messageLog"])
        self.assertEqual(artifact["hero"], "arythea")

        with self.assertRaises(ValueError):
            build_replay_artifact({"seed": 1}, [], extra={"artifact_version": 1})

        with tempfile.TemporaryDirectory() as tmpdir:
            result = RunResult(
                run_index=0,
                seed=99,
                outcome=OUTCOME_INVARIANT_FAILURE,
                steps=1,
                game_id="native-99",
                reason="test",
            )
            trace = [
                ActionTraceEntry(
                    step=0,
                    player_id="player_0",
                    action="EndTurn",
                    source="random",
                    mode="native",
                    current_player_id="player_0",
                )
            ]
            msg = MessageLogEntry(**build_state_update_frame("player_0", [], {"round": 1}))
            out_path = write_failure_artifact(tmpdir, result, trace, [msg])
            written = json.loads(Path(out_path).read_text(encoding="utf-8"))
            self.assertEqual(written["artifact_version"], REPLAY_ARTIFACT_VERSION)
            self.assertEqual(written["actionTrace"][0]["action"], "EndTurn")


if __name__ == "__main__":
    unittest.main()
