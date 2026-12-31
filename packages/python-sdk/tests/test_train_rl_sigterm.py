"""Behavioral tests for graceful SIGTERM checkpoint flush in train_rl.py."""

from __future__ import annotations

import argparse
import contextlib
import io
import json
import os
import signal
import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from typing import Any
from unittest.mock import MagicMock, patch

import numpy as np

from mage_knight_sdk.cli import train_rl
from mage_knight_sdk.sim.rl.curriculum import (
    CurriculumPhase,
    CurriculumSchedule,
    TrainingScenario,
)
from mage_knight_sdk.sim.rl.native_rl_runner import EpisodeTrainingStats, NativeRunResult
from mage_knight_sdk.sim.rl.policy_gradient import OptimizationStats, Transition
from mage_knight_sdk.sim.rl.rewards import RewardBreakdown, RewardConfig


class _RecordingPolicy:
    """Minimal policy double that records real checkpoint payloads on disk."""

    def __init__(self, *, gamma: float = 0.99, gamma_intra: float = 1.0) -> None:
        self.config = SimpleNamespace(
            gamma=gamma,
            gamma_intra=gamma_intra,
            learning_rate=3e-4,
            entropy_coefficient=0.03,
            critic_coefficient=0.5,
            num_value_bins=65,
        )
        self._use_bf16 = False
        self.saved_checkpoints: list[dict[str, Any]] = []

    def save_checkpoint(
        self,
        path: str | Path,
        metadata: dict[str, Any] | None = None,
        reward_normalizer_state: dict[str, float | int] | None = None,
        reward_config: Any | None = None,
    ) -> None:
        target = Path(path)
        target.parent.mkdir(parents=True, exist_ok=True)
        record = {
            "path": target,
            "name": target.name,
            "metadata": dict(metadata) if metadata is not None else None,
            "reward_normalizer_state": (
                dict(reward_normalizer_state) if reward_normalizer_state is not None else None
            ),
            "reward_config": reward_config,
        }
        self.saved_checkpoints.append(record)
        target.write_text(json.dumps({"episode": (metadata or {}).get("episode")}), encoding="utf-8")

    def optimize_ppo(self, *args: Any, **kwargs: Any) -> OptimizationStats:
        return OptimizationStats(
            loss=-0.1,
            total_reward=4.0,
            mean_reward=1.0,
            entropy=0.8,
            action_count=4,
            critic_loss=0.2,
            epochs_used=1,
            approx_kl=0.005,
            clip_fraction=0.05,
            learning_rate=3e-4,
        )

    def optimize_ppo_batch(self, *args: Any, **kwargs: Any) -> OptimizationStats:
        return self.optimize_ppo(*args, **kwargs)

    def update_learning_rate(self, *args: Any, **kwargs: Any) -> float:
        return 3e-4


def _fake_episode_meta(seed: int, *, reward: float = 3.0, fame: int = 2) -> SimpleNamespace:
    return SimpleNamespace(
        seed=seed,
        steps=4,
        action_indices=[0, 1, 2, 3],
        total_reward=reward,
        truncated=False,
        scenario_end_triggered=True,
        reward_breakdown=RewardBreakdown(fame=float(fame)),
        total_fame_delta=fame,
        tiles_explored=1,
        game_score=10,
        achievement_breakdown=None,
        termination_cause="natural_end",
        hero="arythea",
        cities_conquered=0,
        total_wounds=0,
        combats_entered=0,
        turns_resting=0,
        total_achievement_delta=0,
    )


def _fake_rollout_result(
    completed_seeds: list[int],
    *,
    valid_rewards: list[float] | None = None,
) -> SimpleNamespace:
    rewards_vals = valid_rewards if valid_rewards is not None else [1.0, 2.0]
    n = len(rewards_vals)
    batch = SimpleNamespace(
        valid_mask=np.ones((n, 1), dtype=bool),
        rewards=np.array(rewards_vals, dtype=np.float32).reshape(n, 1),
        values=np.zeros((n, 1), dtype=np.float32),
    )
    return SimpleNamespace(
        batch=batch,
        episode_metas=[_fake_episode_meta(seed) for seed in completed_seeds],
        failed_episode_metas=[],
    )


def _curriculum_args(**overrides: Any) -> argparse.Namespace:
    defaults: dict[str, Any] = {
        "episodes": 10,
        "seed": 100,
        "fixed_seed": False,
        "max_steps": 50,
        "hero": "arythea",
        "scenario_id": "first_reconnaissance",
        "expansions": None,
        "gamma": 0.99,
        "gamma_intra": 1.0,
        "gae_lambda": 0.95,
        "clip_epsilon": 0.2,
        "ppo_epochs": 1,
        "max_grad_norm": 0.5,
        "mini_batch_size": 16,
        "target_kl": 0.02,
        "entropy_floor": 0.0,
        "lr_decay": False,
        "min_lr_ratio": 0.0,
        "lr_schedule": "linear",
        "reward_norm": "rms",
        "checkpoint_every": 10,
        "no_final_checkpoint": False,
        "batch_episodes": 2,
        "num_envs": 2,
        "rollout_steps": 4,
        "curriculum": "test_curriculum",
        "curriculum_plan": None,
        "combat_oracle": False,
        "commerce_oracle": False,
        "early_term_fame_step": 0,
        "ppo": True,
    }
    defaults.update(overrides)
    return argparse.Namespace(**defaults)


def _two_phase_schedule(phase0_episodes: int = 10, phase1_episodes: int = 10) -> CurriculumSchedule:
    return CurriculumSchedule(
        hero="arythea",
        phases=[
            CurriculumPhase(
                name="phase_zero",
                scenario=TrainingScenario.full_game(),
                reward_config=RewardConfig(fame_delta_scale=2.0),
                episodes=phase0_episodes,
                max_steps=50,
                early_term_fame_step=0,
            ),
            CurriculumPhase(
                name="phase_one",
                scenario=TrainingScenario.full_game(),
                reward_config=RewardConfig(fame_delta_scale=3.0),
                episodes=phase1_episodes,
                max_steps=50,
                early_term_fame_step=0,
            ),
        ],
    )


class TestTrainRlSigtermFlush(unittest.TestCase):
    """Verify SIGTERM flushes atomic episode checkpoints cleanly without phase/final markers."""

    def test_curriculum_sigterm_flushes_episode_checkpoint_with_full_metadata_and_exits_143(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            root = Path(tmpdir)
            ckpt_dir = root / "checkpoints"
            metrics_path = root / "training_log.ndjson"
            policy = _RecordingPolicy()
            schedule = _two_phase_schedule(phase0_episodes=10, phase1_episodes=10)
            args = _curriculum_args(checkpoint_every=10, reward_norm="rms")

            rollout_calls = 0
            stop_flag = False

            def fake_collect(*_a: Any, **_kw: Any) -> SimpleNamespace:
                nonlocal rollout_calls, stop_flag
                rollout_calls += 1
                if rollout_calls == 1:
                    return _fake_rollout_result([100, 101], valid_rewards=[1.0, 2.0])
                stop_flag = True
                return _fake_rollout_result([102, 103], valid_rewards=[3.0, 4.0])

            def fake_gae(batch: Any, *_a: Any, **_kw: Any) -> tuple[np.ndarray, np.ndarray]:
                zeros = np.zeros_like(batch.rewards)
                return zeros, zeros

            fake_mk_python = SimpleNamespace(PyVecEnv=MagicMock())
            with (
                patch.dict(sys.modules, {"mk_python": fake_mk_python}),
                patch(
                    "mage_knight_sdk.sim.rl.vec_env_runner.collect_fixed_horizon_rollout",
                    side_effect=fake_collect,
                ),
                patch(
                    "mage_knight_sdk.sim.rl.vec_env_runner.compute_gae_matrix",
                    side_effect=fake_gae,
                ),
                contextlib.redirect_stdout(io.StringIO()),
            ):
                rc = train_rl._train_curriculum(
                    args,
                    policy,
                    ckpt_dir,
                    metrics_path,
                    tb=None,
                    resume_episode_offset=20,
                    resolved_schedule=schedule,
                    resume_curriculum_state={
                        "phase_index": 0,
                        "phase_episodes_done": 2,
                        "lr_completed_episodes": 2,
                        "lr_total_episodes": 20,
                    },
                    stop_requested=lambda: stop_flag,
                )

            self.assertEqual(rc, 143)
            self.assertEqual(rollout_calls, 2)
            self.assertEqual([c["name"] for c in policy.saved_checkpoints], ["policy_ep_000024.pt"])
            saved = policy.saved_checkpoints[0]
            meta = saved["metadata"]
            assert meta is not None
            self.assertEqual(meta["episode"], 24)
            self.assertEqual(meta["phase"], "phase_zero")
            self.assertEqual(meta["phase_index"], 0)
            self.assertEqual(meta["phase_episodes_done"], 6)
            self.assertEqual(meta["lr_completed_episodes"], 6)
            self.assertEqual(meta["lr_total_episodes"], 20)
            self.assertEqual(meta["curriculum_phase_names"], ["phase_zero", "phase_one"])
            self.assertIn("timestamp", meta)
            self.assertIsNotNone(saved["reward_normalizer_state"])
            self.assertEqual(saved["reward_normalizer_state"]["count"], 4)
            self.assertEqual(saved["reward_config"], schedule.phases[0].reward_config)
            self.assertFalse((ckpt_dir / "policy_phase_0_phase_zero.pt").exists())
            self.assertFalse((ckpt_dir / "policy_final.pt").exists())

    def test_curriculum_sigterm_saves_optimizer_update_without_completed_episodes_and_skips_duplicates(self) -> None:
        for case_name, completed_seeds, has_valid, checkpoint_every, resume_offset, expected_names in (
            ("periodic_just_saved", [100, 101], True, 2, 0, ["policy_ep_000002.pt"]),
            ("optimizer_update_without_completed_episode", [], True, 10, 50, ["policy_ep_000050.pt"]),
            ("zero_valid_and_zero_completed_after_resume", [], False, 10, 50, []),
        ):
            with self.subTest(case=case_name), tempfile.TemporaryDirectory() as tmpdir:
                root = Path(tmpdir)
                ckpt_dir = root / "checkpoints"
                metrics_path = root / "training_log.ndjson"
                policy = _RecordingPolicy()
                schedule = _two_phase_schedule(phase0_episodes=2, phase1_episodes=5)
                args = _curriculum_args(checkpoint_every=checkpoint_every, reward_norm="rms")
                stop_flag = False

                def fake_collect(*_a: Any, **_kw: Any) -> SimpleNamespace:
                    nonlocal stop_flag
                    stop_flag = True
                    res = _fake_rollout_result(completed_seeds)
                    if not has_valid:
                        res.batch.valid_mask[:] = False
                    return res

                def fake_gae(batch: Any, *_a: Any, **_kw: Any) -> tuple[np.ndarray, np.ndarray]:
                    zeros = np.zeros_like(batch.rewards)
                    return zeros, zeros

                fake_mk_python = SimpleNamespace(PyVecEnv=MagicMock())
                with (
                    patch.dict(sys.modules, {"mk_python": fake_mk_python}),
                    patch(
                        "mage_knight_sdk.sim.rl.vec_env_runner.collect_fixed_horizon_rollout",
                        side_effect=fake_collect,
                    ),
                    patch(
                        "mage_knight_sdk.sim.rl.vec_env_runner.compute_gae_matrix",
                        side_effect=fake_gae,
                    ),
                    contextlib.redirect_stdout(io.StringIO()),
                ):
                    rc = train_rl._train_curriculum(
                        args,
                        policy,
                        ckpt_dir,
                        metrics_path,
                        tb=None,
                        resume_episode_offset=resume_offset,
                        resolved_schedule=schedule,
                        stop_requested=lambda: stop_flag,
                    )

                self.assertEqual(rc, 143)
                self.assertEqual([c["name"] for c in policy.saved_checkpoints], expected_names)
                if case_name == "optimizer_update_without_completed_episode":
                    saved = policy.saved_checkpoints[0]
                    self.assertIsNotNone(saved["reward_normalizer_state"])
                    self.assertEqual(saved["reward_normalizer_state"]["count"], 2)
                self.assertFalse((ckpt_dir / "policy_phase_0_phase_zero.pt").exists())
                self.assertFalse((ckpt_dir / "policy_final.pt").exists())

    def test_curriculum_pre_phase_sigterm_exits_without_launching_vec_env(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            root = Path(tmpdir)
            policy = _RecordingPolicy()
            schedule = _two_phase_schedule(phase0_episodes=5, phase1_episodes=5)
            args = _curriculum_args(checkpoint_every=5, reward_norm="none")
            vec_env_ctor = MagicMock()
            with (
                patch.dict(sys.modules, {"mk_python": SimpleNamespace(PyVecEnv=vec_env_ctor)}),
                contextlib.redirect_stdout(io.StringIO()),
            ):
                rc = train_rl._train_curriculum(
                    args,
                    policy,
                    root / "checkpoints",
                    root / "training_log.ndjson",
                    tb=None,
                    resume_episode_offset=0,
                    resolved_schedule=schedule,
                    stop_requested=lambda: True,
                )
            self.assertEqual(rc, 143)
            vec_env_ctor.assert_not_called()
            self.assertEqual(policy.saved_checkpoints, [])

    def test_ppo_native_sigterm_flushes_once_and_skips_final_checkpoint(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            root = Path(tmpdir)
            ckpt_dir = root / "checkpoints"
            metrics_path = root / "training_log.ndjson"
            policy = _RecordingPolicy()
            reward_cfg = RewardConfig(fame_delta_scale=1.5)
            args = _curriculum_args(
                episodes=6,
                batch_episodes=2,
                checkpoint_every=5,
                reward_norm="rms",
                curriculum=None,
            )

            game_calls = 0
            stop_flag = False

            def fake_ppo_game(seed: int, **_kw: Any) -> tuple[NativeRunResult, list[Transition], bool]:
                nonlocal game_calls, stop_flag
                game_calls += 1
                if game_calls == 2:
                    stop_flag = True
                res = NativeRunResult(
                    seed=seed,
                    outcome="ended",
                    steps=2,
                    fame=3,
                    level=1,
                    round=1,
                    reward_breakdown=RewardBreakdown(fame=3.0),
                )
                trans = [
                    Transition(
                        encoded_step=None,
                        action_index=0,
                        log_prob=-0.5,
                        value=0.1,
                        reward=1.5,
                    )
                ]
                return res, trans, True

            with (
                patch(
                    "mage_knight_sdk.sim.rl.native_rl_runner.run_native_rl_game_ppo",
                    side_effect=fake_ppo_game,
                ),
                patch(
                    "mage_knight_sdk.sim.rl.policy_gradient.compute_gae",
                    return_value=([], [0.5], [1.5]),
                ),
                contextlib.redirect_stdout(io.StringIO()),
            ):
                rc = train_rl._train_ppo_native(
                    args,
                    policy,
                    reward_cfg,
                    ckpt_dir,
                    metrics_path,
                    tb=None,
                    resume_episode_offset=10,
                    stop_requested=lambda: stop_flag,
                )

            self.assertEqual(rc, 143)
            self.assertEqual(game_calls, 2)
            self.assertEqual([c["name"] for c in policy.saved_checkpoints], ["policy_ep_000012.pt"])
            saved = policy.saved_checkpoints[0]
            assert saved["metadata"] is not None
            self.assertEqual(saved["metadata"]["episode"], 12)
            self.assertEqual(saved["metadata"]["seed"], 111)
            self.assertIn("timestamp", saved["metadata"])
            self.assertIsNotNone(saved["reward_normalizer_state"])
            self.assertEqual(saved["reward_normalizer_state"]["count"], 2)
            self.assertEqual(saved["reward_config"], reward_cfg)
            self.assertFalse((ckpt_dir / "policy_final.pt").exists())

    def test_ppo_native_sigterm_skips_duplicate_when_periodic_just_saved(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            root = Path(tmpdir)
            ckpt_dir = root / "checkpoints"
            metrics_path = root / "training_log.ndjson"
            policy = _RecordingPolicy()
            reward_cfg = RewardConfig()
            args = _curriculum_args(
                episodes=6,
                batch_episodes=2,
                checkpoint_every=2,
                reward_norm="none",
                curriculum=None,
            )

            def fake_ppo_game(seed: int, **_kw: Any) -> tuple[NativeRunResult, list[Transition], bool]:
                res = NativeRunResult(seed=seed, outcome="ended", steps=1, fame=1, level=1, round=1)
                trans = [Transition(encoded_step=None, action_index=0, log_prob=-0.2, value=0.0, reward=1.0)]
                return res, trans, True

            with (
                patch(
                    "mage_knight_sdk.sim.rl.native_rl_runner.run_native_rl_game_ppo",
                    side_effect=fake_ppo_game,
                ),
                patch(
                    "mage_knight_sdk.sim.rl.policy_gradient.compute_gae",
                    return_value=([], [0.0], [1.0]),
                ),
                contextlib.redirect_stdout(io.StringIO()),
            ):
                rc = train_rl._train_ppo_native(
                    args,
                    policy,
                    reward_cfg,
                    ckpt_dir,
                    metrics_path,
                    tb=None,
                    resume_episode_offset=0,
                    stop_requested=lambda: True,
                )

            self.assertEqual(rc, 143)
            self.assertEqual([c["name"] for c in policy.saved_checkpoints], ["policy_ep_000002.pt"])
            self.assertFalse((ckpt_dir / "policy_final.pt").exists())

    def test_native_sequential_sigterm_flushes_and_avoids_duplicate(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            root = Path(tmpdir)
            ckpt_dir = root / "checkpoints"
            metrics_path = root / "training_log.ndjson"
            policy = _RecordingPolicy()
            reward_cfg = RewardConfig(fame_delta_scale=2.0)
            args = _curriculum_args(episodes=5, checkpoint_every=4, curriculum=None, ppo=False)

            calls = 0
            stop_flag = False

            def fake_seq_game(seed: int, **_kw: Any) -> tuple[NativeRunResult, EpisodeTrainingStats]:
                nonlocal calls, stop_flag
                calls += 1
                if calls == 2:
                    stop_flag = True
                res = NativeRunResult(seed=seed, outcome="ended", steps=3, fame=2, level=1, round=1)
                stats = EpisodeTrainingStats(
                    outcome="ended",
                    steps=3,
                    total_reward=2.0,
                    optimization=OptimizationStats(
                        loss=-0.1, total_reward=2.0, mean_reward=0.67, entropy=0.7, action_count=3,
                    ),
                )
                return res, stats

            with (
                patch(
                    "mage_knight_sdk.sim.rl.native_rl_runner.run_native_rl_game",
                    side_effect=fake_seq_game,
                ),
                contextlib.redirect_stdout(io.StringIO()),
            ):
                rc = train_rl._train_native_sequential(
                    args,
                    policy,
                    reward_cfg,
                    ckpt_dir,
                    metrics_path,
                    tb=None,
                    resume_episode_offset=5,
                    stop_requested=lambda: stop_flag,
                )

            self.assertEqual(rc, 143)
            self.assertEqual(calls, 2)
            self.assertEqual([c["name"] for c in policy.saved_checkpoints], ["policy_ep_000007.pt"])
            self.assertEqual(policy.saved_checkpoints[0]["metadata"]["episode"], 7)
            self.assertEqual(policy.saved_checkpoints[0]["reward_config"], reward_cfg)
            self.assertFalse((ckpt_dir / "policy_final.pt").exists())

        # Verify no duplicate write when periodic checkpoint just saved on the same episode.
        with tempfile.TemporaryDirectory() as tmpdir:
            root = Path(tmpdir)
            ckpt_dir = root / "checkpoints"
            metrics_path = root / "training_log.ndjson"
            policy = _RecordingPolicy()
            args = _curriculum_args(episodes=5, checkpoint_every=1, curriculum=None, ppo=False)

            def fake_seq_game_dup(seed: int, **_kw: Any) -> tuple[NativeRunResult, EpisodeTrainingStats]:
                res = NativeRunResult(seed=seed, outcome="ended", steps=1, fame=1, level=1, round=1)
                stats = EpisodeTrainingStats(
                    outcome="ended",
                    steps=1,
                    total_reward=1.0,
                    optimization=OptimizationStats(
                        loss=0.0, total_reward=1.0, mean_reward=1.0, entropy=0.5, action_count=1,
                    ),
                )
                return res, stats

            with (
                patch(
                    "mage_knight_sdk.sim.rl.native_rl_runner.run_native_rl_game",
                    side_effect=fake_seq_game_dup,
                ),
                contextlib.redirect_stdout(io.StringIO()),
            ):
                rc = train_rl._train_native_sequential(
                    args,
                    policy,
                    RewardConfig(),
                    ckpt_dir,
                    metrics_path,
                    tb=None,
                    resume_episode_offset=0,
                    stop_requested=lambda: True,
                )

            self.assertEqual(rc, 143)
            self.assertEqual([c["name"] for c in policy.saved_checkpoints], ["policy_ep_000001.pt"])

    def test_main_registers_sigterm_flushes_closes_tb_and_restores_previous_handler(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            run_dir = Path(tmpdir) / "sigterm_main_run"
            policy = _RecordingPolicy()
            tb_closed = False

            class _FakeTBWriter:
                def __init__(self, *_a: Any, **_kw: Any) -> None:
                    pass

                def log_episode(self, *_a: Any, **_kw: Any) -> None:
                    pass

                def close(self) -> None:
                    nonlocal tb_closed
                    tb_closed = True

            def fake_seq_game(seed: int, **_kw: Any) -> tuple[NativeRunResult, EpisodeTrainingStats]:
                # Deliver a real SIGTERM to the current process inside training.
                os.kill(os.getpid(), signal.SIGTERM)
                res = NativeRunResult(seed=seed, outcome="ended", steps=2, fame=1, level=1, round=1)
                stats = EpisodeTrainingStats(
                    outcome="ended",
                    steps=2,
                    total_reward=1.0,
                    optimization=OptimizationStats(
                        loss=-0.05, total_reward=1.0, mean_reward=0.5, entropy=0.6, action_count=2,
                    ),
                )
                return res, stats

            def sentinel_handler(_signum: int, _frame: Any) -> None:
                pass

            original_handler = signal.getsignal(signal.SIGTERM)
            signal.signal(signal.SIGTERM, sentinel_handler)
            try:
                fake_components = {
                    "PolicyGradientConfig": SimpleNamespace,
                    "ReinforcePolicy": lambda _cfg: policy,
                    "RewardConfig": RewardConfig,
                    "validate_reward_config_for_native": lambda _cfg: None,
                }
                with (
                    patch.object(train_rl, "_load_rl_components", return_value=fake_components),
                    patch.object(train_rl, "_TBWriter", _FakeTBWriter),
                    patch.object(train_rl, "_write_run_manifest"),
                    patch(
                        "mage_knight_sdk.sim.rl.policy_gradient.verify_mk_python_versions",
                        return_value=None,
                    ),
                    patch(
                        "mage_knight_sdk.sim.rl.native_rl_runner.run_native_rl_game",
                        side_effect=fake_seq_game,
                    ),
                    contextlib.redirect_stdout(io.StringIO()),
                ):
                    rc = train_rl.main([
                        "--episodes", "5",
                        "--checkpoint-every", "10",
                        "--checkpoint-dir", str(run_dir),
                        "--hero", "arythea",
                    ])

                self.assertEqual(rc, 143)
                self.assertTrue(tb_closed, "tb.close() must run in main() finally block")
                self.assertIs(signal.getsignal(signal.SIGTERM), sentinel_handler)
                self.assertEqual([c["name"] for c in policy.saved_checkpoints], ["policy_ep_000001.pt"])
                self.assertFalse((run_dir / "checkpoints" / "policy_final.pt").exists())
            finally:
                signal.signal(signal.SIGTERM, original_handler)

    def test_colab_train_find_latest_checkpoint_prefers_newer_phase_sigterm_flush_on_episode_tie(self) -> None:
        import importlib.util
        import torch

        colab_train_path = Path(__file__).resolve().parent.parent / "scripts" / "colab_train.py"
        spec = importlib.util.spec_from_file_location("_colab_train_sigterm_check", colab_train_path)
        assert spec is not None and spec.loader is not None
        colab_train = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(colab_train)

        with tempfile.TemporaryDirectory() as tmpdir:
            run_dir = Path(tmpdir) / "run"
            ckpt_dir = run_dir / "checkpoints"
            ckpt_dir.mkdir(parents=True)

            # Phase 0 finishes at ep 50 and writes policy_phase_0_phase_zero.pt.
            phase_ckpt = ckpt_dir / "policy_phase_0_phase_zero.pt"
            torch.save(
                {
                    "metadata": {
                        "episode": 50,
                        "phase_index": 0,
                        "phase_episodes_done": 50,
                        "timestamp": "2026-12-31T01:00:00+00:00",
                    }
                },
                phase_ckpt,
            )
            # Phase 1 runs an optimizer update without completing an episode, then SIGTERM flushes ep 50.
            ep_ckpt = ckpt_dir / "policy_ep_000050.pt"
            torch.save(
                {
                    "metadata": {
                        "episode": 50,
                        "phase_index": 1,
                        "phase_episodes_done": 0,
                        "timestamp": "2026-12-31T01:05:00+00:00",
                    }
                },
                ep_ckpt,
            )

            chosen = colab_train.find_latest_checkpoint(run_dir)
            self.assertEqual(chosen, ep_ckpt)

            # Conversely, when ep 50 is an earlier Phase-0 periodic checkpoint before Phase-0 boundary,
            # policy_phase_0_phase_zero.pt still wins.
            torch.save(
                {
                    "metadata": {
                        "episode": 50,
                        "phase_index": 0,
                        "phase_episodes_done": 50,
                        "timestamp": "2026-12-31T00:59:00+00:00",
                    }
                },
                ep_ckpt,
            )
            chosen_phase = colab_train.find_latest_checkpoint(run_dir)
            self.assertEqual(chosen_phase, phase_ckpt)

    def test_colab_train_run_training_process_preserves_nonzero_crash_after_sigterm(self) -> None:
        import importlib.util
        import threading as _threading
        import time as _time

        colab_train_path = Path(__file__).resolve().parent.parent / "scripts" / "colab_train.py"
        spec = importlib.util.spec_from_file_location("_colab_train_proc_check", colab_train_path)
        assert spec is not None and spec.loader is not None
        colab_train = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(colab_train)

        for label, child_exit, expected_rc in (("flush_crash", 2, 2), ("clean_flush", 143, 143)):
            with self.subTest(case=label), tempfile.TemporaryDirectory() as tmpdir:
                ready_file = Path(tmpdir) / "child_ready"
                child_code = (
                    "import pathlib, signal, sys, time\n"
                    f"signal.signal(signal.SIGTERM, lambda *_: sys.exit({child_exit}))\n"
                    f"pathlib.Path({str(ready_file)!r}).write_text('ok', encoding='utf-8')\n"
                    "time.sleep(30)\n"
                )
                prev_handler = signal.getsignal(signal.SIGTERM)
                stop_sender = _threading.Event()

                def _send_sigterm() -> None:
                    deadline = _time.monotonic() + 10.0
                    while not stop_sender.is_set() and _time.monotonic() < deadline:
                        if ready_file.is_file() and signal.getsignal(signal.SIGTERM) is not prev_handler:
                            os.kill(os.getpid(), signal.SIGTERM)
                            return
                        _time.sleep(0.02)

                t = _threading.Thread(target=_send_sigterm, daemon=True)
                t.start()
                try:
                    rc = colab_train._run_training_process([sys.executable, "-c", child_code])
                finally:
                    stop_sender.set()
                    t.join(timeout=5.0)
                self.assertEqual(rc, expected_rc)


if __name__ == "__main__":
    unittest.main()
