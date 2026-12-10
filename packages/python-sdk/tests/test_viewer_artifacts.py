"""Tests for Python viewer handling of legacy debug-string and v2 LegalAction artifacts."""
from __future__ import annotations

import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

REPO_ROOT = Path(__file__).resolve().parents[3]
SDK_SRC = REPO_ROOT / "packages/python-sdk/src"
if str(SDK_SRC) not in sys.path:
    sys.path.insert(0, str(SDK_SRC))

from mage_knight_sdk.viewer.ndjson_index import build_ndjson_from_message_log, read_slice
from mage_knight_sdk.viewer.replay_converter import (
    ACTION_FORMAT_DEBUG_STRING,
    ACTION_FORMAT_LEGAL_ACTION,
    ACTION_FORMAT_NONE,
    detect_format,
    read_artifact_action_format,
)
from mage_knight_sdk.viewer.server import create_app
from mage_knight_sdk.viewer.states_index import (
    build_states_ndjson,
    read_state_at_step,
    read_states_action_format,
)


def _minimal_state() -> dict:
    return {
        "phase": "round",
        "roundPhase": "player_turns",
        "timeOfDay": "day",
        "round": 1,
        "currentPlayerId": "player_0",
        "turnOrder": ["player_0"],
        "players": [{"id": "player_0", "hero": "arythea"}],
        "map": {"hexes": {}, "tiles": []},
        "source": {"dice": []},
        "offers": {},
        "deckCounts": {},
        "combat": None,
    }


def _legacy_debug_artifact() -> dict:
    state = _minimal_state()
    return {
        "run": {"seed": 42, "outcome": "ended", "steps": 2, "run_index": 0, "game_id": "replay-42"},
        "messageLog": [
            {
                "player_id": "player_0",
                "message_type": "state_update",
                "payload": {
                    "events": [{"type": "gameStarted", "seed": 42, "hero": "arythea"}],
                    "state": state,
                },
            },
            {
                "player_id": "player_0",
                "message_type": "state_update",
                "payload": {
                    "events": [],
                    "state": state,
                    "legal_actions": [
                        'PlayCardBasic { hand_index: 0, card_id: CardId("march") }',
                        "EndTurn",
                    ],
                    "chosen_action_index": 0,
                    "chosen_action": 'PlayCardBasic { hand_index: 0, card_id: CardId("march") }',
                },
            },
            {
                "player_id": "player_0",
                "message_type": "state_update",
                "payload": {
                    "events": [{"type": "turnEnded", "player_id": "player_0"}],
                    "state": state,
                    "legal_actions": ["EndTurn"],
                    "chosen_action_index": 0,
                    "chosen_action": "EndTurn",
                },
            },
        ],
    }


def _v2_legal_action_artifact() -> dict:
    state = _minimal_state()
    return {
        "artifact_version": 2,
        "action_format": "legal_action",
        "run": {"seed": 42, "outcome": "ended", "steps": 2, "run_index": 0, "game_id": "replay-42"},
        "messageLog": [
            {
                "player_id": "player_0",
                "message_type": "state_update",
                "payload": {
                    "events": [{"type": "gameStarted", "seed": 42, "hero": "arythea"}],
                    "state": state,
                },
            },
            {
                "player_id": "player_0",
                "message_type": "state_update",
                "payload": {
                    "events": [],
                    "state": state,
                    "legal_actions": [
                        {"PlayCardBasic": {"hand_index": 0, "card_id": "march"}},
                        "EndTurn",
                    ],
                    "chosen_action_index": 0,
                    "chosen_action": {"PlayCardBasic": {"hand_index": 0, "card_id": "march"}},
                },
            },
            {
                "player_id": "player_0",
                "message_type": "state_update",
                "payload": {
                    "events": [],
                    "state": state,
                    "legal_actions": ["EndTurn"],
                    "chosen_action_index": 0,
                    "chosen_action": "EndTurn",
                },
            },
        ],
    }


class TestViewerArtifacts(unittest.TestCase):
    def test_detects_format_and_action_format_for_legacy_and_v2(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            legacy_path = root / "legacy.json"
            v2_path = root / "v2.json"
            v2_reordered_path = root / "v2_reordered.json"

            legacy_path.write_text(json.dumps(_legacy_debug_artifact()), encoding="utf-8")
            v2_path.write_text(json.dumps(_v2_legal_action_artifact()), encoding="utf-8")
            v2_reordered = {
                "run": _v2_legal_action_artifact()["run"],
                "messageLog": _v2_legal_action_artifact()["messageLog"],
                "action_format": ACTION_FORMAT_LEGAL_ACTION,
            }
            v2_reordered_path.write_text(json.dumps(v2_reordered), encoding="utf-8")

            # Also verify >1 MiB files with messageLog before action_format preserve action_format
            v2_large_reordered_path = root / "v2_large_reordered.json"
            large_state = _minimal_state()
            large_state["map"]["hexes"] = {
                f"{i},0": {"terrain": "plains"} for i in range(40000)
            }
            v2_large_reordered = {
                "run": _v2_legal_action_artifact()["run"],
                "messageLog": [
                    {
                        "player_id": "player_0",
                        "message_type": "state_update",
                        "payload": {"events": [], "state": large_state},
                    }
                ],
                "action_format": ACTION_FORMAT_LEGAL_ACTION,
            }
            v2_large_reordered_path.write_text(json.dumps(v2_large_reordered), encoding="utf-8")
            self.assertGreater(v2_large_reordered_path.stat().st_size, 1_048_576)

            non_string_format_path = root / "non_string_format.json"
            non_string_format_path.write_text(
                json.dumps({
                    "run": _v2_legal_action_artifact()["run"],
                    "messageLog": [],
                    "action_format": 2,
                }),
                encoding="utf-8",
            )

            self.assertEqual(detect_format(legacy_path), "artifact_no_trace")
            self.assertEqual(detect_format(v2_path), "artifact_no_trace")
            self.assertIsNone(read_artifact_action_format(legacy_path))
            self.assertIsNone(read_artifact_action_format(non_string_format_path))
            self.assertEqual(read_artifact_action_format(v2_path), ACTION_FORMAT_LEGAL_ACTION)
            self.assertEqual(read_artifact_action_format(v2_reordered_path), ACTION_FORMAT_LEGAL_ACTION)
            self.assertEqual(read_artifact_action_format(v2_large_reordered_path), ACTION_FORMAT_LEGAL_ACTION)

    def test_indexes_legacy_debug_string_artifact_without_guessing(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            artifact_path = root / "legacy.json"
            ndjson_path = root / "legacy.json.ndjson"
            index_path = root / "legacy.json.ndjson.idx"
            states_path = root / "legacy.json.states.ndjson"
            states_idx_path = root / "legacy.json.states.ndjson.idx"

            artifact_path.write_text(json.dumps(_legacy_debug_artifact()), encoding="utf-8")

            count = build_ndjson_from_message_log(artifact_path, ndjson_path, index_path)
            self.assertEqual(count, 2)
            entries = read_slice(ndjson_path, index_path, 0, 10)
            self.assertEqual(
                entries[0]["action"],
                {
                    "type": "display_only",
                    "description": 'PlayCardBasic { hand_index: 0, card_id: CardId("march") }',
                },
            )
            self.assertEqual(entries[1]["action"]["type"], "turnEnded")

            states_count = build_states_ndjson(artifact_path, states_path, states_idx_path)
            self.assertEqual(states_count, 3)
            self.assertEqual(read_states_action_format(states_idx_path), ACTION_FORMAT_DEBUG_STRING)
            step0 = read_state_at_step(states_path, states_idx_path, 0)
            self.assertIsNotNone(step0)
            self.assertEqual(
                step0[0]["payload"]["chosen_action"],
                'PlayCardBasic { hand_index: 0, card_id: CardId("march") }',
            )

    def test_indexes_v2_legal_action_artifact_and_serves_both_via_flask(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            legacy_path = root / "legacy.json"
            v2_path = root / "v2.json"
            unit_only_unmarked_path = root / "unit_unmarked.json"

            legacy_path.write_text(json.dumps(_legacy_debug_artifact()), encoding="utf-8")
            v2_path.write_text(json.dumps(_v2_legal_action_artifact()), encoding="utf-8")
            unit_only_unmarked = {
                "run": {"seed": 7, "outcome": "ended", "steps": 1},
                "messageLog": [
                    {
                        "player_id": "player_0",
                        "message_type": "state_update",
                        "payload": {"events": [], "state": _minimal_state()},
                    },
                    {
                        "player_id": "player_0",
                        "message_type": "state_update",
                        "payload": {
                            "events": [],
                            "state": _minimal_state(),
                            "legal_actions": ["EndTurn"],
                            "chosen_action_index": 0,
                            "chosen_action": "EndTurn",
                        },
                    },
                ],
            }
            unit_only_unmarked_path.write_text(json.dumps(unit_only_unmarked), encoding="utf-8")

            # Build both states and action indices for unit-only unmarked artifact to confirm it stays display_only
            u_ndjson = root / "unit_unmarked.json.ndjson"
            u_ndjson_idx = root / "unit_unmarked.json.ndjson.idx"
            u_states = root / "unit_unmarked.json.states.ndjson"
            u_states_idx = root / "unit_unmarked.json.states.ndjson.idx"
            build_ndjson_from_message_log(unit_only_unmarked_path, u_ndjson, u_ndjson_idx)
            u_entries = read_slice(u_ndjson, u_ndjson_idx, 0, 10)
            self.assertEqual(
                u_entries[0]["action"],
                {"type": "display_only", "description": "EndTurn"},
            )

            # Multi-key dict in v2 chosen_action falls back to display_only instead of mis-parsing
            multi_key_path = root / "multi_key.json"
            multi_key_path.write_text(
                json.dumps({
                    "artifact_version": 2,
                    "action_format": ACTION_FORMAT_LEGAL_ACTION,
                    "run": {"seed": 8, "outcome": "ended", "steps": 1},
                    "messageLog": [
                        {
                            "player_id": "player_0",
                            "message_type": "state_update",
                            "payload": {"events": [], "state": _minimal_state()},
                        },
                        {
                            "player_id": "player_0",
                            "message_type": "state_update",
                            "payload": {
                                "events": [],
                                "state": _minimal_state(),
                                "chosen_action": {"A": 1, "B": 2},
                            },
                        },
                    ],
                }),
                encoding="utf-8",
            )
            mk_ndjson = root / "multi_key.json.ndjson"
            mk_ndjson_idx = root / "multi_key.json.ndjson.idx"
            build_ndjson_from_message_log(multi_key_path, mk_ndjson, mk_ndjson_idx)
            mk_entries = read_slice(mk_ndjson, mk_ndjson_idx, 0, 10)
            self.assertEqual(
                mk_entries[0]["action"],
                {"type": "display_only", "description": '{"A": 1, "B": 2}'},
            )
            build_states_ndjson(unit_only_unmarked_path, u_states, u_states_idx)
            self.assertEqual(read_states_action_format(u_states_idx), ACTION_FORMAT_DEBUG_STRING)
            self.assertIsNone(read_states_action_format(root / "missing.states.ndjson.idx"))

            # Build indices for an artifact without any action fields
            no_actions_path = root / "no_actions.json"
            no_actions_path.write_text(
                json.dumps({
                    "run": {"seed": 9, "outcome": "ended", "steps": 1},
                    "messageLog": [
                        {
                            "player_id": "player_0",
                            "message_type": "state_update",
                            "payload": {"events": [], "state": _minimal_state()},
                        }
                    ],
                }),
                encoding="utf-8",
            )
            na_states = root / "no_actions.json.states.ndjson"
            na_states_idx = root / "no_actions.json.states.ndjson.idx"
            build_states_ndjson(no_actions_path, na_states, na_states_idx)
            self.assertEqual(read_states_action_format(na_states_idx), ACTION_FORMAT_NONE)

            # Pre-build v2 & legacy indices and verify Flask API endpoints serve both cleanly
            for p in (legacy_path, v2_path):
                build_ndjson_from_message_log(
                    p,
                    p.with_suffix(".json.ndjson"),
                    p.with_suffix(".json.ndjson.idx"),
                )
                build_states_ndjson(
                    p,
                    p.with_suffix(".json.states.ndjson"),
                    p.with_suffix(".json.states.ndjson.idx"),
                )

            app = create_app(root)
            client = app.test_client()

            v2_entries_resp = client.get("/api/artifacts/v2.json/entries?offset=0&limit=10")
            self.assertEqual(v2_entries_resp.status_code, 200)
            v2_entries = v2_entries_resp.get_json()["entries"]
            self.assertEqual(
                v2_entries[0]["action"],
                {"type": "PlayCardBasic", "detail": 'card_id="march", hand_index=0'},
            )
            self.assertEqual(v2_entries[1]["action"], {"type": "EndTurn"})

            v2_state_resp = client.get("/api/artifacts/v2.json/state?step=0")
            self.assertEqual(v2_state_resp.status_code, 200)
            v2_state_data = v2_state_resp.get_json()
            self.assertEqual(v2_state_data["action_format"], ACTION_FORMAT_LEGAL_ACTION)
            self.assertEqual(
                v2_state_data["updates"][0]["payload"]["chosen_action"],
                {"PlayCardBasic": {"hand_index": 0, "card_id": "march"}},
            )

            legacy_state_resp = client.get("/api/artifacts/legacy.json/state?step=0")
            self.assertEqual(legacy_state_resp.status_code, 200)
            legacy_state_data = legacy_state_resp.get_json()
            self.assertEqual(legacy_state_data["action_format"], ACTION_FORMAT_DEBUG_STRING)
            self.assertEqual(
                legacy_state_data["updates"][0]["payload"]["chosen_action"],
                'PlayCardBasic { hand_index: 0, card_id: CardId("march") }',
            )

    def test_read_states_action_format_returns_none_if_index_unlinked_at_open(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            artifact_path = root / "race.json"
            states_path = root / "race.json.states.ndjson"
            states_idx_path = root / "race.json.states.ndjson.idx"
            artifact_path.write_text(json.dumps(_v2_legal_action_artifact()), encoding="utf-8")
            build_states_ndjson(artifact_path, states_path, states_idx_path)
            self.assertTrue(states_idx_path.exists())

            real_open = open
            unlinked = False

            def racing_open(file, *args, **kwargs):
                nonlocal unlinked
                if Path(file) == states_idx_path and not unlinked:
                    unlinked = True
                    states_idx_path.unlink()
                return real_open(file, *args, **kwargs)

            with patch("builtins.open", side_effect=racing_open):
                self.assertIsNone(read_states_action_format(states_idx_path))
            self.assertTrue(unlinked)


if __name__ == "__main__":
    unittest.main()
