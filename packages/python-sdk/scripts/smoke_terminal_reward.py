#!/usr/bin/env python3
"""Fast end-to-end smoke test for terminal-reward fixed-horizon PPO infrastructure."""

from __future__ import annotations

import argparse
from collections import Counter
import json
import math
from pathlib import Path
import tempfile

import numpy as np
import torch

from mk_python import PyVecEnv
from mage_knight_sdk.cli.train_rl import (
    RunningMeanStd,
    _TBWriter,
    _append_metrics_log,
)
from mage_knight_sdk.sim.rl.curriculum import TrainingScenario
from mage_knight_sdk.sim.rl.native_rl_runner import EpisodeTrainingStats
from mage_knight_sdk.sim.rl.policy_gradient import (
    PolicyGradientConfig,
    ReinforcePolicy,
)
from mage_knight_sdk.sim.rl.rewards import RewardConfig
from mage_knight_sdk.sim.rl.vec_env_runner import (
    CollectionResult,
    CompletedEpisodeMeta,
    collect_fixed_horizon_rollout,
    compute_gae_matrix,
)


def _collect(
    policy: ReinforcePolicy,
    reward_config: RewardConfig,
    *,
    num_envs: int,
    rollout_steps: int,
    base_seed: int,
    max_steps: int,
    early_term_fame_step: int,
    scenario: str | None = None,
) -> CollectionResult:
    env = PyVecEnv(
        num_envs=num_envs,
        base_seed=base_seed,
        max_steps=max_steps,
        early_term_fame_step=early_term_fame_step,
        scenario=scenario,
        combat_oracle=True,
        encoder_version=2,
    )
    return collect_fixed_horizon_rollout(
        env,
        policy,
        reward_config,
        rollout_steps=rollout_steps,
    )


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--num-envs", type=int, default=8)
    parser.add_argument("--episodes", type=int, default=256)
    args = parser.parse_args()

    if args.num_envs < 1 or args.episodes < args.num_envs:
        parser.error("episodes must be at least num-envs, and both must be positive")

    policy = ReinforcePolicy(PolicyGradientConfig(
        gamma=0.999,
        embedding_dim=16,
        d_model=64,
        n_heads=4,
        n_layers=2,
        ffn_mult=2,
        device="cpu",
    ))
    combat_scenario = TrainingScenario.combat_drill(
        enemy_tokens=["diggers_1"],
        hand_override=["rage", "determination", "stamina"],
    ).to_rust_json()

    # The default and an explicit zero terminal-fame scale must be identical.
    torch.manual_seed(7)
    default_control = _collect(
        policy,
        RewardConfig(fame_delta_scale=1.0),
        num_envs=args.num_envs,
        rollout_steps=4,
        base_seed=7_000,
        max_steps=20,
        early_term_fame_step=0,
        scenario=combat_scenario,
    )
    torch.manual_seed(7)
    explicit_control = _collect(
        policy,
        RewardConfig(fame_delta_scale=1.0, terminal_fame_scale=0.0),
        num_envs=args.num_envs,
        rollout_steps=4,
        base_seed=7_000,
        max_steps=20,
        early_term_fame_step=0,
        scenario=combat_scenario,
    )
    control_actions_match = [m.action_indices for m in default_control.episode_metas] == [
        m.action_indices for m in explicit_control.episode_metas
    ]
    control_rewards_match = bool(
        np.array_equal(default_control.batch.rewards, explicit_control.batch.rewards),
    )
    if not control_actions_match or not control_rewards_match:
        raise AssertionError("terminal_fame_scale=0 changed the shaped-reward path")

    treatment_steps = math.ceil(args.episodes / args.num_envs)
    treatment_rewards = RewardConfig(
        fame_delta_scale=1.0,
        wound_penalty=-0.5,
        terminal_fame_scale=0.5,
    )
    treatment = _collect(
        policy,
        treatment_rewards,
        num_envs=args.num_envs,
        rollout_steps=treatment_steps,
        base_seed=12_000,
        max_steps=20,
        early_term_fame_step=0,
        scenario=combat_scenario,
    )
    if treatment.total_episodes < args.episodes:
        raise AssertionError("combat smoke did not complete the requested episodes")
    for meta in treatment.episode_metas:
        expected = treatment_rewards.terminal_fame_scale * meta.total_fame_delta
        if meta.termination_cause != "natural_end" or meta.truncated:
            raise AssertionError("cutoff-disabled combat drill did not end naturally")
        if not math.isclose(meta.reward_breakdown.terminal_fame, expected):
            raise AssertionError("natural terminal fame contribution is incorrect")
        if not math.isclose(meta.reward_breakdown.terminal_bonus, 0.0):
            raise AssertionError("terminal fame leaked into the separate end-bonus metric")

    normalizer = RunningMeanStd()
    valid_mask = treatment.batch.valid_mask
    normalizer.update(treatment.batch.rewards[valid_mask].tolist())
    scale = normalizer.normalize_component(1.0)
    norm_rewards = (treatment.batch.rewards.astype(np.float64) * scale).astype(np.float32)
    advantages, returns = compute_gae_matrix(
        treatment.batch,
        gamma=0.999,
        gae_lambda=0.995,
        rewards=norm_rewards,
    )
    optimization = policy.optimize_ppo_batch(
        treatment.batch,
        advantages=advantages,
        returns=returns,
        ppo_epochs=1,
        mini_batch_size=256,
    )

    # Hard limits receive their penalty and bootstrap from the real post-step state
    # even when truncation coincides with the rollout horizon (t == T - 1).
    truncated = _collect(
        policy,
        RewardConfig(
            fame_delta_scale=0.0,
            terminal_end_bonus=7.0,
            terminal_fame_scale=5.0,
            terminal_max_steps_penalty=-3.0,
        ),
        num_envs=args.num_envs,
        rollout_steps=1,
        base_seed=20_000,
        max_steps=1,
        early_term_fame_step=0,
    )
    _, raw_returns = compute_gae_matrix(
        truncated.batch,
        gamma=0.999,
        gae_lambda=0.995,
    )
    if len(truncated.episode_metas) != args.num_envs:
        raise AssertionError(
            f"expected {args.num_envs} hard-limit episodes, got {len(truncated.episode_metas)}"
        )
    post_step_differences = 0
    for env_i, meta in enumerate(truncated.episode_metas):
        if meta.termination_cause != "hard_limit" or not meta.truncated:
            raise AssertionError("hard limit was not classified correctly")
        step_reward = float(truncated.batch.rewards[0, env_i])
        step_value = float(truncated.batch.values[0, env_i])
        bootstrap_val = float(truncated.batch.bootstrap_values[0, env_i])
        if not math.isclose(step_reward, -3.0):
            raise AssertionError("hard-limit reward was contaminated by natural bonuses")
        post_step_differences += int(not math.isclose(step_value, bootstrap_val))
        expected_return = step_reward + 0.999 * bootstrap_val
        if not math.isclose(float(raw_returns[0, env_i]), expected_return, rel_tol=1e-5):
            raise AssertionError("GAE did not use the post-step bootstrap value")

    # Also prove terminal fame is withheld when a truncated game has positive fame.
    positive_fame_cases: list[tuple[int, CompletedEpisodeMeta]] = []
    positive_fame_batch_rewards: np.ndarray | None = None
    for attempt in range(1, 11):
        torch.manual_seed(attempt)
        positive_fame_policy = ReinforcePolicy(PolicyGradientConfig(
            embedding_dim=8,
            d_model=32,
            n_heads=2,
            n_layers=1,
            ffn_mult=2,
            device="cpu",
        ))
        positive_fame_truncations = _collect(
            positive_fame_policy,
            RewardConfig(
                fame_delta_scale=0.0,
                terminal_end_bonus=7.0,
                terminal_fame_scale=5.0,
                terminal_max_steps_penalty=0.0,
            ),
            num_envs=8,
            rollout_steps=30,
            base_seed=40_000 + (attempt - 1) * 8,
            max_steps=30,
            early_term_fame_step=0,
        )
        # Map completed episodes back to their env column via initial seeds.
        base_seed_attempt = 40_000 + (attempt - 1) * 8
        positive_fame_cases = [
            (meta.seed - base_seed_attempt, meta)
            for meta in positive_fame_truncations.episode_metas
            if meta.total_fame_delta > 0 and 0 <= (meta.seed - base_seed_attempt) < 8
        ]
        if positive_fame_cases:
            positive_fame_batch_rewards = positive_fame_truncations.batch.rewards
            break
    if not positive_fame_cases or positive_fame_batch_rewards is None:
        raise AssertionError("positive-fame truncation fixture did not produce fame")
    for env_i, meta in positive_fame_cases:
        if meta.termination_cause != "hard_limit":
            raise AssertionError("positive-fame fixture did not hit its hard limit")
        if not math.isclose(meta.reward_breakdown.terminal_fame, 0.0):
            raise AssertionError("truncation incorrectly received terminal fame")
        if not math.isclose(meta.total_reward, 0.0):
            raise AssertionError("truncation incorrectly received a natural terminal bonus")
        if not np.allclose(positive_fame_batch_rewards[:, env_i], 0.0):
            raise AssertionError("truncation batch rewards were contaminated by natural bonuses")

    early = _collect(
        policy,
        RewardConfig(
            fame_delta_scale=0.0,
            terminal_end_bonus=7.0,
            terminal_fame_scale=5.0,
            terminal_max_steps_penalty=-3.0,
        ),
        num_envs=args.num_envs,
        rollout_steps=1,
        base_seed=30_000,
        max_steps=10,
        early_term_fame_step=1,
    )
    if len(early.episode_metas) != args.num_envs:
        raise AssertionError(
            f"expected {args.num_envs} early-cutoff episodes, got {len(early.episode_metas)}"
        )
    if any(meta.termination_cause != "early_zero_fame" for meta in early.episode_metas):
        raise AssertionError("early cutoff was not classified distinctly")
    if any(not math.isclose(meta.total_reward, 0.0) for meta in early.episode_metas):
        raise AssertionError("early cutoff incorrectly received a hard-limit penalty")
    if not np.allclose(early.batch.rewards, 0.0):
        raise AssertionError("early cutoff batch rewards were contaminated by a hard-limit penalty")

    # Exercise the actual NDJSON/TensorBoard writers and compare their fame units.
    first_meta = treatment.episode_metas[0]
    normalized_terminal = normalizer.normalize_component(
        first_meta.reward_breakdown.terminal_fame,
    )
    stats = EpisodeTrainingStats(
        outcome="ended",
        steps=first_meta.steps,
        total_reward=first_meta.total_reward,
        optimization=optimization,
        scenario_triggered=first_meta.scenario_end_triggered,
    )
    with tempfile.TemporaryDirectory() as directory:
        directory_path = Path(directory)
        ndjson_path = directory_path / "training_log.ndjson"
        _append_metrics_log(
            path=ndjson_path,
            episode=0,
            seed=first_meta.seed,
            stats=stats,
            fame=first_meta.total_fame_delta,
            reward_breakdown=first_meta.reward_breakdown,
            game_score=first_meta.game_score,
            termination_cause=first_meta.termination_cause,
            normalized_terminal_fame=normalized_terminal,
            hero=first_meta.hero or None,
            cities_conquered=first_meta.cities_conquered,
        )
        tb = _TBWriter(directory_path / "tensorboard")
        tb.log_episode(
            1,
            stats,
            fame=first_meta.total_fame_delta,
            game_score=first_meta.game_score,
            reward_breakdown=first_meta.reward_breakdown,
            normalized_terminal_fame=normalized_terminal,
            cities_conquered=first_meta.cities_conquered,
        )
        tb.close()

        from tensorboard.backend.event_processing.event_accumulator import EventAccumulator

        ndjson_record = json.loads(ndjson_path.read_text(encoding="utf-8"))
        events = EventAccumulator(str(directory_path / "tensorboard"))
        events.Reload()
        tb_fame = events.Scalars("reward/fame")[-1].value
        tb_game_score = events.Scalars("episode/game_score")[-1].value
        if tb_fame != ndjson_record["fame"]:
            raise AssertionError("TensorBoard fame does not match NDJSON fame")
        if tb_game_score != ndjson_record["game_score"]:
            raise AssertionError("TensorBoard game score does not match NDJSON")

        checkpoint_path = directory_path / "policy.pt"
        policy.save_checkpoint(
            checkpoint_path,
            metadata={"episode": treatment.total_episodes},
            reward_normalizer_state=normalizer.state_dict(),
        )
        _, checkpoint_meta = ReinforcePolicy.load_checkpoint(
            checkpoint_path,
            device_override="cpu",
        )
        if checkpoint_meta["reward_normalizer"] != normalizer.state_dict():
            raise AssertionError("reward normalizer did not survive checkpoint round trip")

    summary = {
        "control_episodes": default_control.total_episodes,
        "control_scale_zero_identical": True,
        "treatment_episodes": treatment.total_episodes,
        "treatment_causes": dict(Counter(
            meta.termination_cause for meta in treatment.episode_metas
        )),
        "terminal_fame_raw": first_meta.reward_breakdown.terminal_fame,
        "terminal_fame_normalized": normalized_terminal,
        "hard_limit_episodes": truncated.total_episodes,
        "hard_limit_post_value_differs_from_pre": post_step_differences,
        "positive_fame_hard_limits_without_terminal_fame": len(positive_fame_cases),
        "early_zero_fame_episodes": early.total_episodes,
        "ppo_action_count": optimization.action_count,
        "ppo_loss": optimization.loss,
        "reward_normalizer": normalizer.state_dict(),
        "tensorboard_matches_ndjson": True,
    }
    print(json.dumps(summary, indent=2, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
