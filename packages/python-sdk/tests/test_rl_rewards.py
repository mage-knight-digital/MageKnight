"""Tests for RL reward config and EpisodeTrainingStats."""
from __future__ import annotations

import argparse
import unittest
import json
import tempfile
from pathlib import Path

from mage_knight_sdk.cli.train_rl import (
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
            hidden_size=32,
            embedding_dim=8,
            d_model=32,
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
            hidden_size=32, embedding_dim=8, device="cpu",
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
            _train_curriculum(
                args=args,
                policy=policy,
                checkpoint_dir=tmp_path / "ckpts",
                metrics_path=tmp_path / "metrics.ndjson",
                tb=tb,
                resolved_schedule=schedule,
            )

        game_score_calls = [c for c in recorder.calls if c[0] == "episode/game_score"]
        self.assertEqual(
            len(game_score_calls),
            1,
            f"Expected episode/game_score to be logged once per episode, got {game_score_calls}",
        )


class _DeterministicTestPolicy:
    """Minimal deterministic policy compatible with sequential and VecEnv collectors."""

    def __init__(self, action_seed: int = 12345, gamma: float = 0.95) -> None:
        import random
        from types import SimpleNamespace

        self.config = SimpleNamespace(gamma=gamma)
        self._rng = random.Random(action_seed)
        self.last_step_info = None
        self._step_rewards: list[float] = []
        self._terminal_added = 0.0

    def choose_action_from_encoded(self, encoded_step, _rng=None) -> int:
        from mage_knight_sdk.sim.rl.policy_gradient import StepInfo

        n = len(encoded_step.actions)
        idx = self._rng.randrange(n) if n > 0 else 0
        self.last_step_info = StepInfo(
            encoded_step=encoded_step,
            action_index=idx,
            log_prob=-0.5,
            value=1.25,
        )
        self._step_rewards.append(0.0)
        return idx

    def choose_actions_batch(self, batch_dict):
        import numpy as np

        counts = batch_dict["action_counts"]
        actions = []
        for count in counts:
            n = int(count)
            actions.append(self._rng.randrange(n) if n > 0 else 0)
        n_envs = len(actions)
        return (
            np.array(actions, dtype=np.int32),
            np.full(n_envs, -0.5, dtype=np.float32),
            np.full(n_envs, 1.25, dtype=np.float32),
        )

    def evaluate_encoded_value(self, _encoded_step) -> float:
        return 2.5

    def evaluate_values_batch(self, batch_dict):
        import numpy as np

        return np.full(len(batch_dict["action_counts"]), 2.5, dtype=np.float32)

    def record_step_reward(self, reward: float) -> None:
        if self._step_rewards:
            self._step_rewards[-1] = reward

    def add_terminal_reward(self, reward: float) -> None:
        self._terminal_added += reward
        if self._step_rewards:
            self._step_rewards[-1] += reward

    def optimize_episode(self) -> OptimizationStats:
        total = sum(self._step_rewards)
        count = len(self._step_rewards)
        self._reset_episode_buffers()
        return OptimizationStats(
            loss=0.0,
            total_reward=total,
            mean_reward=total / max(count, 1),
            entropy=0.0,
            action_count=count,
        )

    def _reset_episode_buffers(self) -> None:
        self._step_rewards = []
        self._terminal_added = 0.0
        self.last_step_info = None


class CollectorRewardParityTest(unittest.TestCase):
    def test_seeded_truncated_trajectory_matches_across_sequential_and_vecenv(self) -> None:
        from mk_python import PyVecEnv
        from mage_knight_sdk.sim.rl.native_rl_runner import run_native_rl_game_ppo
        from mage_knight_sdk.sim.rl.vec_env_runner import collect_vecenv_rollout

        reward_config = RewardConfig(
            fame_delta_scale=1.5,
            step_penalty=-0.03,
            terminal_end_bonus=5.0,
            terminal_fame_scale=0.5,
            terminal_max_steps_penalty=-1.5,
            new_hex_bonus=0.25,
            wound_penalty=-0.4,
            cards_remaining_bonus=10.0,
            wound_shaping_k=4.0,
            scenario_trigger_bonus=2.5,
            tile_explore_bonus=0.75,
        )

        seq_policy = _DeterministicTestPolicy(action_seed=777, gamma=0.95)
        seq_result, seq_transitions, seq_terminated = run_native_rl_game_ppo(
            seed=42,
            hero="arythea",
            policy=seq_policy,  # type: ignore[arg-type]
            reward_config=reward_config,
            max_steps=80,
        )

        vec_policy = _DeterministicTestPolicy(action_seed=777, gamma=0.95)
        vec_env = PyVecEnv(
            num_envs=1,
            base_seed=42,
            hero="arythea",
            max_steps=80,
            combat_oracle=False,
            commerce_oracle=False,
            early_term_fame_step=0,
        )
        vec_result = collect_vecenv_rollout(
            vec_env,
            vec_policy,  # type: ignore[arg-type]
            reward_config,
            total_steps=80,
        )

        self.assertFalse(seq_terminated)
        self.assertEqual(vec_result.total_episodes, 1)
        vec_ep = vec_result.episodes[0]
        vec_meta = vec_result.episode_metas[0]
        self.assertEqual(len(seq_transitions), len(vec_ep))

        for step_idx, (seq_t, vec_t) in enumerate(zip(seq_transitions, vec_ep)):
            self.assertAlmostEqual(
                seq_t.reward,
                vec_t.reward,
                places=6,
                msg=f"Step {step_idx} reward mismatch",
            )

        self.assertEqual(seq_result.reward_breakdown, vec_meta.reward_breakdown)
        self.assertGreater(vec_meta.reward_breakdown.cards_remaining_bonus, 0.0)

    def test_cards_remaining_bonus_changes_terminal_reward_in_all_collectors(self) -> None:
        from mk_python import PyVecEnv
        from mage_knight_sdk.sim.rl.native_rl_runner import (
            run_native_rl_game,
            run_native_rl_game_ppo,
        )
        from mage_knight_sdk.sim.rl.vec_env_runner import collect_vecenv_rollout

        cfg_zero = RewardConfig(cards_remaining_bonus=0.0)
        cfg_ten = RewardConfig(cards_remaining_bonus=10.0)

        # Natural-end trajectory (seed=10 completes in 180 steps with non-wound cards in hand)
        _, trans_zero, term_zero = run_native_rl_game_ppo(
            seed=10,
            hero="arythea",
            policy=_DeterministicTestPolicy(action_seed=11),  # type: ignore[arg-type]
            reward_config=cfg_zero,
            max_steps=5000,
        )
        res_ten, trans_ten, term_ten = run_native_rl_game_ppo(
            seed=10,
            hero="arythea",
            policy=_DeterministicTestPolicy(action_seed=11),  # type: ignore[arg-type]
            reward_config=cfg_ten,
            max_steps=5000,
        )
        self.assertTrue(term_zero)
        self.assertTrue(term_ten)

        _, stats_zero = run_native_rl_game(
            seed=10,
            hero="arythea",
            policy=_DeterministicTestPolicy(action_seed=11),  # type: ignore[arg-type]
            reward_config=cfg_zero,
            max_steps=5000,
        )
        _, stats_ten = run_native_rl_game(
            seed=10,
            hero="arythea",
            policy=_DeterministicTestPolicy(action_seed=11),  # type: ignore[arg-type]
            reward_config=cfg_ten,
            max_steps=5000,
        )

        vec_env_zero = PyVecEnv(
            num_envs=1, base_seed=10, hero="arythea", max_steps=5000,
            combat_oracle=False, commerce_oracle=False, early_term_fame_step=0,
        )
        vec_zero = collect_vecenv_rollout(
            vec_env_zero,
            _DeterministicTestPolicy(action_seed=11),  # type: ignore[arg-type]
            cfg_zero,
            total_steps=len(trans_zero),
        )
        vec_env_ten = PyVecEnv(
            num_envs=1, base_seed=10, hero="arythea", max_steps=5000,
            combat_oracle=False, commerce_oracle=False, early_term_fame_step=0,
        )
        vec_ten = collect_vecenv_rollout(
            vec_env_ten,
            _DeterministicTestPolicy(action_seed=11),  # type: ignore[arg-type]
            cfg_ten,
            total_steps=len(trans_ten),
        )

        ppo_diff = sum(t.reward for t in trans_ten) - sum(t.reward for t in trans_zero)
        reinforce_diff = stats_ten.total_reward - stats_zero.total_reward
        vec_diff = (
            sum(t.reward for t in vec_ten.episodes[0])
            - sum(t.reward for t in vec_zero.episodes[0])
        )

        self.assertAlmostEqual(vec_diff, 30.0, places=6)
        self.assertAlmostEqual(ppo_diff, vec_diff, places=6)
        self.assertAlmostEqual(reinforce_diff, vec_diff, places=6)
        self.assertAlmostEqual(res_ten.reward_breakdown.cards_remaining_bonus, vec_diff, places=6)
        self.assertEqual(res_ten.reward_breakdown, vec_ten.episode_metas[0].reward_breakdown)

    def test_unsupported_sequential_reward_terms_are_rejected(self) -> None:
        from mage_knight_sdk.cli import train_rl
        from mage_knight_sdk.sim.rl.native_rl_runner import (
            run_native_rl_game,
            run_native_rl_game_ppo,
        )

        unsupported_configs = [
            ("wasted_move_penalty", "--wasted-move-penalty", "-0.02", RewardConfig(wasted_move_penalty=-0.02)),
            ("backtrack_penalty", "--backtrack-penalty", "-0.3", RewardConfig(backtrack_penalty=-0.3)),
            ("achievement_reward_scale", "--achievement-reward-scale", "0.5", RewardConfig(achievement_reward_scale=0.5)),
        ]
        for field_name, cli_flag, cli_val, cfg in unsupported_configs:
            with self.subTest(field=field_name):
                with self.assertRaisesRegex(ValueError, field_name):
                    run_native_rl_game_ppo(
                        seed=1,
                        hero="arythea",
                        policy=_DeterministicTestPolicy(),  # type: ignore[arg-type]
                        reward_config=cfg,
                        max_steps=5,
                    )
                with self.assertRaisesRegex(ValueError, field_name):
                    run_native_rl_game(
                        seed=1,
                        hero="arythea",
                        policy=_DeterministicTestPolicy(),  # type: ignore[arg-type]
                        reward_config=cfg,
                        max_steps=5,
                    )

                with tempfile.TemporaryDirectory() as tmp:
                    run_dir = Path(tmp) / "rejected_run"
                    rc = train_rl.main([
                        "--ppo",
                        "--episodes", "1",
                        "--max-steps", "5",
                        "--checkpoint-dir", str(run_dir),
                        "--no-final-checkpoint",
                        cli_flag, cli_val,
                    ])
                    self.assertEqual(rc, 2)
                    self.assertFalse((run_dir / "run_config.json").exists())


class CliRewardOverrideAndManifestTest(unittest.TestCase):
    def test_curriculum_explicit_zero_and_default_matching_overrides(self) -> None:
        from unittest.mock import patch
        from mage_knight_sdk.cli import train_rl

        with tempfile.TemporaryDirectory() as tmp:
            run_dir = Path(tmp) / "zero_override_run"
            with patch("mage_knight_sdk.cli.train_rl._train_curriculum", return_value=0) as mock_train:
                rc = train_rl.main([
                    "--curriculum", "default",
                    "--checkpoint-dir", str(run_dir),
                    "--no-final-checkpoint",
                    "--wound-penalty", "0",
                    "--wasted-move-penalty", "0",
                    "--achievement-reward-scale", "0",
                    "--wound-shaping-k", "0",
                    "--scenario-trigger-bonus", "0",
                ])
            self.assertEqual(rc, 0)
            resolved_schedule = mock_train.call_args.args[7]
            phase_rc = resolved_schedule.phases[0].reward_config
            self.assertEqual(phase_rc.wound_penalty, 0.0)
            self.assertEqual(phase_rc.wasted_move_penalty, 0.0)
            self.assertEqual(phase_rc.achievement_reward_scale, 0.0)
            self.assertEqual(phase_rc.wound_shaping_k, 0.0)
            self.assertEqual(phase_rc.scenario_trigger_bonus, 0.0)
            # Non-overridden field keeps curriculum default
            self.assertEqual(phase_rc.fame_delta_scale, 1.0)

            manifest = json.loads((run_dir / "run_config.json").read_text(encoding="utf-8"))
            self.assertEqual(manifest["curriculum"]["phases"][0]["reward_config"]["wound_penalty"], 0.0)
            self.assertEqual(manifest["curriculum"]["phases"][0]["reward_config"]["wasted_move_penalty"], 0.0)
            self.assertEqual(manifest["curriculum"]["phases"][0]["reward_config"]["achievement_reward_scale"], 0.0)
            self.assertEqual(manifest["reward"]["wound_penalty"], 0.0)
            self.assertEqual(manifest["reward"]["wasted_move_penalty"], 0.0)
            self.assertEqual(manifest["reward"]["achievement_reward_scale"], 0.0)

        with tempfile.TemporaryDirectory() as tmp:
            run_dir = Path(tmp) / "guardsmen_override_run"
            with patch("mage_knight_sdk.cli.train_rl._train_curriculum", return_value=0) as mock_train:
                rc = train_rl.main([
                    "--curriculum", "guardsmen",
                    "--checkpoint-dir", str(run_dir),
                    "--no-final-checkpoint",
                    "--fame-delta-scale", "1.0",
                ])
            self.assertEqual(rc, 0)
            resolved_schedule = mock_train.call_args.args[7]
            for phase in resolved_schedule.phases:
                self.assertEqual(phase.reward_config.fame_delta_scale, 1.0)
                self.assertEqual(phase.reward_config.wound_penalty, -4.0)
            manifest = json.loads((run_dir / "run_config.json").read_text(encoding="utf-8"))
            self.assertIsNone(manifest["reward"])
            self.assertEqual(
                manifest["curriculum"]["cli_reward_overrides"],
                {"fame_delta_scale": 1.0},
            )

    def test_sequential_ppo_manifest_records_effective_rewards(self) -> None:
        from unittest.mock import patch
        from mage_knight_sdk.cli import train_rl

        with tempfile.TemporaryDirectory() as tmp:
            run_dir = Path(tmp) / "seq_ppo_run"
            with patch("mage_knight_sdk.cli.train_rl._train_ppo_native", return_value=0):
                rc = train_rl.main([
                    "--ppo",
                    "--episodes", "1",
                    "--max-steps", "5",
                    "--checkpoint-dir", str(run_dir),
                    "--no-final-checkpoint",
                    "--cards-remaining-bonus", "10",
                    "--tile-explore-bonus", "2.5",
                    "--scenario-trigger-bonus", "3.0",
                ])
            self.assertEqual(rc, 0)
            manifest = json.loads((run_dir / "run_config.json").read_text(encoding="utf-8"))
            self.assertEqual(manifest["reward"]["cards_remaining_bonus"], 10.0)
            self.assertEqual(manifest["reward"]["tile_explore_bonus"], 2.5)
            self.assertEqual(manifest["reward"]["scenario_trigger_bonus"], 3.0)

    def test_reinforce_also_rejects_unsupported_reward_flags(self) -> None:
        from mage_knight_sdk.cli import train_rl

        with tempfile.TemporaryDirectory() as tmp:
            run_dir = Path(tmp) / "rejected_reinforce"
            rc = train_rl.main([
                "--episodes", "1",
                "--max-steps", "5",
                "--checkpoint-dir", str(run_dir),
                "--no-final-checkpoint",
                "--achievement-reward-scale", "0.5",
            ])
            self.assertEqual(rc, 2)
            self.assertFalse((run_dir / "run_config.json").exists())

    def test_missing_curriculum_plan_returns_exit_code_2(self) -> None:
        from mage_knight_sdk.cli import train_rl

        with tempfile.TemporaryDirectory() as tmp:
            missing_plan = Path(tmp) / "does_not_exist.json"
            run_dir = Path(tmp) / "missing_plan_run"
            rc = train_rl.main([
                "--curriculum-plan", str(missing_plan),
                "--checkpoint-dir", str(run_dir),
            ])
            self.assertEqual(rc, 2)
            self.assertFalse((run_dir / "run_config.json").exists())

    def test_shared_tracker_movement_achievement_and_empty_episode(self) -> None:
        from mage_knight_sdk.sim.rl.native_rl_runner import (
            run_native_rl_game,
            run_native_rl_game_ppo,
        )
        from mage_knight_sdk.sim.rl.rewards import (
            EpisodeRewardTracker,
            StepRewardSignals,
            TerminalRewardSignals,
        )

        tracker = EpisodeRewardTracker()
        cfg = RewardConfig(
            fame_delta_scale=2.0,
            wasted_move_penalty=-0.1,
            backtrack_penalty=-0.3,
            achievement_reward_scale=0.5,
            tile_explore_bonus=1.5,
            scenario_trigger_bonus=4.0,
        )
        r1 = tracker.compute_step_reward(
            StepRewardSignals(
                fame_delta=3,
                wasted_move_points=3,
                backtrack_moves=1,
                achievement_delta=4,
                new_tiles=2,
                scenario_end_triggered=True,
            ),
            cfg,
            gamma=0.99,
        )
        # 2*3 - 0.1*9 - 0.3 + 0.5*4 + 1.5*(1+2) + 4.0 = 6 - 0.9 - 0.3 + 2.0 + 4.5 + 4.0 = 15.3
        self.assertAlmostEqual(r1, 15.3, places=6)
        r2 = tracker.compute_step_reward(
            StepRewardSignals(scenario_end_triggered=True),
            cfg,
            gamma=0.99,
        )
        # Scenario bonus is one-time only
        self.assertAlmostEqual(r2, 0.0, places=6)
        rt = tracker.compute_terminal_reward(
            TerminalRewardSignals(final_fame=3, non_wound_hand_size=2),
            RewardConfig(terminal_end_bonus=5.0, terminal_fame_scale=1.0, cards_remaining_bonus=0.5),
        )
        self.assertAlmostEqual(rt, 9.0, places=6)
        bd = tracker.breakdown()
        self.assertAlmostEqual(bd.wasted_move_penalty, -0.9, places=6)
        self.assertAlmostEqual(bd.backtrack_penalty, -0.3, places=6)
        self.assertAlmostEqual(bd.achievement, 2.0, places=6)
        self.assertAlmostEqual(bd.tile_explore, 4.5, places=6)
        self.assertAlmostEqual(bd.scenario_trigger_bonus, 4.0, places=6)
        self.assertAlmostEqual(bd.cards_remaining_bonus, 1.0, places=6)

        # max_steps=0 produces empty trajectory with zeroed breakdown
        res_ppo, trans_ppo, term_ppo = run_native_rl_game_ppo(
            seed=1, hero="arythea",
            policy=_DeterministicTestPolicy(),  # type: ignore[arg-type]
            reward_config=RewardConfig(cards_remaining_bonus=10.0),
            max_steps=0,
        )
        self.assertEqual(trans_ppo, [])
        self.assertFalse(term_ppo)
        self.assertEqual(res_ppo.reward_breakdown, RewardBreakdown())

        res_reinf, stats_reinf = run_native_rl_game(
            seed=1, hero="arythea",
            policy=_DeterministicTestPolicy(),  # type: ignore[arg-type]
            reward_config=RewardConfig(cards_remaining_bonus=10.0),
            max_steps=0,
        )
        self.assertIsNotNone(stats_reinf)
        assert stats_reinf is not None
        self.assertEqual(stats_reinf.total_reward, 0.0)
        self.assertEqual(res_reinf.reward_breakdown, RewardBreakdown())

    def test_ppo_engine_error_records_failure_penalty_in_breakdown(self) -> None:
        from dataclasses import asdict
        from mage_knight_sdk.sim.rl.native_rl_runner import run_native_rl_game_ppo

        class _FailingAfterOneStepPolicy(_DeterministicTestPolicy):
            def __init__(self) -> None:
                super().__init__(action_seed=7)
                self._calls = 0

            def choose_action_from_encoded(self, encoded_step, _rng=None) -> int:
                self._calls += 1
                if self._calls >= 2:
                    raise RuntimeError("simulated mid-episode error")
                return super().choose_action_from_encoded(encoded_step, _rng)

        cfg = RewardConfig(step_penalty=-0.1, terminal_failure_penalty=-1.5)
        result, transitions, terminated = run_native_rl_game_ppo(
            seed=42,
            hero="arythea",
            policy=_FailingAfterOneStepPolicy(),  # type: ignore[arg-type]
            reward_config=cfg,
            max_steps=10,
        )
        self.assertEqual(result.outcome, "engine_error")
        self.assertFalse(terminated)
        self.assertEqual(len(transitions), 1)
        self.assertAlmostEqual(result.reward_breakdown.terminal_bonus, -1.5, places=6)
        breakdown_total = sum(asdict(result.reward_breakdown).values())
        self.assertAlmostEqual(
            breakdown_total,
            sum(t.reward for t in transitions),
            places=6,
        )

    def test_ppo_bootstrap_error_does_not_leak_terminal_reward_into_breakdown(self) -> None:
        from dataclasses import asdict
        from mage_knight_sdk.sim.rl.native_rl_runner import run_native_rl_game_ppo

        class _FailingBootstrapPolicy(_DeterministicTestPolicy):
            def evaluate_encoded_value(self, _encoded_step) -> float:
                raise RuntimeError("simulated bootstrap evaluation failure")

        cfg = RewardConfig(
            step_penalty=-0.1,
            terminal_max_steps_penalty=-0.5,
            terminal_failure_penalty=-1.5,
        )
        result, transitions, terminated = run_native_rl_game_ppo(
            seed=42,
            hero="arythea",
            policy=_FailingBootstrapPolicy(action_seed=7),  # type: ignore[arg-type]
            reward_config=cfg,
            max_steps=1,
        )
        self.assertEqual(result.outcome, "engine_error")
        self.assertFalse(terminated)
        self.assertEqual(len(transitions), 1)
        self.assertAlmostEqual(result.reward_breakdown.terminal_bonus, -1.5, places=6)
        self.assertAlmostEqual(
            sum(asdict(result.reward_breakdown).values()),
            sum(t.reward for t in transitions),
            places=6,
        )
