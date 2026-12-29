"""Tests for the native Rust engine runner."""
from __future__ import annotations

import contextlib
import io
import re
import sys
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[3]
SDK_SRC = REPO_ROOT / "packages/python-sdk/src"
if str(SDK_SRC) not in sys.path:
    sys.path.insert(0, str(SDK_SRC))

from mage_knight_sdk.sim.native_runner import run_native_game, run_native_sweep
from mage_knight_sdk.sim.reporting import OUTCOME_ENDED


class TestGameEngine(unittest.TestCase):
    """Test the mk_python.GameEngine class directly."""

    def test_create_engine(self) -> None:
        from mk_python import GameEngine
        engine = GameEngine(seed=42, hero="arythea")
        self.assertFalse(engine.is_game_ended())
        self.assertGreater(engine.legal_action_count(), 0)

    def test_apply_action(self) -> None:
        from mk_python import GameEngine
        engine = GameEngine(seed=42, hero="arythea")
        engine.apply_action(0)
        self.assertEqual(engine.step_count(), 1)

    def test_game_completes(self) -> None:
        from mk_python import GameEngine
        import random
        engine = GameEngine(seed=42, hero="arythea")
        rng = random.Random(42)
        steps = 0
        while steps < 10000 and not engine.is_game_ended():
            n = engine.legal_action_count()
            engine.apply_action(rng.randint(0, n - 1))
            steps += 1
        self.assertTrue(engine.is_game_ended())

    def test_all_heroes(self) -> None:
        from mk_python import GameEngine
        for hero in ("arythea", "tovak", "goldyx", "norowas", "wolfhawk", "krang", "braevalar"):
            engine = GameEngine(seed=1, hero=hero)
            self.assertFalse(engine.is_game_ended())
            self.assertGreater(engine.legal_action_count(), 0)

    def test_invalid_hero_raises(self) -> None:
        from mk_python import GameEngine
        with self.assertRaises(ValueError):
            GameEngine(seed=1, hero="nonexistent")

    def test_multi_scenario_and_validation(self) -> None:
        import json
        from mk_python import GameEngine

        solo = GameEngine(seed=42, hero="arythea", scenario_id="solo_conquest")
        scores = json.loads(solo.final_scores_json())
        module_types = [m["moduleType"] for m in scores["playerResults"][0]["moduleResults"]]
        self.assertEqual(module_types, ["objective_completion", "time_efficiency"])
        self.assertGreater(solo.legal_action_count(), 0)

        volkare = GameEngine(
            seed=42,
            hero="wolfhawk",
            scenario_id="volkares_return_1p",
            enabled_expansions=["krang"],
        )
        self.assertGreater(volkare.legal_action_count(), 0)

        with self.assertRaises(ValueError):
            GameEngine(seed=1, scenario_id="full_conquest_2p")
        with self.assertRaises(ValueError):
            GameEngine(seed=1, scenario_id="nonexistent_scenario")
        with self.assertRaises(ValueError):
            GameEngine(seed=1, enabled_expansions=["nonexistent_expansion"])

    def test_action_out_of_range_raises(self) -> None:
        from mk_python import GameEngine
        engine = GameEngine(seed=42)
        with self.assertRaises(ValueError):
            engine.apply_action(9999)

    def test_repr(self) -> None:
        from mk_python import GameEngine
        engine = GameEngine(seed=42)
        r = repr(engine)
        self.assertIn("GameEngine", r)
        self.assertIn("round=", r)

    def test_client_state_json(self) -> None:
        from mk_python import GameEngine
        import json
        engine = GameEngine(seed=42)
        state_json = engine.client_state_json()
        state = json.loads(state_json)
        self.assertIn("players", state)
        self.assertIn("round", state)

    def test_legal_actions_json(self) -> None:
        from mk_python import GameEngine
        import json
        engine = GameEngine(seed=42)
        actions_json = engine.legal_actions_json()
        actions = json.loads(actions_json)
        self.assertIsInstance(actions, list)
        self.assertGreater(len(actions), 0)

    def test_game_engine_undo_preserves_rl_mode(self) -> None:
        from mk_python import GameEngine
        import json

        engine = GameEngine(seed=42, hero="arythea")
        engine.set_rl_mode(True)

        # Select a tactic to enter normal turn
        actions = json.loads(engine.legal_actions_json())
        tactic_idx = next(i for i, a in enumerate(actions) if isinstance(a, dict) and "SelectTactic" in a)
        engine.apply_action(tactic_idx)

        # Apply three actions (first may checkpoint, next two push reversible snapshots
        # so undo stack still has >= 1 entry after one undo()).
        for _ in range(3):
            actions = json.loads(engine.legal_actions_json())
            self.assertNotIn("Undo", actions)
            play_idx = next(
                (i for i, a in enumerate(actions) if isinstance(a, dict) and (
                    "PlayCardBasic" in a or "PlayCardSideways" in a or "TakeManaDie" in a
                )),
                None,
            )
            self.assertIsNotNone(play_idx, f"Expected a reversible action in {actions}")
            engine.apply_action(play_idx)

        self.assertTrue(engine.undo())
        actions_after_undo = json.loads(engine.legal_actions_json())
        self.assertNotIn(
            "Undo",
            actions_after_undo,
            "GameEngine.undo() must retain rl_mode filtering of Undo actions",
        )

    def test_game_engine_undo_advances_epoch_monotonically(self) -> None:
        from mk_python import GameEngine
        import json

        engine = GameEngine(seed=42, hero="arythea")

        # Select Early Bird (no pending choice, human goes first) to enter normal turn.
        actions = json.loads(engine.legal_actions_json())
        tactic_idx = next(
            i
            for i, a in enumerate(actions)
            if isinstance(a, dict)
            and a.get("SelectTactic", {}).get("tactic_id") == "early_bird"
        )
        engine.apply_action(tactic_idx)

        # Perform a guaranteed-reversible sideways card play.
        actions = json.loads(engine.legal_actions_json())
        sideways_idx = next(
            i
            for i, a in enumerate(actions)
            if isinstance(a, dict) and "PlayCardSideways" in a
        )
        epoch_before_play = engine.epoch()
        engine.apply_action(sideways_idx)
        epoch_after_play = engine.epoch()
        self.assertEqual(epoch_after_play, epoch_before_play + 1)

        # Direct Python undo() must advance epoch monotonically by 1 and emit Undone.
        self.assertTrue(engine.undo())
        epoch_after_undo = engine.epoch()
        self.assertEqual(
            epoch_after_undo,
            epoch_after_play + 1,
            "GameEngine.undo() must advance action_epoch by 1 instead of rolling it back",
        )
        undo_events = json.loads(engine.events_json())
        self.assertEqual(len(undo_events), 1)
        self.assertEqual(undo_events[0]["type"], "undone")

        # Empty undo stack returns False without mutating epoch.
        self.assertFalse(engine.undo())
        self.assertEqual(engine.epoch(), epoch_after_undo)

        # Applying a refreshed legal action after undo succeeds and advances epoch again.
        refreshed_actions = json.loads(engine.legal_actions_json())
        next_idx = next(
            i
            for i, a in enumerate(refreshed_actions)
            if isinstance(a, dict) and "PlayCardSideways" in a
        )
        engine.apply_action(next_idx)
        self.assertEqual(engine.epoch(), epoch_after_undo + 1)

    def test_game_engine_auto_resolve_commerce_updates_accounting_and_rl_mode(self) -> None:
        from mk_python import GameEngine
        import json
        import random

        # Walk deterministic games until we reach a BeginInteraction action at a site.
        engine = None
        for seed in range(1, 50):
            cand = GameEngine(seed=seed, hero="arythea")
            cand.set_rl_mode(True)
            rng = random.Random(seed)
            for _ in range(400):
                if cand.is_game_ended():
                    break
                actions = json.loads(cand.legal_actions_json())
                begin_idx = next(
                    (i for i, a in enumerate(actions) if a == "BeginInteraction"),
                    None,
                )
                if begin_idx is not None:
                    cand.apply_action(begin_idx)
                    if cand.is_interacting():
                        engine = cand
                        break
                cand.apply_action(rng.randint(0, len(actions) - 1))
            if engine is not None:
                break

        self.assertIsNotNone(engine, "Failed to reach a site interaction state in seeds 1..50")
        assert engine is not None
        steps_before = engine.step_count()
        events_before = engine.events_json()

        indices = engine.auto_resolve_commerce()
        self.assertGreater(len(indices), 0, "auto_resolve_commerce should apply at least one action")
        self.assertEqual(
            engine.step_count(),
            steps_before + len(indices),
            "auto_resolve_commerce must increment step_count for every applied action",
        )
        self.assertNotEqual(
            engine.events_json(),
            events_before,
            "auto_resolve_commerce must update last_events",
        )
        actions_after = json.loads(engine.legal_actions_json())
        self.assertNotIn(
            "Undo",
            actions_after,
            "auto_resolve_commerce must retain rl_mode filtering of Undo actions",
        )


class TestNativeRunner(unittest.TestCase):
    """Test the Python-level native runner."""

    def test_single_game(self) -> None:
        result = run_native_game(42, max_steps=10000)
        self.assertEqual(result.outcome, OUTCOME_ENDED)
        self.assertGreater(result.steps, 0)

    def test_sweep(self) -> None:
        seeds = list(range(1, 11))
        results, summary = run_native_sweep(seeds, max_steps=10000, verbose=False)
        self.assertEqual(len(results), 10)
        self.assertEqual(summary.total_runs, 10)
        self.assertEqual(summary.ended, 10)

    def test_reproducible(self) -> None:
        r1 = run_native_game(42, max_steps=10000)
        r2 = run_native_game(42, max_steps=10000)
        self.assertEqual(r1.steps, r2.steps)
        self.assertEqual(r1.outcome, r2.outcome)

    def test_parallel_sweep(self) -> None:
        seeds = list(range(1, 6))
        results, summary = run_native_sweep(
            seeds, max_steps=10000, verbose=False, workers=2,
        )
        self.assertEqual(len(results), 5)
        self.assertEqual(summary.total_runs, 5)
        self.assertEqual(summary.ended, 5)

    def test_no_undo_filters_undo_actions(self) -> None:
        result = run_native_game(
            42, max_steps=300, allow_undo=False, record_artifact=True,
        )
        undo_actions = [entry for entry in result.action_trace if entry.action == "Undo"]
        self.assertEqual(
            undo_actions,
            [],
            f"Expected no Undo actions when allow_undo=False, found {len(undo_actions)}",
        )

    def test_readme_programmatic_examples_execute_verbatim(self) -> None:
        examples = (
            (REPO_ROOT / "README.md", "### Programmatic Python API"),
            (REPO_ROOT / "packages/python-sdk/README.md", "### Programmatic usage"),
        )
        for readme_path, heading in examples:
            with self.subTest(readme=str(readme_path.relative_to(REPO_ROOT))):
                text = readme_path.read_text(encoding="utf-8")
                match = re.search(
                    rf"{re.escape(heading)}\s+```python\n(.*?)\n```",
                    text,
                    flags=re.DOTALL,
                )
                self.assertIsNotNone(
                    match,
                    f"Missing python snippet after {heading!r} in {readme_path}",
                )
                assert match is not None
                code = match.group(1)
                stdout = io.StringIO()
                with contextlib.redirect_stdout(stdout):
                    exec(compile(code, str(readme_path), "exec"), {})
                output = stdout.getvalue().strip()
                self.assertIn(f"Outcome: {OUTCOME_ENDED}", output)
                self.assertRegex(output, r"Steps: [1-9]\d*")
                self.assertIn("Game ID: native-42", output)


if __name__ == "__main__":
    unittest.main()
