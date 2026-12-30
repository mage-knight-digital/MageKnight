"""Tests for RL reward config and EpisodeTrainingStats."""
from __future__ import annotations

import argparse
import unittest
import json
import tempfile
from pathlib import Path
from typing import Any

from mage_knight_sdk.cli.train_rl import (
    RunningMeanStd,
    _TBWriter,
    _append_metrics_log,
    _write_run_manifest,
)
from mage_knight_sdk.sim.rl.rewards import RewardConfig
from mage_knight_sdk.sim.rl.native_rl_runner import EpisodeTrainingStats
from mage_knight_sdk.sim.rl.curriculum import (
    CurriculumPhase,
    CurriculumSchedule,
    TrainingScenario,
)
from mage_knight_sdk.sim.rl.policy_gradient import (
    OptimizationStats,
    PolicyGradientConfig,
    ReinforcePolicy,
    Transition,
    compute_gae,
)
from mage_knight_sdk.sim.rl.vec_env_runner import (
    RewardBreakdown,
    TERMINATION_CAUSE_ENGINE_FAILURE,
    termination_cause_name,
)


class RewardConfigTest(unittest.TestCase):
    def test_default_values(self) -> None:
        config = RewardConfig()
        self.assertAlmostEqual(config.fame_delta_scale, 1.0)
        self.assertAlmostEqual(config.step_penalty, 0.0)
        self.assertAlmostEqual(config.terminal_end_bonus, 0.0)
        self.assertAlmostEqual(config.terminal_fame_scale, 0.0)
        self.assertAlmostEqual(config.terminal_max_steps_penalty, -0.5)
        self.assertAlmostEqual(config.terminal_failure_penalty, -1.0)

    def test_custom_values(self) -> None:
        config = RewardConfig(
            fame_delta_scale=2.0,
            step_penalty=-0.01,
            terminal_end_bonus=5.0,
            terminal_fame_scale=0.5,
        )
        self.assertAlmostEqual(config.fame_delta_scale, 2.0)
        self.assertAlmostEqual(config.step_penalty, -0.01)
        self.assertAlmostEqual(config.terminal_end_bonus, 5.0)
        self.assertAlmostEqual(config.terminal_fame_scale, 0.5)


class EpisodeTrainingStatsDefaultsTest(unittest.TestCase):
    def test_defaults(self) -> None:
        stats = EpisodeTrainingStats(
            outcome="ended",
            steps=100,
            total_reward=5.0,
            optimization=OptimizationStats(
                loss=0.1, total_reward=5.0, mean_reward=0.05,
                entropy=0.5, action_count=100,
            ),
        )
        self.assertFalse(stats.scenario_triggered)
        self.assertAlmostEqual(stats.achievement_bonus, 0.0)


class GaeBootstrapTest(unittest.TestCase):
    def test_truncation_uses_post_step_bootstrap_value(self) -> None:
        transition = Transition(
            encoded_step=None,  # type: ignore[arg-type]
            action_index=0,
            log_prob=0.0,
            value=2.0,
            reward=1.0,
            bootstrap_value=7.0,
        )

        _, advantages, returns = compute_gae(
            [[transition]],
            gamma=0.9,
            gae_lambda=1.0,
            terminated=[False],
        )

        self.assertAlmostEqual(advantages[0], 1.0 + 0.9 * 7.0 - 2.0)
        self.assertAlmostEqual(returns[0], 1.0 + 0.9 * 7.0)

    def test_compute_gae_with_turn_boundaries_and_config_validation(self) -> None:
        t0 = Transition(encoded_step=None, action_index=0, log_prob=0.0, value=1.0, reward=1.0)  # type: ignore[arg-type]
        t1 = Transition(encoded_step=None, action_index=0, log_prob=0.0, value=2.0, reward=3.0)  # type: ignore[arg-type]
        t2 = Transition(encoded_step=None, action_index=0, log_prob=0.0, value=0.5, reward=4.0)  # type: ignore[arg-type]

        _, adv, ret = compute_gae(
            [[t0, t1, t2]],
            gamma=0.5,
            gae_lambda=1.0,
            terminated=[True],
            is_turn_boundary=[[False, True, True]],
            gamma_intra=1.0,
        )
        # t2 terminal: ret[2] = 4.0; t1 boundary (g=0.5): 3.0 + 0.5 * 4.0 = 5.0; t0 intra (g=1.0): 1.0 + 1.0 * 5.0 = 6.0
        self.assertAlmostEqual(ret[2], 4.0)
        self.assertAlmostEqual(ret[1], 5.0)
        self.assertAlmostEqual(ret[0], 6.0)
        self.assertAlmostEqual(adv[0], 6.0 - 1.0)

        with self.assertRaisesRegex(ValueError, "is_turn_boundary"):
            compute_gae(
                [[t0, t1]],
                gamma=0.9,
                gae_lambda=0.95,
                is_turn_boundary=[[False]],
                gamma_intra=1.0,
            )

        for bad_gamma in (0.0, -0.1, 1.1):
            with self.assertRaises(ValueError):
                PolicyGradientConfig(gamma=bad_gamma)
            with self.assertRaises(ValueError):
                PolicyGradientConfig(gamma_intra=bad_gamma)


class CurriculumPhaseTerminationTest(unittest.TestCase):
    def test_phase_can_override_global_early_termination(self) -> None:
        phase = CurriculumPhase(
            name="terminal_phase",
            scenario=TrainingScenario.full_game(),
            reward_config=RewardConfig(),
            episodes=10,
            early_term_fame_step=0,
        )

        self.assertEqual(phase.resolve_early_term_fame_step(global_default=60), 0)

    def test_phase_without_override_uses_global_default(self) -> None:
        phase = CurriculumPhase(
            name="warmup",
            scenario=TrainingScenario.full_game(),
            reward_config=RewardConfig(),
            episodes=10,
        )

        self.assertEqual(phase.resolve_early_term_fame_step(global_default=60), 60)

    def test_manifest_records_resolved_phase_reward_and_cutoff(self) -> None:
        phase = CurriculumPhase(
            name="terminal_phase",
            scenario=TrainingScenario.full_game(),
            reward_config=RewardConfig(terminal_fame_scale=0.5),
            episodes=10,
            early_term_fame_step=0,
        )
        schedule = CurriculumSchedule(phases=[phase])
        policy = ReinforcePolicy(PolicyGradientConfig(
            embedding_dim=8,
            d_model=32,
            n_heads=2,
            n_layers=1,
            ffn_mult=2,
            device="cpu",
        ))
        args = argparse.Namespace(early_term_fame_step=60)

        with tempfile.TemporaryDirectory() as directory:
            _write_run_manifest(
                Path(directory),
                args,
                policy,
                RewardConfig(),
                curriculum_name="test",
                curriculum_schedule=schedule,
            )
            record = json.loads(
                (Path(directory) / "run_config.json").read_text(encoding="utf-8"),
            )

        recorded_phase = record["curriculum"]["phases"][0]
        self.assertEqual(recorded_phase["early_term_fame_step"], 0)
        self.assertEqual(
            recorded_phase["reward_config"]["terminal_fame_scale"], 0.5,
        )


class TerminationLoggingTest(unittest.TestCase):
    def test_engine_failure_code_has_stable_name(self) -> None:
        self.assertEqual(
            termination_cause_name(TERMINATION_CAUSE_ENGINE_FAILURE),
            "engine_failure",
        )

    def test_ndjson_records_explicit_termination_cause(self) -> None:
        stats = EpisodeTrainingStats(
            outcome="max_steps",
            steps=3,
            total_reward=-0.5,
            optimization=OptimizationStats(
                loss=0.0,
                total_reward=-0.5,
                mean_reward=-1.0 / 6.0,
                entropy=0.0,
                action_count=3,
            ),
        )
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "training_log.ndjson"
            _append_metrics_log(
                path=path,
                episode=0,
                seed=42,
                stats=stats,
                termination_cause="early_zero_fame",
            )
            record = json.loads(path.read_text(encoding="utf-8"))

        self.assertEqual(record["termination_cause"], "early_zero_fame")

    def test_ndjson_records_raw_and_normalized_terminal_fame(self) -> None:
        stats = EpisodeTrainingStats(
            outcome="ended",
            steps=3,
            total_reward=4.0,
            optimization=OptimizationStats(
                loss=0.0,
                total_reward=4.0,
                mean_reward=4.0 / 3.0,
                entropy=0.0,
                action_count=3,
            ),
        )
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "training_log.ndjson"
            _append_metrics_log(
                path=path,
                episode=0,
                seed=42,
                stats=stats,
                reward_breakdown=RewardBreakdown(terminal_fame=4.0),
                normalized_terminal_fame=2.0,
            )
            record = json.loads(path.read_text(encoding="utf-8"))

        self.assertEqual(record["reward_breakdown"]["terminal_fame"], 4.0)
        self.assertEqual(
            record["reward_breakdown"]["terminal_fame_normalized"], 2.0,
        )


class TensorBoardFameMetricTest(unittest.TestCase):
    def test_fame_metrics_use_explicit_fame_not_shaped_reward(self) -> None:
        class CaptureWriter:
            def __init__(self) -> None:
                self.scalars: dict[str, float] = {}

            def add_scalar(self, tag: str, value: float, _step: int) -> None:
                self.scalars[tag] = value

        capture = CaptureWriter()
        writer = _TBWriter.__new__(_TBWriter)
        writer._writer = capture
        writer._max_fame = 0.0
        writer._wrote_guide = True
        stats = EpisodeTrainingStats(
            outcome="ended",
            steps=10,
            total_reward=100.0,
            optimization=OptimizationStats(
                loss=0.0,
                total_reward=100.0,
                mean_reward=10.0,
                entropy=0.0,
                action_count=10,
            ),
        )

        writer.log_episode(1, stats, fame=0, game_score=12)

        self.assertEqual(capture.scalars["reward/fame"], 0)
        self.assertEqual(capture.scalars["episode/fame_binary"], 0.0)
        self.assertEqual(capture.scalars["episode/game_score"], 12)

    def test_train_curriculum_logs_game_score_once_per_episode(self) -> None:
        import tempfile
        from argparse import Namespace
        from pathlib import Path
        from mage_knight_sdk.cli.train_rl import _train_curriculum
        from mage_knight_sdk.sim.rl.curriculum import (
            CurriculumPhase,
            CurriculumSchedule,
            TrainingScenario,
        )
        from mage_knight_sdk.sim.rl.policy_gradient import (
            PolicyGradientConfig,
            ReinforcePolicy,
        )
        from mage_knight_sdk.sim.rl.rewards import RewardConfig

        class RecordingWriter:
            def __init__(self) -> None:
                self.calls: list[tuple[str, float, int]] = []

            def add_scalar(self, tag: str, value: float, step: int) -> None:
                self.calls.append((tag, value, step))

            def add_text(self, _tag: str, _text: str, _step: int) -> None:
                pass

        recorder = RecordingWriter()
        tb = _TBWriter.__new__(_TBWriter)
        tb._writer = recorder
        tb._max_fame = 0.0
        tb._wrote_guide = True

        schedule = CurriculumSchedule(
            hero="arythea",
            phases=[
                CurriculumPhase(
                    name="p1",
                    scenario=TrainingScenario.full_game(),
                    reward_config=RewardConfig(),
                    episodes=1,
                    max_steps=5,
                ),
            ],
        )
        policy = ReinforcePolicy(PolicyGradientConfig(
            embedding_dim=8, d_model=32, n_heads=2, n_layers=1, ffn_mult=2, device="cpu",
        ))
        args = Namespace(
            curriculum="test_single_ep",
            hero="arythea",
            batch_episodes=1,
            seed=42,
            combat_oracle=False,
            commerce_oracle=False,
            early_term_fame_step=0,
            checkpoint_every=0,
            ppo_epochs=1,
            clip_epsilon=0.2,
            value_loss_coef=0.5,
            entropy_coef=0.01,
            entropy_coef_end=None,
            max_grad_norm=0.5,
            gae_lambda=0.95,
            gamma=0.99,
            mini_batch_size=32,
            target_kl=None,
            lr_schedule="constant",
            lr_end=0.0,
            total_episodes=1,
            eval_every=0,
            eval_seeds=0,
            eval_suite=None,
            save_best_eval=False,
            save_replays=0,
            replay_dir=None,
            max_steps=5,
            no_final_checkpoint=True,
        )

        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            metrics_path = tmp_path / "metrics.ndjson"
            _train_curriculum(
                args=args,
                policy=policy,
                checkpoint_dir=tmp_path / "ckpts",
                metrics_path=metrics_path,
                tb=tb,
                resolved_schedule=schedule,
            )
            records = [json.loads(line) for line in metrics_path.read_text(encoding="utf-8").splitlines()]

        episodes_logged = len(records)
        self.assertGreaterEqual(episodes_logged, 1)
        expected_steps = list(range(1, episodes_logged + 1))
        game_score_calls = [c for c in recorder.calls if c[0] == "episode/game_score"]
        self.assertEqual(
            [c[2] for c in game_score_calls],
            expected_steps,
            f"Expected episode/game_score to be logged once per episode, got {game_score_calls}",
        )
        cities_calls = [c for c in recorder.calls if c[0] == "episode/cities_conquered"]
        self.assertEqual([c[2] for c in cities_calls], expected_steps)
        self.assertEqual(records[0]["hero"], "arythea")
        self.assertIn("cities_conquered", records[0])


class _DeterministicTestPolicy(ReinforcePolicy):
    """Deterministic ReinforcePolicy subclass for cross-collector testing."""

    def __init__(self, action_selector: Any = None) -> None:
        super().__init__(PolicyGradientConfig(
            embedding_dim=8,
            d_model=32,
            n_heads=2,
            n_layers=1,
            ffn_mult=2,
            gamma=0.95,
            gamma_intra=0.95,
            device="cpu",
        ))
        self.last_step_info = None
        self._selector = action_selector or (lambda n_actions, _step_idx: n_actions - 1)
        self._step_idx = 0

    def choose_action_from_encoded(self, encoded_step: Any, rng: Any = None) -> int:
        del rng
        from mage_knight_sdk.sim.rl.policy_gradient import StepInfo

        n_actions = (
            encoded_step.action_count()
            if callable(getattr(encoded_step, "action_count", None))
            else len(encoded_step.actions)
        )
        idx = self._selector(n_actions, self._step_idx)
        self._step_idx += 1
        self.last_step_info = StepInfo(
            encoded_step=encoded_step,
            action_index=idx,
            log_prob=-0.5,
            value=1.0,
        )
        return idx

    def choose_actions_batch(self, batch_dict: dict[str, Any]) -> tuple[Any, Any, Any]:
        import numpy as np

        n = int(batch_dict["action_counts"].shape[0])
        actions = np.array(
            [self._selector(int(batch_dict["action_counts"][i]), self._step_idx) for i in range(n)],
            dtype=np.int32,
        )
        self._step_idx += 1
        log_probs = np.full(n, -0.5, dtype=np.float32)
        values = np.full(n, 1.0, dtype=np.float32)
        return actions, log_probs, values

    def evaluate_encoded_value(self, encoded_step: Any) -> float:
        del encoded_step
        return 2.5

    def evaluate_values_batch(self, batch_dict: dict[str, Any]) -> Any:
        import numpy as np

        n = int(batch_dict["action_counts"].shape[0])
        return np.full(n, 2.5, dtype=np.float32)

    def record_step_reward(self, reward: float) -> None:
        del reward

    def add_terminal_reward(self, reward: float) -> None:
        del reward

    def optimize_episode(self) -> OptimizationStats:
        return OptimizationStats(
            loss=0.0,
            total_reward=0.0,
            mean_reward=0.0,
            entropy=0.0,
            action_count=self._step_idx,
        )

    def _reset_episode_buffers(self) -> None:
        pass


class CrossCollectorRewardConsistencyTest(unittest.TestCase):
    def test_native_and_vec_ppo_match_per_step_and_terminal_cards_bonus(self) -> None:
        from mk_python import PyVecEnv
        from mage_knight_sdk.sim.rl.native_rl_runner import run_native_rl_game_ppo
        from mage_knight_sdk.sim.rl.vec_env_runner import collect_fixed_horizon_rollout

        shared_rewards = RewardConfig(
            fame_delta_scale=1.5,
            step_penalty=-0.02,
            terminal_end_bonus=3.0,
            terminal_fame_scale=0.5,
            terminal_max_steps_penalty=-0.75,
            scenario_trigger_bonus=4.0,
            new_hex_bonus=0.25,
            wound_penalty=-0.4,
            cards_remaining_bonus=10.0,
            wound_shaping_k=2.0,
            tile_explore_bonus=1.25,
        )
        zero_cards_rewards = RewardConfig(
            fame_delta_scale=1.5,
            step_penalty=-0.02,
            terminal_end_bonus=3.0,
            terminal_fame_scale=0.5,
            terminal_max_steps_penalty=-0.75,
            scenario_trigger_bonus=4.0,
            new_hex_bonus=0.25,
            wound_penalty=-0.4,
            cards_remaining_bonus=0.0,
            wound_shaping_k=2.0,
            tile_explore_bonus=1.25,
        )

        import random

        def make_selector():
            sel_rng = random.Random(13)
            return lambda n_actions, _step_idx: sel_rng.randrange(n_actions)

        native_result, native_transitions, native_terminated = run_native_rl_game_ppo(
            seed=13,
            hero="arythea",
            policy=_DeterministicTestPolicy(make_selector()),
            reward_config=shared_rewards,
            max_steps=120,
        )
        native_zero_result, native_zero_transitions, _ = run_native_rl_game_ppo(
            seed=13,
            hero="arythea",
            policy=_DeterministicTestPolicy(make_selector()),
            reward_config=zero_cards_rewards,
            max_steps=120,
        )

        vec_env = PyVecEnv(
            num_envs=1,
            base_seed=13,
            hero="arythea",
            max_steps=120,
            combat_oracle=False,
            commerce_oracle=False,
            early_term_fame_step=0,
            encoder_version=2,
        )
        vec_collection = collect_fixed_horizon_rollout(
            vec_env,
            _DeterministicTestPolicy(make_selector()),
            shared_rewards,
            rollout_steps=120,
        )

        self.assertFalse(native_terminated)
        self.assertEqual(vec_collection.total_episodes, 1)
        vec_batch = vec_collection.batch
        vec_meta = vec_collection.episode_metas[0]

        self.assertEqual(len(native_transitions), vec_batch.num_steps)
        for idx, nt in enumerate(native_transitions):
            self.assertAlmostEqual(
                nt.reward,
                float(vec_batch.rewards[idx, 0]),
                places=5,
                msg=f"Step {idx} reward mismatch between native and vec PPO",
            )
            if idx == len(native_transitions) - 1:
                self.assertTrue(bool(vec_batch.truncated[idx, 0]))
                self.assertAlmostEqual(
                    nt.bootstrap_value or 0.0,
                    float(vec_batch.bootstrap_values[idx, 0]),
                    places=5,
                )
            else:
                self.assertIsNone(nt.bootstrap_value)
                self.assertFalse(bool(vec_batch.truncated[idx, 0]))

        self.assertGreater(vec_meta.reward_breakdown.cards_remaining_bonus, 0.0)
        self.assertAlmostEqual(
            sum(t.reward for t in native_transitions) - sum(t.reward for t in native_zero_transitions),
            vec_meta.reward_breakdown.cards_remaining_bonus,
            places=6,
        )
        self.assertEqual(native_result.tiles_explored, vec_meta.tiles_explored)
        self.assertEqual(native_result.reward_breakdown, vec_meta.reward_breakdown)

    def test_natural_end_parity_across_collectors_and_reinforce(self) -> None:
        import random
        from mk_python import PyVecEnv
        from mage_knight_sdk.sim.rl.native_rl_runner import (
            run_native_rl_game,
            run_native_rl_game_ppo,
        )
        from mage_knight_sdk.sim.rl.vec_env_runner import collect_fixed_horizon_rollout

        rewards = RewardConfig(
            fame_delta_scale=1.2,
            step_penalty=-0.01,
            terminal_end_bonus=5.0,
            terminal_fame_scale=2.5,
            terminal_max_steps_penalty=-1.0,
            new_hex_bonus=0.2,
            wound_penalty=-0.3,
            cards_remaining_bonus=4.0,
            wound_shaping_k=1.5,
            tile_explore_bonus=0.75,
        )

        def make_selector(chosen_seed: int):
            sel_rng = random.Random(chosen_seed)
            return lambda n_actions, _step_idx: sel_rng.randrange(n_actions)

        # Find a deterministic uniform random walk that ends the game naturally with fame
        # earned and non-wound cards left in hand. The seed is data, not a rule: an engine
        # change to any legal action set reroutes the walk, so search from 20.
        seed = None
        reinforce_result = None
        reinforce_stats = None
        for candidate in range(20, 200):
            cand_result, cand_stats = run_native_rl_game(
                seed=candidate,
                hero="arythea",
                policy=_DeterministicTestPolicy(make_selector(candidate)),
                reward_config=rewards,
                max_steps=1000,
            )
            if (
                cand_result.outcome == "ended"
                and cand_result.reward_breakdown.terminal_fame > 0.0
                and cand_result.reward_breakdown.cards_remaining_bonus > 0.0
            ):
                seed = candidate
                reinforce_result = cand_result
                reinforce_stats = cand_stats
                break

        self.assertIsNotNone(seed, "Expected a natural-end seed with fame and remaining cards")
        assert seed is not None and reinforce_result is not None
        native_result, native_transitions, native_terminated = run_native_rl_game_ppo(
            seed=seed,
            hero="arythea",
            policy=_DeterministicTestPolicy(make_selector(seed)),
            reward_config=rewards,
            max_steps=1000,
        )
        vec_env = PyVecEnv(
            num_envs=1,
            base_seed=seed,
            hero="arythea",
            max_steps=1000,
            combat_oracle=False,
            commerce_oracle=False,
            early_term_fame_step=0,
            encoder_version=2,
        )
        vec_collection = collect_fixed_horizon_rollout(
            vec_env,
            _DeterministicTestPolicy(make_selector(seed)),
            rewards,
            rollout_steps=reinforce_result.steps,
        )

        self.assertEqual(reinforce_result.outcome, "ended")
        self.assertTrue(native_terminated)
        self.assertEqual(vec_collection.total_episodes, 1)
        vec_batch = vec_collection.batch
        vec_meta = vec_collection.episode_metas[0]
        self.assertFalse(vec_meta.truncated)
        self.assertEqual(vec_meta.termination_cause, "natural_end")
        self.assertGreater(vec_meta.reward_breakdown.terminal_fame, 0.0)
        self.assertGreater(vec_meta.reward_breakdown.cards_remaining_bonus, 0.0)
        self.assertEqual(vec_meta.reward_breakdown.terminal_bonus, 5.0)

        self.assertEqual(len(native_transitions), vec_batch.num_steps)
        for idx, nt in enumerate(native_transitions):
            self.assertAlmostEqual(
                nt.reward,
                float(vec_batch.rewards[idx, 0]),
                places=5,
                msg=f"Step {idx} mismatch",
            )
            self.assertIsNone(nt.bootstrap_value)
            self.assertFalse(bool(vec_batch.truncated[idx, 0]))

        self.assertEqual(reinforce_result.reward_breakdown, vec_meta.reward_breakdown)
        self.assertEqual(native_result.reward_breakdown, vec_meta.reward_breakdown)
        assert reinforce_stats is not None
        self.assertAlmostEqual(
            reinforce_stats.total_reward,
            sum(t.reward for t in native_transitions),
            places=6,
        )

    def test_vectorized_only_terms_accumulate_and_reset(self) -> None:
        from mage_knight_sdk.sim.rl.rewards import (
            TERMINATION_NATURAL_END,
            EpisodeRewardAccumulator,
            StepRewardSignals,
        )

        config = RewardConfig(
            wasted_move_penalty=-0.05,
            backtrack_penalty=-0.3,
            achievement_reward_scale=0.5,
            scenario_trigger_bonus=3.0,
        )
        acc = EpisodeRewardAccumulator()
        step1 = acc.record_step(
            config,
            gamma=0.99,
            signals=StepRewardSignals(
                wasted_move_points=3,
                backtrack_moves=1,
                achievement_delta=4,
                scenario_end_triggered=True,
            ),
        )
        # Second trigger must not re-fire scenario_trigger_bonus
        step2 = acc.record_step(
            config,
            gamma=0.99,
            signals=StepRewardSignals(scenario_end_triggered=True),
        )
        terminal = acc.record_terminal(config, TERMINATION_NATURAL_END, final_fame=0, non_wound_hand_size=0)

        self.assertAlmostEqual(step1, -0.05 * 9 - 0.3 + 2.0 + 3.0)
        self.assertAlmostEqual(step2, 0.0)
        self.assertAlmostEqual(terminal, 0.0)
        bd = acc.breakdown()
        self.assertAlmostEqual(bd.wasted_move_penalty, -0.45)
        self.assertAlmostEqual(bd.backtrack_penalty, -0.3)
        self.assertAlmostEqual(bd.achievement, 2.0)
        self.assertAlmostEqual(bd.scenario_trigger_bonus, 3.0)

        acc.reset()
        self.assertEqual(acc.breakdown(), RewardBreakdown())


class NativeRewardValidationAndCliTest(unittest.TestCase):
    def test_native_runners_reject_unsupported_reward_terms(self) -> None:
        from mage_knight_sdk.sim.rl.native_rl_runner import (
            run_native_rl_game,
            run_native_rl_game_ppo,
        )

        for field_name, value in (
            ("wasted_move_penalty", -0.02),
            ("backtrack_penalty", -0.3),
            ("achievement_reward_scale", 0.5),
            ("game_score_delta_scale", 1.0),
            ("objective_score_delta_scale", 0.5),
        ):
            bad_config = RewardConfig(**{field_name: value})
            with self.assertRaises(ValueError, msg=f"Expected ValueError for {field_name}"):
                run_native_rl_game_ppo(
                    seed=42,
                    hero="arythea",
                    policy=_DeterministicTestPolicy(),
                    reward_config=bad_config,
                    max_steps=5,
                )
            with self.assertRaises(ValueError, msg=f"Expected ValueError for {field_name}"):
                run_native_rl_game(
                    seed=42,
                    hero="arythea",
                    policy=_DeterministicTestPolicy(),
                    reward_config=bad_config,
                    max_steps=5,
                )

    def test_cli_help_works_without_torch(self) -> None:
        import os
        import subprocess
        import sys

        env = os.environ.copy()
        repo_src = str(Path(__file__).resolve().parents[1] / "src")
        env["PYTHONPATH"] = repo_src
        proc = subprocess.run(
            [
                sys.executable,
                "-c",
                "import sys; sys.modules['torch'] = None; "
                "from mage_knight_sdk.cli.train_rl import main; "
                "raise SystemExit(main(['--help']))",
            ],
            env=env,
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(proc.returncode, 0, msg=proc.stderr)
        self.assertIn("--cards-remaining-bonus", proc.stdout)

    def test_cli_rejects_unsupported_native_rewards_before_creating_run_dir(self) -> None:
        from mage_knight_sdk.cli.train_rl import main

        with tempfile.TemporaryDirectory() as tmp:
            ckpt_dir = Path(tmp) / "should_not_exist"
            exit_code = main([
                "--ppo",
                "--episodes",
                "1",
                "--checkpoint-dir",
                str(ckpt_dir),
                "--achievement-reward-scale",
                "0.5",
            ])
            self.assertEqual(exit_code, 2)
            self.assertFalse(ckpt_dir.exists())

    def test_cli_rejects_non_positive_batch_episodes_before_creating_run_dir(self) -> None:
        import contextlib
        import io
        from mage_knight_sdk.cli.train_rl import main

        for mode_args in (["--curriculum", "exploration"], ["--ppo"]):
            for batch_episodes in ("-1", "0"):
                with (
                    self.subTest(mode=mode_args[0], batch_episodes=batch_episodes),
                    tempfile.TemporaryDirectory() as tmp,
                ):
                    ckpt_dir = Path(tmp) / "should_not_exist"
                    stderr = io.StringIO()
                    with contextlib.redirect_stderr(stderr):
                        exit_code = main([
                            *mode_args,
                            "--episodes",
                            "1",
                            "--batch-episodes",
                            batch_episodes,
                            "--checkpoint-dir",
                            str(ckpt_dir),
                        ])
                    self.assertEqual(exit_code, 2)
                    self.assertIn("--batch-episodes must be >= 1", stderr.getvalue())
                    self.assertFalse(ckpt_dir.exists())

    def test_cli_accepts_batch_episodes_one(self) -> None:
        from mage_knight_sdk.cli.train_rl import main

        with tempfile.TemporaryDirectory() as tmp:
            run_dir = Path(tmp) / "run_batch_one"
            exit_code = main([
                "--ppo",
                "--episodes", "1",
                "--batch-episodes", "1",
                "--ppo-epochs", "1",
                "--seed", "5",
                "--max-steps", "3",
                "--device", "cpu",
                "--hero", "arythea",
                "--embedding-dim", "8",
                "--d-model", "32",
                "--n-heads", "2",
                "--n-layers", "1",
                "--ffn-mult", "2",
                "--checkpoint-dir", str(run_dir),
                "--no-final-checkpoint",
            ])
            self.assertEqual(exit_code, 0)
            lines = (run_dir / "training_log.ndjson").read_text(encoding="utf-8").splitlines()
            self.assertEqual(len(lines), 1)
            self.assertEqual(json.loads(lines[0])["seed"], 5)

    def test_cli_explicit_zero_overrides_curriculum_defaults_and_manifest(self) -> None:
        from unittest.mock import patch
        from mage_knight_sdk.cli.train_rl import main

        captured: list[CurriculumSchedule | None] = []

        def fake_train_curriculum(
            _args: argparse.Namespace,
            _policy: ReinforcePolicy,
            _checkpoint_dir: Path,
            _metrics_path: Path,
            _tb: _TBWriter | None = None,
            _resume_offset: int = 0,
            _resume_norm: dict[str, object] | None = None,
            resolved_schedule: CurriculumSchedule | None = None,
        ) -> int:
            captured.append(resolved_schedule)
            return 0

        with tempfile.TemporaryDirectory() as tmp:
            run_dir = Path(tmp) / "run"
            with patch("mage_knight_sdk.cli.train_rl._train_curriculum", side_effect=fake_train_curriculum):
                exit_code = main([
                    "--curriculum",
                    "exploration",
                    "--hero",
                    "arythea",
                    "--checkpoint-dir",
                    str(run_dir),
                    "--tile-explore-bonus",
                    "0",
                    "--new-hex-bonus",
                    "0",
                    "--wasted-move-penalty",
                    "0",
                    "--fame-delta-scale",
                    "1.0",
                ])

            self.assertEqual(exit_code, 0)
            manifest = json.loads((run_dir / "run_config.json").read_text(encoding="utf-8"))

        self.assertEqual(manifest["curriculum"]["hero"], "arythea")

        self.assertEqual(len(captured), 1)
        schedule = captured[0]
        assert schedule is not None
        for phase in schedule.phases:
            self.assertEqual(phase.reward_config.tile_explore_bonus, 0.0)
            self.assertEqual(phase.reward_config.new_hex_bonus, 0.0)
            self.assertEqual(phase.reward_config.wasted_move_penalty, 0.0)
            self.assertEqual(phase.reward_config.fame_delta_scale, 1.0)

        self.assertIsNone(manifest["reward"])
        self.assertEqual(
            manifest["curriculum"]["reward_overrides"],
            {
                "fame_delta_scale": 1.0,
                "new_hex_bonus": 0.0,
                "tile_explore_bonus": 0.0,
                "wasted_move_penalty": 0.0,
            },
        )
        for recorded_phase in manifest["curriculum"]["phases"]:
            self.assertEqual(recorded_phase["reward_config"]["tile_explore_bonus"], 0.0)
            self.assertEqual(recorded_phase["reward_config"]["new_hex_bonus"], 0.0)
            self.assertEqual(recorded_phase["reward_config"]["wasted_move_penalty"], 0.0)
            self.assertEqual(recorded_phase["reward_config"]["fame_delta_scale"], 1.0)

    def test_cli_non_curriculum_manifest_records_all_active_reward_fields(self) -> None:
        from unittest.mock import patch
        from mage_knight_sdk.cli.train_rl import main

        with tempfile.TemporaryDirectory() as tmp:
            run_dir = Path(tmp) / "run_ppo"
            with patch("mage_knight_sdk.cli.train_rl._train_ppo_native", return_value=0):
                exit_code = main([
                    "--ppo",
                    "--episodes",
                    "1",
                    "--checkpoint-dir",
                    str(run_dir),
                    "--cards-remaining-bonus",
                    "10.0",
                    "--scenario-trigger-bonus",
                    "5.0",
                ])

            self.assertEqual(exit_code, 0)
            manifest = json.loads((run_dir / "run_config.json").read_text(encoding="utf-8"))

        self.assertEqual(manifest["reward"]["cards_remaining_bonus"], 10.0)
        self.assertEqual(manifest["reward"]["scenario_trigger_bonus"], 5.0)
        self.assertEqual(manifest["reward"]["fame_delta_scale"], 1.0)

    def test_cli_allows_explicit_zero_for_vectorized_only_flags_on_native_ppo(self) -> None:
        from unittest.mock import patch
        from mage_knight_sdk.cli.train_rl import main

        with tempfile.TemporaryDirectory() as tmp:
            run_dir = Path(tmp) / "run_ppo_zero"
            with patch("mage_knight_sdk.cli.train_rl._train_ppo_native", return_value=0):
                exit_code = main([
                    "--ppo",
                    "--episodes",
                    "1",
                    "--checkpoint-dir",
                    str(run_dir),
                    "--wasted-move-penalty",
                    "0",
                    "--backtrack-penalty",
                    "0",
                    "--achievement-reward-scale",
                    "0",
                ])

            self.assertEqual(exit_code, 0)
            self.assertTrue((run_dir / "run_config.json").exists())

    def test_cli_gamma_intra_propagates_to_config_and_compute_gae_matrix(self) -> None:
        from unittest.mock import patch
        from mage_knight_sdk.cli.train_rl import main
        from mage_knight_sdk.sim.rl.vec_env_runner import compute_gae_matrix as real_compute_gae_matrix

        observed_gamma_intra: list[float | None] = []

        def spy_compute_gae_matrix(*args: Any, **kwargs: Any) -> Any:
            observed_gamma_intra.append(kwargs.get("gamma_intra"))
            return real_compute_gae_matrix(*args, **kwargs)

        with tempfile.TemporaryDirectory() as tmp:
            run_dir = Path(tmp) / "run_gamma_intra"
            with patch(
                "mage_knight_sdk.sim.rl.vec_env_runner.compute_gae_matrix",
                side_effect=spy_compute_gae_matrix,
            ):
                exit_code = main([
                    "--ppo",
                    "--curriculum", "exploration",
                    "--hero", "arythea",
                    "--episodes", "2",
                    "--num-envs", "2",
                    "--rollout-steps", "4",
                    "--max-steps", "4",
                    "--gamma", "0.97",
                    "--gamma-intra", "0.995",
                    "--embedding-dim", "8",
                    "--d-model", "32",
                    "--n-heads", "2",
                    "--n-layers", "1",
                    "--ffn-mult", "2",
                    "--device", "cpu",
                    "--no-final-checkpoint",
                    "--checkpoint-dir", str(run_dir),
                ])

            self.assertEqual(exit_code, 0)
            manifest = json.loads((run_dir / "run_config.json").read_text(encoding="utf-8"))

        self.assertAlmostEqual(manifest["policy_config"]["gamma"], 0.97)
        self.assertAlmostEqual(manifest["policy_config"]["gamma_intra"], 0.995)
        self.assertGreaterEqual(len(observed_gamma_intra), 1)
        self.assertTrue(all(g == 0.995 for g in observed_gamma_intra))

    def test_hard_limit_bootstrap_failure_keeps_breakdown_matching_transitions(self) -> None:
        from mage_knight_sdk.sim.rl.native_rl_runner import run_native_rl_game_ppo

        class FailingBootstrapPolicy(_DeterministicTestPolicy):
            def evaluate_encoded_value(self, encoded_step: Any) -> float:
                del encoded_step
                raise RuntimeError("bootstrap failed")

        rewards = RewardConfig(
            step_penalty=-0.02,
            terminal_max_steps_penalty=-0.5,
            terminal_failure_penalty=-1.0,
            cards_remaining_bonus=10.0,
        )
        result, transitions, terminated = run_native_rl_game_ppo(
            seed=42,
            hero="arythea",
            policy=FailingBootstrapPolicy(),
            reward_config=rewards,
            max_steps=3,
        )

        self.assertEqual(result.outcome, "engine_error")
        self.assertFalse(terminated)
        self.assertEqual(len(transitions), 3)
        self.assertAlmostEqual(result.reward_breakdown.terminal_bonus, -1.0)
        self.assertAlmostEqual(result.reward_breakdown.cards_remaining_bonus, 0.0)
        self.assertAlmostEqual(result.reward_breakdown.step_penalty, -0.06)
        self.assertAlmostEqual(sum(t.reward for t in transitions), -1.06)

    def test_train_ppo_native_omits_breakdown_for_discarded_error_episodes(self) -> None:
        from argparse import Namespace
        from unittest.mock import patch
        from mage_knight_sdk.cli.train_rl import _train_ppo_native
        from mage_knight_sdk.sim.rl.native_rl_runner import NativeRunResult

        class RecordingTB(_TBWriter):
            def __init__(self) -> None:
                super().__init__(log_dir=None)
                self.logged: list[tuple[int, float, object | None]] = []

            def log_episode(
                self,
                episode: int,
                stats: Any,
                fame: float,
                game_score: int | None = None,
                reward_breakdown: Any = None,
                normalized_terminal_fame: float = 0.0,
            ) -> None:
                del fame, game_score, normalized_terminal_fame
                self.logged.append((episode, stats.total_reward, reward_breakdown))

            def log_explained_variance(
                self,
                episode: int,
                returns: list[float],
                values: list[float],
            ) -> None:
                del episode, returns, values

        fake_result = NativeRunResult(
            seed=1,
            outcome="engine_error",
            steps=1,
            fame=0,
            level=1,
            round=1,
            reason="boom",
            tiles_explored=2,
            reward_breakdown=RewardBreakdown(step_penalty=-0.02, terminal_bonus=-1.0),
        )
        tb = RecordingTB()
        args = Namespace(
            episodes=1,
            batch_episodes=1,
            seed=1,
            fixed_seed=True,
            hero="arythea",
            max_steps=5,
            gamma=0.99,
            gae_lambda=0.95,
            clip_epsilon=0.2,
            ppo_epochs=1,
            max_grad_norm=0.5,
            mini_batch_size=32,
            checkpoint_every=0,
            no_final_checkpoint=True,
        )
        policy = _DeterministicTestPolicy()

        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            metrics_path = tmp_path / "training_log.ndjson"
            with patch(
                "mage_knight_sdk.sim.rl.native_rl_runner.run_native_rl_game_ppo",
                return_value=(fake_result, [], False),
            ):
                exit_code = _train_ppo_native(
                    args=args,
                    policy=policy,
                    reward_config=RewardConfig(),
                    checkpoint_dir=tmp_path,
                    metrics_path=metrics_path,
                    tb=tb,
                )
            record = json.loads(metrics_path.read_text(encoding="utf-8"))

        self.assertEqual(exit_code, 0)
        self.assertEqual(record["total_reward"], 0.0)
        self.assertEqual(record["tiles_explored"], 0)
        self.assertNotIn("reward_breakdown", record)
        self.assertEqual(tb.logged, [(1, 0.0, None)])


class TrainRlCheckpointSeedTest(unittest.TestCase):
    def _base_cli_args(
        self,
        extra_args: list[str],
        *,
        seed: int,
        episodes: int = 2,
        checkpoint_every: int = 2,
        fixed_seed: bool = False,
        run_dir: Path | None = None,
        resume: Path | None = None,
    ) -> list[str]:
        argv = [
            *extra_args,
            "--episodes", str(episodes),
            "--seed", str(seed),
            "--checkpoint-every", str(checkpoint_every),
            "--max-steps", "3",
            "--device", "cpu",
            "--hero", "arythea",
            "--embedding-dim", "8",
            "--d-model", "32",
            "--n-heads", "2",
            "--n-layers", "1",
            "--ffn-mult", "2",
        ]
        if fixed_seed:
            argv.append("--fixed-seed")
        if run_dir is not None:
            argv.extend(["--checkpoint-dir", str(run_dir)])
        if resume is not None:
            argv.extend(["--resume", str(resume)])
        return argv

    def _read_episode_seeds(self, run_dir: Path) -> list[tuple[int, int]]:
        lines = (run_dir / "training_log.ndjson").read_text(encoding="utf-8").splitlines()
        return [(r["episode"], r["seed"]) for r in (json.loads(line) for line in lines)]

    def test_fixed_seed_recorded_consistently_in_checkpoints_and_log(self) -> None:
        from mage_knight_sdk.cli.train_rl import main

        for mode, extra_args in (
            ("reinforce", []),
            ("ppo", ["--ppo", "--batch-episodes", "2", "--ppo-epochs", "1"]),
        ):
            with self.subTest(mode=mode), tempfile.TemporaryDirectory() as tmp:
                run_dir = Path(tmp) / mode
                exit_code = main(self._base_cli_args(
                    extra_args, seed=77, fixed_seed=True, run_dir=run_dir,
                ))
                self.assertEqual(exit_code, 0)
                self.assertEqual(self._read_episode_seeds(run_dir), [(1, 77), (2, 77)])

                _, periodic_meta = ReinforcePolicy.load_checkpoint(
                    run_dir / "checkpoints" / "policy_ep_000002.pt",
                    device_override="cpu",
                )
                final_ckpt = run_dir / "checkpoints" / "policy_final.pt"
                _, final_meta = ReinforcePolicy.load_checkpoint(
                    final_ckpt,
                    device_override="cpu",
                )
                self.assertEqual((periodic_meta["episode"], periodic_meta["seed"]), (2, 77))
                self.assertEqual((final_meta["episode"], final_meta["seed"]), (2, 77))

                resumed_code = main(self._base_cli_args(
                    extra_args, seed=77, fixed_seed=True, resume=final_ckpt,
                ))
                self.assertEqual(resumed_code, 0)
                self.assertEqual(
                    self._read_episode_seeds(run_dir),
                    [(1, 77), (2, 77), (3, 77), (4, 77)],
                )

                _, resumed_periodic = ReinforcePolicy.load_checkpoint(
                    run_dir / "checkpoints" / "policy_ep_000004.pt",
                    device_override="cpu",
                )
                _, resumed_final = ReinforcePolicy.load_checkpoint(
                    final_ckpt,
                    device_override="cpu",
                )
                self.assertEqual((resumed_periodic["episode"], resumed_periodic["seed"]), (4, 77))
                self.assertEqual((resumed_final["episode"], resumed_final["seed"]), (4, 77))

    def test_advancing_and_resumed_seeds_recorded_consistently(self) -> None:
        from mage_knight_sdk.cli.train_rl import main

        for mode, extra_args in (
            ("reinforce", []),
            ("ppo", ["--ppo", "--batch-episodes", "2", "--ppo-epochs", "1"]),
        ):
            with self.subTest(mode=mode), tempfile.TemporaryDirectory() as tmp:
                run_dir = Path(tmp) / mode
                exit_code = main(self._base_cli_args(
                    extra_args, seed=10, fixed_seed=False, run_dir=run_dir,
                ))
                self.assertEqual(exit_code, 0)
                self.assertEqual(self._read_episode_seeds(run_dir), [(1, 10), (2, 11)])

                _, periodic_meta = ReinforcePolicy.load_checkpoint(
                    run_dir / "checkpoints" / "policy_ep_000002.pt",
                    device_override="cpu",
                )
                final_ckpt = run_dir / "checkpoints" / "policy_final.pt"
                _, final_meta = ReinforcePolicy.load_checkpoint(
                    final_ckpt,
                    device_override="cpu",
                )
                self.assertEqual((periodic_meta["episode"], periodic_meta["seed"]), (2, 11))
                self.assertEqual((final_meta["episode"], final_meta["seed"]), (2, 11))

                resumed_code = main(self._base_cli_args(
                    extra_args, seed=10, fixed_seed=False, resume=final_ckpt,
                ))
                self.assertEqual(resumed_code, 0)
                self.assertEqual(
                    self._read_episode_seeds(run_dir),
                    [(1, 10), (2, 11), (3, 12), (4, 13)],
                )

                _, resumed_periodic = ReinforcePolicy.load_checkpoint(
                    run_dir / "checkpoints" / "policy_ep_000004.pt",
                    device_override="cpu",
                )
                _, resumed_final = ReinforcePolicy.load_checkpoint(
                    final_ckpt,
                    device_override="cpu",
                )
                self.assertEqual((resumed_periodic["episode"], resumed_periodic["seed"]), (4, 13))
                self.assertEqual((resumed_final["episode"], resumed_final["seed"]), (4, 13))


class GenerateReplaysScriptTest(unittest.TestCase):
    script: Any

    @classmethod
    def setUpClass(cls) -> None:
        import importlib.util
        import sys

        script_path = Path(__file__).resolve().parents[1] / "scripts" / "generate_replays.py"
        spec = importlib.util.spec_from_file_location("generate_replays_script", script_path)
        assert spec is not None and spec.loader is not None
        module = importlib.util.module_from_spec(spec)
        saved_sys_path = list(sys.path)
        try:
            spec.loader.exec_module(module)
        finally:
            sys.path[:] = saved_sys_path
        cls.script = module

    def test_step_through_instruction_points_to_actual_written_replay(self) -> None:
        import contextlib
        import io
        import shlex

        policy = ReinforcePolicy(PolicyGradientConfig(
            embedding_dim=8,
            d_model=32,
            n_heads=2,
            n_layers=1,
            ffn_mult=2,
            device="cpu",
        ))

        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            ckpt_path = tmp_path / "policy.pt"
            policy.save_checkpoint(ckpt_path, metadata={"episode": 1, "seed": 1})

            cases = (
                (
                    "absolute_with_spaces",
                    "7",
                    str(tmp_path / "custom dir with spaces" / "replays"),
                    tmp_path / "custom dir with spaces" / "replays",
                    [7],
                ),
                (
                    "relative_multiple_seeds",
                    "7,9",
                    "rel replays/out",
                    tmp_path / "rel replays" / "out",
                    [7, 9],
                ),
            )
            for label, seeds_arg, output_dir_arg, expected_dir, expected_seeds in cases:
                with self.subTest(case=label):
                    stdout = io.StringIO()
                    with contextlib.chdir(tmp_path), contextlib.redirect_stdout(stdout):
                        exit_code = self.script.main([
                            str(ckpt_path),
                            "--seeds", seeds_arg,
                            "--hero", "arythea",
                            "--max-steps", "5",
                            "--output-dir", output_dir_arg,
                        ])
                    output = stdout.getvalue()
                    self.assertEqual(exit_code, 0)

                    for seed in expected_seeds:
                        matches = list(expected_dir.glob(f"seed_{seed}_arythea_*score.json"))
                        self.assertEqual(
                            len(matches), 1,
                            msg=f"Expected 1 replay file for seed {seed}, got {matches}",
                        )

                    first_written = next(
                        expected_dir.glob(f"seed_{expected_seeds[0]}_arythea_*score.json"),
                    )
                    replay_lines = [line for line in output.splitlines() if "--replay" in line]
                    self.assertEqual(len(replay_lines), 1, msg=output)
                    tokens = shlex.split(replay_lines[0])
                    replay_idx = tokens.index("--replay")
                    replay_arg = tokens[replay_idx + 1]
                    self.assertEqual(tokens[replay_idx + 2], "--step")
                    replay_path = Path(replay_arg)

                    self.assertTrue(replay_path.is_absolute(), msg=replay_arg)
                    self.assertTrue(
                        replay_path.is_file(),
                        msg=f"Printed --replay path does not exist: {replay_arg!r}\nstdout:\n{output}",
                    )
                    self.assertEqual(replay_path.resolve(), first_written.resolve())
                    self.assertEqual(
                        json.loads(replay_path.read_text(encoding="utf-8"))["seed"],
                        expected_seeds[0],
                    )

    def test_empty_seed_range_omits_step_through_command(self) -> None:
        import contextlib
        import io

        policy = ReinforcePolicy(PolicyGradientConfig(
            embedding_dim=8,
            d_model=32,
            n_heads=2,
            n_layers=1,
            ffn_mult=2,
            device="cpu",
        ))

        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            ckpt_path = tmp_path / "policy.pt"
            policy.save_checkpoint(ckpt_path, metadata={"episode": 1, "seed": 1})
            out_dir = tmp_path / "empty_out"

            stdout = io.StringIO()
            with contextlib.redirect_stdout(stdout):
                exit_code = self.script.main([
                    str(ckpt_path),
                    "--seeds", "5-3",
                    "--hero", "arythea",
                    "--max-steps", "5",
                    "--output-dir", str(out_dir),
                ])
            self.assertEqual(exit_code, 0)
            self.assertEqual(list(out_dir.glob("*.json")), [])
            self.assertNotIn("--replay", stdout.getvalue())


class RunningMeanStdContractTest(unittest.TestCase):
    def test_zero_invariance_sign_preservation_and_additivity_after_skewed_updates(self) -> None:
        for skewed_batch in ([10.0] * 50 + [0.0] * 10, [-10.0] * 50 + [0.0] * 10):
            with self.subTest(first_val=skewed_batch[0]):
                rms = RunningMeanStd()
                rms.update(skewed_batch)

                # Zero invariance and sign preservation (no mean subtraction).
                self.assertEqual(rms.normalize([0.0]), [0.0])
                self.assertGreater(rms.normalize([0.25])[0], 0.0)
                self.assertLess(rms.normalize([-0.25])[0], 0.0)

                # Exact component additivity: normalize([a + b])[0] == norm(a) + norm(b).
                a, b = 3.5, -1.25
                self.assertAlmostEqual(
                    rms.normalize([a + b])[0],
                    rms.normalize_component(a) + rms.normalize_component(b),
                    places=12,
                )

    def test_constant_nonzero_batch_and_negative_zero_var_guard(self) -> None:
        rms_neg = RunningMeanStd()
        rms_neg.update([-0.01] * 64)
        normalized_neg = rms_neg.normalize([-0.01] * 64)
        for val in normalized_neg:
            self.assertAlmostEqual(val, -1.0, places=9)

        rms_pos = RunningMeanStd()
        rms_pos.update([0.05] * 64)
        normalized_pos = rms_pos.normalize([0.05] * 64)
        for val in normalized_pos:
            self.assertAlmostEqual(val, 1.0, places=9)

        # Negative-zero variance from floating-point cancellation must not raise TypeError.
        rms_zero_mean = RunningMeanStd()
        rms_zero_mean.update([0.0] * 16)
        rms_zero_mean.var = -1e-18
        self.assertEqual(rms_zero_mean.normalize([0.0]), [0.0])
        self.assertAlmostEqual(rms_zero_mean.normalize_component(0.0), 0.0)

        rms_neg.var = -1e-18
        self.assertAlmostEqual(rms_neg.normalize([-0.01])[0], -1.0, places=9)

        # Cold-start (count == 0) is identity scaling, and state_dict round-trips.
        cold = RunningMeanStd()
        self.assertEqual(cold.normalize([0.0, 2.5, -1.5]), [0.0, 2.5, -1.5])
        restored = RunningMeanStd()
        restored.load_state_dict(rms_neg.state_dict())
        self.assertAlmostEqual(restored.normalize([-0.01])[0], -1.0, places=9)


class CurriculumHeroValidationTest(unittest.TestCase):
    def _write_adaptive_plan(self, path: Path, hero: str = "tovak") -> Path:
        payload = {
            "schema_version": 1,
            "plan_type": "adaptive_curriculum",
            "source_suite_id": "test-suite",
            "source_suite_hash": "abc123",
            "target_success_band": [0.4, 0.7],
            "requirements": {"combat_oracle": False, "commerce_oracle": False},
            "phases": [
                {
                    "name": "p1",
                    "hero": hero,
                    "episodes": 2,
                    "max_steps": 10,
                    "early_term_fame_step": 0,
                    "scenario": None,
                    "reward_config": {},
                }
            ],
        }
        path.write_text(json.dumps(payload), encoding="utf-8")
        return path

    def test_builtin_curriculum_supports_omitted_or_random_hero_and_records_manifest(self) -> None:
        import contextlib
        import io
        from unittest.mock import patch
        from mage_knight_sdk.cli.train_rl import main

        for extra_args in ([], ["--hero", "random"], ["--hero", "RANDOM"]):
            captured_schedules: list[CurriculumSchedule | None] = []

            def fake_train_curriculum(
                _args: argparse.Namespace,
                _policy: ReinforcePolicy,
                _checkpoint_dir: Path,
                _metrics_path: Path,
                _tb: _TBWriter | None = None,
                _resume_offset: int = 0,
                _resume_norm: dict[str, object] | None = None,
                resolved_schedule: CurriculumSchedule | None = None,
            ) -> int:
                captured_schedules.append(resolved_schedule)
                return 0

            with self.subTest(extra_args=extra_args), tempfile.TemporaryDirectory() as tmp:
                run_dir = Path(tmp) / "random_hero_run"
                stdout = io.StringIO()
                with (
                    patch(
                        "mage_knight_sdk.cli.train_rl._train_curriculum",
                        side_effect=fake_train_curriculum,
                    ),
                    contextlib.redirect_stdout(stdout),
                ):
                    rc = main([
                        "--curriculum",
                        "exploration",
                        "--checkpoint-dir",
                        str(run_dir),
                        *extra_args,
                    ])
                self.assertEqual(rc, 0)
                manifest = json.loads((run_dir / "run_config.json").read_text(encoding="utf-8"))
                self.assertEqual(manifest["curriculum"]["hero"], "random")
                self.assertIn("hero=random (seeded rotation)", stdout.getvalue())
                self.assertEqual(len(captured_schedules), 1)
                assert captured_schedules[0] is not None
                self.assertEqual(captured_schedules[0].hero, "random")

    def test_cli_vectorized_flags_scenario_expansions_rollout_steps_and_num_envs(self) -> None:
        from unittest.mock import patch
        import mk_python
        from mage_knight_sdk.cli.train_rl import main

        real_vec_env = mk_python.PyVecEnv
        recorded_vec_kwargs: list[dict[str, Any]] = []

        def recording_vec_env(*args: Any, **kwargs: Any) -> Any:
            recorded_vec_kwargs.append(dict(kwargs))
            return real_vec_env(*args, **kwargs)

        with tempfile.TemporaryDirectory() as tmp:
            run_dir = Path(tmp) / "solo_conquest_run"
            with patch.object(mk_python, "PyVecEnv", side_effect=recording_vec_env):
                rc = main([
                    "--ppo",
                    "--curriculum", "default",
                    "--scenario-id", "solo_conquest",
                    "--expansions", "krang",
                    "--hero", "random",
                    "--num-envs", "4",
                    "--rollout-steps", "4",
                    "--episodes", "4",
                    "--max-steps", "4",
                    "--ppo-epochs", "1",
                    "--mini-batch-size", "8",
                    "--early-term-fame-step", "0",
                    "--no-combat-oracle",
                    "--no-commerce-oracle",
                    "--device", "cpu",
                    "--embedding-dim", "8",
                    "--d-model", "32",
                    "--n-heads", "2",
                    "--n-layers", "1",
                    "--ffn-mult", "2",
                    "--checkpoint-dir", str(run_dir),
                    "--no-final-checkpoint",
                ])
            self.assertEqual(rc, 0)
            self.assertEqual(len(recorded_vec_kwargs), 1)
            self.assertEqual(recorded_vec_kwargs[0]["scenario_id"], "solo_conquest")
            self.assertEqual(recorded_vec_kwargs[0]["enabled_expansions"], ["krang"])
            self.assertEqual(recorded_vec_kwargs[0]["hero"], "random")
            self.assertEqual(recorded_vec_kwargs[0]["encoder_version"], 2)
            self.assertEqual(recorded_vec_kwargs[0]["num_envs"], 4)
            self.assertEqual(recorded_vec_kwargs[0]["max_steps"], 4)

            manifest = json.loads((run_dir / "run_config.json").read_text(encoding="utf-8"))
            self.assertEqual(manifest["cli"]["scenario_id"], "solo_conquest")
            self.assertEqual(manifest["cli"]["expansions"], ["krang"])
            self.assertEqual(manifest["cli"]["rollout_steps"], 4)
            self.assertEqual(manifest["cli"]["num_envs"], 4)
            lines = (run_dir / "training_log.ndjson").read_text(encoding="utf-8").splitlines()
            self.assertGreaterEqual(len(lines), 4)
            records = [json.loads(line) for line in lines]
            heroes_seen = {rec["hero"] for rec in records}
            self.assertGreaterEqual(len(heroes_seen), 2)
            for rec in records:
                self.assertIn("cities_conquered", rec)
                self.assertGreaterEqual(rec["cities_conquered"], 0)

    def test_cli_non_curriculum_forwards_scenario_expansions_and_rejects_vec_only_flags(self) -> None:
        import contextlib
        import io
        from unittest.mock import patch
        import mk_python
        from mage_knight_sdk.cli.train_rl import main

        # 1. --num-envs and --rollout-steps fail fast on non-curriculum paths before mkdir.
        for bad_flags in (["--num-envs", "4"], ["--rollout-steps", "16"]):
            with self.subTest(bad_flags=bad_flags), tempfile.TemporaryDirectory() as tmp:
                run_dir = Path(tmp) / "should_not_exist"
                stderr = io.StringIO()
                with contextlib.redirect_stderr(stderr):
                    rc = main([
                        "--ppo",
                        "--episodes", "1",
                        "--checkpoint-dir", str(run_dir),
                        *bad_flags,
                    ])
                self.assertEqual(rc, 2)
                self.assertIn("require vectorized --curriculum", stderr.getvalue())
                self.assertFalse(run_dir.exists())

        # 2. --scenario-id and --expansions reach GameEngine on both native PPO and REINFORCE.
        real_engine = mk_python.GameEngine
        for mode_label, extra_flags in (
            ("native_ppo", ["--ppo", "--batch-episodes", "1", "--ppo-epochs", "1"]),
            ("native_reinforce", []),
        ):
            recorded_engine_kwargs: list[dict[str, Any]] = []

            def recording_engine(*args: Any, **kwargs: Any) -> Any:
                recorded_engine_kwargs.append(dict(kwargs))
                return real_engine(*args, **kwargs)

            with self.subTest(mode=mode_label), tempfile.TemporaryDirectory() as tmp:
                run_dir = Path(tmp) / mode_label
                with patch(
                    "mage_knight_sdk.sim.rl.native_rl_runner._get_engine_class",
                    return_value=recording_engine,
                ):
                    rc = main([
                        *extra_flags,
                        "--scenario-id", "solo_conquest",
                        "--expansions", "krang",
                        "--episodes", "1",
                        "--max-steps", "3",
                        "--hero", "krang",
                        "--device", "cpu",
                        "--embedding-dim", "8",
                        "--d-model", "32",
                        "--n-heads", "2",
                        "--n-layers", "1",
                        "--ffn-mult", "2",
                        "--checkpoint-dir", str(run_dir),
                        "--no-final-checkpoint",
                    ])
                self.assertEqual(rc, 0)
                self.assertEqual(len(recorded_engine_kwargs), 1)
                self.assertEqual(recorded_engine_kwargs[0]["scenario_id"], "solo_conquest")
                self.assertEqual(recorded_engine_kwargs[0]["enabled_expansions"], ["krang"])
                self.assertEqual(recorded_engine_kwargs[0]["hero"], "krang")
                lines = (run_dir / "training_log.ndjson").read_text(encoding="utf-8").splitlines()
                self.assertEqual(len(lines), 1)
                self.assertEqual(json.loads(lines[0])["outcome"], "max_steps")

    def test_builtin_curriculum_explicit_hero_updates_banner_and_manifest(self) -> None:
        import contextlib
        import io
        from unittest.mock import patch
        from mage_knight_sdk.cli.train_rl import main

        captured_schedules: list[CurriculumSchedule | None] = []

        def fake_train_curriculum(
            _args: argparse.Namespace,
            _policy: ReinforcePolicy,
            _checkpoint_dir: Path,
            _metrics_path: Path,
            _tb: _TBWriter | None = None,
            _resume_offset: int = 0,
            _resume_norm: dict[str, object] | None = None,
            resolved_schedule: CurriculumSchedule | None = None,
        ) -> int:
            captured_schedules.append(resolved_schedule)
            return 0

        with tempfile.TemporaryDirectory() as tmp:
            run_dir = Path(tmp) / "explicit_hero_run"
            stdout = io.StringIO()
            with (
                patch("mage_knight_sdk.cli.train_rl._train_curriculum", side_effect=fake_train_curriculum),
                contextlib.redirect_stdout(stdout),
            ):
                rc = main([
                    "--curriculum",
                    "exploration",
                    "--hero",
                    "Arythea",
                    "--checkpoint-dir",
                    str(run_dir),
                ])

            self.assertEqual(rc, 0)
            manifest = json.loads((run_dir / "run_config.json").read_text(encoding="utf-8"))

        self.assertEqual(manifest["curriculum"]["hero"], "arythea")
        self.assertIn("hero=arythea", stdout.getvalue())
        self.assertNotIn("random (seeded rotation)", stdout.getvalue())
        self.assertEqual(len(captured_schedules), 1)
        assert captured_schedules[0] is not None
        self.assertEqual(captured_schedules[0].hero, "arythea")

    def test_adaptive_curriculum_plan_resolves_plan_hero_and_rejects_conflict(self) -> None:
        import contextlib
        import io
        from unittest.mock import patch
        from mage_knight_sdk.cli.train_rl import main

        with tempfile.TemporaryDirectory() as tmp:
            plan_path = self._write_adaptive_plan(Path(tmp) / "plan.json", hero="tovak")

            # Default --hero random resolves schedule.hero cleanly and displays concrete hero.
            ok_dir = Path(tmp) / "plan_ok"
            stdout = io.StringIO()
            with (
                patch("mage_knight_sdk.cli.train_rl._train_curriculum", return_value=0),
                contextlib.redirect_stdout(stdout),
            ):
                rc_ok = main([
                    "--curriculum-plan",
                    str(plan_path),
                    "--checkpoint-dir",
                    str(ok_dir),
                ])
            self.assertEqual(rc_ok, 0)
            manifest = json.loads((ok_dir / "run_config.json").read_text(encoding="utf-8"))
            self.assertEqual(manifest["curriculum"]["hero"], "tovak")
            self.assertIn("hero=tovak", stdout.getvalue())
            self.assertNotIn("random (seeded rotation)", stdout.getvalue())

            # Conflicting explicit --hero fails early with exit code 2 before creating run_dir.
            bad_dir = Path(tmp) / "plan_conflict"
            stderr = io.StringIO()
            with contextlib.redirect_stderr(stderr):
                rc_bad = main([
                    "--curriculum-plan",
                    str(plan_path),
                    "--hero",
                    "arythea",
                    "--checkpoint-dir",
                    str(bad_dir),
                ])
            self.assertEqual(rc_bad, 2)
            self.assertIn("conflicts", stderr.getvalue())
            self.assertFalse(bad_dir.exists())

            # Adaptive plan with hero="random" is accepted for 7-hero training.
            random_plan = self._write_adaptive_plan(Path(tmp) / "random_plan.json", hero="random")
            random_dir = Path(tmp) / "plan_random_ok"
            stdout_rand = io.StringIO()
            with (
                patch("mage_knight_sdk.cli.train_rl._train_curriculum", return_value=0),
                contextlib.redirect_stdout(stdout_rand),
            ):
                rc_rand = main([
                    "--curriculum-plan",
                    str(random_plan),
                    "--checkpoint-dir",
                    str(random_dir),
                ])
            self.assertEqual(rc_rand, 0)
            rand_manifest = json.loads((random_dir / "run_config.json").read_text(encoding="utf-8"))
            self.assertEqual(rand_manifest["curriculum"]["hero"], "random")
            self.assertIn("hero=random (seeded rotation)", stdout_rand.getvalue())

            # Invalid hero inside plan JSON or typo on built-in curriculum fails early before mkdir.
            for bad_hero in ("", "  ", "unknown_hero"):
                with self.subTest(bad_plan_hero=bad_hero):
                    bad_plan = self._write_adaptive_plan(Path(tmp) / "bad_plan.json", hero=bad_hero)
                    invalid_dir = Path(tmp) / f"invalid_plan_{bad_hero.strip() or 'empty'}"
                    err = io.StringIO()
                    with contextlib.redirect_stderr(err):
                        rc_invalid = main([
                            "--curriculum-plan",
                            str(bad_plan),
                            "--checkpoint-dir",
                            str(invalid_dir),
                        ])
                    self.assertEqual(rc_invalid, 2)
                    self.assertIn("Invalid adaptive plan hero", err.getvalue())
                    self.assertFalse(invalid_dir.exists())

            typo_dir = Path(tmp) / "typo_hero"
            typo_err = io.StringIO()
            with contextlib.redirect_stderr(typo_err):
                rc_typo = main([
                    "--curriculum",
                    "exploration",
                    "--hero",
                    "not_a_hero",
                    "--checkpoint-dir",
                    str(typo_dir),
                ])
            self.assertEqual(rc_typo, 2)
            self.assertIn("Unknown --hero", typo_err.getvalue())
            self.assertFalse(typo_dir.exists())

    def test_scripts_train_default_flags_include_explicit_hero(self) -> None:
        import subprocess
        from mage_knight_sdk.cli.train_rl import _build_parser

        train_script = Path(__file__).resolve().parents[1] / "scripts" / "train"
        # Extract DEFAULT_FLAGS array verbatim via bash so comments/spacing don't fool parsing.
        proc = subprocess.run(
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
        default_argv = proc.stdout.splitlines()
        parsed = _build_parser().parse_args(default_argv)
        self.assertEqual(parsed.curriculum, "default")
        self.assertEqual(parsed.hero, "arythea")
        self.assertIsNone(parsed.episodes)
        self.assertNotIn("--max-critic-loss", default_argv)
        self.assertEqual(parsed.max_critic_loss, 0.0)
        self.assertIsNone(parsed.reward_norm)
        self.assertEqual(parsed.num_value_bins, 65)
        self.assertIsNone(parsed.gamma)
        self.assertIsNone(parsed.gamma_intra)
        self.assertIsNone(parsed.learning_rate)
        self.assertIsNone(parsed.entropy_coef)
        self.assertIsNone(parsed.critic_coef)

    def test_cli_rejects_gamma_intra_in_non_curriculum_native_mode(self) -> None:
        import contextlib
        import io
        from mage_knight_sdk.cli.train_rl import main

        with tempfile.TemporaryDirectory() as tmp:
            run_dir = Path(tmp) / "should_not_exist_gamma_intra"
            stderr = io.StringIO()
            with contextlib.redirect_stderr(stderr):
                rc = main([
                    "--ppo",
                    "--episodes", "1",
                    "--gamma-intra", "0.95",
                    "--checkpoint-dir", str(run_dir),
                ])
            self.assertEqual(rc, 2)
            self.assertIn("--gamma-intra requires vectorized --curriculum training", stderr.getvalue())
            self.assertFalse(run_dir.exists())

    def test_cli_resume_preserves_and_overrides_discount_factors(self) -> None:
        import contextlib
        import io
        from unittest.mock import patch
        from mage_knight_sdk.cli.train_rl import main

        policy = ReinforcePolicy(PolicyGradientConfig(
            embedding_dim=8,
            d_model=32,
            n_heads=2,
            n_layers=1,
            ffn_mult=2,
            gamma=0.95,
            gamma_intra=0.98,
            device="cpu",
        ))
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            ckpt = root / "discount_ckpt.pt"
            policy.save_checkpoint(ckpt, metadata={"episode": 3})

            # 1. Omitted --gamma / --gamma-intra preserves checkpoint values.
            with patch("mage_knight_sdk.cli.train_rl._train_curriculum", return_value=0) as mock_cur:
                rc_keep = main([
                    "--ppo",
                    "--curriculum", "exploration",
                    "--hero", "arythea",
                    "--episodes", "1",
                    "--resume", str(ckpt),
                    "--checkpoint-dir", str(root / "keep_discounts"),
                    "--device", "cpu",
                ])
            self.assertEqual(rc_keep, 0)
            kept_args = mock_cur.call_args.args[0]
            kept_policy = mock_cur.call_args.args[1]
            self.assertAlmostEqual(kept_policy.config.gamma, 0.95)
            self.assertAlmostEqual(kept_policy.config.gamma_intra, 0.98)
            self.assertAlmostEqual(kept_args.gamma, 0.95)
            self.assertAlmostEqual(kept_args.gamma_intra, 0.98)

            # 2. Explicit --gamma / --gamma-intra overrides checkpoint values.
            with patch("mage_knight_sdk.cli.train_rl._train_curriculum", return_value=0) as mock_cur:
                rc_override = main([
                    "--ppo",
                    "--curriculum", "exploration",
                    "--hero", "arythea",
                    "--episodes", "1",
                    "--gamma", "0.92",
                    "--gamma-intra", "0.99",
                    "--resume", str(ckpt),
                    "--checkpoint-dir", str(root / "override_discounts"),
                    "--device", "cpu",
                ])
            self.assertEqual(rc_override, 0)
            ov_args = mock_cur.call_args.args[0]
            ov_policy = mock_cur.call_args.args[1]
            self.assertAlmostEqual(ov_policy.config.gamma, 0.92)
            self.assertAlmostEqual(ov_policy.config.gamma_intra, 0.99)
            self.assertAlmostEqual(ov_args.gamma, 0.92)
            self.assertAlmostEqual(ov_args.gamma_intra, 0.99)

            # 3. Invalid override on --resume fails fast with exit code 2 before creating run dir.
            bad_dir = root / "bad_override"
            stderr = io.StringIO()
            with contextlib.redirect_stderr(stderr):
                rc_bad = main([
                    "--ppo",
                    "--curriculum", "exploration",
                    "--hero", "arythea",
                    "--episodes", "1",
                    "--gamma", "1.5",
                    "--resume", str(ckpt),
                    "--checkpoint-dir", str(bad_dir),
                    "--device", "cpu",
                ])
            self.assertEqual(rc_bad, 2)
            self.assertIn("gamma", stderr.getvalue())
            self.assertFalse(bad_dir.exists())

    def test_cli_reward_norm_default_none_vs_opt_in_rms_and_value_bins(self) -> None:
        import contextlib
        import io
        from mage_knight_sdk.cli.train_rl import main

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            none_dir = root / "norm_none"
            rc_none = main([
                "--ppo",
                "--episodes", "2",
                "--batch-episodes", "2",
                "--ppo-epochs", "1",
                "--max-steps", "4",
                "--terminal-max-steps-penalty", "-3.0",
                "--embedding-dim", "8",
                "--d-model", "32",
                "--n-heads", "2",
                "--n-layers", "1",
                "--ffn-mult", "2",
                "--num-value-bins", "33",
                "--value-symlog-max", "5.0",
                "--device", "cpu",
                "--checkpoint-dir", str(none_dir),
            ])
            self.assertEqual(rc_none, 0)
            none_cfg = json.loads((none_dir / "run_config.json").read_text(encoding="utf-8"))
            self.assertEqual(none_cfg["cli"]["reward_norm"], "none")
            self.assertEqual(none_cfg["policy_config"]["num_value_bins"], 33)
            self.assertAlmostEqual(none_cfg["policy_config"]["value_symlog_max"], 5.0)
            _, none_meta = ReinforcePolicy.load_checkpoint(
                none_dir / "checkpoints" / "policy_final.pt",
                device_override="cpu",
            )
            self.assertNotIn("reward_normalizer", none_meta)

            rms_dir = root / "norm_rms"
            stderr = io.StringIO()
            with contextlib.redirect_stderr(stderr):
                rc_rms = main([
                    "--ppo",
                    "--episodes", "2",
                    "--batch-episodes", "2",
                    "--ppo-epochs", "1",
                    "--max-steps", "4",
                    "--reward-norm", "rms",
                    "--max-critic-loss", "2.0",
                    "--embedding-dim", "8",
                    "--d-model", "32",
                    "--n-heads", "2",
                    "--n-layers", "1",
                    "--ffn-mult", "2",
                    "--device", "cpu",
                    "--checkpoint-dir", str(rms_dir),
                ])
            self.assertEqual(rc_rms, 0)
            self.assertIn("--max-critic-loss is deprecated", stderr.getvalue())
            rms_cfg = json.loads((rms_dir / "run_config.json").read_text(encoding="utf-8"))
            self.assertEqual(rms_cfg["cli"]["reward_norm"], "rms")
            rms_ckpt = rms_dir / "checkpoints" / "policy_final.pt"
            _, rms_meta = ReinforcePolicy.load_checkpoint(rms_ckpt, device_override="cpu")
            self.assertIn("reward_normalizer", rms_meta)
            initial_rms_count = rms_meta["reward_normalizer"]["count"]
            self.assertGreater(initial_rms_count, 0)

            # Resuming an RMS checkpoint with --reward-norm omitted preserves RMS mode and updates state.
            resumed_rms_dir = root / "resumed_rms_preserved"
            rc_resumed_rms = main([
                "--ppo",
                "--episodes", "2",
                "--batch-episodes", "2",
                "--ppo-epochs", "1",
                "--max-steps", "4",
                "--resume", str(rms_ckpt),
                "--checkpoint-dir", str(resumed_rms_dir),
                "--device", "cpu",
            ])
            self.assertEqual(rc_resumed_rms, 0)
            _, preserved_meta = ReinforcePolicy.load_checkpoint(
                resumed_rms_dir / "checkpoints" / "policy_final.pt",
                device_override="cpu",
            )
            self.assertIn("reward_normalizer", preserved_meta)
            self.assertGreater(preserved_meta["reward_normalizer"]["count"], initial_rms_count)

            # Explicit --reward-norm none disables RMS even when resuming an RMS checkpoint.
            resumed_none_dir = root / "resumed_rms_disabled"
            rc_resumed_none = main([
                "--ppo",
                "--episodes", "2",
                "--batch-episodes", "2",
                "--ppo-epochs", "1",
                "--max-steps", "4",
                "--reward-norm", "none",
                "--resume", str(rms_ckpt),
                "--checkpoint-dir", str(resumed_none_dir),
                "--device", "cpu",
            ])
            self.assertEqual(rc_resumed_none, 0)
            _, disabled_meta = ReinforcePolicy.load_checkpoint(
                resumed_none_dir / "checkpoints" / "policy_final.pt",
                device_override="cpu",
            )
            self.assertNotIn("reward_normalizer", disabled_meta)

    def test_cli_rejects_reward_norm_rms_without_ppo(self) -> None:
        import contextlib
        import io
        from mage_knight_sdk.cli.train_rl import main

        with tempfile.TemporaryDirectory() as tmp:
            run_dir = Path(tmp) / "should_not_exist_reinforce_rms"
            stderr = io.StringIO()
            with contextlib.redirect_stderr(stderr):
                rc = main([
                    "--episodes", "1",
                    "--reward-norm", "rms",
                    "--checkpoint-dir", str(run_dir),
                ])
            self.assertEqual(rc, 2)
            self.assertIn("--reward-norm rms requires --ppo", stderr.getvalue())
            self.assertFalse(run_dir.exists())

    def test_scripts_train_preflight_rejects_invalid_hero_before_creating_run_dir(self) -> None:
        import os
        import subprocess
        import sys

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

            proc = subprocess.run(
                ["bash", str(train_script), "start", "bad-hero-run", "--", "--hero", "not_a_hero"],
                env=env,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 2, msg=proc.stdout + proc.stderr)
            self.assertIn("--hero", proc.stderr)
            self.assertFalse((training_root / "runs" / "bad-hero-run").exists())
            self.assertFalse((training_root / ".train.pid").exists())
            self.assertFalse((training_root / ".active_run").exists())


class OfficialScoreRewardsAndCurriculaTest(unittest.TestCase):
    def test_accumulator_tracks_game_score_and_objective_score_deltas(self) -> None:
        from mage_knight_sdk.sim.rl.rewards import EpisodeRewardAccumulator, StepRewardSignals

        config = RewardConfig(
            fame_delta_scale=0.0,
            achievement_reward_scale=0.0,
            wound_penalty=0.0,
            game_score_delta_scale=1.0,
            objective_score_delta_scale=0.5,
        )
        acc = EpisodeRewardAccumulator()
        r1 = acc.record_step(
            config,
            gamma=0.99,
            signals=StepRewardSignals(
                fame_delta=5,
                wound_delta=1,
                achievement_delta=3,
                game_score_delta=13,
                objective_score_delta=10,
            ),
        )
        r2 = acc.record_step(
            config,
            gamma=0.99,
            signals=StepRewardSignals(
                game_score_delta=30,
                objective_score_delta=25,
            ),
        )
        self.assertAlmostEqual(r1, 13.0 + 5.0)
        self.assertAlmostEqual(r2, 30.0 + 12.5)
        bd = acc.breakdown()
        self.assertAlmostEqual(bd.fame, 0.0)
        self.assertAlmostEqual(bd.achievement, 0.0)
        self.assertAlmostEqual(bd.wound_penalty, 0.0)
        self.assertAlmostEqual(bd.game_score_delta, 43.0)
        self.assertAlmostEqual(bd.objective_score_delta, 17.5)
        self.assertEqual(acc.total_game_score_delta, 43)
        self.assertEqual(acc.total_objective_score_delta, 35)

        acc.reset()
        self.assertEqual(acc.breakdown(), RewardBreakdown())
        self.assertEqual(acc.total_game_score_delta, 0)
        self.assertEqual(acc.total_objective_score_delta, 0)

    def test_vectorized_solo_conquest_reward_telescoping_and_objective_deltas(self) -> None:
        """Edge Case 4: sum(game_score_deltas) == official game_scores and objective_score_deltas +10/+25."""
        import numpy as np
        from mk_python import PyVecEnv
        from mage_knight_sdk.sim.rl.vec_env_runner import (
            EpisodeTracker,
            collect_fixed_horizon_rollout,
        )

        # 1. Real PyVecEnv solo_conquest rollout telescoping parity with zero double-counting.
        policy = ReinforcePolicy(PolicyGradientConfig(
            embedding_dim=8, d_model=32, n_heads=2, n_layers=1, ffn_mult=2, device="cpu",
        ))
        reward_config = RewardConfig(
            fame_delta_scale=0.0,
            achievement_reward_scale=0.0,
            wound_penalty=0.0,
            terminal_max_steps_penalty=0.0,
            game_score_delta_scale=1.0,
        )
        env = PyVecEnv(
            num_envs=4,
            base_seed=11,
            hero="random",
            max_steps=40,
            scenario=None,
            combat_oracle=False,
            commerce_oracle=False,
            early_term_fame_step=0,
            scenario_id="solo_conquest",
            encoder_version=2,
        )
        tracker = EpisodeTracker()
        completed = []
        for _ in range(3):
            res = collect_fixed_horizon_rollout(
                env, policy, reward_config, rollout_steps=20, tracker=tracker,
            )
            completed.extend(res.episode_metas)
        self.assertGreaterEqual(len(completed), 4)
        for meta in completed:
            self.assertAlmostEqual(
                meta.reward_breakdown.game_score_delta,
                float(meta.game_score),
                places=5,
                msg=f"seed={meta.seed} hero={meta.hero}",
            )
            self.assertAlmostEqual(meta.total_reward, float(meta.game_score), places=5)
            self.assertEqual(meta.reward_breakdown.fame, 0.0)
            self.assertEqual(meta.reward_breakdown.achievement, 0.0)
            self.assertEqual(meta.reward_breakdown.wound_penalty, 0.0)

        # 2. Synthetic city conquest step sequence verifying +10 / +25 objective_score_deltas wiring.
        from mage_knight_sdk.sim.rl.features import (
            ACTION_ID_COUNT,
            ACTION_SCALAR_DIM,
            ENTITY_ID_COUNT_V2,
            ENTITY_SCALAR_DIM_V2,
            STATE_ID_COUNT_V2,
            STATE_SCALAR_DIM_V2,
        )
        from mage_knight_sdk.termination_codes import TERMINATION_CAUSE_NATURAL_END

        class _CityConquestStubEnv:
            def __init__(self) -> None:
                self._step = 0

            def num_envs(self) -> int:
                return 1

            def seeds(self) -> list[int]:
                return [42]

            def heroes(self) -> list[str]:
                return ["arythea"]

            def encode_batch(self) -> dict[str, Any]:
                return {
                    "state_scalars": np.zeros((1, STATE_SCALAR_DIM_V2), dtype=np.float32),
                    "state_ids": np.zeros((1, STATE_ID_COUNT_V2), dtype=np.int32),
                    "entity_types": np.zeros((1, 1), dtype=np.int32),
                    "entity_ids": np.zeros((1, 1, ENTITY_ID_COUNT_V2), dtype=np.int32),
                    "entity_scalars": np.zeros((1, 1, ENTITY_SCALAR_DIM_V2), dtype=np.float32),
                    "entity_counts": np.ones((1,), dtype=np.int32),
                    "max_entities": 1,
                    "action_ids": np.zeros((1, ACTION_ID_COUNT), dtype=np.int32),
                    "action_scalars": np.zeros((1, ACTION_SCALAR_DIM), dtype=np.float32),
                    "action_target_entity_idx": np.full((1,), -1, dtype=np.int32),
                    "action_secondary_entity_idx": np.full((1,), -1, dtype=np.int32),
                    "action_counts": np.ones((1,), dtype=np.int32),
                    "action_target_ids": np.empty((0,), dtype=np.int32),
                    "action_target_offsets": np.zeros((2,), dtype=np.int32),
                    "action_target_entity_indices": np.empty((0,), dtype=np.int32),
                    "action_target_entity_offsets": np.zeros((2,), dtype=np.int32),
                    "max_actions": 1,
                }

            def step_batch(self, _actions: np.ndarray) -> dict[str, Any]:
                self._step += 1
                if self._step == 1:
                    gs_d, obj_d, done, cause, score, cities = 14, 10, False, 0, 14, 1
                else:
                    gs_d, obj_d, done, cause, score, cities = 35, 25, True, TERMINATION_CAUSE_NATURAL_END, 49, 2
                return {
                    "dones": np.array([done], dtype=np.bool_),
                    "panicked": np.array([False], dtype=np.bool_),
                    "truncated": np.array([False], dtype=np.bool_),
                    "bootstrap_batch": None,
                    "bootstrap_indices": np.array([], dtype=np.int64),
                    "fame_deltas": np.array([4], dtype=np.int32),
                    "fames": np.array([8], dtype=np.int32),
                    "termination_causes": np.array([cause], dtype=np.int32),
                    "scenario_end_triggered": np.array([done], dtype=np.bool_),
                    "new_hexes": np.array([0], dtype=np.int32),
                    "wound_deltas": np.array([0], dtype=np.int32),
                    "non_wound_hand_sizes": np.array([5], dtype=np.int32),
                    "new_tiles": np.array([0], dtype=np.int32),
                    "wasted_move_points": np.array([0], dtype=np.int32),
                    "backtrack_moves": np.array([0], dtype=np.int32),
                    "wound_counts": np.array([0], dtype=np.int32),
                    "total_card_counts": np.array([16], dtype=np.int32),
                    "in_combat": np.array([False], dtype=np.bool_),
                    "rested_turns": np.array([0], dtype=np.int32),
                    "achievement_deltas": np.array([0], dtype=np.int32),
                    "game_scores": np.array([score], dtype=np.int32),
                    "achievement_categories": np.zeros((1, 6), dtype=np.int32),
                    "applied_actions": np.array([0], dtype=np.int32),
                    "is_turn_boundary": np.array([True], dtype=np.bool_),
                    "cities_conquered": np.array([cities], dtype=np.int32),
                    "game_score_deltas": np.array([gs_d], dtype=np.int32),
                    "objective_score_deltas": np.array([obj_d], dtype=np.int32),
                }

        boosted_cfg = RewardConfig(
            fame_delta_scale=0.0,
            achievement_reward_scale=0.0,
            wound_penalty=0.0,
            game_score_delta_scale=1.0,
            objective_score_delta_scale=1.0,
        )
        res = collect_fixed_horizon_rollout(
            _CityConquestStubEnv(), policy, boosted_cfg, rollout_steps=2,
        )
        self.assertEqual(len(res.episode_metas), 1)
        meta = res.episode_metas[0]
        self.assertAlmostEqual(meta.reward_breakdown.game_score_delta, 49.0)
        self.assertAlmostEqual(meta.reward_breakdown.objective_score_delta, 35.0)
        self.assertAlmostEqual(meta.total_reward, 84.0)
        self.assertEqual(meta.reward_breakdown.fame, 0.0)
        self.assertEqual(meta.cities_conquered, 2)

    def test_combat_drill_player_level_city_color_and_adaptive_plan_scenario_fields(self) -> None:
        from mage_knight_sdk.sim.rl.curriculum import load_adaptive_curriculum_plan

        drill = TrainingScenario.combat_drill(
            enemy_tokens=["guardsmen_1"],
            is_fortified=True,
            player_level=5,
            city_color="white",
        )
        rust_json = drill.to_rust_json()
        assert rust_json is not None
        parsed = json.loads(rust_json)
        self.assertEqual(parsed["type"], "CombatDrill")
        self.assertEqual(parsed["player_level"], 5)
        self.assertEqual(parsed["city_color"], "white")

        with tempfile.TemporaryDirectory() as tmp:
            plan_path = Path(tmp) / "adaptive_solo.json"
            plan_path.write_text(
                json.dumps({
                    "schema_version": 1,
                    "plan_type": "adaptive_curriculum",
                    "source_suite_id": "mk-solo-conquest-v1",
                    "source_suite_hash": "hash123",
                    "target_success_band": [0.4, 0.7],
                    "requirements": {"combat_oracle": False, "commerce_oracle": False},
                    "phases": [
                        {
                            "name": "adaptive_001_city",
                            "hero": "random",
                            "episodes": 10,
                            "max_steps": 350,
                            "scenario_id": "solo_conquest",
                            "enabled_expansions": ["krang", "lost_legion"],
                            "scenario": parsed,
                            "reward_config": {"game_score_delta_scale": 1.0, "fame_delta_scale": 0.0},
                        }
                    ],
                }),
                encoding="utf-8",
            )
            schedule = load_adaptive_curriculum_plan(plan_path)
            self.assertEqual(schedule.hero, "random")
            self.assertEqual(len(schedule.phases), 1)
            self.assertEqual(schedule.phases[0].scenario_id, "solo_conquest")
            self.assertEqual(schedule.phases[0].enabled_expansions, ("krang", "lost_legion"))

    def test_all_seven_heroes_across_new_curricula_emit_zero_warnings_or_early_zero_fame(self) -> None:
        """Edge Case 3: every phase of pure_neural_skill, solo_conquest, solo_conquest_mixed works for all 7 heroes."""
        import subprocess
        import sys
        from mage_knight_sdk.sim.rl.curriculum import CURRICULA

        for name in ("solo_conquest", "solo_conquest_mixed"):
            schedule = CURRICULA[name]()
            for phase in schedule.phases:
                self.assertEqual(phase.scenario_id, "solo_conquest", f"{name}/{phase.name}")
                self.assertEqual(phase.early_term_fame_step, 0, f"{name}/{phase.name}")
                self.assertEqual(phase.reward_config.game_score_delta_scale, 1.0)
                self.assertEqual(phase.reward_config.fame_delta_scale, 0.0)
                self.assertEqual(phase.reward_config.achievement_reward_scale, 0.0)
                self.assertEqual(phase.reward_config.wound_penalty, 0.0)

        for phase in CURRICULA["pure_neural_skill"]().phases:
            self.assertEqual(phase.early_term_fame_step, 0, phase.name)

        # Run in a child process to capture Rust stderr (eprintln!) cleanly across all 7 heroes.
        probe_code = """
import numpy as np
from mk_python import PyVecEnv
from mage_knight_sdk.sim.hero_selection import ALL_HEROES
from mage_knight_sdk.sim.rl.curriculum import CURRICULA
from mage_knight_sdk.termination_codes import TERMINATION_CAUSE_EARLY_ZERO_FAME

expected = set(ALL_HEROES)
for cname in ("pure_neural_skill", "solo_conquest", "solo_conquest_mixed"):
    schedule = CURRICULA[cname]()
    for phase in schedule.phases:
        env = PyVecEnv(
            num_envs=7,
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
        assert heroes == expected, f"{cname}/{phase.name}: got {heroes}"
        for _ in range(4):
            batch = env.encode_batch()
            assert (batch["action_counts"] > 0).all()
            res = env.step_batch(np.zeros(7, dtype=np.int32))
            assert not (res["termination_causes"] == TERMINATION_CAUSE_EARLY_ZERO_FAME).any(), (
                f"early_zero_fame in {cname}/{phase.name}"
            )
print("ALL_7_HEROES_OK")
"""
        proc = subprocess.run(
            [sys.executable, "-c", probe_code],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(proc.returncode, 0, msg=proc.stdout + proc.stderr)
        self.assertIn("ALL_7_HEROES_OK", proc.stdout)
        self.assertNotIn("hand_override", proc.stderr)
        self.assertNotIn("not found in deck", proc.stderr)


class PreemptionResumeAndInitWeightsTest(unittest.TestCase):
    def test_seed_namespace_guard_rejects_negative_and_eval_overlap(self) -> None:
        import contextlib
        import io
        from unittest.mock import patch
        from mage_knight_sdk.cli.train_rl import main

        for bad_seed in ("-1", str(2**31), str(0x9000_0000)):
            with self.subTest(bad_seed=bad_seed), tempfile.TemporaryDirectory() as tmp:
                run_dir = Path(tmp) / "bad_seed"
                stderr = io.StringIO()
                with contextlib.redirect_stderr(stderr):
                    rc = main([
                        "--curriculum", "solo_conquest",
                        "--seed", bad_seed,
                        "--checkpoint-dir", str(run_dir),
                    ])
                self.assertEqual(rc, 2)
                self.assertIn("--seed must be in", stderr.getvalue())
                self.assertFalse(run_dir.exists())

        # F8: non-fixed-seed run whose planned range spills into 2**31+ fails before mkdir.
        for spill_argv in (
            ["--curriculum", "solo_conquest", "--episodes", "4", "--num-envs", "2", "--seed", str(2**31 - 1)],
            ["--ppo", "--episodes", "4", "--seed", str(2**31 - 1)],
        ):
            with self.subTest(spill_argv=spill_argv), tempfile.TemporaryDirectory() as tmp:
                run_dir = Path(tmp) / "spill_seed"
                stderr = io.StringIO()
                with contextlib.redirect_stderr(stderr):
                    rc = main([*spill_argv, "--checkpoint-dir", str(run_dir)])
                self.assertEqual(rc, 2)
                self.assertIn("overlaps held-out evaluation suites", stderr.getvalue())
                self.assertFalse(run_dir.exists())

        # Valid boundary cases: seed 0, curriculum staying strictly below 2**31, and fixed-seed at 2**31 - 1.
        for ok_argv, target_fn in (
            (["--curriculum", "solo_conquest", "--episodes", "4", "--num-envs", "2", "--seed", "0"], "_train_curriculum"),
            (["--curriculum", "solo_conquest", "--episodes", "4", "--num-envs", "2", "--seed", str(2**31 - 8)], "_train_curriculum"),
            (["--ppo", "--episodes", "4", "--fixed-seed", "--seed", str(2**31 - 1)], "_train_ppo_native"),
        ):
            with self.subTest(ok_argv=ok_argv), tempfile.TemporaryDirectory() as tmp:
                run_dir = Path(tmp) / "good_seed"
                with patch(f"mage_knight_sdk.cli.train_rl.{target_fn}", return_value=0):
                    rc = main([*ok_argv, "--checkpoint-dir", str(run_dir)])
                self.assertEqual(rc, 0)

    def test_checkpoint_persists_and_reloads_reward_config_metadata(self) -> None:
        policy = ReinforcePolicy(PolicyGradientConfig(
            embedding_dim=8, d_model=32, n_heads=2, n_layers=1, ffn_mult=2, device="cpu",
        ))
        rcfg = RewardConfig(
            fame_delta_scale=0.0,
            game_score_delta_scale=1.0,
            objective_score_delta_scale=0.25,
        )
        with tempfile.TemporaryDirectory() as tmp:
            ckpt = Path(tmp) / "with_rcfg.pt"
            policy.save_checkpoint(ckpt, metadata={"episode": 7}, reward_config=rcfg)
            _, meta = ReinforcePolicy.load_checkpoint(ckpt, device_override="cpu")
            self.assertEqual(meta["episode"], 7)
            self.assertEqual(meta["reward_config"]["game_score_delta_scale"], 1.0)
            self.assertEqual(meta["reward_config"]["objective_score_delta_scale"], 0.25)
            self.assertEqual(meta["reward_config"]["fame_delta_scale"], 0.0)

            legacy_ckpt = Path(tmp) / "without_rcfg.pt"
            policy.save_checkpoint(legacy_ckpt, metadata={"episode": 3})
            _, legacy_meta = ReinforcePolicy.load_checkpoint(legacy_ckpt, device_override="cpu")
            self.assertNotIn("reward_config", legacy_meta)

    def test_phase_aware_resume_mid_phase_1_skips_phase_0_and_keeps_lr_monotonic(self) -> None:
        """Edge Case 1: preemption mid-Phase 1 skips Phase 0, finishes Phase 1, enters Phase 2 with monotonic LR."""
        from unittest.mock import patch
        from mage_knight_sdk.cli.train_rl import main
        from mage_knight_sdk.sim.rl import curriculum as curriculum_mod

        def three_phase_schedule() -> CurriculumSchedule:
            rcfg = RewardConfig(game_score_delta_scale=1.0, fame_delta_scale=0.0)
            return CurriculumSchedule(phases=[
                CurriculumPhase(
                    name="phase_zero",
                    scenario=TrainingScenario.combat_drill(enemy_tokens=["diggers_1"]),
                    reward_config=rcfg,
                    episodes=4,
                    max_steps=2,
                    early_term_fame_step=0,
                    scenario_id="solo_conquest",
                ),
                CurriculumPhase(
                    name="phase_one",
                    scenario=TrainingScenario.combat_drill(enemy_tokens=["prowlers_1"]),
                    reward_config=rcfg,
                    episodes=8,
                    max_steps=2,
                    early_term_fame_step=0,
                    scenario_id="solo_conquest",
                ),
                CurriculumPhase(
                    name="phase_two",
                    scenario=TrainingScenario.combat_drill(enemy_tokens=["diggers_1"]),
                    reward_config=rcfg,
                    episodes=4,
                    max_steps=2,
                    early_term_fame_step=0,
                    scenario_id="solo_conquest",
                ),
            ])

        recorded_lrs_run1: list[float] = []
        recorded_lrs_run2: list[float] = []
        orig_update_lr = ReinforcePolicy.update_learning_rate

        def track_lr(target_list: list[float]):
            def _wrapped(self: ReinforcePolicy, progress_remaining: float, *a: Any, **kw: Any) -> Any:
                res = orig_update_lr(self, progress_remaining, *a, **kw)
                target_list.append(float(self._optimizer.param_groups[0]["lr"]))
                return res
            return _wrapped

        with tempfile.TemporaryDirectory() as tmp:
            run_dir = Path(tmp) / "three_phase_run"
            common = [
                "--ppo",
                "--curriculum", "test_three_phase",
                "--hero", "random",
                "--num-envs", "2",
                "--rollout-steps", "4",
                "--checkpoint-every", "4",
                "--ppo-epochs", "1",
                "--mini-batch-size", "8",
                "--learning-rate", "1e-3",
                "--lr-decay",
                "--no-combat-oracle",
                "--no-commerce-oracle",
                "--device", "cpu",
                "--embedding-dim", "8",
                "--d-model", "32",
                "--n-heads", "2",
                "--n-layers", "1",
                "--ffn-mult", "2",
                "--checkpoint-dir", str(run_dir),
            ]
            # Run 1: stop cleanly after saving policy_ep_000008.pt (mid Phase 1: 4/8 done).
            orig_save = ReinforcePolicy.save_checkpoint

            class _Preempted(Exception):
                pass

            def save_then_preempt(self: ReinforcePolicy, path: str | Path, *a: Any, **kw: Any) -> None:
                orig_save(self, path, *a, **kw)
                if Path(path).name == "policy_ep_000008.pt":
                    raise _Preempted()

            with (
                patch.dict(curriculum_mod.CURRICULA, {"test_three_phase": three_phase_schedule}),
                patch.object(ReinforcePolicy, "update_learning_rate", track_lr(recorded_lrs_run1)),
                patch.object(ReinforcePolicy, "save_checkpoint", save_then_preempt),
            ):
                with self.assertRaises(_Preempted):
                    main(common)

            mid_ckpt = run_dir / "checkpoints" / "policy_ep_000008.pt"
            self.assertTrue(mid_ckpt.is_file())
            _, mid_meta = ReinforcePolicy.load_checkpoint(mid_ckpt, device_override="cpu")
            self.assertEqual(mid_meta["phase"], "phase_one")
            self.assertEqual(mid_meta["phase_index"], 1)
            self.assertEqual(mid_meta["phase_episodes_done"], 4)
            self.assertEqual(mid_meta["lr_total_episodes"], 16)
            self.assertEqual(mid_meta["reward_config"]["game_score_delta_scale"], 1.0)

            # Run 2: resume from mid_ckpt; must skip Phase 0, run remaining 4 of Phase 1, then Phase 2.
            lines_before = len((run_dir / "training_log.ndjson").read_text(encoding="utf-8").splitlines())
            with (
                patch.dict(curriculum_mod.CURRICULA, {"test_three_phase": three_phase_schedule}),
                patch.object(ReinforcePolicy, "update_learning_rate", track_lr(recorded_lrs_run2)),
            ):
                rc2 = main([*common, "--resume", str(mid_ckpt)])
            self.assertEqual(rc2, 0)

            all_records = [
                json.loads(line)
                for line in (run_dir / "training_log.ndjson").read_text(encoding="utf-8").splitlines()
            ]
            resumed_records = all_records[lines_before:]
            resumed_phases = [r["phase"] for r in resumed_records]
            self.assertNotIn("phase_zero", resumed_phases)
            self.assertEqual(resumed_phases.count("phase_one"), 4)
            self.assertEqual(resumed_phases.count("phase_two"), 4)
            self.assertEqual([r["phase"] for r in all_records].count("phase_zero"), 4)
            self.assertEqual([r["phase"] for r in all_records].count("phase_one"), 8)
            self.assertEqual([r["phase"] for r in all_records].count("phase_two"), 4)

            combined_lrs = recorded_lrs_run1 + recorded_lrs_run2
            self.assertGreaterEqual(len(recorded_lrs_run2), 2)
            for earlier, later in zip(combined_lrs, combined_lrs[1:]):
                self.assertLessEqual(
                    later, earlier + 1e-12,
                    msg=f"LR jumped upward on resume: {combined_lrs}",
                )
            self.assertLess(recorded_lrs_run2[0], recorded_lrs_run1[-1])

    def test_init_weights_from_zero_lr_checkpoint_writes_manifest_and_updates_params(self) -> None:
        """Edge Case 2: Stage 1 ending at lr==0.0 -> Stage 2 --init-weights gets lr=1e-4 and updates weights."""
        import contextlib
        import io
        import torch
        from mage_knight_sdk.cli.train_rl import main

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            stage1_dir = root / "stage1"
            stage2_dir = root / "stage2"

            # Stage 1: train with --lr-decay and finish at lr == 0.0 (via update_learning_rate(0.0)).
            rc1 = main([
                "--ppo",
                "--curriculum", "solo_conquest",
                "--hero", "random",
                "--episodes", "4",
                "--num-envs", "2",
                "--rollout-steps", "4",
                "--max-steps", "2",
                "--ppo-epochs", "1",
                "--mini-batch-size", "8",
                "--learning-rate", "1e-3",
                "--lr-decay",
                "--no-combat-oracle",
                "--no-commerce-oracle",
                "--device", "cpu",
                "--embedding-dim", "8",
                "--d-model", "32",
                "--n-heads", "2",
                "--n-layers", "1",
                "--ffn-mult", "2",
                "--checkpoint-dir", str(stage1_dir),
            ])
            self.assertEqual(rc1, 0)
            stage1_ckpt = stage1_dir / "checkpoints" / "policy_final.pt"
            s1_policy, _ = ReinforcePolicy.load_checkpoint(stage1_ckpt, device_override="cpu")
            # Force optimizer lr=0.0 exactly as after full linear decay to 0.
            s1_policy.update_learning_rate(0.0)
            self.assertEqual(s1_policy._optimizer.param_groups[0]["lr"], 0.0)
            zero_lr_ckpt = stage1_dir / "checkpoints" / "policy_zero_lr.pt"
            s1_policy.save_checkpoint(zero_lr_ckpt, metadata={"episode": 100, "phase": "solo_conquest"})
            params_before = {
                name: p.detach().cpu().clone()
                for name, p in s1_policy._network.named_parameters()
            }

            # Mutual exclusion: --resume and --init-weights together rejected by parser (exit 2).
            with self.assertRaises(SystemExit) as cm:
                with contextlib.redirect_stderr(io.StringIO()):
                    main(["--resume", str(zero_lr_ckpt), "--init-weights", str(zero_lr_ckpt)])
            self.assertEqual(cm.exception.code, 2)

            # Stage 2: --init-weights into new --checkpoint-dir with --learning-rate 1e-4.
            stdout = io.StringIO()
            with contextlib.redirect_stdout(stdout):
                rc2 = main([
                    "--ppo",
                    "--curriculum", "solo_conquest",
                    "--hero", "random",
                    "--episodes", "4",
                    "--num-envs", "2",
                    "--rollout-steps", "4",
                    "--max-steps", "2",
                    "--ppo-epochs", "2",
                    "--mini-batch-size", "4",
                    "--learning-rate", "1e-4",
                    "--no-combat-oracle",
                    "--no-commerce-oracle",
                    "--device", "cpu",
                    "--init-weights", str(zero_lr_ckpt),
                    "--checkpoint-dir", str(stage2_dir),
                ])
            self.assertEqual(rc2, 0)
            self.assertIn("combat_oracle=False commerce_oracle=False", stdout.getvalue())

            # Fresh run_config.json written with init_weights source metadata.
            manifest = json.loads((stage2_dir / "run_config.json").read_text(encoding="utf-8"))
            self.assertEqual(manifest["init_weights"]["path"], str(zero_lr_ckpt.resolve()))
            self.assertEqual(manifest["init_weights"]["source_episode"], 100)
            self.assertAlmostEqual(manifest["policy_config"]["learning_rate"], 1e-4)

            # Episode counter reset to 1..4 (not 101..104).
            s2_records = [
                json.loads(line)
                for line in (stage2_dir / "training_log.ndjson").read_text(encoding="utf-8").splitlines()
            ]
            self.assertEqual(s2_records[0]["episode"], 1)

            # Optimizer lr initialized to 1e-4 and parameters strictly updated.
            s2_policy, _ = ReinforcePolicy.load_checkpoint(
                stage2_dir / "checkpoints" / "policy_final.pt",
                device_override="cpu",
            )
            self.assertAlmostEqual(s2_policy._optimizer.param_groups[0]["lr"], 1e-4)
            any_changed = any(
                not torch.equal(params_before[name], param.detach().cpu())
                for name, param in s2_policy._network.named_parameters()
            )
            self.assertTrue(any_changed, "Stage 2 weights did not update from lr==0.0 checkpoint")

    def test_resume_explicit_hyperparam_overrides_and_missing_run_config_creation(self) -> None:
        from unittest.mock import patch
        from mage_knight_sdk.cli.train_rl import main

        policy = ReinforcePolicy(PolicyGradientConfig(
            embedding_dim=8,
            d_model=32,
            n_heads=2,
            n_layers=1,
            ffn_mult=2,
            learning_rate=3e-4,
            entropy_coefficient=0.03,
            critic_coefficient=0.5,
            device="cpu",
        ))
        policy.update_learning_rate(0.0)
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            ckpt = root / "old_run" / "checkpoints" / "policy_ep_000010.pt"
            policy.save_checkpoint(ckpt, metadata={"episode": 10})

            new_dir = root / "resumed_new_dir"
            with patch("mage_knight_sdk.cli.train_rl._train_curriculum", return_value=0) as mock_cur:
                rc = main([
                    "--ppo",
                    "--curriculum", "solo_conquest",
                    "--resume", str(ckpt),
                    "--learning-rate", "2e-4",
                    "--entropy-coef", "0.01",
                    "--critic-coef", "0.25",
                    "--checkpoint-dir", str(new_dir),
                    "--device", "cpu",
                ])
            self.assertEqual(rc, 0)
            resumed_policy = mock_cur.call_args.args[1]
            self.assertAlmostEqual(resumed_policy.config.learning_rate, 2e-4)
            self.assertAlmostEqual(resumed_policy._optimizer.param_groups[0]["lr"], 2e-4)
            self.assertAlmostEqual(resumed_policy.config.entropy_coefficient, 0.01)
            self.assertAlmostEqual(resumed_policy.config.critic_coefficient, 0.25)
            self.assertTrue(mock_cur.call_args.kwargs["explicit_lr_override"])
            # Missing run_config.json in new checkpoint_dir was written!
            manifest = json.loads((new_dir / "run_config.json").read_text(encoding="utf-8"))
            self.assertEqual(manifest["resumed_from"], str(ckpt.resolve()))
            self.assertAlmostEqual(manifest["policy_config"]["learning_rate"], 2e-4)

            # F6: resuming an lr==0.0 checkpoint with the SAME --learning-rate and --lr-decay
            # must NOT spike LR back up to 3e-4.
            with patch("mage_knight_sdk.cli.train_rl._train_curriculum", return_value=0) as mock_same:
                rc_same = main([
                    "--ppo",
                    "--curriculum", "solo_conquest",
                    "--resume", str(ckpt),
                    "--learning-rate", "3e-4",
                    "--lr-decay",
                    "--checkpoint-dir", str(root / "same_lr_decay"),
                    "--device", "cpu",
                ])
            self.assertEqual(rc_same, 0)
            self.assertFalse(mock_same.call_args.kwargs["explicit_lr_override"])
            self.assertEqual(mock_same.call_args.args[1]._optimizer.param_groups[0]["lr"], 0.0)

    def test_curriculum_lr_resume_extending_budget_and_overshoot_safety(self) -> None:
        """F5 & F6 regression: no lr_start double-counting on extension, no early exhaustion on overshoot."""
        from mage_knight_sdk.cli.train_rl import (
            _curriculum_effective_episodes,
            _resolve_curriculum_resume_state,
        )

        # F5: Run 2 had LR override at ep 40 (schedule 100 -> lr_start=40, lr_total=100).
        # Run 3 resumes at ep 70 and extends target to 120 -> lr_total must be 120 (not 160).
        sched_100 = CurriculumSchedule(phases=[
            CurriculumPhase(name="p0", scenario=TrainingScenario.full_game(), reward_config=RewardConfig(), episodes=100),
        ])
        _, _, lr_start_2, lr_total_2 = _resolve_curriculum_resume_state(
            sched_100,
            resume_episode_offset=40,
            resume_meta={"phase_index": 0, "phase_episodes_done": 40, "lr_total_episodes": 100},
            resume_path=None,
            explicit_lr_override=True,
        )
        self.assertEqual((lr_start_2, lr_total_2), (40, 100))

        sched_120 = CurriculumSchedule(phases=[
            CurriculumPhase(name="p0", scenario=TrainingScenario.full_game(), reward_config=RewardConfig(), episodes=120),
        ])
        _, _, lr_start_3, lr_total_3 = _resolve_curriculum_resume_state(
            sched_120,
            resume_episode_offset=70,
            resume_meta={
                "phase_index": 0,
                "phase_episodes_done": 70,
                "lr_start_episode": lr_start_2,
                "lr_total_episodes": lr_total_2,
            },
            resume_path=None,
            explicit_lr_override=False,
        )
        self.assertEqual((lr_start_3, lr_total_3), (40, 120))

        # F6: Phase 0 overshoots (10 done vs 4 budget), but Phase 1 starts at effective_ep == 4 (50% remaining).
        two_phase = CurriculumSchedule(phases=[
            CurriculumPhase(name="drill", scenario=TrainingScenario.full_game(), reward_config=RewardConfig(), episodes=4),
            CurriculumPhase(name="full", scenario=TrainingScenario.full_game(), reward_config=RewardConfig(), episodes=4),
        ])
        self.assertEqual(_curriculum_effective_episodes(two_phase, 0, 10), 4)
        self.assertEqual(_curriculum_effective_episodes(two_phase, 1, 0), 4)
        self.assertEqual(_curriculum_effective_episodes(two_phase, 1, 2), 6)
        self.assertEqual(_curriculum_effective_episodes(two_phase, 1, 6), 8)


class DiagnosticsAndReplayScriptsTest(unittest.TestCase):
    def test_tensorboard_logs_ppo_diagnostics_and_score_deltas(self) -> None:
        class CaptureWriter:
            def __init__(self) -> None:
                self.scalars: dict[str, float] = {}

            def add_scalar(self, tag: str, value: float, _step: int) -> None:
                self.scalars[tag] = value

        capture = CaptureWriter()
        writer = _TBWriter.__new__(_TBWriter)
        writer._writer = capture
        writer._max_fame = 0.0
        writer._wrote_guide = True
        stats = EpisodeTrainingStats(
            outcome="ended",
            steps=12,
            total_reward=25.0,
            optimization=OptimizationStats(
                loss=-0.1,
                total_reward=25.0,
                mean_reward=2.0,
                entropy=0.8,
                action_count=12,
                critic_loss=0.4,
                epochs_used=3,
                approx_kl=0.015,
                effective_entropy_coef=0.04,
                clip_fraction=0.125,
                learning_rate=1.5e-4,
            ),
        )
        bd = RewardBreakdown(game_score_delta=20.0, objective_score_delta=10.0)
        writer.log_episode(5, stats, fame=7, game_score=20, reward_breakdown=bd)

        self.assertAlmostEqual(capture.scalars["optimization/approx_kl"], 0.015)
        self.assertEqual(capture.scalars["optimization/epochs_used"], 3)
        self.assertAlmostEqual(capture.scalars["optimization/clip_fraction"], 0.125)
        self.assertAlmostEqual(capture.scalars["optimization/learning_rate"], 1.5e-4)
        self.assertAlmostEqual(capture.scalars["reward_breakdown/game_score_delta"], 20.0)
        self.assertAlmostEqual(capture.scalars["reward_breakdown/objective_score_delta"], 10.0)

    def test_combat_fame_and_min_lr_ratio_validation(self) -> None:
        import contextlib
        import io
        from mage_knight_sdk.cli.train_rl import _fame_per_tile_explored, main

        self.assertEqual(_fame_per_tile_explored("first_reconnaissance"), 1)
        self.assertEqual(_fame_per_tile_explored("lost_relic_solo"), 1)
        self.assertEqual(_fame_per_tile_explored("solo_conquest"), 0)

        stats = EpisodeTrainingStats(
            outcome="ended",
            steps=10,
            total_reward=5.0,
            optimization=OptimizationStats(
                loss=0.0, total_reward=5.0, mean_reward=0.5, entropy=1.0,
                action_count=10, clip_fraction=0.2, learning_rate=2e-4,
            ),
        )
        with tempfile.TemporaryDirectory() as tmp:
            log_path = Path(tmp) / "metrics.ndjson"
            _append_metrics_log(
                path=log_path, episode=0, seed=1, stats=stats,
                fame=5, tiles_explored=4, fame_per_tile_explored=0,
            )
            _append_metrics_log(
                path=log_path, episode=1, seed=2, stats=stats,
                fame=5, tiles_explored=4, fame_per_tile_explored=1,
            )
            recs = [json.loads(line) for line in log_path.read_text(encoding="utf-8").splitlines()]
            self.assertEqual(recs[0]["combat_fame"], 5)
            self.assertEqual(recs[1]["combat_fame"], 1)
            self.assertAlmostEqual(recs[0]["optimization"]["clip_fraction"], 0.2)
            self.assertAlmostEqual(recs[0]["optimization"]["learning_rate"], 2e-4)

            bad_dir = Path(tmp) / "bad_min_lr"
            stderr = io.StringIO()
            with contextlib.redirect_stderr(stderr):
                rc = main([
                    "--curriculum", "solo_conquest",
                    "--min-lr-ratio", "1.5",
                    "--checkpoint-dir", str(bad_dir),
                ])
            self.assertEqual(rc, 2)
            self.assertIn("--min-lr-ratio", stderr.getvalue())
            self.assertFalse(bad_dir.exists())

    def test_generate_replays_and_replay_policy_support_solo_conquest_hero_level_city_and_greedy(self) -> None:
        import contextlib
        import importlib.util
        import io
        import sys

        policy = ReinforcePolicy(PolicyGradientConfig(
            embedding_dim=8, d_model=32, n_heads=2, n_layers=1, ffn_mult=2, device="cpu",
        ))
        scripts_dir = Path(__file__).resolve().parents[1] / "scripts"

        def _load_script(name: str):
            spec = importlib.util.spec_from_file_location(f"test_{name}", scripts_dir / f"{name}.py")
            assert spec is not None and spec.loader is not None
            mod = importlib.util.module_from_spec(spec)
            saved = list(sys.path)
            try:
                spec.loader.exec_module(mod)
            finally:
                sys.path[:] = saved
            return mod

        gen_mod = _load_script("generate_replays")
        replay_mod = _load_script("replay_policy")

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            ckpt = root / "policy_v2.pt"
            policy.save_checkpoint(ckpt, metadata={"episode": 1})

            # 1. generate_replays.py with --scenario-id solo_conquest --expansions krang --greedy.
            out_a = root / "replays_a"
            out_b = root / "replays_b"
            gen_outputs: list[str] = []
            for out_dir in (out_a, out_b):
                buf = io.StringIO()
                with contextlib.redirect_stdout(buf):
                    rc = gen_mod.main([
                        str(ckpt),
                        "--scenario-id", "solo_conquest",
                        "--expansions", "krang",
                        "--hero", "krang",
                        "--seeds", "1",
                        "--max-steps", "10",
                        "--greedy",
                        "--output-dir", str(out_dir),
                    ])
                self.assertEqual(rc, 0)
                gen_outputs.append(buf.getvalue())
            # F3: non-first_reconnaissance lightweight replays must not print a broken mk-cli --replay hint.
            self.assertNotIn("cargo run --release -p mk-cli", gen_outputs[0])
            self.assertIn("--artifact", gen_outputs[0])
            file_a = next(out_a.glob("seed_1_krang_*score.json"))
            file_b = next(out_b.glob("seed_1_krang_*score.json"))
            data_a = json.loads(file_a.read_text(encoding="utf-8"))
            data_b = json.loads(file_b.read_text(encoding="utf-8"))
            self.assertEqual(data_a["scenario_id"], "solo_conquest")
            self.assertEqual(data_a["enabled_expansions"], ["krang"])
            self.assertEqual(data_a["actions"], data_b["actions"])

            # 2. replay_policy.py with --hero, --scenario-id, --player-level, --city-color, --max-steps, --greedy.
            stdout_drill = io.StringIO()
            with contextlib.redirect_stdout(stdout_drill):
                rc_drill = replay_mod.main([
                    str(ckpt),
                    "--seeds", "1",
                    "--hero", "tovak",
                    "--scenario-id", "solo_conquest",
                    "--enemy", "guardsmen_1",
                    "--fortified",
                    "--player-level", "5",
                    "--city-color", "white",
                    "--max-steps", "42",
                    "--greedy",
                ])
            self.assertEqual(rc_drill, 0)
            self.assertIn("L5", stdout_drill.getvalue())
            self.assertIn("white city", stdout_drill.getvalue())
            self.assertIn("solo_conquest", stdout_drill.getvalue())
            self.assertIn("Max steps: 42", stdout_drill.getvalue())

            # 3. replay_policy.py with --curriculum solo_conquest_mixed --phase 2 inherits phase max_steps=350 (F10).
            stdout_cur = io.StringIO()
            with contextlib.redirect_stdout(stdout_cur):
                rc_cur = replay_mod.main([
                    str(ckpt),
                    "--seeds", "1",
                    "--curriculum", "solo_conquest_mixed",
                    "--phase", "2",
                    "--hero", "random",
                    "--greedy",
                ])
            self.assertEqual(rc_cur, 0)
            self.assertIn("refresher_city_l5_white", stdout_cur.getvalue())
            self.assertIn("solo_conquest", stdout_cur.getvalue())
            self.assertIn("Max steps: 350", stdout_cur.getvalue())
