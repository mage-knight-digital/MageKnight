"""Contract tests for the frozen skill benchmark and offline league tools."""

from __future__ import annotations

import json
import random
import tempfile
import unittest
from pathlib import Path


class TestEvaluationSuite(unittest.TestCase):
    def test_termination_labels_are_isolated_from_training_rewards(self) -> None:
        from mage_knight_sdk.evaluation.runner import TERMINATION_CAUSES
        from mage_knight_sdk.termination_codes import TERMINATION_CAUSE_NAMES

        code = next(iter(TERMINATION_CAUSE_NAMES))
        original_name = TERMINATION_CAUSES[code]
        TERMINATION_CAUSES[code] = f"{original_name}_evaluation_test"
        try:
            self.assertEqual(TERMINATION_CAUSE_NAMES[code], original_name)
        finally:
            TERMINATION_CAUSES[code] = original_name

    def test_builtin_suite_is_locked_unique_and_held_out(self) -> None:
        from mage_knight_sdk.evaluation.suite import load_builtin_suite

        suite = load_builtin_suite("mk-solo-skill-v1")
        cases = suite.expand_cases()

        self.assertEqual(suite.schema_version, 1)
        self.assertTrue(suite.locked)
        self.assertEqual(
            suite.content_hash,
            "7dc9b153870c3d5cf65044a41216653bf966b95f3ab8621e95b40908fee9e629",
        )
        self.assertEqual(len(cases), 352)
        self.assertEqual(len({case.case_id for case in cases}), len(cases))
        self.assertEqual(len({case.engine_seed for case in cases}), len(cases))
        self.assertTrue(all(case.engine_seed >= 2**31 for case in cases))
        self.assertEqual(sum(case.adaptive_eligible for case in cases), 128)

    def test_solo_conquest_suite_is_locked_disjoint_and_valid_ids(self) -> None:
        from mk_python import PyVecEnv, get_vocabularies
        from mage_knight_sdk.evaluation.suite import load_builtin_suite

        skill = load_builtin_suite("mk-solo-skill-v1")
        conquest = load_builtin_suite("mk-solo-conquest-v1")
        cases = conquest.expand_cases()

        self.assertEqual(conquest.schema_version, 1)
        self.assertTrue(conquest.locked)
        self.assertEqual(
            conquest.content_hash,
            "8f5f30c4ee33d3f907f0df1ee8648930e7ebbde76794d9fa288079cd83db7361",
        )
        self.assertEqual(len(cases), 240)
        self.assertEqual(sum(case.adaptive_eligible for case in cases), 128)

        conquest_seeds = {case.engine_seed for case in cases}
        skill_seeds = {case.engine_seed for case in skill.expand_cases()}
        self.assertEqual(len(conquest_seeds), 240)
        self.assertTrue(all(2**31 <= seed < 2**32 for seed in conquest_seeds))
        self.assertTrue(conquest_seeds.isdisjoint(skill_seeds))

        core_cases = [case for case in cases if case.category == "full_game_core"]
        self.assertEqual(len(core_cases), 112)
        self.assertEqual(
            {case.hero for case in core_cases},
            {"arythea", "tovak", "goldyx", "norowas", "wolfhawk", "krang", "braevalar"},
        )
        self.assertTrue(all(case.scenario_id == "solo_conquest" for case in cases))
        self.assertTrue(all(case.success_metric == "all_cities_conquered" for case in core_cases))

        vocabs = get_vocabularies()
        known_cards = set(vocabs["card"])
        known_units = set(vocabs["unit"])
        known_enemies = set(vocabs["enemy"])

        for bucket in conquest.buckets:
            if not bucket.scenario:
                continue
            scenario = bucket.scenario
            for token in scenario.get("enemy_tokens", ()):
                enemy_id = token.rsplit("_", 1)[0]
                self.assertIn(enemy_id, known_enemies, f"unknown enemy {token} in {bucket.bucket_id}")
            for unit_id in scenario.get("units", ()):
                self.assertIn(unit_id, known_units, f"unknown unit {unit_id} in {bucket.bucket_id}")
            for card_id in scenario.get("extra_cards", ()):
                self.assertIn(card_id, known_cards, f"unknown extra card {card_id} in {bucket.bucket_id}")
            for card_id in scenario.get("hand_override", ()):
                self.assertIn(card_id, known_cards, f"unknown hand card {card_id} in {bucket.bucket_id}")
                self.assertIn(
                    card_id,
                    scenario.get("extra_cards", ()),
                    f"hand_override card {card_id} must be present in extra_cards in {bucket.bucket_id}",
                )
            # Verify Rust PyVecEnv accepts and initializes every drill bucket cleanly.
            env = PyVecEnv(
                num_envs=1,
                base_seed=bucket.base_seed,
                hero=bucket.hero,
                max_steps=bucket.max_steps,
                scenario=json.dumps(scenario),
                scenario_id=bucket.scenario_id,
            )
            batch = env.encode_batch()
            self.assertEqual(len(batch["action_counts"]), 1)

    def test_suite_validation_enforces_u32_high_bit_and_metric_thresholds(self) -> None:
        from mage_knight_sdk.evaluation.suite import EvaluationSuite

        base_bucket = {
            "bucket_id": "core",
            "category": "full_game_core",
            "hero": "arythea",
            "base_seed": 2**31,
            "count": 1,
            "max_steps": 20,
            "success_metric": "all_cities_conquered",
            "scenario_id": "solo_conquest",
        }
        valid = EvaluationSuite.from_dict({
            "schema_version": 1,
            "suite_id": "valid-conquest",
            "locked": True,
            "buckets": [base_bucket],
        })
        self.assertEqual(valid.buckets[0].scenario_id, "solo_conquest")
        legacy_dict = EvaluationSuite.from_dict({
            "schema_version": 1,
            "suite_id": "legacy",
            "locked": True,
            "buckets": [{
                **base_bucket,
                "scenario_id": "first_reconnaissance",
                "success_metric": "scenario_triggered",
            }],
        }).to_dict()
        self.assertNotIn("scenario_id", legacy_dict["buckets"][0])

        for bad_seed in (1, 2**31 - 1, 2**32):
            with self.assertRaises(ValueError):
                EvaluationSuite.from_dict({
                    "schema_version": 1,
                    "suite_id": "bad-seed",
                    "locked": True,
                    "buckets": [{**base_bucket, "base_seed": bad_seed}],
                })

        with self.assertRaisesRegex(ValueError, "scenario_id"):
            EvaluationSuite.from_dict({
                "schema_version": 1,
                "suite_id": "empty-scenario",
                "locked": True,
                "buckets": [{**base_bucket, "scenario_id": "   "}],
            })

        with self.assertRaisesRegex(ValueError, "fame_at_least"):
            EvaluationSuite.from_dict({
                "schema_version": 1,
                "suite_id": "missing-threshold",
                "locked": True,
                "buckets": [{**base_bucket, "success_metric": "fame_at_least"}],
            })

        with self.assertRaisesRegex(ValueError, "success_threshold"):
            EvaluationSuite.from_dict({
                "schema_version": 1,
                "suite_id": "zero-threshold",
                "locked": True,
                "buckets": [{**base_bucket, "success_threshold": 0}],
            })

    def test_suite_hash_changes_when_definition_changes(self) -> None:
        from mage_knight_sdk.evaluation.suite import EvaluationSuite

        original = EvaluationSuite.from_dict({
            "schema_version": 1,
            "suite_id": "test",
            "locked": True,
            "buckets": [{
                "bucket_id": "easy",
                "category": "combat",
                "hero": "arythea",
                "base_seed": 2**31,
                "count": 2,
                "max_steps": 20,
                "success_metric": "fame_positive",
                "scenario": {
                    "type": "CombatDrill",
                    "enemy_tokens": ["diggers_1"],
                    "is_fortified": False,
                },
            }],
        })
        changed = EvaluationSuite.from_dict({
            **original.to_dict(),
            "buckets": [{**original.to_dict()["buckets"][0], "count": 3}],
        })
        self.assertNotEqual(original.content_hash, changed.content_hash)

    def test_run_suite_end_to_end_preserves_unit_counts_and_resources(self) -> None:
        from mage_knight_sdk.evaluation.runner import RandomEvaluationPolicy, load_cases, run_suite
        from mage_knight_sdk.evaluation.suite import EvaluationSuite

        suite = EvaluationSuite.from_dict({
            "schema_version": 1,
            "suite_id": "unit-count-smoke",
            "locked": True,
            "buckets": [{
                "bucket_id": "combat_with_unit",
                "category": "combat",
                "hero": "arythea",
                "base_seed": 2**31,
                "count": 2,
                "max_steps": 40,
                "success_metric": "fame_positive",
                "scenario": {
                    "type": "CombatDrill",
                    "enemy_tokens": ["diggers_1"],
                    "is_fortified": False,
                    "units": ["peasants"],
                },
            }],
        })
        with tempfile.TemporaryDirectory() as tmp:
            summary = run_suite(suite, RandomEvaluationPolicy(), tmp)
            cases = load_cases(tmp)
        self.assertEqual(summary["metrics"]["case_count"], 2)
        self.assertEqual(len(cases), 2)
        for case in cases:
            self.assertEqual(case["final_resources"]["units"], 1)

    def test_checkpoint_evaluation_policy_runs_suite_with_v2_checkpoint(self) -> None:
        from mage_knight_sdk.evaluation.runner import (
            CheckpointEvaluationPolicy,
            load_cases,
            run_suite,
        )
        from mage_knight_sdk.evaluation.suite import EvaluationSuite
        from mage_knight_sdk.sim.rl.policy_gradient import (
            PolicyGradientConfig,
            ReinforcePolicy,
        )

        suite = EvaluationSuite.from_dict({
            "schema_version": 1,
            "suite_id": "v2-checkpoint-smoke",
            "locked": True,
            "buckets": [{
                "bucket_id": "combat_smoke",
                "category": "combat",
                "hero": "arythea",
                "base_seed": 2**31 + 10,
                "count": 2,
                "max_steps": 10,
                "success_metric": "fame_positive",
                "scenario": {
                    "type": "CombatDrill",
                    "enemy_tokens": ["diggers_1"],
                    "is_fortified": False,
                },
            }],
        })
        policy = ReinforcePolicy(PolicyGradientConfig(
            embedding_dim=8, d_model=32, n_heads=2, n_layers=1, ffn_mult=2, device="cpu",
        ))
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            ckpt = root / "v2_policy.pt"
            policy.save_checkpoint(ckpt, metadata={"episode": 1})
            eval_policy = CheckpointEvaluationPolicy(ckpt, name="v2-smoke", device="cpu")
            summary = run_suite(suite, eval_policy, root / "results")
            cases = load_cases(root / "results")

        from mage_knight_sdk.termination_codes import (
            TERMINATION_ENGINE_FAILURE,
            TERMINATION_HARD_LIMIT,
            TERMINATION_NATURAL_END,
        )

        self.assertEqual(summary["metrics"]["case_count"], 2)
        self.assertEqual(len(cases), 2)
        for case in cases:
            self.assertNotEqual(case["termination_cause"], TERMINATION_ENGINE_FAILURE)
            self.assertIn(
                case["termination_cause"],
                {TERMINATION_NATURAL_END, TERMINATION_HARD_LIMIT},
            )
        self.assertEqual(summary["manifest"]["policy"]["policy_type"], "checkpoint_greedy")
        self.assertEqual(summary["manifest"]["policy"]["policy_config"]["d_model"], 32)

    def test_case_success_distinguishes_victory_defeat_truncation_and_fame_threshold(self) -> None:
        from mage_knight_sdk.evaluation.runner import _case_success
        from mage_knight_sdk.evaluation.suite import EvaluationCase
        from mage_knight_sdk.termination_codes import (
            TERMINATION_CAUSE_HARD_LIMIT,
            TERMINATION_CAUSE_NATURAL_END,
        )

        conquest_case = EvaluationCase(
            case_id="c:0000", bucket_id="c", category="full_game_core",
            engine_seed=2**31, policy_seed=0, hero="arythea",
            max_steps=2000, success_metric="all_cities_conquered",
            scenario_id="solo_conquest",
        )
        # Round 6 loss: natural_end=True, cities_conquered=1 -> NOT a conquest win
        loss_result = {
            "cities_conquered": [1],
            "termination_causes": [TERMINATION_CAUSE_NATURAL_END],
        }
        self.assertFalse(_case_success(conquest_case, loss_result, 0))
        # Truncation even with 2 cities conquered is NOT a natural conquest win
        trunc_result = {
            "cities_conquered": [2],
            "termination_causes": [TERMINATION_CAUSE_HARD_LIMIT],
        }
        self.assertFalse(_case_success(conquest_case, trunc_result, 0))
        # Natural victory with 2 cities conquered -> success
        win_result = {
            "cities_conquered": [2],
            "termination_causes": [TERMINATION_CAUSE_NATURAL_END],
        }
        self.assertTrue(_case_success(conquest_case, win_result, 0))

        fame_case = EvaluationCase(
            case_id="f:0000", bucket_id="f", category="combat_mechanics",
            engine_seed=2**31 + 1, policy_seed=1, hero="arythea",
            max_steps=200, success_metric="fame_at_least",
            scenario_id="solo_conquest", success_threshold=16,
        )
        self.assertFalse(_case_success(fame_case, {"fames": [15]}, 0))
        self.assertTrue(_case_success(fame_case, {"fames": [16]}, 0))

    def test_run_suite_records_deed_counts_level_city_color_and_oracle_metadata(self) -> None:
        from mage_knight_sdk.evaluation.runner import RandomEvaluationPolicy, load_cases, run_suite
        from mage_knight_sdk.evaluation.suite import EvaluationSuite

        suite = EvaluationSuite.from_dict({
            "schema_version": 1,
            "suite_id": "city-drill-smoke",
            "locked": True,
            "buckets": [{
                "bucket_id": "city_smoke",
                "category": "combat_mechanics",
                "hero": "arythea",
                "scenario_id": "solo_conquest",
                "base_seed": 2**31 + 500,
                "count": 2,
                "max_steps": 60,
                "success_metric": "fame_at_least",
                "success_threshold": 3,
                "scenario": {
                    "type": "CombatDrill",
                    "enemy_tokens": ["guardsmen_1"],
                    "is_fortified": True,
                    "player_level": 5,
                    "city_color": "white",
                    "extra_cards": ["fireball", "intimidate", "horn_of_wrath"],
                    "crystals": {"red": 2, "blue": 1, "green": 0, "white": 1},
                },
            }],
        })
        policy = RandomEvaluationPolicy("random-oracle", combat_oracle=True)
        with tempfile.TemporaryDirectory() as tmp:
            summary = run_suite(suite, policy, tmp, combat_oracle=True)
            cases = load_cases(tmp)
        self.assertEqual(summary["manifest"]["oracles"], {"combat": True, "commerce": False})
        self.assertEqual(summary["manifest"]["policy"]["policy_type"], "uniform_random_oracle")
        self.assertEqual(len(cases), 2)
        for case in cases:
            self.assertEqual(case["scenario_id"], "solo_conquest")
            self.assertEqual(case["enabled_expansions"], [])
            self.assertEqual(case["cities_conquered"], 0)
            self.assertEqual(case["rounds_remaining"], 0)
            res = case["final_resources"]
            self.assertEqual(res["level"], 5)
            self.assertGreaterEqual(res["spells"], 1)
            self.assertGreaterEqual(res["advanced_actions"], 1)
            self.assertGreaterEqual(res["artifacts"], 1)


class TestEvaluationMetrics(unittest.TestCase):
    def _case(self, case_id: str, *, score: int, fame: int, wounds: int,
              success: bool, steps: int = 100, cities: int = 0,
              rounds_remaining: int = 0, natural_end: bool | None = None) -> dict:
        return {
            "case_id": case_id,
            "bucket_id": "core",
            "category": "full_game_core",
            "success": success,
            "natural_end": success if natural_end is None else natural_end,
            "game_score": score,
            "fame": fame,
            "cities_conquered": cities,
            "rounds_remaining": rounds_remaining,
            "final_wounds": wounds,
            "wounds_gained": wounds,
            "steps": steps,
            "achievement_breakdown": {
                "knowledge": 2,
                "loot": 1,
                "leader": 3,
                "conqueror": 4,
                "adventurer": 0,
                "beating": -2,
            },
            "final_resources": {
                "non_wound_hand": 3,
                "total_cards": 16,
                "crystals": 2,
                "ready_units": 1,
            },
        }

    def test_summary_reports_skill_and_efficiency_metrics(self) -> None:
        from mage_knight_sdk.evaluation.metrics import summarize_cases

        summary = summarize_cases([
            self._case("a", score=20, fame=16, wounds=2, success=True, cities=2, rounds_remaining=1),
            self._case("b", score=10, fame=8, wounds=0, success=False, steps=200, cities=1, natural_end=True),
        ])
        self.assertEqual(summary["case_count"], 2)
        self.assertEqual(summary["success_rate"], 0.5)
        self.assertEqual(summary["full_victory_rate"], 0.5)
        self.assertEqual(summary["city_1_conquest_rate"], 1.0)
        self.assertEqual(summary["city_2_conquest_rate"], 0.5)
        self.assertEqual(summary["cities_conquered"]["mean"], 1.5)
        self.assertEqual(summary["rounds_remaining"]["mean"], 0.5)
        self.assertEqual(summary["game_score"]["mean"], 15.0)
        self.assertEqual(summary["game_score"]["p25"], 12.5)
        self.assertEqual(summary["game_score"]["p75"], 17.5)
        self.assertEqual(summary["fame"]["mean"], 12.0)
        self.assertEqual(summary["final_wounds"]["mean"], 1.0)
        self.assertAlmostEqual(summary["wound_efficiency"]["wounds_per_fame"], 1 / 12)
        self.assertEqual(summary["resources"]["crystals"]["mean"], 2.0)
        self.assertEqual(summary["achievement_breakdown"]["knowledge"]["mean"], 2.0)
        self.assertEqual(summary["achievement_breakdown"]["beating"]["mean"], -2.0)

    def test_pairwise_comparison_uses_identical_cases(self) -> None:
        from mage_knight_sdk.evaluation.metrics import compare_case_sets

        candidate = [
            self._case("a", score=20, fame=12, wounds=1, success=True),
            self._case("b", score=8, fame=8, wounds=0, success=True),
        ]
        baseline = [
            self._case("a", score=18, fame=12, wounds=1, success=True),
            self._case("b", score=9, fame=8, wounds=0, success=True),
        ]
        comparison = compare_case_sets(candidate, baseline)
        self.assertEqual(comparison["paired_cases"], 2)
        self.assertEqual(comparison["wins"], 1)
        self.assertEqual(comparison["losses"], 1)
        self.assertEqual(comparison["mean_score_delta"], 0.5)


class TestCheckpointLeaderboard(unittest.TestCase):
    def _write_result(
        self,
        root: Path,
        policy_id: str,
        policy_type: str,
        scores: list[int],
        *,
        oracles: dict[str, bool] | None = None,
        bucket_id: str = "full_arythea_core",
        scenario_id: str = "first_reconnaissance",
        cities: list[int] | None = None,
    ) -> Path:
        from mage_knight_sdk.evaluation.metrics import summarize_cases

        target = root / policy_id
        target.mkdir()
        cases = [
            {
                "case_id": f"{bucket_id}:{index:04d}",
                "bucket_id": bucket_id,
                "category": "full_game_core",
                "scenario_id": scenario_id,
                "success": score > 0,
                "natural_end": True,
                "game_score": score,
                "fame": max(0, score),
                "cities_conquered": cities[index] if cities else 0,
                "rounds_remaining": 0,
                "final_wounds": 0,
                "wounds_gained": 0,
                "steps": 10,
                "final_resources": {},
            }
            for index, score in enumerate(scores)
        ]
        manifest: dict = {
            "suite_id": "locked-test",
            "suite_hash": "fixed-hash",
            "complete_suite": True,
            "policy": {"policy_id": policy_id, "policy_type": policy_type},
            "regression_thresholds": {
                "max_core_completion_drop": 0.05,
                "max_core_mean_score_drop": 2.0,
                "max_overall_paired_loss_rate": 0.55,
            },
        }
        if oracles is not None:
            manifest["oracles"] = oracles
        (target / "summary.json").write_text(json.dumps({
            "manifest": manifest,
            "metrics": summarize_cases(cases),
        }), encoding="utf-8")
        (target / "cases.ndjson").write_text(
            "".join(json.dumps(case) + "\n" for case in cases),
            encoding="utf-8",
        )
        return target

    def test_leaderboard_anchors_random_and_flags_regressions(self) -> None:
        from mage_knight_sdk.evaluation.leaderboard import build_leaderboard, leaderboard_markdown

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            random_result = self._write_result(
                root, "random", "uniform_random", [-5, -5],
            )
            champion_result = self._write_result(
                root, "champion", "checkpoint_greedy", [10, 12],
            )
            leaderboard = build_leaderboard([random_result, champion_result])
            md = leaderboard_markdown(leaderboard)
        self.assertEqual(leaderboard["champion_policy_id"], "champion")
        self.assertEqual(leaderboard["baseline_policy_id"], "random")
        self.assertTrue(leaderboard["champion_is_pure_neural"])
        self.assertNotIn("| City 1 |", md)
        rows = {row["policy_id"]: row for row in leaderboard["rows"]}
        self.assertTrue(rows["champion"]["regression_gate"]["passed"])
        self.assertFalse(rows["random"]["regression_gate"]["passed"])

    def test_leaderboard_excludes_oracle_runs_from_champion_and_renders_city_columns(self) -> None:
        from mage_knight_sdk.evaluation.leaderboard import build_leaderboard, leaderboard_markdown

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            random_result = self._write_result(
                root, "random", "uniform_random", [0, 0],
                bucket_id="conquest_arythea_core", scenario_id="solo_conquest", cities=[0, 0],
            )
            oracle_result = self._write_result(
                root, "random-oracle", "uniform_random_oracle", [50, 60],
                oracles={"combat": True, "commerce": True},
                bucket_id="conquest_arythea_core", scenario_id="solo_conquest", cities=[2, 1],
            )
            pure_checkpoint = self._write_result(
                root, "pure-ppo", "checkpoint_greedy", [15, 18],
                oracles={"combat": False, "commerce": False},
                bucket_id="conquest_arythea_core", scenario_id="solo_conquest", cities=[1, 0],
            )
            oracle_checkpoint = self._write_result(
                root, "oracle-ppo", "checkpoint_greedy", [80, 90],
                oracles={"combat": True, "commerce": False},
                bucket_id="conquest_arythea_core", scenario_id="solo_conquest", cities=[2, 2],
            )
            leaderboard = build_leaderboard([
                random_result, oracle_result, pure_checkpoint, oracle_checkpoint,
            ])
            md = leaderboard_markdown(leaderboard)
        self.assertEqual(leaderboard["champion_policy_id"], "pure-ppo")
        self.assertTrue(leaderboard["champion_is_pure_neural"])
        rows = {row["policy_id"]: row for row in leaderboard["rows"]}
        self.assertTrue(rows["pure-ppo"]["is_champion"])
        self.assertFalse(rows["oracle-ppo"]["is_champion"])
        self.assertTrue(rows["oracle-ppo"]["is_oracle_anchor"])
        self.assertTrue(rows["random-oracle"]["is_oracle_anchor"])
        self.assertAlmostEqual(rows["pure-ppo"]["core_city_1_conquest_rate"], 0.5)
        self.assertAlmostEqual(rows["pure-ppo"]["core_city_2_conquest_rate"], 0.0)
        self.assertIn("| City 1 | City 2 |", md)
        self.assertIn("(oracle anchor)", md)

    def test_leaderboard_rejects_different_case_sets(self) -> None:
        from mage_knight_sdk.evaluation.leaderboard import build_leaderboard

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            first = self._write_result(root, "first", "checkpoint_greedy", [1, 2])
            second = self._write_result(root, "second", "checkpoint_greedy", [1])
            with self.assertRaisesRegex(ValueError, "identical frozen case IDs"):
                build_leaderboard([first, second])


class TestAdaptiveCurriculum(unittest.TestCase):
    def test_sampler_focuses_on_learnable_weakness_band(self) -> None:
        from mage_knight_sdk.evaluation.adaptive import AdaptiveCurriculum

        curriculum = AdaptiveCurriculum(target_low=0.40, target_high=0.70)
        weights = curriculum.weights_from_success_rates({
            "too_hard": 0.05,
            "learnable": 0.55,
            "mastered": 0.95,
        })
        self.assertGreater(weights["learnable"], weights["too_hard"])
        self.assertGreater(weights["learnable"], weights["mastered"])
        self.assertAlmostEqual(sum(weights.values()), 1.0)

    def test_plan_is_reproducible_and_round_trips(self) -> None:
        from mage_knight_sdk.evaluation.adaptive import AdaptiveCurriculum
        from mage_knight_sdk.evaluation.suite import EvaluationSuite

        suite = EvaluationSuite.from_dict({
            "schema_version": 1,
            "suite_id": "adaptive-test",
            "locked": True,
            "buckets": [
                {
                    "bucket_id": name,
                    "category": "combat",
                    "hero": "arythea",
                    "base_seed": 2**31 + index * 100,
                    "count": 2,
                    "max_steps": 50,
                    "success_metric": "fame_positive",
                    "adaptive_eligible": True,
                    "scenario": {
                        "type": "CombatDrill",
                        "enemy_tokens": [enemy],
                        "is_fortified": False,
                    },
                }
                for index, (name, enemy) in enumerate([
                    ("easy", "diggers_1"),
                    ("medium", "prowlers_1"),
                ])
            ],
        })
        cases = [
            {"bucket_id": "easy", "success": True},
            {"bucket_id": "easy", "success": True},
            {"bucket_id": "medium", "success": True},
            {"bucket_id": "medium", "success": False},
        ]
        curriculum = AdaptiveCurriculum()
        first = curriculum.build_plan(suite, cases, total_episodes=1000, seed=7)
        second = curriculum.build_plan(suite, cases, total_episodes=1000, seed=7)
        self.assertEqual(first, second)
        self.assertEqual(sum(phase["episodes"] for phase in first["phases"]), 1000)
        self.assertGreater(
            sum(p["episodes"] for p in first["phases"] if p["bucket_id"] == "medium"),
            sum(p["episodes"] for p in first["phases"] if p["bucket_id"] == "easy"),
        )

        with tempfile.TemporaryDirectory() as tmp:
            target = Path(tmp) / "plan.json"
            target.write_text(json.dumps(first), encoding="utf-8")
            loaded = json.loads(target.read_text(encoding="utf-8"))
            from mage_knight_sdk.sim.rl.curriculum import load_adaptive_curriculum_plan

            schedule = load_adaptive_curriculum_plan(target)
        self.assertEqual(first, loaded)
        self.assertEqual(sum(phase.episodes for phase in schedule.phases), 1000)
        self.assertEqual(schedule.hero, "arythea")
        self.assertEqual(schedule.phases[0].early_term_fame_step, 0)
        self.assertEqual(schedule.source["requirements"], {
            "combat_oracle": False,
            "commerce_oracle": False,
        })

    def test_adaptive_plan_propagates_scenario_id_expansions_and_drill_fields(self) -> None:
        from mage_knight_sdk.evaluation.adaptive import AdaptiveCurriculum
        from mage_knight_sdk.evaluation.suite import EvaluationSuite
        from mage_knight_sdk.sim.rl.curriculum import load_adaptive_curriculum_plan

        suite = EvaluationSuite.from_dict({
            "schema_version": 1,
            "suite_id": "adaptive-conquest",
            "locked": True,
            "buckets": [{
                "bucket_id": "city_drill",
                "category": "combat_mechanics",
                "hero": "arythea",
                "scenario_id": "solo_conquest",
                "enabled_expansions": ["krang"],
                "base_seed": 2**31 + 10,
                "count": 2,
                "max_steps": 350,
                "success_metric": "fame_at_least",
                "success_threshold": 13,
                "adaptive_eligible": True,
                "scenario": {
                    "type": "CombatDrill",
                    "enemy_tokens": ["guardsmen_1", "thugs_1", "shocktroops_1"],
                    "is_fortified": True,
                    "player_level": 5,
                    "city_color": "white",
                },
            }],
        })
        plan = AdaptiveCurriculum().build_plan(
            suite,
            [{"bucket_id": "city_drill", "success": False}],
            total_episodes=100,
            seed=3,
        )
        phase = plan["phases"][0]
        self.assertEqual(phase["scenario_id"], "solo_conquest")
        self.assertEqual(phase["enabled_expansions"], ["krang"])
        with tempfile.TemporaryDirectory() as tmp:
            target = Path(tmp) / "plan.json"
            target.write_text(json.dumps(plan), encoding="utf-8")
            schedule = load_adaptive_curriculum_plan(target)
        rust_payload = json.loads(schedule.phases[0].scenario.to_rust_json() or "{}")
        self.assertEqual(rust_payload["player_level"], 5)
        self.assertEqual(rust_payload["city_color"], "white")

    def test_weighted_sampling_is_deterministic_for_seed(self) -> None:
        from mage_knight_sdk.evaluation.adaptive import weighted_bucket_sequence

        weights = {"a": 0.25, "b": 0.75}
        self.assertEqual(
            weighted_bucket_sequence(weights, 20, random.Random(42)),
            weighted_bucket_sequence(weights, 20, random.Random(42)),
        )

    def test_cli_run_oracle_flags_mark_manifest_as_oracle_anchor(self) -> None:
        from mage_knight_sdk.cli.evaluate import main as eval_main

        suite_payload = {
            "schema_version": 1,
            "suite_id": "cli-oracle-smoke",
            "locked": True,
            "buckets": [{
                "bucket_id": "drill",
                "category": "combat_mechanics",
                "hero": "arythea",
                "scenario_id": "solo_conquest",
                "base_seed": 2**31 + 900,
                "count": 1,
                "max_steps": 40,
                "success_metric": "fame_positive",
                "scenario": {
                    "type": "CombatDrill",
                    "enemy_tokens": ["diggers_1"],
                    "is_fortified": False,
                },
            }],
        }
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            suite_path = root / "suite.json"
            suite_path.write_text(json.dumps(suite_payload), encoding="utf-8")
            exit_code = eval_main([
                "run",
                "--suite", str(suite_path),
                "--random",
                "--combat-oracle",
                "--commerce-oracle",
                "--output-root", str(root / "results"),
            ])
            self.assertEqual(exit_code, 0)
            summaries = list((root / "results" / "cli-oracle-smoke").glob("*/summary.json"))
            self.assertEqual(len(summaries), 1)
            manifest = json.loads(summaries[0].read_text(encoding="utf-8"))["manifest"]
            self.assertEqual(manifest["oracles"], {"combat": True, "commerce": True})
            self.assertEqual(manifest["policy"]["policy_type"], "uniform_random_oracle")
