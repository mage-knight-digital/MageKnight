"""Tests for RL vocabularies and feature dataclasses."""
from __future__ import annotations

import unittest

import numpy as np

from mage_knight_sdk.sim.rl.features import (
    ACTION_SCALAR_DIM,
    COMBAT_ENEMY_SCALAR_DIM,
    HEX_SCALAR_DIM,
    MAP_ENEMY_SCALAR_DIM,
    SITE_SCALAR_DIM,
    STATE_SCALAR_DIM,
    UNIT_SCALAR_DIM,
)
from mage_knight_sdk.sim.rl.vocabularies import (
    ACTION_TYPE_VOCAB,
    CARD_VOCAB,
    ENEMY_VOCAB,
    MODE_VOCAB,
    SITE_VOCAB,
    SKILL_VOCAB,
    SOURCE_VOCAB,
    TERRAIN_VOCAB,
    UNIT_VOCAB,
    _build_vocab,
)


# ---------------------------------------------------------------------------
# Vocabulary tests
# ---------------------------------------------------------------------------


class VocabularyTest(unittest.TestCase):
    def test_build_vocab_size(self) -> None:
        vocab = _build_vocab("test", ("a", "b", "c"))
        self.assertEqual(vocab.size, 4)  # 3 + 1 for <UNK>

    def test_encode_known(self) -> None:
        vocab = _build_vocab("test", ("a", "b", "c"))
        self.assertEqual(vocab.encode("a"), 1)
        self.assertEqual(vocab.encode("b"), 2)
        self.assertEqual(vocab.encode("c"), 3)

    def test_encode_unknown_returns_zero(self) -> None:
        vocab = _build_vocab("test", ("a", "b"))
        self.assertEqual(vocab.encode("unknown_value"), 0)

    def test_contains(self) -> None:
        vocab = _build_vocab("test", ("a", "b"))
        self.assertIn("a", vocab)
        self.assertNotIn("z", vocab)


class CardVocabTest(unittest.TestCase):
    def test_known_cards(self) -> None:
        self.assertGreater(CARD_VOCAB.encode("march"), 0)
        self.assertGreater(CARD_VOCAB.encode("rage"), 0)
        self.assertGreater(CARD_VOCAB.encode("wound"), 0)
        self.assertGreater(CARD_VOCAB.encode("fireball"), 0)

    def test_unknown_card(self) -> None:
        self.assertEqual(CARD_VOCAB.encode("nonexistent_card"), 0)

    def test_size_reasonable(self) -> None:
        self.assertGreater(CARD_VOCAB.size, 100)
        self.assertLess(CARD_VOCAB.size, 200)


class UnitVocabTest(unittest.TestCase):
    def test_known_units(self) -> None:
        self.assertGreater(UNIT_VOCAB.encode("peasants"), 0)
        self.assertGreater(UNIT_VOCAB.encode("foresters"), 0)
        self.assertGreater(UNIT_VOCAB.encode("fire_mages"), 0)


class EnemyVocabTest(unittest.TestCase):
    def test_known_enemies(self) -> None:
        self.assertGreater(ENEMY_VOCAB.encode("diggers"), 0)
        self.assertGreater(ENEMY_VOCAB.encode("fire_dragon"), 0)


class ActionTypeVocabTest(unittest.TestCase):
    def test_known_action_types(self) -> None:
        self.assertGreater(ACTION_TYPE_VOCAB.encode("PLAY_CARD"), 0)
        self.assertGreater(ACTION_TYPE_VOCAB.encode("MOVE"), 0)
        self.assertGreater(ACTION_TYPE_VOCAB.encode("END_TURN"), 0)
        self.assertGreater(ACTION_TYPE_VOCAB.encode("USE_FACTION_TOKEN"), 0)
        self.assertGreater(ACTION_TYPE_VOCAB.encode("DISCARD_FACTION_TOKEN_FOR_BONUS"), 0)


class ModeVocabTest(unittest.TestCase):
    def test_known_modes(self) -> None:
        self.assertGreater(MODE_VOCAB.encode("normal_turn"), 0)
        self.assertGreater(MODE_VOCAB.encode("combat"), 0)


class SourceVocabTest(unittest.TestCase):
    def test_known_sources(self) -> None:
        self.assertGreater(SOURCE_VOCAB.encode("normal.play_card.basic"), 0)
        self.assertGreater(SOURCE_VOCAB.encode("normal.move"), 0)
        self.assertGreater(SOURCE_VOCAB.encode("turn.undo"), 0)
        self.assertGreater(SOURCE_VOCAB.encode("combat.faction_tokens.activate"), 0)
        self.assertGreater(SOURCE_VOCAB.encode("normal.faction_tokens.activate"), 0)
        self.assertGreater(SOURCE_VOCAB.encode("normal.faction_tokens.discard_fame"), 0)
        self.assertGreater(SOURCE_VOCAB.encode("normal.faction_tokens.discard_influence"), 0)


class SiteVocabTest(unittest.TestCase):
    def test_known_sites(self) -> None:
        self.assertGreater(SITE_VOCAB.encode("village"), 0)
        self.assertGreater(SITE_VOCAB.encode("dungeon"), 0)


class TerrainVocabTest(unittest.TestCase):
    def test_known_terrains(self) -> None:
        self.assertGreater(TERRAIN_VOCAB.encode("plains"), 0)
        self.assertGreater(TERRAIN_VOCAB.encode("forest"), 0)
        self.assertGreater(TERRAIN_VOCAB.encode("mountain"), 0)
        self.assertGreater(TERRAIN_VOCAB.encode("ocean"), 0)

    def test_size(self) -> None:
        self.assertEqual(TERRAIN_VOCAB.size, 10)  # 9 terrains + UNK


class SkillVocabTest(unittest.TestCase):
    def test_known_skills(self) -> None:
        self.assertGreater(SKILL_VOCAB.encode("arythea_dark_paths"), 0)
        self.assertGreater(SKILL_VOCAB.encode("tovak_double_time"), 0)
        self.assertGreater(SKILL_VOCAB.encode("braevalar_shapeshift"), 0)

    def test_size(self) -> None:
        self.assertEqual(SKILL_VOCAB.size, 71)  # 70 skills + UNK


# ---------------------------------------------------------------------------
# Cross-validation: Python vocab sizes must match Rust vocab sizes
# ---------------------------------------------------------------------------

class VocabSyncWithRustTest(unittest.TestCase):
    """Ensure Python vocabulary sizes match the Rust encoder's vocab sizes."""

    def test_all_vocab_sizes_match_rust(self) -> None:
        from mk_python import get_vocab_sizes

        rust_sizes = get_vocab_sizes()
        self.assertEqual(list(rust_sizes), sorted(rust_sizes))
        python_vocabs = {
            "card": CARD_VOCAB,
            "unit": UNIT_VOCAB,
            "enemy": ENEMY_VOCAB,
            "action_type": ACTION_TYPE_VOCAB,
            "mode": MODE_VOCAB,
            "source": SOURCE_VOCAB,
            "site": SITE_VOCAB,
            "terrain": TERRAIN_VOCAB,
            "skill": SKILL_VOCAB,
        }
        for name, rust_size in rust_sizes.items():
            py_vocab = python_vocabs[name]
            self.assertEqual(
                py_vocab.size,
                rust_size,
                f"{name} vocab: Python size {py_vocab.size} != Rust size {rust_size}",
            )

    def test_all_vocab_indices_and_round_trips_match_rust(self) -> None:
        from mk_python import get_vocabularies

        rust_vocabs = get_vocabularies()
        self.assertEqual(list(rust_vocabs), sorted(rust_vocabs))
        python_vocabs = {
            "card": CARD_VOCAB,
            "unit": UNIT_VOCAB,
            "enemy": ENEMY_VOCAB,
            "action_type": ACTION_TYPE_VOCAB,
            "mode": MODE_VOCAB,
            "source": SOURCE_VOCAB,
            "site": SITE_VOCAB,
            "terrain": TERRAIN_VOCAB,
            "skill": SKILL_VOCAB,
        }
        self.assertEqual(rust_vocabs.keys(), python_vocabs.keys())
        for name, values in rust_vocabs.items():
            vocab = python_vocabs[name]
            self.assertEqual(vocab.size, len(values) + 1, name)
            self.assertIsNone(vocab.decode(0), name)
            self.assertIsNone(vocab.decode(vocab.size), name)
            for index, value in enumerate(values, start=1):
                self.assertEqual(vocab.encode(value), index, f"{name}: {value}")
                self.assertEqual(vocab.decode(index), value, f"{name}: {index}")
            self.assertEqual(vocab.encode("<unknown>"), 0, name)

    def test_vocabulary_version_and_retired_rows_match_rust(self) -> None:
        import mk_python
        from mage_knight_sdk.sim.rl.policy_gradient import CHECKPOINT_VOCABULARY_VERSION

        self.assertEqual(
            getattr(mk_python, "FEATURE_VOCABULARY_VERSION", None),
            CHECKPOINT_VOCABULARY_VERSION,
        )
        self.assertEqual(CHECKPOINT_VOCABULARY_VERSION, 11)

        rust_vocabs = mk_python.get_vocabularies()
        for retired_action in (
            "DECLARE_ATTACK",
            "FINALIZE_ATTACK",
            "RESOLVE_DISCARD_FOR_CRYSTAL",
            "REST",
        ):
            self.assertNotIn(retired_action, rust_vocabs["action_type"])
            self.assertEqual(ACTION_TYPE_VOCAB.encode(retired_action), 0)
        for retired_source in (
            "combat.assign_attack",
            "crystal_joy.card",
            "discard_for_crystal.card",
            "discard_for_crystal.skip",
            "steady_tempo.place",
        ):
            self.assertNotIn(retired_source, rust_vocabs["source"])
            self.assertEqual(SOURCE_VOCAB.encode(retired_source), 0)
        for retired_mode in (
            "cannot_act",
            "pending_discard_cost",
            "pending_discard_for_crystal",
        ):
            self.assertNotIn(retired_mode, rust_vocabs["mode"])
            self.assertEqual(MODE_VOCAB.encode(retired_mode), 0)

    def test_vocabularies_requires_mk_python_with_get_vocabularies(self) -> None:
        import importlib
        import sys
        from types import SimpleNamespace
        from unittest.mock import patch

        import mage_knight_sdk.sim.rl.vocabularies as vocab_module

        try:
            with patch.dict(sys.modules, {"mk_python": None}):
                with self.assertRaisesRegex(ImportError, "maturin develop --release"):
                    importlib.reload(vocab_module)

            with patch.dict(sys.modules, {"mk_python": SimpleNamespace()}):
                with self.assertRaisesRegex(ImportError, "get_vocabularies"):
                    importlib.reload(vocab_module)

            with patch.dict(
                sys.modules,
                {"mk_python": SimpleNamespace(get_vocabularies=lambda: {"card": ["march"]})},
            ):
                with self.assertRaisesRegex(KeyError, "unit"):
                    importlib.reload(vocab_module)
        finally:
            importlib.reload(vocab_module)


# ---------------------------------------------------------------------------
# Dimension constants
# ---------------------------------------------------------------------------


class DimensionConstantsTest(unittest.TestCase):
    def test_dimensions(self) -> None:
        self.assertEqual(STATE_SCALAR_DIM, 99)
        self.assertEqual(ACTION_SCALAR_DIM, 34)
        self.assertEqual(SITE_SCALAR_DIM, 8)
        self.assertEqual(MAP_ENEMY_SCALAR_DIM, 11)
        self.assertEqual(COMBAT_ENEMY_SCALAR_DIM, 20)

    def test_all_dimensions_match_rust(self) -> None:
        from mk_python import get_feature_dimensions

        python_dimensions = {
            "state": STATE_SCALAR_DIM,
            "action": ACTION_SCALAR_DIM,
            "unit": UNIT_SCALAR_DIM,
            "combat_enemy": COMBAT_ENEMY_SCALAR_DIM,
            "site": SITE_SCALAR_DIM,
            "map_enemy": MAP_ENEMY_SCALAR_DIM,
            "hex": HEX_SCALAR_DIM,
        }
        self.assertEqual(get_feature_dimensions(), python_dimensions)
        self.assertEqual(list(get_feature_dimensions()), sorted(python_dimensions))


class NativeFeatureContractTest(unittest.TestCase):
    """Public live, search, and bootstrap APIs keep the same feature shapes."""

    def test_live_search_and_bootstrap_observations_share_dimensions(self) -> None:
        from mk_python import GameEngine, PyVecEnv, SEARCH_COMBAT_MODE_CHEAP

        engine = GameEngine(seed=42, hero="arythea")
        live = engine.encode_step()
        self.assertEqual(len(live.state_scalars()), STATE_SCALAR_DIM)
        self.assertTrue(all(len(values) == ACTION_SCALAR_DIM for values in live.action_scalars()))

        env = PyVecEnv(num_envs=1, base_seed=42, max_steps=1)
        batch = env.encode_batch()
        self._assert_batch_dimensions(batch)

        root = env.fork_roots([0])[0]
        search_batch = env.encode_search_batch([root])
        self._assert_batch_dimensions(search_batch)
        child = env.step_search_batch([root], [0], SEARCH_COMBAT_MODE_CHEAP)
        self._assert_batch_dimensions(env.encode_search_batch(child))

        result = env.step_batch(np.zeros(1, dtype=np.int32))
        bootstrap = result["bootstrap_batch"]
        self.assertIsNotNone(bootstrap, "max-step truncation should return pre-reset bootstrap features")
        self._assert_batch_dimensions(bootstrap)
        env.drop_search_states([root, *child])

    def test_termination_codes_match_rust_exports(self) -> None:
        import mk_python
        from mage_knight_sdk.termination_codes import (
            TERMINATION_CAUSE_NAMES,
            TERMINATION_CAUSE_ENGINE_FAILURE,
            TERMINATION_CAUSE_EARLY_ZERO_FAME,
            TERMINATION_CAUSE_HARD_LIMIT,
            TERMINATION_CAUSE_NATURAL_END,
            TERMINATION_CAUSE_ONGOING,
        )

        python_codes = {
            "TERMINATION_CAUSE_ONGOING": TERMINATION_CAUSE_ONGOING,
            "TERMINATION_CAUSE_NATURAL_END": TERMINATION_CAUSE_NATURAL_END,
            "TERMINATION_CAUSE_EARLY_ZERO_FAME": TERMINATION_CAUSE_EARLY_ZERO_FAME,
            "TERMINATION_CAUSE_HARD_LIMIT": TERMINATION_CAUSE_HARD_LIMIT,
            "TERMINATION_CAUSE_ENGINE_FAILURE": TERMINATION_CAUSE_ENGINE_FAILURE,
        }
        self.assertEqual(
            {code: name for code, name in TERMINATION_CAUSE_NAMES.items()},
            {0: "ongoing", 1: "natural_end", 2: "early_zero_fame", 3: "hard_limit", 4: "engine_failure"},
        )
        with self.assertRaises(TypeError):
            TERMINATION_CAUSE_NAMES[TERMINATION_CAUSE_ONGOING] = "modified"
        for name, value in python_codes.items():
            self.assertEqual(getattr(mk_python, name), value, name)

    def _assert_batch_dimensions(self, batch: dict) -> None:
        self.assertEqual(batch["state_scalars"].shape[1], STATE_SCALAR_DIM)
        self.assertEqual(batch["action_scalars"].shape[-1], ACTION_SCALAR_DIM)
        for field, dimension in (
            ("unit_scalars", UNIT_SCALAR_DIM),
            ("combat_enemy_scalars", COMBAT_ENEMY_SCALAR_DIM),
            ("visible_site_scalars", SITE_SCALAR_DIM),
            ("map_enemy_scalars", MAP_ENEMY_SCALAR_DIM),
            ("revealed_hex_scalars", HEX_SCALAR_DIM),
        ):
            self.assertEqual(batch[field].shape[-1], dimension, field)


if __name__ == "__main__":
    unittest.main()
