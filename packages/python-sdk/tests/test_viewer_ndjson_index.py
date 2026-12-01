"""Tests for replay viewer NDJSON event summarization."""
from __future__ import annotations

import sys
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[3]
SDK_SRC = REPO_ROOT / "packages/python-sdk/src"
if str(SDK_SRC) not in sys.path:
    sys.path.insert(0, str(SDK_SRC))

from mage_knight_sdk.viewer.ndjson_index import _summarize_events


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


if __name__ == "__main__":
    unittest.main()
