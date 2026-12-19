"""Tests for replay viewer NDJSON event summarization."""
from __future__ import annotations

import json
import sys
import tempfile
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[3]
SDK_SRC = REPO_ROOT / "packages/python-sdk/src"
if str(SDK_SRC) not in sys.path:
    sys.path.insert(0, str(SDK_SRC))

from mage_knight_sdk.sim.reporting import REPLAY_ARTIFACT_VERSION
from mage_knight_sdk.viewer.ndjson_index import (
    _summarize_events,
    build_ndjson_and_index,
    build_ndjson_from_message_log,
    read_slice,
    summarize_legal_action,
)
from mage_knight_sdk.viewer.states_index import build_states_ndjson, read_state_at_step


class TestSummarizeEvents(unittest.TestCase):
    def test_empty_events_returns_unknown(self) -> None:
        self.assertEqual(_summarize_events([]), {"type": "unknown"})

    def test_card_played_powered_and_sideways_dict(self) -> None:
        powered = _summarize_events([
            {
                "type": "cardPlayed",
                "player_id": "player_0",
                "card_id": "rage",
                "mode": "powered",
                "effect_description": "Attack 4",
                "mana_color": "red",
            }
        ])
        self.assertEqual(powered["type"], "cardPlayed")
        self.assertEqual(powered["cardId"], "rage")
        self.assertEqual(powered["as"], "powered")
        self.assertEqual(powered["manaColor"], "red")
        self.assertEqual(powered["description"], "Played Rage (powered by Red) — Attack 4")

        sideways = _summarize_events([
            {
                "type": "cardPlayed",
                "player_id": "player_0",
                "card_id": "march",
                "mode": {"sideways": "block"},
                "effect_description": "Block 3",
            }
        ])
        self.assertEqual(sideways["as"], {"sideways": "block"})
        self.assertEqual(sideways["description"], "Played March → Block 3")

    def test_choice_resolved_uses_chosen_description(self) -> None:
        res = _summarize_events([
            {
                "type": "choiceResolved",
                "player_id": "player_0",
                "choice_index": 0,
                "card_id": "concentration",
                "chosen_description": "Red Mana 1",
            }
        ])
        self.assertEqual(res["decision"], 0)
        self.assertEqual(res["description"], "Chose: Red Mana 1 (Concentration)")

    def test_combat_events_and_priority_selection(self) -> None:
        blk = _summarize_events([
            {
                "type": "blockDeclared",
                "player_id": "player_0",
                "enemy_id": "orc_war_beasts",
                "attack_index": 0,
                "block_used": 3,
                "required_block": 3,
                "success": True,
                "enemy_fully_blocked": True,
            }
        ])
        self.assertEqual(blk["type"], "blockDeclared")
        self.assertEqual(blk["target"], "orc_war_beasts")
        self.assertEqual(blk["description"], "Blocked Orc War Beasts (3/3 block — fully blocked)")

        # attackResolved outranks enemyDefeated / fameGained in same step
        atk = _summarize_events([
            {
                "type": "enemyDefeated",
                "player_id": "player_0",
                "enemy_id": "orc_war_beasts",
                "fame_gained": 3,
            },
            {
                "type": "attackResolved",
                "player_id": "player_0",
                "attack_type": "melee",
                "enemy_ids": ["orc_war_beasts"],
                "effective_attack": 5,
                "total_armor": 5,
                "defeated": True,
                "fame_gained": 3,
            },
        ])
        self.assertEqual(atk["type"], "attackResolved")
        self.assertEqual(
            atk["description"],
            "Attacked Orc War Beasts: 5 attack vs 5 armor — DEFEATED (+3 fame)",
        )

        dmg_hero = _summarize_events([
            {
                "type": "damageAssigned",
                "player_id": "player_0",
                "enemy_id": "prowlers",
                "attack_index": 0,
                "damage": 4,
                "wounds": 2,
            }
        ])
        self.assertEqual(dmg_hero["description"], "Took 4 damage from Prowlers (2 wounds)")

        dmg_unit = _summarize_events([
            {
                "type": "damageAssigned",
                "player_id": "player_0",
                "enemy_id": "cursed_hags",
                "attack_index": 0,
                "damage": 3,
                "target_unit_id": "peasants",
                "wounds": 2,
                "poison": True,
            }
        ])
        self.assertEqual(
            dmg_unit["description"],
            "Assigned 3 damage from Cursed Hags to Peasants (poisoned)",
        )

    def test_phase_summaries_and_enemy_defeated(self) -> None:
        skipped = _summarize_events([
            {
                "type": "combatPhaseEnded",
                "player_id": "player_0",
                "phase": "ranged_siege",
                "summary": "Skipped Ranged/Siege",
            },
            {
                "type": "combatPhaseChanged",
                "phase": "block",
            },
        ])
        self.assertEqual(skipped["type"], "combatPhaseEnded")
        self.assertEqual(skipped["description"], "Skipped Ranged/Siege")

        no_dmg = _summarize_events([
            {
                "type": "combatPhaseChanged",
                "phase": "assign_damage",
                "summary": "No unblocked damage",
            }
        ])
        self.assertEqual(no_dmg["description"], "— Assign Damage Phase — No unblocked damage")

        defeated = _summarize_events([
            {
                "type": "enemyDefeated",
                "player_id": "player_0",
                "enemy_id": "orc_war_beasts",
                "fame_gained": 3,
            }
        ])
        self.assertEqual(defeated["description"], "Defeated Orc War Beasts (+3 fame)")


class TestViewerV2Contract(unittest.TestCase):
    def _v2_fixture(self) -> dict:
        struct_action = {"PlayCardBasic": {"hand_index": 0, "card_id": "march"}}
        unit_action = "EndTurn"
        policy_info = {
            "chosen_index": 0,
            "chosen_action": struct_action,
            "entropy": 0.42,
            "actions": [
                {"action": struct_action, "prob": 0.75, "logit": -0.15},
                {"action": unit_action, "prob": 0.25, "logit": -1.25},
            ],
        }
        return {
            "artifact_version": REPLAY_ARTIFACT_VERSION,
            "run": {"seed": 42, "outcome": "ended", "steps": 3},
            "messageLog": [
                {
                    "player_id": "player_0",
                    "message_type": "state_update",
                    "payload": {
                        "events": [{"type": "gameStarted", "seed": 42, "hero": "arythea"}],
                        "state": {"round": 1, "gameEnded": False},
                    },
                },
                {
                    "player_id": "player_0",
                    "message_type": "state_update",
                    "payload": {
                        "events": [{"type": "cardPlayed", "player_id": "player_0", "card_id": "march", "mode": "basic"}],
                        "state": {"round": 1, "gameEnded": False},
                        "legal_actions": [struct_action, unit_action],
                        "chosen_action_index": 0,
                        "chosen_action": struct_action,
                    },
                    "policy_info": policy_info,
                },
                {
                    "player_id": "player_0",
                    "message_type": "state_update",
                    "payload": {
                        "events": [{"type": "turnEnded", "player_id": "player_0"}],
                        "state": {"round": 1, "gameEnded": False},
                        "legal_actions": [unit_action],
                        "chosen_action_index": 0,
                        "chosen_action": unit_action,
                    },
                },
                {
                    "player_id": "player_0",
                    "message_type": "state_update",
                    "payload": {
                        "events": [{"type": "fameGained", "player_id": "player_0", "amount": 2}],
                        "state": {"round": 1, "gameEnded": True},
                    },
                },
            ],
        }

    def test_summarize_legal_action_struct_unit_and_rejects_debug_strings(self) -> None:
        self.assertEqual(summarize_legal_action("EndTurn"), {"type": "EndTurn"})
        self.assertEqual(
            summarize_legal_action({"PlayCardBasic": {"hand_index": 0, "card_id": "march"}}),
            {"type": "PlayCardBasic", "detail": "hand_index=0, card_id=march"},
        )
        self.assertEqual(
            summarize_legal_action({"Move": {"target": {"q": 1, "r": -1}, "cost": 2}}),
            {"type": "Move", "detail": 'target={"q": 1, "r": -1}, cost=2'},
        )
        with self.assertRaises(ValueError):
            summarize_legal_action('PlayCardBasic { hand_index: 0, card_id: CardId("march") }')
        with self.assertRaises(ValueError):
            summarize_legal_action({"PlayCardBasic": None})

    def test_ijson_streams_v2_artifact_with_floats_and_preserves_policy_info(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            artifact_path = root / "v2.json"
            artifact_path.write_text(json.dumps(self._v2_fixture()), encoding="utf-8")

            ndjson_path = root / "v2.ndjson"
            idx_path = root / "v2.ndjson.idx"
            count = build_ndjson_from_message_log(artifact_path, ndjson_path, idx_path)
            self.assertEqual(count, 3)

            entries = read_slice(ndjson_path, idx_path, 0, 10)
            self.assertEqual(
                entries[0]["action"],
                {"type": "PlayCardBasic", "detail": "hand_index=0, card_id=march"},
            )
            self.assertEqual(entries[1]["action"], {"type": "EndTurn"})
            # Oracle / no-chosen_action frame falls back to event summarization
            self.assertEqual(entries[2]["action"]["type"], "fameGained")

            states_path = root / "v2.states.ndjson"
            states_idx = root / "v2.states.ndjson.idx"
            state_count = build_states_ndjson(artifact_path, states_path, states_idx)
            self.assertEqual(state_count, 4)

            step0_views = read_state_at_step(states_path, states_idx, 0)
            assert step0_views is not None
            pi = step0_views[0]["policy_info"]
            self.assertEqual(pi["entropy"], 0.42)
            self.assertEqual(pi["actions"][0]["prob"], 0.75)
            self.assertEqual(pi["actions"][0]["logit"], -0.15)
            self.assertIsInstance(pi["entropy"], float)
            self.assertIsInstance(pi["actions"][0]["prob"], float)
            self.assertIsInstance(pi["actions"][0]["logit"], float)

    def test_rejects_unversioned_and_legacy_debug_string_artifacts(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            # Unit-variant-only unversioned artifact must be rejected by version gate
            unversioned = root / "unversioned.json"
            unversioned.write_text(
                json.dumps(
                    {
                        "run": {"seed": 42, "outcome": "ended", "steps": 1},
                        "messageLog": [
                            {"player_id": "p0", "message_type": "state_update", "payload": {"state": {}}},
                            {
                                "player_id": "p0",
                                "message_type": "state_update",
                                "payload": {
                                    "state": {},
                                    "legal_actions": ["EndTurn"],
                                    "chosen_action": "EndTurn",
                                },
                            },
                        ],
                    }
                ),
                encoding="utf-8",
            )
            with self.assertRaises(ValueError):
                build_ndjson_from_message_log(unversioned, root / "u.ndjson", root / "u.idx")
            with self.assertRaises(ValueError):
                build_states_ndjson(unversioned, root / "u.states", root / "u.states.idx")

            # v2 envelope containing legacy Rust Debug string must also be rejected
            debug_artifact = self._v2_fixture()
            debug_artifact["messageLog"][1]["payload"]["chosen_action"] = (
                'PlayCardBasic { hand_index: 0, card_id: CardId("march") }'
            )
            debug_path = root / "debug.json"
            debug_path.write_text(json.dumps(debug_artifact), encoding="utf-8")
            with self.assertRaises(ValueError):
                build_ndjson_from_message_log(debug_path, root / "d.ndjson", root / "d.idx")
            with self.assertRaises(ValueError):
                build_states_ndjson(debug_path, root / "d.states", root / "d.states.idx")

            # actionTrace path normalizes wire LegalAction and rejects unversioned files
            trace_path = root / "trace.json"
            trace_path.write_text(
                json.dumps(
                    {
                        "artifact_version": REPLAY_ARTIFACT_VERSION,
                        "run": {"seed": 42, "outcome": "ended", "steps": 1},
                        "actionTrace": [
                            {
                                "step": 0,
                                "player_id": "player_0",
                                "action": {"SelectTactic": {"tactic_id": "rethink"}},
                                "source": "random",
                                "mode": "native",
                                "current_player_id": "player_0",
                            }
                        ],
                        "messageLog": [],
                    }
                ),
                encoding="utf-8",
            )
            self.assertEqual(build_ndjson_and_index(trace_path, root / "t.ndjson", root / "t.idx"), 1)
            trace_entries = read_slice(root / "t.ndjson", root / "t.idx", 0, 10)
            self.assertEqual(
                trace_entries[0]["action"],
                {"type": "SelectTactic", "detail": "tactic_id=rethink"},
            )


if __name__ == "__main__":
    unittest.main()
