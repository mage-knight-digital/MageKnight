"""Tests for RL reward config and EpisodeTrainingStats."""
from __future__ import annotations

import argparse
import unittest
import json
import tempfile
from pathlib import Path
from typing import Any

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


class _DeterministicTestPolicy(ReinforcePolicy):
    """Deterministic ReinforcePolicy subclass for cross-collector testing."""

    def __init__(self, action_selector: Any = None) -> None:
        super().__init__(PolicyGradientConfig(
            hidden_size=32,
            embedding_dim=8,
            gamma=0.95,
            device="cpu",
        ))
        self.last_step_info = None
        self._selector = action_selector or (lambda n_actions, _step_idx: n_actions - 1)
        self._step_idx = 0

    def choose_action_from_encoded(self, encoded_step: Any, rng: Any = None) -> int:
        del rng
        from mage_knight_sdk.sim.rl.policy_gradient import StepInfo

        idx = self._selector(len(encoded_step.actions), self._step_idx)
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
        from mage_knight_sdk.sim.rl.vec_env_runner import collect_vecenv_rollout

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
        )
        vec_collection = collect_vecenv_rollout(
            vec_env,
            _DeterministicTestPolicy(make_selector()),
            shared_rewards,
            total_steps=120,
        )

        self.assertFalse(native_terminated)
        self.assertEqual(vec_collection.total_episodes, 1)
        vec_transitions = vec_collection.episodes[0]
        vec_meta = vec_collection.episode_metas[0]

        self.assertEqual(len(native_transitions), len(vec_transitions))
        for idx, (nt, vt) in enumerate(zip(native_transitions, vec_transitions)):
            self.assertAlmostEqual(
                nt.reward,
                vt.reward,
                places=6,
                msg=f"Step {idx} reward mismatch between native and vec PPO",
            )
            self.assertEqual(nt.bootstrap_value, vt.bootstrap_value)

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
        from mage_knight_sdk.sim.rl.vec_env_runner import collect_vecenv_rollout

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

        # A uniform random walk that ends the game naturally with fame earned and non-wound
        # cards left in hand. The seed is data, not a rule: an engine change to any legal
        # action set reroutes the walk, so then pick another seed that still meets both.
        seed = 20

        def make_selector():
            sel_rng = random.Random(seed)
            return lambda n_actions, _step_idx: sel_rng.randrange(n_actions)

        reinforce_result, reinforce_stats = run_native_rl_game(
            seed=seed,
            hero="arythea",
            policy=_DeterministicTestPolicy(make_selector()),
            reward_config=rewards,
            max_steps=1000,
        )
        native_result, native_transitions, native_terminated = run_native_rl_game_ppo(
            seed=seed,
            hero="arythea",
            policy=_DeterministicTestPolicy(make_selector()),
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
        )
        vec_collection = collect_vecenv_rollout(
            vec_env,
            _DeterministicTestPolicy(make_selector()),
            rewards,
            total_steps=reinforce_result.steps,
        )

        self.assertEqual(reinforce_result.outcome, "ended")
        self.assertTrue(native_terminated)
        self.assertEqual(vec_collection.total_episodes, 1)
        vec_transitions = vec_collection.episodes[0]
        vec_meta = vec_collection.episode_metas[0]
        self.assertFalse(vec_meta.truncated)
        self.assertEqual(vec_meta.termination_cause, "natural_end")
        self.assertGreater(vec_meta.reward_breakdown.terminal_fame, 0.0)
        self.assertGreater(vec_meta.reward_breakdown.cards_remaining_bonus, 0.0)
        self.assertEqual(vec_meta.reward_breakdown.terminal_bonus, 5.0)

        self.assertEqual(len(native_transitions), len(vec_transitions))
        for idx, (nt, vt) in enumerate(zip(native_transitions, vec_transitions)):
            self.assertAlmostEqual(nt.reward, vt.reward, places=6, msg=f"Step {idx} mismatch")
            self.assertIsNone(nt.bootstrap_value)
            self.assertIsNone(vt.bootstrap_value)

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
