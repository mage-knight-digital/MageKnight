"""Behavioral tests for #1723 Slice 1: official-score rewards, 7-hero curricula,
preemption-safe --resume, cross-stage --init-weights, reward_config checkpoint metadata,
seed namespace safety, and startup oracle banner.
"""

from __future__ import annotations

import contextlib
import io
import json
import subprocess
import sys
import tempfile
import unittest
from dataclasses import asdict
from pathlib import Path
from typing import Any
from unittest.mock import patch

import numpy as np
import torch

from mage_knight_sdk.cli.train_rl import (
    _curriculum_effective_episodes,
    _extract_resume_curriculum_state,
    _train_curriculum,
    main as train_rl_main,
)
from mage_knight_sdk.sim.rl.curriculum import (
    CURRICULA,
    CurriculumPhase,
    CurriculumSchedule,
    TrainingScenario,
    load_adaptive_curriculum_plan,
)
from mage_knight_sdk.sim.rl.policy_gradient import (
    PolicyGradientConfig,
    ReinforcePolicy,
)
from mage_knight_sdk.sim.rl.rewards import (
    UNSUPPORTED_NATIVE_REWARD_FIELDS,
    EpisodeRewardAccumulator,
    RewardBreakdown,
    RewardConfig,
    StepRewardSignals,
    validate_reward_config_for_native,
)
from mage_knight_sdk.sim.rl.vec_env_runner import (
    EpisodeTracker,
    collect_fixed_horizon_rollout,
)


def _small_policy_args() -> list[str]:
    return [
        "--device", "cpu",
        "--embedding-dim", "8",
        "--d-model", "32",
        "--n-heads", "2",
        "--n-layers", "1",
        "--ffn-mult", "2",
    ]


def _small_policy(**overrides: Any) -> ReinforcePolicy:
    kwargs: dict[str, Any] = {
        "embedding_dim": 8,
        "d_model": 32,
        "n_heads": 2,
        "n_layers": 1,
        "ffn_mult": 2,
        "device": "cpu",
    }
    kwargs.update(overrides)
    return ReinforcePolicy(PolicyGradientConfig(**kwargs))


class OfficialScoreRewardsTest(unittest.TestCase):
    def test_accumulator_and_native_validation_for_score_and_objective_deltas(self) -> None:
        self.assertIn("game_score_delta_scale", UNSUPPORTED_NATIVE_REWARD_FIELDS)
        self.assertIn("objective_score_delta_scale", UNSUPPORTED_NATIVE_REWARD_FIELDS)

        for field_name in ("game_score_delta_scale", "objective_score_delta_scale"):
            with self.subTest(field_name=field_name):
                with self.assertRaises(ValueError):
                    validate_reward_config_for_native(RewardConfig(**{field_name: 1.0}))
                with tempfile.TemporaryDirectory() as tmp:
                    run_dir = Path(tmp) / "should_not_exist"
                    stderr = io.StringIO()
                    with contextlib.redirect_stderr(stderr):
                        rc = train_rl_main([
                            "--ppo",
                            "--episodes", "1",
                            "--checkpoint-dir", str(run_dir),
                            f"--{field_name.replace('_', '-')}", "1.0",
                        ])
                    self.assertEqual(rc, 2)
                    self.assertFalse(run_dir.exists())

        cfg = RewardConfig(
            fame_delta_scale=0.0,
            game_score_delta_scale=1.0,
            objective_score_delta_scale=0.5,
        )
        acc = EpisodeRewardAccumulator()
        r1 = acc.record_step(
            cfg,
            0.99,
            StepRewardSignals(fame_delta=4, game_score_delta=14, objective_score_delta=10),
        )
        r2 = acc.record_step(
            cfg,
            0.99,
            StepRewardSignals(fame_delta=6, game_score_delta=31, objective_score_delta=25),
        )
        self.assertAlmostEqual(r1, 14.0 + 5.0)
        self.assertAlmostEqual(r2, 31.0 + 12.5)
        bd = acc.breakdown()
        self.assertAlmostEqual(bd.fame, 0.0)
        self.assertAlmostEqual(bd.game_score_delta, 45.0)
        self.assertAlmostEqual(bd.objective_score_delta, 17.5)

        acc.reset()
        self.assertEqual(acc.breakdown(), RewardBreakdown())

    def test_vectorized_solo_conquest_game_score_telescoping_parity(self) -> None:
        """Real Rust PyVecEnv Solo Conquest rollout confirms sum(game_score_deltas) == game_score."""
        from mk_python import PyVecEnv

        vec_env = PyVecEnv(
            num_envs=4,
            base_seed=101,
            hero="random",
            max_steps=4000,
            combat_oracle=True,
            commerce_oracle=True,
            early_term_fame_step=0,
            scenario_id="solo_conquest",
            encoder_version=2,
        )
        policy = _small_policy()
        reward_cfg = RewardConfig(
            fame_delta_scale=0.0,
            game_score_delta_scale=1.0,
            objective_score_delta_scale=0.0,
            achievement_reward_scale=0.0,
            wound_penalty=0.0,
        )
        tracker = EpisodeTracker()
        natural_metas = []
        for _ in range(40):
            res = collect_fixed_horizon_rollout(
                vec_env,
                policy,
                reward_cfg,
                rollout_steps=64,
                tracker=tracker,
            )
            natural_metas.extend(m for m in res.episode_metas if not m.truncated)
            if natural_metas:
                break

        self.assertTrue(natural_metas, "Expected at least one natural-end solo_conquest episode")
        for meta in natural_metas:
            self.assertAlmostEqual(meta.reward_breakdown.game_score_delta, float(meta.game_score), places=5)
            self.assertAlmostEqual(meta.total_reward, float(meta.game_score), places=5)
            self.assertAlmostEqual(meta.reward_breakdown.fame, 0.0)
            self.assertAlmostEqual(meta.reward_breakdown.achievement, 0.0)
            self.assertAlmostEqual(meta.reward_breakdown.wound_penalty, 0.0)
            self.assertAlmostEqual(meta.reward_breakdown.objective_score_delta, 0.0)

    def test_vec_env_runner_wires_game_and_objective_score_deltas(self) -> None:
        """City 1 (+10) and City 2 (+25) objective deltas propagate with zero double-counting."""
        from mk_python import PyVecEnv

        real_env = PyVecEnv(
            num_envs=1,
            base_seed=7,
            hero="arythea",
            max_steps=3,
            scenario_id="solo_conquest",
            encoder_version=2,
        )

        class _InjectedCityDeltaEnv:
            def __init__(self, inner: Any) -> None:
                self._inner = inner
                self._step = 0

            def num_envs(self) -> int:
                return self._inner.num_envs()

            def seeds(self) -> list[int]:
                return self._inner.seeds()

            def heroes(self) -> list[str]:
                return self._inner.heroes()

            def encode_batch(self) -> dict[str, Any]:
                return self._inner.encode_batch()

            def step_batch(self, actions: Any) -> dict[str, Any]:
                res = self._inner.step_batch(actions)
                self._step += 1
                if self._step == 1:
                    res["objective_score_deltas"] = np.array([10], dtype=np.int32)
                    res["game_score_deltas"] = np.array([14], dtype=np.int32)
                elif self._step == 2:
                    res["objective_score_deltas"] = np.array([25], dtype=np.int32)
                    res["game_score_deltas"] = np.array([31], dtype=np.int32)
                else:
                    res["objective_score_deltas"] = np.array([0], dtype=np.int32)
                    res["game_score_deltas"] = np.array([0], dtype=np.int32)
                return res

        policy = _small_policy()
        reward_cfg = RewardConfig(
            fame_delta_scale=0.0,
            game_score_delta_scale=1.0,
            objective_score_delta_scale=1.0,
            achievement_reward_scale=0.0,
            wound_penalty=0.0,
            terminal_max_steps_penalty=0.0,
        )
        collection = collect_fixed_horizon_rollout(
            _InjectedCityDeltaEnv(real_env),
            policy,
            reward_cfg,
            rollout_steps=3,
        )
        self.assertEqual(collection.total_episodes, 1)
        meta = collection.episode_metas[0]
        self.assertAlmostEqual(meta.reward_breakdown.objective_score_delta, 35.0)
        self.assertAlmostEqual(meta.reward_breakdown.game_score_delta, 45.0)
        self.assertAlmostEqual(meta.total_reward, 80.0)


class PureNeuralCurriculaAndAdaptivePlanTest(unittest.TestCase):
    def test_combat_drill_serializes_player_level_and_city_color(self) -> None:
        scenario = TrainingScenario.combat_drill(
            enemy_tokens=["guardsmen_1", "thugs_1"],
            is_fortified=True,
            player_level=5,
            city_color="white",
        )
        payload = json.loads(scenario.to_rust_json() or "{}")
        self.assertEqual(payload["type"], "CombatDrill")
        self.assertEqual(payload["player_level"], 5)
        self.assertEqual(payload["city_color"], "white")
        self.assertTrue(payload["is_fortified"])

    def test_adaptive_plan_preserves_scenario_id_expansions_and_random_hero(self) -> None:
        plan = {
            "schema_version": 1,
            "plan_type": "adaptive_curriculum",
            "source_suite_id": "mk-solo-conquest-v1",
            "source_suite_hash": "deadbeef",
            "target_success_band": [0.4, 0.7],
            "requirements": {"combat_oracle": False, "commerce_oracle": False},
            "phases": [
                {
                    "name": "p1_city",
                    "hero": "RANDOM",
                    "episodes": 2,
                    "max_steps": 4,
                    "early_term_fame_step": 0,
                    "scenario_id": "solo_conquest",
                    "enabled_expansions": ["krang"],
                    "scenario": {
                        "type": "CombatDrill",
                        "enemy_tokens": ["guardsmen_1"],
                        "is_fortified": True,
                        "player_level": 5,
                        "city_color": "white",
                    },
                    "reward_config": {"game_score_delta_scale": 1.0, "fame_delta_scale": 0.0},
                },
            ],
        }
        import mk_python

        real_vec_env = mk_python.PyVecEnv
        recorded_kwargs: list[dict[str, Any]] = []

        def recording_vec_env(*args: Any, **kwargs: Any) -> Any:
            recorded_kwargs.append(dict(kwargs))
            return real_vec_env(*args, **kwargs)

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            plan_path = root / "plan.json"
            plan_path.write_text(json.dumps(plan), encoding="utf-8")
            schedule = load_adaptive_curriculum_plan(plan_path)
            self.assertEqual(schedule.hero, "random")
            self.assertEqual(schedule.phases[0].scenario_id, "solo_conquest")
            self.assertEqual(schedule.phases[0].enabled_expansions, ("krang",))

            run_dir = root / "adaptive_run"
            with patch.object(mk_python, "PyVecEnv", side_effect=recording_vec_env):
                rc = train_rl_main([
                    "--ppo",
                    "--curriculum-plan", str(plan_path),
                    "--expansions", "lost_legion",
                    "--num-envs", "2",
                    "--rollout-steps", "4",
                    "--ppo-epochs", "1",
                    "--mini-batch-size", "8",
                    "--checkpoint-dir", str(run_dir),
                    "--no-final-checkpoint",
                    *_small_policy_args(),
                ])
            self.assertEqual(rc, 0)
            self.assertEqual(len(recorded_kwargs), 1)
            self.assertEqual(recorded_kwargs[0]["hero"], "random")
            self.assertEqual(recorded_kwargs[0]["scenario_id"], "solo_conquest")
            self.assertEqual(recorded_kwargs[0]["enabled_expansions"], ["krang", "lost_legion"])
            manifest = json.loads((run_dir / "run_config.json").read_text(encoding="utf-8"))
            self.assertEqual(manifest["curriculum"]["phases"][0]["scenario_id"], "solo_conquest")
            self.assertEqual(
                manifest["curriculum"]["phases"][0]["enabled_expansions"],
                ["krang", "lost_legion"],
            )

    def test_full_game_training_scenario_serialization_and_validation(self) -> None:
        """TrainingScenario.full_game validates types/keys and keeps vanilla serialization None."""
        self.assertIsNone(TrainingScenario.full_game().to_rust_json())
        self.assertIsNone(
            TrainingScenario(kind="full_game", params={"starting_level": None}).to_rust_json()
        )
        self.assertEqual(
            TrainingScenario.from_rust_dict({"type": "FullGame"}),
            TrainingScenario.full_game(),
        )

        ramp = TrainingScenario.full_game(
            starting_level=4,
            higher_level_influence_per_level=8,
            city_levels=(2, 4),
        )
        raw_json = ramp.to_rust_json()
        self.assertIsNotNone(raw_json)
        parsed = json.loads(raw_json)
        self.assertEqual(
            parsed,
            {
                "type": "FullGame",
                "starting_level": 4,
                "higher_level_influence_per_level": 8,
                "city_levels": [2, 4],
            },
        )
        self.assertEqual(TrainingScenario.from_rust_dict(parsed), ramp)

        # Unknown keys fail in both from_rust_dict and to_rust_json.
        with self.assertRaises(ValueError):
            TrainingScenario.from_rust_dict({"type": "FullGame", "city_level": [2, 4]})
        with self.assertRaises(ValueError):
            TrainingScenario(kind="full_game", params={"city_level": [2, 4]}).to_rust_json()

        # Invalid types (bools, strings) fail cleanly.
        for kwargs in (
            {"starting_level": True},
            {"higher_level_influence_per_level": False},
            {"city_levels": "24"},
            {"city_levels": [True, 4]},
            {"city_levels": ["2", "4"]},
        ):
            with self.subTest(kwargs=kwargs):
                with self.assertRaises(ValueError):
                    TrainingScenario.full_game(**kwargs)

    def test_new_curricula_contracts_and_zero_warnings_across_all_seven_heroes(self) -> None:
        """All 7 heroes step cleanly through every phase of pure_neural_skill, solo_conquest,
        and solo_conquest_ramp with zero warnings and strict single-axis ramp contracts.
        """
        self.assertNotIn("solo_conquest_mixed", CURRICULA)

        for name in ("pure_neural_skill", "solo_conquest", "solo_conquest_ramp"):
            self.assertIn(name, CURRICULA)
            schedule = CURRICULA[name]()
            self.assertEqual(schedule.hero, "random")
            self.assertGreaterEqual(len(schedule.phases), 1)
            for phase in schedule.phases:
                self.assertEqual(phase.early_term_fame_step, 0, msg=f"{name}/{phase.name}")
                if name in ("solo_conquest", "solo_conquest_ramp"):
                    rc = phase.reward_config
                    self.assertEqual(rc.game_score_delta_scale, 1.0, msg=f"{name}/{phase.name}")
                    self.assertEqual(rc.fame_delta_scale, 0.0, msg=f"{name}/{phase.name}")
                    self.assertEqual(rc.achievement_reward_scale, 0.0, msg=f"{name}/{phase.name}")
                    self.assertEqual(rc.wound_penalty, 0.0, msg=f"{name}/{phase.name}")
                    self.assertEqual(rc.objective_score_delta_scale, 0.0, msg=f"{name}/{phase.name}")

        # pure_neural_skill: 5 basic combat drills (no god-hand L5/L8 city drills) + 25k First Recon = 90k.
        skill_phases = CURRICULA["pure_neural_skill"]().phases
        self.assertEqual(len(skill_phases), 6)
        self.assertEqual(sum(p.episodes for p in skill_phases), 90000)
        self.assertEqual(
            [p.scenario.kind for p in skill_phases],
            ["combat_drill"] * 5 + ["full_game"],
        )
        for p in skill_phases[:5]:
            self.assertNotIn("player_level", p.scenario.params)
            self.assertNotIn("city_color", p.scenario.params)
        self.assertEqual(skill_phases[-1].name, "first_recon_full")
        self.assertEqual(skill_phases[-1].episodes, 25000)
        self.assertEqual(skill_phases[-1].scenario_id, "first_reconnaissance")

        # solo_conquest_ramp: 7 single-axis phases totaling 200k episodes.
        ramp_phases = CURRICULA["solo_conquest_ramp"]().phases
        self.assertEqual(len(ramp_phases), 7)
        self.assertEqual(sum(p.episodes for p in ramp_phases), 200000)
        expected_steps = [
            (4, [2, 4]),
            (3, [2, 4]),
            (2, [2, 4]),
            (1, [2, 4]),
            (1, [3, 5]),
            (1, [4, 6]),
            (None, None),
        ]
        observed_steps = []
        for p, (exp_lvl, exp_cities) in zip(ramp_phases, expected_steps, strict=True):
            self.assertEqual(p.scenario.kind, "full_game", msg=p.name)
            self.assertEqual(p.scenario_id, "solo_conquest", msg=p.name)
            self.assertEqual(p.scenario.params.get("starting_level"), exp_lvl, msg=p.name)
            self.assertEqual(p.scenario.params.get("city_levels"), exp_cities, msg=p.name)
            observed_steps.append((exp_lvl or 1, exp_cities or [5, 8]))
        # Strict single-axis monotonicity: never drop starting_level and raise cities together.
        for (prev_lvl, prev_cities), (curr_lvl, curr_cities) in zip(
            observed_steps, observed_steps[1:], strict=False
        ):
            level_changed = curr_lvl != prev_lvl
            cities_changed = curr_cities != prev_cities
            self.assertTrue(level_changed ^ cities_changed)
            self.assertLessEqual(curr_lvl, prev_lvl)
            self.assertGreaterEqual(curr_cities, prev_cities)

        # Subprocess captures real OS-level fd 2 stderr from Rust eprintln! calls.
        probe_code = """
import json
import numpy as np
from mk_python import PyVecEnv, TERMINATION_CAUSE_EARLY_ZERO_FAME
from mage_knight_sdk.sim.hero_selection import ALL_HEROES
from mage_knight_sdk.sim.rl.curriculum import CURRICULA

checked = 0
for name in ("pure_neural_skill", "solo_conquest", "solo_conquest_ramp"):
    schedule = CURRICULA[name]()
    for phase in schedule.phases:
        env = PyVecEnv(
            num_envs=len(ALL_HEROES),
            base_seed=1,
            hero="random",
            max_steps=8,
            scenario=phase.scenario.to_rust_json(),
            combat_oracle=False,
            commerce_oracle=False,
            early_term_fame_step=phase.resolve_early_term_fame_step(60),
            scenario_id=phase.scenario_id or "first_reconnaissance",
            enabled_expansions=list(phase.enabled_expansions) if phase.enabled_expansions else None,
            encoder_version=2,
        )
        heroes = set(env.heroes())
        assert heroes == set(ALL_HEROES), f"{name}/{phase.name}: {heroes}"
        expected_level = phase.scenario.params.get("starting_level")
        for step_idx in range(4):
            batch = env.encode_batch()
            assert np.all(batch["action_counts"] > 0), f"{name}/{phase.name}: 0 legal actions"
            res = env.step_batch([0] * len(ALL_HEROES))
            assert not np.any(res["panicked"]), f"{name}/{phase.name}: panicked"
            assert not np.any(res["termination_causes"] == TERMINATION_CAUSE_EARLY_ZERO_FAME), (
                f"{name}/{phase.name}: unexpected early_zero_fame truncation"
            )
            if step_idx == 0 and expected_level is not None:
                assert np.all(res["player_levels"] >= expected_level), (
                    f"{name}/{phase.name}: expected player_levels >= {expected_level}, got {res['player_levels']}"
                )
        checked += 1
print(json.dumps({"checked_phases": checked}))
"""
        proc = subprocess.run(
            [sys.executable, "-c", probe_code],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(proc.returncode, 0, msg=f"stdout:\n{proc.stdout}\nstderr:\n{proc.stderr}")
        self.assertNotIn("hand_override", proc.stderr)
        self.assertNotIn("not found in deck", proc.stderr)
        summary = json.loads(proc.stdout.strip().splitlines()[-1])
        expected_total = sum(
            len(CURRICULA[name]().phases)
            for name in ("pure_neural_skill", "solo_conquest", "solo_conquest_ramp")
        )
        self.assertEqual(summary["checked_phases"], expected_total)


class PreemptionResumeAndInitWeightsTest(unittest.TestCase):
    def _three_phase_schedule(self) -> CurriculumSchedule:
        reward = RewardConfig(fame_delta_scale=1.0)
        return CurriculumSchedule(
            hero="arythea",
            phases=[
                CurriculumPhase("p0_warmup", TrainingScenario.full_game(), reward, episodes=4, max_steps=2, early_term_fame_step=0),
                CurriculumPhase("p1_mid", TrainingScenario.full_game(), reward, episodes=8, max_steps=2, early_term_fame_step=0),
                CurriculumPhase("p2_final", TrainingScenario.full_game(), reward, episodes=4, max_steps=2, early_term_fame_step=0),
            ],
        )

    def test_preemption_mid_phase_1_resumes_without_phase0_restart_or_lr_jump(self) -> None:
        """Preempting mid-Phase 1 skips Phase 0, runs only remaining Phase 1 eps, enters Phase 2,
        and maintains strictly monotonic LR decay identical to an uninterrupted run.
        """
        schedule = self._three_phase_schedule()
        base_lr = 1e-3

        def _make_args(checkpoint_every: int = 4) -> Any:
            import argparse

            return argparse.Namespace(
                curriculum="test_3phase",
                hero="arythea",
                seed=10,
                batch_episodes=2,
                num_envs=2,
                rollout_steps=4,
                ppo_epochs=1,
                clip_epsilon=0.2,
                gae_lambda=0.95,
                max_grad_norm=0.5,
                mini_batch_size=8,
                target_kl=None,
                lr_decay=True,
                entropy_floor=0.0,
                combat_oracle=False,
                commerce_oracle=False,
                early_term_fame_step=0,
                checkpoint_every=checkpoint_every,
                no_final_checkpoint=False,
                scenario_id="first_reconnaissance",
                expansions=None,
                reward_norm="none",
            )

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            ckpt_dir = root / "checkpoints"
            ckpt_dir.mkdir()
            metrics_path = root / "training_log.ndjson"

            # Phase 1a: Simulate run 1 preempted mid-Phase 1 (right after episode 8 checkpoint).
            policy1 = _small_policy(learning_rate=base_lr)
            lrs_run1: list[float] = []
            orig_opt = policy1.optimize_ppo_batch

            def _preempt_after_ep8(*args: Any, **kwargs: Any) -> Any:
                lrs_run1.append(float(policy1._optimizer.param_groups[0]["lr"]))
                return orig_opt(*args, **kwargs)

            orig_save = policy1.save_checkpoint

            class _SimulatedPreemption(Exception):
                pass

            def _save_and_preempt(path: str | Path, *args: Any, **kwargs: Any) -> None:
                orig_save(path, *args, **kwargs)
                if Path(path).name == "policy_ep_000008.pt":
                    raise _SimulatedPreemption()

            with (
                patch.object(policy1, "optimize_ppo_batch", side_effect=_preempt_after_ep8),
                patch.object(policy1, "save_checkpoint", side_effect=_save_and_preempt),
            ):
                with self.assertRaises(_SimulatedPreemption):
                    _train_curriculum(
                        _make_args(),
                        policy1,
                        ckpt_dir,
                        metrics_path,
                        tb=None,
                        resolved_schedule=schedule,
                    )

            preempt_ckpt = ckpt_dir / "policy_ep_000008.pt"
            self.assertTrue(preempt_ckpt.is_file())
            _, saved_meta = ReinforcePolicy.load_checkpoint(preempt_ckpt, device_override="cpu")
            self.assertEqual(saved_meta["episode"], 8)
            self.assertEqual(saved_meta["phase_index"], 1)
            self.assertEqual(saved_meta["phase_episodes_done"], 4)
            self.assertEqual(saved_meta["lr_total_episodes"], 16)
            self.assertEqual(saved_meta["reward_config"], asdict(schedule.phases[1].reward_config))

            # Phase 1b: Resume from the preemption checkpoint via train_rl_main.
            lrs_run2: list[float] = []
            orig_cls_opt = ReinforcePolicy.optimize_ppo_batch

            def _record_resumed_lr(self_pol: ReinforcePolicy, *args: Any, **kwargs: Any) -> Any:
                lrs_run2.append(float(self_pol._optimizer.param_groups[0]["lr"]))
                return orig_cls_opt(self_pol, *args, **kwargs)

            with (
                patch.dict(CURRICULA, {"test_3phase": self._three_phase_schedule}),
                patch.object(ReinforcePolicy, "optimize_ppo_batch", autospec=True, side_effect=_record_resumed_lr),
            ):
                rc = train_rl_main([
                    "--ppo",
                    "--curriculum", "test_3phase",
                    "--hero", "arythea",
                    "--seed", "10",
                    "--num-envs", "2",
                    "--rollout-steps", "4",
                    "--ppo-epochs", "1",
                    "--mini-batch-size", "8",
                    "--lr-decay",
                    "--checkpoint-every", "4",
                    "--no-combat-oracle",
                    "--no-commerce-oracle",
                    "--resume", str(preempt_ckpt),
                    "--checkpoint-dir", str(root),
                    "--device", "cpu",
                ])
            self.assertEqual(rc, 0)

            records = [
                json.loads(line)
                for line in metrics_path.read_text(encoding="utf-8").splitlines()
            ]
            self.assertEqual([r["episode"] for r in records], list(range(1, 17)))
            phases_logged = [r["phase"] for r in records]
            self.assertEqual(
                phases_logged,
                ["p0_warmup"] * 4 + ["p1_mid"] * 8 + ["p2_final"] * 4,
            )

            all_lrs = lrs_run1 + lrs_run2
            self.assertEqual(len(all_lrs), 4)
            self.assertAlmostEqual(all_lrs[0], base_lr * 1.00, places=9)
            self.assertAlmostEqual(all_lrs[1], base_lr * 0.75, places=9)
            self.assertAlmostEqual(all_lrs[2], base_lr * 0.50, places=9)
            self.assertAlmostEqual(all_lrs[3], base_lr * 0.25, places=9)

            # Resuming from completed final checkpoint must not restart Phase 0.
            final_ckpt = ckpt_dir / "policy_final.pt"
            self.assertTrue(final_ckpt.is_file())
            stdout_done = io.StringIO()
            with (
                patch.dict(CURRICULA, {"test_3phase": self._three_phase_schedule}),
                contextlib.redirect_stdout(stdout_done),
            ):
                rc_done = train_rl_main([
                    "--ppo",
                    "--curriculum", "test_3phase",
                    "--hero", "arythea",
                    "--seed", "10",
                    "--num-envs", "2",
                    "--rollout-steps", "4",
                    "--resume", str(final_ckpt),
                    "--checkpoint-dir", str(root),
                    "--device", "cpu",
                ])
            self.assertEqual(rc_done, 0)
            self.assertIn("All curriculum phases already completed", stdout_done.getvalue())
            records_after = metrics_path.read_text(encoding="utf-8").splitlines()
            self.assertEqual(len(records_after), 16)

            # Resuming from a Phase 0 boundary checkpoint skips Phase 0 cleanly and starts Phase 1.
            phase0_ckpt = ckpt_dir / "policy_phase_0_p0_warmup.pt"
            self.assertTrue(phase0_ckpt.is_file())
            from_p0_dir = root / "from_p0_boundary"
            with patch.dict(CURRICULA, {"test_3phase": self._three_phase_schedule}):
                rc_p0 = train_rl_main([
                    "--ppo",
                    "--curriculum", "test_3phase",
                    "--hero", "arythea",
                    "--seed", "10",
                    "--num-envs", "2",
                    "--rollout-steps", "4",
                    "--ppo-epochs", "1",
                    "--mini-batch-size", "8",
                    "--lr-decay",
                    "--no-combat-oracle",
                    "--no-commerce-oracle",
                    "--resume", str(phase0_ckpt),
                    "--checkpoint-dir", str(from_p0_dir),
                    "--device", "cpu",
                ])
            self.assertEqual(rc_p0, 0)
            p0_resumed_records = [
                json.loads(line)
                for line in (from_p0_dir / "training_log.ndjson").read_text(encoding="utf-8").splitlines()
            ]
            self.assertEqual(
                [r["phase"] for r in p0_resumed_records],
                ["p1_mid"] * 8 + ["p2_final"] * 4,
            )
            # Resuming into a new checkpoint-dir without run_config.json writes one.
            self.assertTrue((from_p0_dir / "run_config.json").is_file())

            # Resuming into a dir with an existing run_config.json preserves it.
            sentinel_manifest = {"preserved": True}
            (from_p0_dir / "run_config.json").write_text(
                json.dumps(sentinel_manifest), encoding="utf-8",
            )
            with patch.dict(CURRICULA, {"test_3phase": self._three_phase_schedule}):
                rc_preserve = train_rl_main([
                    "--ppo",
                    "--curriculum", "test_3phase",
                    "--hero", "arythea",
                    "--seed", "10",
                    "--num-envs", "2",
                    "--rollout-steps", "4",
                    "--resume", str(final_ckpt),
                    "--checkpoint-dir", str(from_p0_dir),
                    "--device", "cpu",
                ])
            self.assertEqual(rc_preserve, 0)
            self.assertEqual(
                json.loads((from_p0_dir / "run_config.json").read_text(encoding="utf-8")),
                sentinel_manifest,
            )

            # Resuming a checkpoint from one curriculum against a different curriculum fails fast
            # with exit code 2 (before creating run_dir) and directs the user to --init-weights.
            mismatch_dir = root / "mismatch_curriculum"
            mismatch_err = io.StringIO()
            with contextlib.redirect_stderr(mismatch_err):
                rc_mismatch = train_rl_main([
                    "--ppo",
                    "--curriculum", "solo_conquest",
                    "--hero", "arythea",
                    "--resume", str(preempt_ckpt),
                    "--checkpoint-dir", str(mismatch_dir),
                    "--device", "cpu",
                ])
            self.assertEqual(rc_mismatch, 2)
            self.assertIn("--init-weights", mismatch_err.getvalue())
            self.assertFalse(mismatch_dir.exists())

    def test_curriculum_effective_episodes_caps_phase_overshoot(self) -> None:
        schedule = self._three_phase_schedule()  # budgets: [4, 8, 4] -> total 16
        self.assertEqual(_curriculum_effective_episodes(schedule, 0, 0), 0)
        self.assertEqual(_curriculum_effective_episodes(schedule, 0, 2), 2)
        self.assertEqual(_curriculum_effective_episodes(schedule, 0, 50), 4)
        self.assertEqual(_curriculum_effective_episodes(schedule, 1, 0), 4)
        self.assertEqual(_curriculum_effective_episodes(schedule, 1, 5), 9)
        self.assertEqual(_curriculum_effective_episodes(schedule, 1, 99), 12)
        self.assertEqual(_curriculum_effective_episodes(schedule, 2, 0), 12)
        self.assertEqual(_curriculum_effective_episodes(schedule, 2, 10), 16)
        self.assertEqual(_curriculum_effective_episodes(schedule, 1, -3), 4)
        self.assertEqual(_curriculum_effective_episodes(schedule, -1, 5), 0)
        self.assertEqual(_curriculum_effective_episodes(schedule, 3, 0), 16)
        empty = CurriculumSchedule(hero="arythea", phases=[])
        self.assertEqual(_curriculum_effective_episodes(empty, 0, 5), 0)

    def test_curriculum_lr_decay_survives_earlier_phase_overshoot_and_legacy_preemption(self) -> None:
        """Fast Phase 0 rollout overshoot past the entire schedule episode budget must not
        collapse Phase 1 LR to zero, including across a legacy-resume preemption boundary.
        """
        import argparse

        reward = RewardConfig(fame_delta_scale=1.0)

        def _overshoot_schedule() -> CurriculumSchedule:
            return CurriculumSchedule(
                hero="arythea",
                phases=[
                    # With num_envs=4, rollout_steps=6, max_steps=2 -> 12 eps in 1 rollout (> total 9)
                    CurriculumPhase("p0_fast", TrainingScenario.full_game(), reward, episodes=1, max_steps=2, early_term_fame_step=0),
                    # With num_envs=4, rollout_steps=6, max_steps=4 -> 4 eps in rollout 1, 8 eps in rollout 2
                    CurriculumPhase("p1_main", TrainingScenario.full_game(), reward, episodes=8, max_steps=4, early_term_fame_step=0),
                ],
            )

        schedule = _overshoot_schedule()
        base_lr = 1e-3

        def _make_args(checkpoint_every: int = 0) -> Any:
            return argparse.Namespace(
                curriculum="test_overshoot",
                hero="arythea",
                seed=7,
                batch_episodes=4,
                num_envs=4,
                rollout_steps=6,
                ppo_epochs=1,
                clip_epsilon=0.2,
                gae_lambda=0.95,
                max_grad_norm=0.5,
                mini_batch_size=8,
                target_kl=None,
                lr_decay=True,
                entropy_floor=0.0,
                combat_oracle=False,
                commerce_oracle=False,
                early_term_fame_step=0,
                checkpoint_every=checkpoint_every,
                no_final_checkpoint=False,
                scenario_id="first_reconnaissance",
                expansions=None,
                reward_norm="none",
            )

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)

            # Part 1: Fresh curriculum run where Phase 0 completes 12 eps (overshooting total budget 9).
            fresh_ckpt_dir = root / "fresh_ckpts"
            fresh_ckpt_dir.mkdir()
            fresh_metrics = root / "fresh_metrics.ndjson"
            policy_fresh = _small_policy(learning_rate=base_lr)
            fresh_lrs: list[float] = []
            orig_opt = policy_fresh.optimize_ppo_batch

            def _record_fresh_lr(*args: Any, **kwargs: Any) -> Any:
                fresh_lrs.append(float(policy_fresh._optimizer.param_groups[0]["lr"]))
                return orig_opt(*args, **kwargs)

            with patch.object(policy_fresh, "optimize_ppo_batch", side_effect=_record_fresh_lr):
                rc = _train_curriculum(
                    _make_args(checkpoint_every=0),
                    policy_fresh,
                    fresh_ckpt_dir,
                    fresh_metrics,
                    tb=None,
                    resolved_schedule=schedule,
                )
            self.assertEqual(rc, 0)
            fresh_records = [
                json.loads(line)
                for line in fresh_metrics.read_text(encoding="utf-8").splitlines()
            ]
            p0_count = sum(1 for r in fresh_records if r["phase"] == "p0_fast")
            self.assertGreater(p0_count, 9, "Expected Phase 0 rollout to overshoot total schedule budget")
            # 3 PPO updates: Phase 0 rollout 1 (eff=0/9), Phase 1 rollout 1 (eff=1/9), Phase 1 rollout 2 (eff=5/9).
            self.assertEqual(len(fresh_lrs), 3)
            self.assertAlmostEqual(fresh_lrs[0], base_lr * (1.0 - 0 / 9), places=9)
            self.assertAlmostEqual(fresh_lrs[1], base_lr * (1.0 - 1 / 9), places=9)
            self.assertAlmostEqual(fresh_lrs[2], base_lr * (1.0 - 5 / 9), places=9)

            # Part 2: Legacy non-curriculum resume (offset=10 -> lr_total=19) with Phase 0 overshoot,
            # preempted after Phase 1 rollout 1, then resumed via train_rl_main.
            legacy_dir = root / "legacy_run"
            legacy_ckpt_dir = legacy_dir / "checkpoints"
            legacy_ckpt_dir.mkdir(parents=True)
            legacy_metrics = legacy_dir / "training_log.ndjson"
            policy_leg = _small_policy(learning_rate=base_lr)
            leg_lrs_run1: list[float] = []
            orig_leg_opt = policy_leg.optimize_ppo_batch
            orig_leg_save = policy_leg.save_checkpoint

            class _PreemptLegacy(Exception):
                pass

            def _record_leg_lr(*args: Any, **kwargs: Any) -> Any:
                leg_lrs_run1.append(float(policy_leg._optimizer.param_groups[0]["lr"]))
                return orig_leg_opt(*args, **kwargs)

            def _save_and_preempt_p1(path: str | Path, *args: Any, **kwargs: Any) -> None:
                orig_leg_save(path, *args, **kwargs)
                meta = kwargs.get("metadata") or {}
                if meta.get("phase_index") == 1 and meta.get("phase_episodes_done") == 4:
                    raise _PreemptLegacy()

            with (
                patch.object(policy_leg, "optimize_ppo_batch", side_effect=_record_leg_lr),
                patch.object(policy_leg, "save_checkpoint", side_effect=_save_and_preempt_p1),
            ):
                with self.assertRaises(_PreemptLegacy):
                    _train_curriculum(
                        _make_args(checkpoint_every=1),
                        policy_leg,
                        legacy_ckpt_dir,
                        legacy_metrics,
                        tb=None,
                        resume_episode_offset=10,
                        resume_curriculum_state=None,
                        resolved_schedule=schedule,
                    )

            self.assertEqual(len(leg_lrs_run1), 2)
            self.assertAlmostEqual(leg_lrs_run1[0], base_lr * (1.0 - 10 / 19), places=9)
            self.assertAlmostEqual(leg_lrs_run1[1], base_lr * (1.0 - 11 / 19), places=9)

            preempt_ckpts = sorted(legacy_ckpt_dir.glob("policy_ep_*.pt"))
            self.assertTrue(preempt_ckpts)
            preempt_ckpt = preempt_ckpts[-1]
            _, preempt_meta = ReinforcePolicy.load_checkpoint(preempt_ckpt, device_override="cpu")
            self.assertEqual(preempt_meta["phase_index"], 1)
            self.assertEqual(preempt_meta["phase_episodes_done"], 4)
            self.assertEqual(preempt_meta["lr_completed_episodes"], 15)
            self.assertEqual(preempt_meta["lr_total_episodes"], 19)
            self.assertGreater(preempt_meta["episode"], 19)

            leg_lrs_run2: list[float] = []
            orig_cls_opt = ReinforcePolicy.optimize_ppo_batch

            def _record_leg_run2_lr(self_pol: ReinforcePolicy, *args: Any, **kwargs: Any) -> Any:
                leg_lrs_run2.append(float(self_pol._optimizer.param_groups[0]["lr"]))
                return orig_cls_opt(self_pol, *args, **kwargs)

            with (
                patch.dict(CURRICULA, {"test_overshoot": _overshoot_schedule}),
                patch.object(ReinforcePolicy, "optimize_ppo_batch", autospec=True, side_effect=_record_leg_run2_lr),
            ):
                rc_resume = train_rl_main([
                    "--ppo",
                    "--curriculum", "test_overshoot",
                    "--hero", "arythea",
                    "--seed", "7",
                    "--num-envs", "4",
                    "--rollout-steps", "6",
                    "--ppo-epochs", "1",
                    "--mini-batch-size", "8",
                    "--lr-decay",
                    "--no-combat-oracle",
                    "--no-commerce-oracle",
                    "--resume", str(preempt_ckpt),
                    "--checkpoint-dir", str(legacy_dir),
                    "--device", "cpu",
                ])
            self.assertEqual(rc_resume, 0)
            self.assertEqual(len(leg_lrs_run2), 1)
            self.assertAlmostEqual(leg_lrs_run2[0], base_lr * (1.0 - 15 / 19), places=9)

    def test_resume_with_shortened_episodes_override_preserves_completed_lr_progress(self) -> None:
        """Resuming a curriculum checkpoint with a smaller --episodes override must preserve
        exact completed LR progress both in Phase 0 (persisted or migrated pre-PR metadata)
        and in Phase 1+ (retaining completed Phase 0's original budget without raising LR).
        """
        for bad_completed in (-1, True, "5"):
            with self.assertRaises(ValueError):
                _extract_resume_curriculum_state({
                    "phase_index": 0,
                    "phase_episodes_done": 4,
                    "lr_completed_episodes": bad_completed,
                })

        reward = RewardConfig(fame_delta_scale=1.0)
        base_lr = 1e-3

        def _two_phase_schedule() -> CurriculumSchedule:
            return CurriculumSchedule(
                hero="arythea",
                phases=[
                    CurriculumPhase("p0", TrainingScenario.full_game(), reward, episodes=20, max_steps=2, early_term_fame_step=0),
                    CurriculumPhase("p1", TrainingScenario.full_game(), reward, episodes=20, max_steps=2, early_term_fame_step=0),
                ],
            )

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            policy = _small_policy(learning_rate=base_lr)

            # Cases 1 & 2: Phase 0 resume with --episodes 8 (schedule_total=16 < saved lr_total=40).
            # First update at p0 done=4 must use progress 4/40 (lr=0.9*base_lr), NOT (24+4)/40.
            for case_name, include_completed in (("persisted_p0", True), ("migrated_legacy_p0", False)):
                with self.subTest(case=case_name):
                    ckpt = root / f"{case_name}.pt"
                    meta: dict[str, Any] = {
                        "episode": 4,
                        "phase": "p0",
                        "phase_index": 0,
                        "phase_episodes_done": 4,
                        "lr_total_episodes": 40,
                        "curriculum_phase_names": ["p0", "p1"],
                    }
                    if include_completed:
                        meta["lr_completed_episodes"] = 4
                    policy.save_checkpoint(ckpt, metadata=meta)

                    run_dir = root / f"run_{case_name}"
                    observed_lrs: list[float] = []
                    orig_opt = ReinforcePolicy.optimize_ppo_batch

                    def _capture_lr(self_pol: ReinforcePolicy, *args: Any, **kwargs: Any) -> Any:
                        observed_lrs.append(float(self_pol._optimizer.param_groups[0]["lr"]))
                        return orig_opt(self_pol, *args, **kwargs)

                    with (
                        patch.dict(CURRICULA, {"test_2phase_override": _two_phase_schedule}),
                        patch.object(ReinforcePolicy, "optimize_ppo_batch", autospec=True, side_effect=_capture_lr),
                    ):
                        rc = train_rl_main([
                            "--ppo",
                            "--curriculum", "test_2phase_override",
                            "--episodes", "8",
                            "--hero", "arythea",
                            "--seed", "5",
                            "--num-envs", "2",
                            "--rollout-steps", "4",
                            "--ppo-epochs", "1",
                            "--mini-batch-size", "8",
                            "--lr-decay",
                            "--no-combat-oracle",
                            "--no-commerce-oracle",
                            "--resume", str(ckpt),
                            "--checkpoint-dir", str(run_dir),
                            "--device", "cpu",
                        ])
                    self.assertEqual(rc, 0)
                    self.assertGreaterEqual(len(observed_lrs), 2)
                    self.assertAlmostEqual(observed_lrs[0], base_lr * (1.0 - 4 / 40), places=9)
                    self.assertAlmostEqual(observed_lrs[1], base_lr * (1.0 - 8 / 40), places=9)

                    _, final_meta = ReinforcePolicy.load_checkpoint(
                        run_dir / "checkpoints" / "policy_final.pt",
                        device_override="cpu",
                    )
                    self.assertEqual(final_meta["lr_completed_episodes"], 16)
                    self.assertEqual(final_meta["lr_total_episodes"], 40)

            # Case 3: Phase 1 resume after completing original Phase 0 (20 eps) + 4 eps of Phase 1
            # (lr_completed_episodes=24, lr_total_episodes=40), resumed with --episodes 8.
            # Must keep Phase 0's 20 completed episodes so next update uses 24/40 (0.40), NOT (8+4)/40 (0.70)!
            ckpt_p1 = root / "persisted_p1.pt"
            policy.save_checkpoint(
                ckpt_p1,
                metadata={
                    "episode": 24,
                    "phase": "p1",
                    "phase_index": 1,
                    "phase_episodes_done": 4,
                    "lr_completed_episodes": 24,
                    "lr_total_episodes": 40,
                    "curriculum_phase_names": ["p0", "p1"],
                },
            )
            run_p1 = root / "run_persisted_p1"
            p1_lrs: list[float] = []
            orig_opt = ReinforcePolicy.optimize_ppo_batch

            def _capture_p1_lr(self_pol: ReinforcePolicy, *args: Any, **kwargs: Any) -> Any:
                p1_lrs.append(float(self_pol._optimizer.param_groups[0]["lr"]))
                return orig_opt(self_pol, *args, **kwargs)

            with (
                patch.dict(CURRICULA, {"test_2phase_override": _two_phase_schedule}),
                patch.object(ReinforcePolicy, "optimize_ppo_batch", autospec=True, side_effect=_capture_p1_lr),
            ):
                rc_p1 = train_rl_main([
                    "--ppo",
                    "--curriculum", "test_2phase_override",
                    "--episodes", "8",
                    "--hero", "arythea",
                    "--seed", "5",
                    "--num-envs", "2",
                    "--rollout-steps", "4",
                    "--ppo-epochs", "1",
                    "--mini-batch-size", "8",
                    "--lr-decay",
                    "--no-combat-oracle",
                    "--no-commerce-oracle",
                    "--resume", str(ckpt_p1),
                    "--checkpoint-dir", str(run_p1),
                    "--device", "cpu",
                ])
            self.assertEqual(rc_p1, 0)
            self.assertEqual(len(p1_lrs), 1)
            self.assertAlmostEqual(p1_lrs[0], base_lr * (1.0 - 24 / 40), places=9)
            _, p1_final_meta = ReinforcePolicy.load_checkpoint(
                run_p1 / "checkpoints" / "policy_final.pt",
                device_override="cpu",
            )
            self.assertEqual(p1_final_meta["lr_completed_episodes"], 28)
            self.assertEqual(p1_final_meta["lr_total_episodes"], 40)

    def test_init_weights_from_zero_lr_checkpoint_produces_nonzero_step1_updates(self) -> None:
        """Stage 1 ending at lr==0.0 -> Stage 2 --init-weights into new dir starts fresh at
        lr=1e-4, writes run_config.json with init_weights metadata, and updates weights on step 1.
        """
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            stage1_dir = root / "stage1"
            rc1 = train_rl_main([
                "--ppo",
                "--curriculum", "default",
                "--hero", "arythea",
                "--num-envs", "2",
                "--rollout-steps", "4",
                "--episodes", "2",
                "--max-steps", "2",
                "--ppo-epochs", "1",
                "--mini-batch-size", "8",
                "--lr-decay",
                "--learning-rate", "3e-4",
                "--no-combat-oracle",
                "--no-commerce-oracle",
                "--checkpoint-dir", str(stage1_dir),
                *_small_policy_args(),
            ])
            self.assertEqual(rc1, 0)
            stage1_ckpt = stage1_dir / "checkpoints" / "policy_final.pt"
            stage1_policy, stage1_meta = ReinforcePolicy.load_checkpoint(
                stage1_ckpt, device_override="cpu",
            )
            # Explicitly freeze Stage 1 optimizer at lr == 0.0 as happens at end of --lr-decay.
            stage1_policy.update_learning_rate(0.0)
            self.assertEqual(stage1_policy._optimizer.param_groups[0]["lr"], 0.0)
            stage1_policy.save_checkpoint(
                stage1_ckpt,
                metadata={**stage1_meta, "episode": 50000, "phase_index": 7, "phase_episodes_done": 5000},
                reward_config=RewardConfig(fame_delta_scale=5.0),
            )
            initial_weights = {
                name: tensor.detach().clone()
                for name, tensor in stage1_policy._network.state_dict().items()
            }

            stage2_dir = root / "stage2"
            observed_step1_lr: list[float] = []
            observed_step1_delta: list[float] = []
            orig_opt = ReinforcePolicy.optimize_ppo_batch

            def _spy_step1_update(self_pol: ReinforcePolicy, *args: Any, **kwargs: Any) -> Any:
                before = {k: v.detach().clone() for k, v in self_pol._network.state_dict().items()}
                observed_step1_lr.append(float(self_pol._optimizer.param_groups[0]["lr"]))
                stats = orig_opt(self_pol, *args, **kwargs)
                delta = sum(
                    float((self_pol._network.state_dict()[k] - before[k]).abs().sum().item())
                    for k in before
                )
                observed_step1_delta.append(delta)
                return stats

            with patch.object(
                ReinforcePolicy, "optimize_ppo_batch", autospec=True, side_effect=_spy_step1_update,
            ):
                rc2 = train_rl_main([
                    "--ppo",
                    "--curriculum", "solo_conquest",
                    "--hero", "random",
                    "--num-envs", "2",
                    "--rollout-steps", "4",
                    "--episodes", "2",
                    "--max-steps", "2",
                    "--ppo-epochs", "1",
                    "--mini-batch-size", "8",
                    "--learning-rate", "1e-4",
                    "--no-combat-oracle",
                    "--no-commerce-oracle",
                    "--init-weights", str(stage1_ckpt),
                    "--checkpoint-dir", str(stage2_dir),
                    "--device", "cpu",
                ])
            self.assertEqual(rc2, 0)
            self.assertGreaterEqual(len(observed_step1_lr), 1)
            self.assertAlmostEqual(observed_step1_lr[0], 1e-4, places=9)
            self.assertGreater(observed_step1_delta[0], 0.0)

            manifest_path = stage2_dir / "run_config.json"
            self.assertTrue(manifest_path.is_file())
            manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
            self.assertEqual(manifest["init_weights"]["path"], str(stage1_ckpt.resolve()))
            self.assertEqual(manifest["init_weights"]["source_episode"], 50000)
            self.assertEqual(manifest["init_weights"]["source_phase_index"], 7)
            self.assertEqual(
                manifest["init_weights"]["source_reward_config"]["fame_delta_scale"],
                5.0,
            )
            self.assertAlmostEqual(manifest["policy_config"]["learning_rate"], 1e-4)

            # Stage 2 started at episode 1 / phase 0, not episode 50001.
            stage2_records = [
                json.loads(line)
                for line in (stage2_dir / "training_log.ndjson").read_text(encoding="utf-8").splitlines()
            ]
            self.assertEqual(stage2_records[0]["episode"], 1)
            self.assertEqual(stage2_records[0]["phase_index"], 0)

            # Stage 2 checkpoint weights diverged from Stage 1 and persisted official reward_config.
            stage2_policy, stage2_meta = ReinforcePolicy.load_checkpoint(
                stage2_dir / "checkpoints" / "policy_final.pt",
                device_override="cpu",
            )
            total_change = sum(
                float((stage2_policy._network.state_dict()[k] - initial_weights[k]).abs().sum().item())
                for k in initial_weights
            )
            self.assertGreater(total_change, 0.0)
            self.assertEqual(stage2_meta["reward_config"]["game_score_delta_scale"], 1.0)
            self.assertEqual(stage2_meta["reward_config"]["fame_delta_scale"], 0.0)

    def test_init_weights_mutual_exclusion_and_version_validation(self) -> None:
        policy = _small_policy()
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            ckpt = root / "valid.pt"
            policy.save_checkpoint(ckpt, metadata={"episode": 1})

            # --resume and --init-weights are mutually exclusive (argparse exits 2).
            stderr = io.StringIO()
            with contextlib.redirect_stderr(stderr):
                with self.assertRaises(SystemExit) as ctx:
                    train_rl_main(["--resume", str(ckpt), "--init-weights", str(ckpt)])
            self.assertEqual(ctx.exception.code, 2)

            # Incompatible arch_version / encoding_version / vocabulary_version fails fast before mkdir.
            for key, bad_val in (
                ("arch_version", 999),
                ("encoding_version", 999),
                ("vocabulary_version", 999),
            ):
                with self.subTest(key=key):
                    bad_ckpt = root / f"bad_{key}.pt"
                    payload = torch.load(ckpt, map_location="cpu", weights_only=True)
                    payload[key] = bad_val
                    torch.save(payload, bad_ckpt)
                    bad_dir = root / f"dir_{key}"
                    err = io.StringIO()
                    with contextlib.redirect_stderr(err):
                        rc = train_rl_main([
                            "--ppo",
                            "--episodes", "1",
                            "--init-weights", str(bad_ckpt),
                            "--checkpoint-dir", str(bad_dir),
                            "--device", "cpu",
                        ])
                    self.assertEqual(rc, 2)
                    self.assertIn(key, err.getvalue())
                    self.assertFalse(bad_dir.exists())

    def test_resume_explicit_hyperparameter_overrides_and_preservation(self) -> None:
        policy = _small_policy(
            learning_rate=5e-4,
            entropy_coefficient=0.07,
            critic_coefficient=0.8,
        )
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            ckpt = root / "hp.pt"
            policy.save_checkpoint(ckpt, metadata={"episode": 3})

            # Omitting flags preserves checkpoint values.
            with patch("mage_knight_sdk.cli.train_rl._train_curriculum", return_value=0) as mock_cur:
                rc_keep = train_rl_main([
                    "--ppo",
                    "--curriculum", "exploration",
                    "--hero", "arythea",
                    "--episodes", "1",
                    "--resume", str(ckpt),
                    "--checkpoint-dir", str(root / "keep"),
                    "--device", "cpu",
                ])
            self.assertEqual(rc_keep, 0)
            kept_policy = mock_cur.call_args.args[1]
            self.assertAlmostEqual(kept_policy.config.learning_rate, 5e-4)
            self.assertAlmostEqual(kept_policy._optimizer.param_groups[0]["lr"], 5e-4)
            self.assertAlmostEqual(kept_policy.config.entropy_coefficient, 0.07)
            self.assertAlmostEqual(kept_policy.config.critic_coefficient, 0.8)

            # Explicit CLI overrides update both policy.config and active optimizer LR.
            with patch("mage_knight_sdk.cli.train_rl._train_curriculum", return_value=0) as mock_cur:
                rc_ov = train_rl_main([
                    "--ppo",
                    "--curriculum", "exploration",
                    "--hero", "arythea",
                    "--episodes", "1",
                    "--learning-rate", "1e-4",
                    "--entropy-coef", "0.02",
                    "--critic-coef", "0.25",
                    "--resume", str(ckpt),
                    "--checkpoint-dir", str(root / "override"),
                    "--device", "cpu",
                ])
            self.assertEqual(rc_ov, 0)
            ov_policy = mock_cur.call_args.args[1]
            self.assertAlmostEqual(ov_policy.config.learning_rate, 1e-4)
            self.assertAlmostEqual(ov_policy._optimizer.param_groups[0]["lr"], 1e-4)
            self.assertAlmostEqual(ov_policy.config.entropy_coefficient, 0.02)
            self.assertAlmostEqual(ov_policy.config.critic_coefficient, 0.25)

    def test_seed_namespace_guard_and_oracle_startup_banner(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for bad_seed in (-1, 2**31, 2**31 + 42):
                with self.subTest(bad_seed=bad_seed):
                    bad_dir = root / f"bad_seed_{bad_seed}"
                    stderr = io.StringIO()
                    with contextlib.redirect_stderr(stderr):
                        rc = train_rl_main([
                            "--ppo",
                            "--seed", str(bad_seed),
                            "--episodes", "1",
                            "--checkpoint-dir", str(bad_dir),
                        ])
                    self.assertEqual(rc, 2)
                    self.assertIn("--seed must be in", stderr.getvalue())
                    self.assertFalse(bad_dir.exists())

            for good_seed, extra_flags, expected_banner in (
                (0, [], "Oracles: combat_oracle=True commerce_oracle=True"),
                (
                    2**31 - 1,
                    ["--fixed-seed", "--no-combat-oracle", "--no-commerce-oracle"],
                    "Oracles: combat_oracle=False commerce_oracle=False",
                ),
            ):
                with self.subTest(good_seed=good_seed):
                    ok_dir = root / f"good_seed_{good_seed}"
                    stdout = io.StringIO()
                    with (
                        patch("mage_knight_sdk.cli.train_rl._train_curriculum", return_value=0),
                        contextlib.redirect_stdout(stdout),
                    ):
                        rc = train_rl_main([
                            "--ppo",
                            "--curriculum", "solo_conquest",
                            "--seed", str(good_seed),
                            "--checkpoint-dir", str(ok_dir),
                            *extra_flags,
                            *_small_policy_args(),
                        ])
                    self.assertEqual(rc, 0)
                    self.assertIn(expected_banner, stdout.getvalue())

            # Non-fixed run whose episode/env seed range spills into >= 2**31 fails fast before mkdir.
            spill_dir = root / "seed_spill"
            spill_err = io.StringIO()
            with contextlib.redirect_stderr(spill_err):
                rc_spill = train_rl_main([
                    "--ppo",
                    "--curriculum", "solo_conquest",
                    "--seed", str(2**31 - 1),
                    "--num-envs", "4",
                    "--episodes", "4",
                    "--checkpoint-dir", str(spill_dir),
                    *_small_policy_args(),
                ])
            self.assertEqual(rc_spill, 2)
            self.assertIn("overlaps reserved held-out evaluation seeds", spill_err.getvalue())
            self.assertFalse(spill_dir.exists())

    def test_checkpoint_reward_config_persistence_and_legacy_backwards_compat(self) -> None:
        policy = _small_policy()
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            new_ckpt = root / "with_reward.pt"
            rcfg = RewardConfig(game_score_delta_scale=1.0, fame_delta_scale=0.0)
            policy.save_checkpoint(new_ckpt, metadata={"episode": 5}, reward_config=rcfg)
            _, loaded_meta = ReinforcePolicy.load_checkpoint(new_ckpt, device_override="cpu")
            self.assertEqual(RewardConfig(**loaded_meta["reward_config"]), rcfg)

            legacy_ckpt = root / "legacy.pt"
            policy.save_checkpoint(legacy_ckpt, metadata={"episode": 5})
            _, legacy_meta = ReinforcePolicy.load_checkpoint(legacy_ckpt, device_override="cpu")
            self.assertNotIn("reward_config", legacy_meta)

    def test_tb_writer_logs_game_and_objective_score_delta_breakdown(self) -> None:
        from mage_knight_sdk.cli.train_rl import _TBWriter
        from mage_knight_sdk.sim.rl.native_rl_runner import EpisodeTrainingStats
        from mage_knight_sdk.sim.rl.policy_gradient import OptimizationStats

        scalars: dict[str, float] = {}

        class _CaptureWriter:
            def add_scalar(self, tag: str, value: float, _step: int) -> None:
                scalars[tag] = float(value)

            def add_text(self, _tag: str, _text: str, _step: int) -> None:
                pass

        tb = _TBWriter.__new__(_TBWriter)
        tb._writer = _CaptureWriter()
        tb._max_fame = 0.0
        tb._wrote_guide = True
        stats = EpisodeTrainingStats(
            outcome="ended",
            steps=10,
            total_reward=45.0,
            optimization=OptimizationStats(
                loss=0.0, total_reward=45.0, mean_reward=4.5, entropy=0.1, action_count=10,
            ),
        )
        tb.log_episode(
            1,
            stats,
            fame=10,
            game_score=45,
            reward_breakdown=RewardBreakdown(game_score_delta=45.0, objective_score_delta=10.0),
        )
        self.assertAlmostEqual(scalars["reward_breakdown/game_score_delta"], 45.0)
        self.assertAlmostEqual(scalars["reward_breakdown/objective_score_delta"], 10.0)

    def test_combat_drill_official_score_signal_and_city_player_levels(self) -> None:
        """Verify Rust applies player_level (L5/L8) and emits positive game_score_delta in CombatDrill."""
        from mk_python import PyVecEnv
        from mage_knight_sdk.sim.rl.curriculum import _official_score_reward

        l5_white_drill = TrainingScenario.combat_drill(
            enemy_tokens=["guardsmen_1", "thugs_1", "shocktroops_1"],
            is_fortified=True,
            player_level=5,
            city_color="white",
            units=["catapults", "utem_swordsmen"],
            extra_cards=["fireball", "snowstorm", "blood_rage"],
            crystals={"red": 3, "blue": 3, "green": 1, "white": 2},
        )
        l8_blue_drill = TrainingScenario.combat_drill(
            enemy_tokens=["monks_1", "fire_mages_1", "freezers_1", "altem_guardsmen_1"],
            is_fortified=True,
            player_level=8,
            city_color="blue",
            units=["altem_mages", "catapults"],
            extra_cards=["snowstorm", "fireball", "horn_of_wrath"],
            crystals={"red": 3, "blue": 3, "green": 2, "white": 2},
        )

        # 1. City assault drills initialize authentic L5 / L8 player levels in Rust.
        for drill, expected_level in (
            (l5_white_drill, 5),
            (l8_blue_drill, 8),
        ):
            env = PyVecEnv(
                num_envs=1,
                base_seed=11,
                hero="arythea",
                max_steps=10,
                scenario=drill.to_rust_json(),
                combat_oracle=False,
                commerce_oracle=False,
                early_term_fame_step=0,
                scenario_id="solo_conquest",
                encoder_version=2,
            )
            step_res = env.step_batch([0])
            self.assertEqual(int(step_res["player_levels"][0]), expected_level)

        # 2. CombatDrill with _official_score_reward() emits positive game_score_delta on
        #    clean enemy defeat (basic swift_bolt = Ranged Attack 3 kills unfortified prowlers_1
        #    in Ranged/Siege phase for +2 fame, 0 wounds).
        clean_kill_drill = TrainingScenario.combat_drill(
            enemy_tokens=["prowlers_1"],
            is_fortified=False,
            extra_cards=["swift_bolt"],
            hand_override=["swift_bolt"],
        )
        drill_env = PyVecEnv(
            num_envs=1,
            base_seed=11,
            hero="arythea",
            max_steps=20,
            scenario=clean_kill_drill.to_rust_json(),
            combat_oracle=True,
            commerce_oracle=False,
            early_term_fame_step=0,
            scenario_id="solo_conquest",
            encoder_version=2,
        )
        class _FixedActionPolicy(ReinforcePolicy):
            def choose_actions_batch(
                self, batch_dict: dict[str, Any],
            ) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
                n = int(batch_dict["action_counts"].shape[0])
                return (
                    np.ones(n, dtype=np.int32),
                    np.zeros(n, dtype=np.float32),
                    np.zeros(n, dtype=np.float32),
                )

        collection = collect_fixed_horizon_rollout(
            drill_env,
            _FixedActionPolicy(PolicyGradientConfig(
                embedding_dim=8, d_model=32, n_heads=2, n_layers=1, ffn_mult=2, device="cpu",
            )),
            _official_score_reward(),
            rollout_steps=1,
        )
        self.assertEqual(collection.total_episodes, 1)
        meta = collection.episode_metas[0]
        self.assertEqual(meta.total_fame_delta, 2)
        self.assertEqual(meta.total_wounds, 0)
        self.assertAlmostEqual(meta.reward_breakdown.game_score_delta, 2.0)
        self.assertAlmostEqual(meta.reward_breakdown.fame, 0.0)

    def test_two_phase_adaptive_plan_switches_scenario_and_expansions_including_direct_resume(self) -> None:
        import mk_python

        plan = {
            "schema_version": 1,
            "plan_type": "adaptive_curriculum",
            "source_suite_id": "multi-phase-test",
            "source_suite_hash": "cafebabe",
            "target_success_band": [0.4, 0.7],
            "requirements": {"combat_oracle": False, "commerce_oracle": False},
            "phases": [
                {
                    "name": "p0_conquest_krang",
                    "hero": "random",
                    "episodes": 2,
                    "max_steps": 2,
                    "early_term_fame_step": 0,
                    "scenario_id": "solo_conquest",
                    "enabled_expansions": ["krang"],
                    "scenario": None,
                    "reward_config": {"game_score_delta_scale": 1.0, "fame_delta_scale": 0.0},
                },
                {
                    "name": "p1_recon_base",
                    "hero": "random",
                    "episodes": 2,
                    "max_steps": 2,
                    "early_term_fame_step": 0,
                    "scenario_id": "first_reconnaissance",
                    "enabled_expansions": [],
                    "scenario": None,
                    "reward_config": {"fame_delta_scale": 1.0},
                },
            ],
        }
        real_vec_env = mk_python.PyVecEnv
        recorded: list[tuple[str, list[str] | None]] = []

        def _rec(*args: Any, **kwargs: Any) -> Any:
            recorded.append((kwargs["scenario_id"], kwargs["enabled_expansions"]))
            return real_vec_env(*args, **kwargs)

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            plan_path = root / "two_phase.json"
            plan_path.write_text(json.dumps(plan), encoding="utf-8")
            run_dir = root / "fresh"
            with patch.object(mk_python, "PyVecEnv", side_effect=_rec):
                rc = train_rl_main([
                    "--ppo",
                    "--curriculum-plan", str(plan_path),
                    "--num-envs", "2",
                    "--rollout-steps", "4",
                    "--ppo-epochs", "1",
                    "--mini-batch-size", "8",
                    "--checkpoint-dir", str(run_dir),
                    *_small_policy_args(),
                ])
            self.assertEqual(rc, 0)
            self.assertEqual(
                recorded,
                [("solo_conquest", ["krang"]), ("first_reconnaissance", None)],
            )

            # Resuming directly from Phase 0 boundary enters Phase 1 with first_reconnaissance + None.
            recorded.clear()
            p0_ckpt = run_dir / "checkpoints" / "policy_phase_0_p0_conquest_krang.pt"
            resume_dir = root / "resumed_p1"
            with patch.object(mk_python, "PyVecEnv", side_effect=_rec):
                rc_res = train_rl_main([
                    "--ppo",
                    "--curriculum-plan", str(plan_path),
                    "--num-envs", "2",
                    "--rollout-steps", "4",
                    "--ppo-epochs", "1",
                    "--mini-batch-size", "8",
                    "--resume", str(p0_ckpt),
                    "--checkpoint-dir", str(resume_dir),
                    "--device", "cpu",
                ])
            self.assertEqual(rc_res, 0)
            self.assertEqual(recorded, [("first_reconnaissance", None)])

    def test_scripts_train_preflight_validates_init_weights_and_preserves_resumed_lr(self) -> None:
        import os

        train_script = Path(__file__).resolve().parents[1] / "scripts" / "train"
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            training_root = root / "training"
            stub_bin = root / "stub_bin"
            stub_bin.mkdir()
            pgrep_stub = stub_bin / "pgrep"
            pgrep_stub.write_text("#!/bin/sh\nexit 1\n", encoding="utf-8")
            pgrep_stub.chmod(0o755)

            env = os.environ.copy()
            env["MK_TRAINING_DIR"] = str(training_root)
            env["VIRTUAL_ENV"] = sys.prefix
            env["PATH"] = f"{stub_bin}:{Path(sys.executable).parent}:{env.get('PATH', '')}"

            # 1. Missing --init-weights fails synchronously before creating run dir.
            proc = subprocess.run(
                [
                    "bash",
                    str(train_script),
                    "start",
                    "bad-init",
                    "--",
                    "--init-weights",
                    str(root / "missing.pt"),
                ],
                env=env,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 2, msg=proc.stdout + proc.stderr)
            self.assertFalse((training_root / "runs" / "bad-init").exists())

            # 2. DEFAULT_FLAGS auto-resume preserves custom checkpoint LR and entropy.
            ckpt_path = root / "custom_hp.pt"
            custom_policy = _small_policy(learning_rate=1e-4, entropy_coefficient=0.01)
            custom_policy.update_learning_rate(0.5)
            custom_policy.save_checkpoint(ckpt_path, metadata={"episode": 5})

            default_proc = subprocess.run(
                [
                    "bash",
                    "-c",
                    "eval \"$(awk '/^DEFAULT_FLAGS=\\(/,/^\\)/' \"$1\")\"; printf '%s\\n' \"${DEFAULT_FLAGS[@]}\"",
                    "--",
                    str(train_script),
                ],
                capture_output=True,
                text=True,
                check=True,
            )
            default_argv = default_proc.stdout.splitlines()
            with patch("mage_knight_sdk.cli.train_rl._train_curriculum", return_value=0) as mock_cur:
                rc = train_rl_main([
                    *default_argv,
                    "--checkpoint-dir", str(root / "preserved_run"),
                    "--resume", str(ckpt_path),
                    "--device", "cpu",
                ])
            self.assertEqual(rc, 0)
            resumed_policy = mock_cur.call_args.args[1]
            self.assertAlmostEqual(resumed_policy.config.learning_rate, 1e-4)
            self.assertAlmostEqual(resumed_policy._optimizer.param_groups[0]["lr"], 5e-5)
            self.assertAlmostEqual(resumed_policy.config.entropy_coefficient, 0.01)


class DiagnosticsLrScheduleAndReplayCliTest(unittest.TestCase):
    def test_clip_fraction_learning_rate_and_capped_entropy_floor(self) -> None:
        from mk_python import PyVecEnv
        from mage_knight_sdk.sim.rl.policy_gradient import (
            MAX_ENTROPY_FLOOR_BOOST_RATIO,
            _compute_effective_entropy_coef,
        )
        from mage_knight_sdk.sim.rl.vec_env_runner import compute_gae_matrix

        # Capped entropy_floor boost must never blow up when entropy collapses toward 0.
        base_ent = 0.03
        self.assertAlmostEqual(
            _compute_effective_entropy_coef(base_ent, 0.8, entropy_floor=0.6), base_ent,
        )
        self.assertAlmostEqual(
            _compute_effective_entropy_coef(base_ent, 0.3, entropy_floor=0.6), base_ent * 2.0,
        )
        self.assertAlmostEqual(
            _compute_effective_entropy_coef(base_ent, 0.0, entropy_floor=0.6),
            base_ent * MAX_ENTROPY_FLOOR_BOOST_RATIO,
        )

        # Real PPO batch tracks clip_fraction in [0, 1], learning_rate, and capped effective_entropy_coef.
        policy = _small_policy(learning_rate=1e-2, entropy_coefficient=0.02)
        env = PyVecEnv(
            num_envs=2,
            base_seed=21,
            hero="arythea",
            max_steps=8,
            combat_oracle=False,
            commerce_oracle=False,
            early_term_fame_step=0,
            encoder_version=2,
        )
        collection = collect_fixed_horizon_rollout(
            env, policy, RewardConfig(), rollout_steps=8,
        )
        advantages, returns = compute_gae_matrix(collection.batch, 0.99, 0.95)
        # Shift old log_probs to force ratio divergence and verify clip_fraction > 0.
        collection.batch.log_probs[:] -= 1.0
        stats = policy.optimize_ppo_batch(
            collection.batch,
            advantages=advantages,
            returns=returns,
            clip_epsilon=0.2,
            ppo_epochs=2,
            mini_batch_size=8,
            entropy_floor=100.0,
        )
        # target_kl <= 0 disables KL early stopping so all requested PPO epochs run.
        stats_no_kl = policy.optimize_ppo_batch(
            collection.batch,
            advantages=advantages,
            returns=returns,
            clip_epsilon=0.2,
            ppo_epochs=3,
            mini_batch_size=8,
            target_kl=0.0,
        )
        self.assertEqual(stats_no_kl.epochs_used, 3)

        self.assertGreater(stats.clip_fraction, 0.0)
        self.assertLessEqual(stats.clip_fraction, 1.0)
        self.assertAlmostEqual(stats.learning_rate, 1e-2, places=9)
        self.assertAlmostEqual(
            stats.effective_entropy_coef,
            0.02 * MAX_ENTROPY_FLOOR_BOOST_RATIO,
            places=9,
        )

    def test_lr_min_floor_and_cosine_schedule_plus_tb_and_ndjson_diagnostics(self) -> None:
        import math
        from mage_knight_sdk.cli.train_rl import _TBWriter, _append_metrics_log
        from mage_knight_sdk.sim.rl.native_rl_runner import EpisodeTrainingStats
        from mage_knight_sdk.sim.rl.policy_gradient import OptimizationStats

        # 1. Linear & cosine schedule math + validation.
        policy = _small_policy(learning_rate=1e-3)
        self.assertAlmostEqual(
            policy.update_learning_rate(1.0, min_lr_ratio=0.1, schedule="linear"), 1e-3,
        )
        self.assertAlmostEqual(
            policy.update_learning_rate(0.5, min_lr_ratio=0.1, schedule="linear"), 5.5e-4,
        )
        self.assertAlmostEqual(
            policy.update_learning_rate(0.0, min_lr_ratio=0.1, schedule="linear"), 1e-4,
        )
        self.assertAlmostEqual(
            policy.update_learning_rate(1.0, min_lr_ratio=0.1, schedule="cosine"), 1e-3,
        )
        self.assertAlmostEqual(
            policy.update_learning_rate(0.5, min_lr_ratio=0.1, schedule="cosine"), 5.5e-4,
        )
        expected_q = 1e-3 * (0.1 + 0.9 * 0.5 * (1.0 + math.cos(math.pi * 0.75)))
        self.assertAlmostEqual(
            policy.update_learning_rate(0.25, min_lr_ratio=0.1, schedule="cosine"), expected_q,
        )
        self.assertAlmostEqual(
            policy.update_learning_rate(0.0, min_lr_ratio=0.1, schedule="cosine"), 1e-4,
        )
        with self.assertRaises(ValueError):
            policy.update_learning_rate(0.5, min_lr_ratio=1.5)
        with self.assertRaises(ValueError):
            policy.update_learning_rate(0.5, schedule="exponential")

        # 2. Invalid --min-lr-ratio fails fast in CLI before mkdir.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for bad_ratio in ("-0.1", "1.1"):
                bad_dir = root / f"bad_ratio_{bad_ratio}"
                err = io.StringIO()
                with contextlib.redirect_stderr(err):
                    rc = train_rl_main([
                        "--ppo",
                        "--episodes", "1",
                        "--min-lr-ratio", bad_ratio,
                        "--checkpoint-dir", str(bad_dir),
                    ])
                self.assertEqual(rc, 2)
                self.assertIn("--min-lr-ratio", err.getvalue())
                self.assertFalse(bad_dir.exists())

            # 3. End-to-end cosine LR decay + min_lr_ratio + NDJSON/TB diagnostic fields
            #    across multiple rollouts so global_ep advances (0 -> 2 -> 4 -> 6) and LR decays.
            run_dir = root / "cosine_run"
            rc_ok = train_rl_main([
                "--ppo",
                "--curriculum", "solo_conquest",
                "--hero", "arythea",
                "--num-envs", "2",
                "--rollout-steps", "2",
                "--episodes", "8",
                "--max-steps", "2",
                "--ppo-epochs", "2",
                "--mini-batch-size", "4",
                "--learning-rate", "1e-3",
                "--lr-decay",
                "--lr-schedule", "cosine",
                "--min-lr-ratio", "0.2",
                "--target-kl", "0",
                "--no-combat-oracle",
                "--no-commerce-oracle",
                "--checkpoint-dir", str(run_dir),
                "--no-final-checkpoint",
                *_small_policy_args(),
            ])
            self.assertEqual(rc_ok, 0)
            records = [
                json.loads(line)
                for line in (run_dir / "training_log.ndjson").read_text(encoding="utf-8").splitlines()
            ]
            self.assertEqual(len(records), 8)
            opt0 = records[0]["optimization"]
            opt_last = records[-1]["optimization"]
            self.assertIn("clip_fraction", opt0)
            self.assertIn("learning_rate", opt0)
            self.assertAlmostEqual(opt0["learning_rate"], 1e-3, places=9)
            self.assertEqual(opt0["epochs_used"], 2)
            # Last rollout started at global_ep=6 of 8 -> progress_remaining=0.25.
            expected_last_lr = 1e-3 * (0.2 + 0.8 * 0.5 * (1.0 + math.cos(math.pi * 0.75)))
            self.assertLess(opt_last["learning_rate"], 1e-3)
            self.assertGreaterEqual(opt_last["learning_rate"], 0.2 * 1e-3)
            self.assertAlmostEqual(opt_last["learning_rate"], expected_last_lr, places=9)

        # 4. TensorBoard logs approx_kl, epochs_used, clip_fraction, learning_rate.
        scalars: dict[str, float] = {}

        class _CaptureWriter:
            def add_scalar(self, tag: str, value: float, _step: int) -> None:
                scalars[tag] = float(value)

            def add_text(self, _tag: str, _text: str, _step: int) -> None:
                pass

        tb = _TBWriter.__new__(_TBWriter)
        tb._writer = _CaptureWriter()
        tb._max_fame = 0.0
        tb._wrote_guide = True
        stats = EpisodeTrainingStats(
            outcome="ended",
            steps=10,
            total_reward=12.0,
            optimization=OptimizationStats(
                loss=-0.1,
                total_reward=12.0,
                mean_reward=1.2,
                entropy=0.7,
                action_count=10,
                critic_loss=0.3,
                epochs_used=3,
                approx_kl=0.014,
                effective_entropy_coef=0.03,
                clip_fraction=0.125,
                learning_rate=2.5e-4,
            ),
        )
        tb.log_episode(1, stats, fame=6)
        self.assertAlmostEqual(scalars["optimization/approx_kl"], 0.014)
        self.assertAlmostEqual(scalars["optimization/epochs_used"], 3.0)
        self.assertAlmostEqual(scalars["optimization/clip_fraction"], 0.125)
        self.assertAlmostEqual(scalars["optimization/learning_rate"], 2.5e-4)

        # 5. combat_fame does NOT subtract tiles_explored on zero-tile-fame solo_conquest.
        with tempfile.TemporaryDirectory() as tmp:
            sc_log = Path(tmp) / "sc.ndjson"
            fr_log = Path(tmp) / "fr.ndjson"
            _append_metrics_log(
                path=sc_log, episode=0, seed=1, stats=stats,
                fame=6, tiles_explored=4, scenario_id="solo_conquest",
            )
            _append_metrics_log(
                path=fr_log, episode=0, seed=1, stats=stats,
                fame=6, tiles_explored=4, scenario_id="first_reconnaissance",
            )
            sc_rec = json.loads(sc_log.read_text(encoding="utf-8"))
            fr_rec = json.loads(fr_log.read_text(encoding="utf-8"))
            self.assertEqual(sc_rec["combat_fame"], 6)
            self.assertEqual(fr_rec["combat_fame"], 2)

    def test_generate_replays_and_replay_policy_solo_conquest_flags(self) -> None:
        import importlib.util

        scripts_dir = Path(__file__).resolve().parents[1] / "scripts"

        def _load_script(name: str) -> Any:
            spec = importlib.util.spec_from_file_location(name, scripts_dir / f"{name}.py")
            assert spec is not None and spec.loader is not None
            mod = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(mod)
            return mod

        gen_mod = _load_script("generate_replays")
        rep_mod = _load_script("replay_policy")

        policy = _small_policy()
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            ckpt = root / "v2_policy.pt"
            policy.save_checkpoint(ckpt, metadata={"episode": 1, "seed": 1})

            # 1. generate_replays.py supports --scenario-id solo_conquest, --expansions, --greedy,
            #    and warns instead of recommending mk-cli --replay for non-default scenarios.
            out1 = root / "replays_1"
            out2 = root / "replays_2"
            gen_outputs: list[str] = []
            for out_dir in (out1, out2):
                stdout = io.StringIO()
                with contextlib.redirect_stdout(stdout):
                    rc = gen_mod.main([
                        str(ckpt),
                        "--scenario-id", "solo_conquest",
                        "--expansions", "krang",
                        "--hero", "krang",
                        "--seeds", "1",
                        "--max-steps", "50",
                        "--greedy",
                        "--output-dir", str(out_dir),
                    ])
                self.assertEqual(rc, 0)
                gen_outputs.append(stdout.getvalue())
            self.assertIn("--artifact", gen_outputs[0])
            self.assertNotIn("cargo run --release -p mk-cli", gen_outputs[0])

            # Default first_reconnaissance without expansions keeps the mk-cli --replay hint.
            out_default = root / "replays_default"
            default_stdout = io.StringIO()
            with contextlib.redirect_stdout(default_stdout):
                rc_def = gen_mod.main([
                    str(ckpt),
                    "--hero", "arythea",
                    "--seeds", "1",
                    "--max-steps", "20",
                    "--greedy",
                    "--output-dir", str(out_default),
                ])
            self.assertEqual(rc_def, 0)
            self.assertIn("cargo run --release -p mk-cli", default_stdout.getvalue())

            file1 = next(out1.glob("seed_1_krang_*score.json"))
            file2 = next(out2.glob("seed_1_krang_*score.json"))
            data1 = json.loads(file1.read_text(encoding="utf-8"))
            data2 = json.loads(file2.read_text(encoding="utf-8"))
            self.assertEqual(data1["scenario_id"], "solo_conquest")
            self.assertEqual(data1["enabled_expansions"], ["krang"])
            self.assertEqual(data1["hero"], "krang")
            self.assertEqual(data1["actions"], data2["actions"])
            self.assertGreater(len(data1["actions"]), 0)

            # 2. replay_policy.py supports --hero, --scenario-id, --player-level, --city-color, --greedy,
            #    and --hero random matches Rust PyVecEnv HeroSelection::RandomAll.
            from mk_python import PyVecEnv

            expected_seed1_hero = PyVecEnv(1, 1, "random", 10, None, encoder_version=2).heroes()[0]
            rep_stdout = io.StringIO()
            with contextlib.redirect_stdout(rep_stdout):
                rc_rep = rep_mod.main([
                    str(ckpt),
                    "--seeds", "1",
                    "--verbose",
                    "--hero", "random",
                    "--scenario-id", "solo_conquest",
                    "--enemy", "guardsmen_1",
                    "--fortified",
                    "--player-level", "5",
                    "--city-color", "white",
                    "--greedy",
                ])
            self.assertEqual(rc_rep, 0)
            rep_out = rep_stdout.getvalue()
            self.assertIn("L5", rep_out)
            self.assertIn("white", rep_out)
            self.assertIn("Scenario ID: solo_conquest", rep_out)
            self.assertIn("Mode: greedy", rep_out)
            self.assertIn(f"Seed 1 ({expected_seed1_hero})", rep_out)

            # Deterministic greedy replay_seed produces identical actions across calls.
            drill_json = json.dumps({
                "type": "CombatDrill",
                "enemy_tokens": ["prowlers_1"],
                "is_fortified": False,
                "player_level": 5,
                "city_color": "blue",
            })
            r1 = rep_mod.replay_seed(
                policy, 3, drill_json, max_steps=15,
                hero="tovak", scenario_id="solo_conquest", greedy=True,
            )
            r2 = rep_mod.replay_seed(
                policy, 3, drill_json, max_steps=15,
                hero="tovak", scenario_id="solo_conquest", greedy=True,
            )
            self.assertEqual(r1["hero"], "tovak")
            self.assertEqual(r1["scenario_id"], "solo_conquest")
            self.assertEqual(
                [s["chosen_idx"] for s in r1["steps"]],
                [s["chosen_idx"] for s in r2["steps"]],
            )

    def test_replay_policy_inherits_curriculum_max_steps_and_supports_override(self) -> None:
        import importlib.util

        scripts_dir = Path(__file__).resolve().parents[1] / "scripts"
        spec = importlib.util.spec_from_file_location("replay_policy", scripts_dir / "replay_policy.py")
        assert spec is not None and spec.loader is not None
        rep_mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(rep_mod)

        scenario, phase_name, scenario_id, phase_max_steps = rep_mod._scenario_from_curriculum(
            "pure_neural_skill", 5,
        )
        self.assertEqual(phase_name, "combat_units_multi")
        self.assertIsNone(scenario_id)
        self.assertEqual(phase_max_steps, 300)
        self.assertEqual(scenario.get("units"), ["peasants"])

        # Preserve explicit scenario_id + city_color propagation coverage for combat drills.
        def _city_drill_schedule() -> CurriculumSchedule:
            return CurriculumSchedule(
                hero="random",
                phases=[
                    CurriculumPhase(
                        name="city_white_custom",
                        scenario=TrainingScenario.combat_drill(
                            enemy_tokens=["guardsmen_1"],
                            is_fortified=True,
                            player_level=5,
                            city_color="white",
                        ),
                        reward_config=RewardConfig(fame_delta_scale=1.0),
                        episodes=100,
                        max_steps=350,
                        early_term_fame_step=0,
                        scenario_id="solo_conquest",
                    )
                ],
            )

        with patch.dict(CURRICULA, {"test_city_drill": _city_drill_schedule}):
            c_sc, c_name, c_sid, c_max = rep_mod._scenario_from_curriculum("test_city_drill", 1)
            self.assertEqual(c_name, "city_white_custom")
            self.assertEqual(c_sid, "solo_conquest")
            self.assertEqual(c_max, 350)
            self.assertEqual(c_sc.get("city_color"), "white")

        # Parameterized FullGame phases (solo_conquest_ramp) must exit cleanly as non-combat-drill.
        stdout_ramp = io.StringIO()
        with contextlib.redirect_stdout(stdout_ramp):
            with self.assertRaises(SystemExit) as exit_ctx:
                rep_mod._scenario_from_curriculum("solo_conquest_ramp", 1)
        self.assertEqual(exit_ctx.exception.code, 1)
        self.assertIn("not a combat drill", stdout_ramp.getvalue())

        policy = _small_policy()
        with tempfile.TemporaryDirectory() as tmp:
            ckpt = Path(tmp) / "v2_policy.pt"
            policy.save_checkpoint(ckpt, metadata={"episode": 1, "seed": 1})

            # 1. Curriculum phase inherits phase.max_steps (300) into replay_seed and header.
            seen_max_steps: list[int] = []
            seen_total_steps: list[int] = []
            orig_replay_seed = rep_mod.replay_seed

            def _spy_replay_seed(*args: Any, **kwargs: Any) -> Any:
                seen_max_steps.append(int(kwargs["max_steps"]))
                result = orig_replay_seed(*args, **kwargs)
                seen_total_steps.append(int(result["total_steps"]))
                return result

            stdout_cur = io.StringIO()
            with (
                patch.object(rep_mod, "replay_seed", side_effect=_spy_replay_seed),
                contextlib.redirect_stdout(stdout_cur),
            ):
                rc_cur = rep_mod.main([
                    str(ckpt),
                    "--curriculum", "pure_neural_skill",
                    "--phase", "5",
                    "--seeds", "1",
                    "--greedy",
                ])
            self.assertEqual(rc_cur, 0)
            self.assertEqual(seen_max_steps, [300])
            self.assertIn("Max steps: 300", stdout_cur.getvalue())
            control_steps = seen_total_steps[0]
            self.assertGreater(control_steps, 1)

            # 2. Explicit --max-steps overrides curriculum phase max_steps and truncates the replay.
            override_cap = min(12, control_steps - 1)
            seen_max_steps.clear()
            seen_total_steps.clear()
            stdout_ovr = io.StringIO()
            with (
                patch.object(rep_mod, "replay_seed", side_effect=_spy_replay_seed),
                contextlib.redirect_stdout(stdout_ovr),
            ):
                rc_ovr = rep_mod.main([
                    str(ckpt),
                    "--curriculum", "pure_neural_skill",
                    "--phase", "5",
                    "--seeds", "1",
                    "--max-steps", str(override_cap),
                    "--greedy",
                ])
            self.assertEqual(rc_ovr, 0)
            self.assertEqual(seen_max_steps, [override_cap])
            self.assertEqual(seen_total_steps, [override_cap])
            self.assertIn(f"Max steps: {override_cap}", stdout_ovr.getvalue())

            # 3. Custom drill defaults to DEFAULT_MAX_STEPS (200) when --max-steps is omitted.
            seen_max_steps.clear()
            stdout_def = io.StringIO()
            with (
                patch.object(rep_mod, "replay_seed", side_effect=_spy_replay_seed),
                contextlib.redirect_stdout(stdout_def),
            ):
                rc_def = rep_mod.main([
                    str(ckpt),
                    "--enemy", "diggers_1",
                    "--seeds", "1",
                    "--greedy",
                ])
            self.assertEqual(rc_def, 0)
            self.assertEqual(seen_max_steps, [rep_mod.DEFAULT_MAX_STEPS])
            self.assertIn(f"Max steps: {rep_mod.DEFAULT_MAX_STEPS}", stdout_def.getvalue())

            # 4. Non-positive --max-steps fails fast with exit code 2 before loading checkpoint.
            for bad_val in ("0", "-5"):
                with self.subTest(max_steps=bad_val):
                    stderr_bad = io.StringIO()
                    with (
                        patch.object(rep_mod, "load_policy", side_effect=AssertionError("should not load checkpoint")),
                        contextlib.redirect_stderr(stderr_bad),
                    ):
                        rc_bad = rep_mod.main([
                            str(ckpt),
                            "--max-steps", bad_val,
                        ])
                    self.assertEqual(rc_bad, 2)
                    self.assertIn("--max-steps must be >= 1", stderr_bad.getvalue())

    def test_train_rl_parameterized_full_game_manifest_banner_cities_and_resume(self) -> None:
        """Parameterized FullGame phases write run_config, log overrides + cities=, and resume cleanly."""
        import mk_python
        from mage_knight_sdk.sim.rl.curriculum import _official_score_reward

        def _tiny_ramp_schedule() -> CurriculumSchedule:
            official = _official_score_reward()
            return CurriculumSchedule(
                hero="random",
                phases=[
                    CurriculumPhase(
                        name="ramp_l4_c2_4",
                        scenario=TrainingScenario.full_game(starting_level=4, city_levels=[2, 4]),
                        reward_config=official,
                        episodes=4,
                        max_steps=2,
                        early_term_fame_step=0,
                        scenario_id="solo_conquest",
                    ),
                    CurriculumPhase(
                        name="ramp_l1_c5_8_final",
                        scenario=TrainingScenario.full_game(),
                        reward_config=official,
                        episodes=2,
                        max_steps=2,
                        early_term_fame_step=0,
                        scenario_id="solo_conquest",
                    ),
                ],
            )

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "ramp_run"
            ckpt_dir = root / "checkpoints"

            # Run 1: preempt mid-Phase 0 right after saving policy_ep_000002.pt.
            seen_scenarios_run1: list[str | None] = []
            orig_py_vec_env = mk_python.PyVecEnv

            def _spy_vec_env(*args: Any, **kwargs: Any) -> Any:
                seen_scenarios_run1.append(kwargs.get("scenario"))
                return orig_py_vec_env(*args, **kwargs)

            orig_save = ReinforcePolicy.save_checkpoint

            class _SimulatedPreemption(Exception):
                pass

            def _save_and_preempt(self_pol: ReinforcePolicy, path: str | Path, *args: Any, **kwargs: Any) -> None:
                orig_save(self_pol, path, *args, **kwargs)
                if Path(path).name == "policy_ep_000002.pt":
                    raise _SimulatedPreemption()

            stdout1 = io.StringIO()
            with (
                patch.dict(CURRICULA, {"test_tiny_ramp": _tiny_ramp_schedule}),
                patch.object(mk_python, "PyVecEnv", side_effect=_spy_vec_env),
                patch.object(ReinforcePolicy, "save_checkpoint", autospec=True, side_effect=_save_and_preempt),
                contextlib.redirect_stdout(stdout1),
            ):
                with self.assertRaises(_SimulatedPreemption):
                    train_rl_main([
                        "--ppo",
                        "--curriculum", "test_tiny_ramp",
                        "--scenario-id", "solo_conquest",
                        "--hero", "random",
                        "--seed", "10",
                        "--num-envs", "2",
                        "--rollout-steps", "2",
                        "--ppo-epochs", "1",
                        "--mini-batch-size", "4",
                        "--checkpoint-every", "2",
                        "--no-combat-oracle",
                        "--no-commerce-oracle",
                        "--checkpoint-dir", str(root),
                        "--device", "cpu",
                    ])
            out1 = stdout1.getvalue()
            self.assertIn("[starting_level=4, city_levels=[2, 4]]", out1)
            self.assertIn("cities=", out1)
            self.assertEqual(len(seen_scenarios_run1), 1)
            self.assertEqual(
                json.loads(seen_scenarios_run1[0]),
                {"type": "FullGame", "starting_level": 4, "city_levels": [2, 4]},
            )

            # Verify run_config.json captured parameterized FullGame fields.
            run_config = json.loads((root / "run_config.json").read_text(encoding="utf-8"))
            self.assertEqual(
                run_config["curriculum"]["phases"][0]["scenario"],
                {"kind": "full_game", "starting_level": 4, "city_levels": [2, 4]},
            )
            self.assertEqual(
                run_config["curriculum"]["phases"][1]["scenario"],
                {"kind": "full_game"},
            )

            # Run 2: resume from ep=2 mid-Phase 0 and confirm exact parameterized FullGame JSON
            # is passed back into PyVecEnv for Phase 0, followed by None for vanilla Phase 1.
            preempt_ckpt = ckpt_dir / "policy_ep_000002.pt"
            self.assertTrue(preempt_ckpt.is_file())
            seen_scenarios_run2: list[str | None] = []

            def _spy_vec_env_run2(*args: Any, **kwargs: Any) -> Any:
                seen_scenarios_run2.append(kwargs.get("scenario"))
                return orig_py_vec_env(*args, **kwargs)

            stdout2 = io.StringIO()
            with (
                patch.dict(CURRICULA, {"test_tiny_ramp": _tiny_ramp_schedule}),
                patch.object(mk_python, "PyVecEnv", side_effect=_spy_vec_env_run2),
                contextlib.redirect_stdout(stdout2),
            ):
                rc2 = train_rl_main([
                    "--ppo",
                    "--curriculum", "test_tiny_ramp",
                    "--scenario-id", "solo_conquest",
                    "--hero", "random",
                    "--seed", "10",
                    "--num-envs", "2",
                    "--rollout-steps", "2",
                    "--ppo-epochs", "1",
                    "--mini-batch-size", "4",
                    "--checkpoint-every", "2",
                    "--no-combat-oracle",
                    "--no-commerce-oracle",
                    "--resume", str(preempt_ckpt),
                    "--checkpoint-dir", str(root),
                    "--device", "cpu",
                ])
            self.assertEqual(rc2, 0)
            self.assertEqual(len(seen_scenarios_run2), 2)
            self.assertEqual(
                json.loads(seen_scenarios_run2[0]),
                {"type": "FullGame", "starting_level": 4, "city_levels": [2, 4]},
            )
            self.assertIsNone(seen_scenarios_run2[1])
            self.assertIn("[starting_level=4, city_levels=[2, 4]]", stdout2.getvalue())


if __name__ == "__main__":
    unittest.main()
