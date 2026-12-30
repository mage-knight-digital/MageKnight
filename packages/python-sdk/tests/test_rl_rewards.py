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
            resume_curriculum_state: dict[str, int] | None = None,
        ) -> int:
            del resume_curriculum_state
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
                resume_curriculum_state: dict[str, int] | None = None,
            ) -> int:
                del resume_curriculum_state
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
            resume_curriculum_state: dict[str, int] | None = None,
        ) -> int:
            del resume_curriculum_state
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

            # Adaptive plan with hero="random" is allowed (7-hero rotation or CLI narrowing).
            random_plan = self._write_adaptive_plan(Path(tmp) / "random_plan.json", hero="random")
            random_dir = Path(tmp) / "plan_random_ok"
            with patch("mage_knight_sdk.cli.train_rl._train_curriculum", return_value=0):
                rc_random = main([
                    "--curriculum-plan",
                    str(random_plan),
                    "--checkpoint-dir",
                    str(random_dir),
                ])
            self.assertEqual(rc_random, 0)
            random_manifest = json.loads((random_dir / "run_config.json").read_text(encoding="utf-8"))
            self.assertEqual(random_manifest["curriculum"]["hero"], "random")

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
