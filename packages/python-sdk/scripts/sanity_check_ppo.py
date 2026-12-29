#!/usr/bin/env python3
"""Sanity check: can PPO learn a trivial 2-action bandit?

Uses a real game state from the Rust engine for correct dimensions,
but overrides reward: action 0 = +1, action 1 = 0.
If this doesn't converge to ~100% action 0, the RL infra is broken.
"""

import sys
sys.path.insert(0, "src")

from mage_knight_sdk.sim.rl.policy_gradient import (
    PolicyGradientConfig,
    ReinforcePolicy,
    Transition,
    compute_gae,
)
from mage_knight_sdk.sim.rl.features import EncodedStepV2

import random


def get_tactic_step() -> EncodedStepV2:
    """Get initial tactic-selection state — tests whether tactic vocab fix works."""
    from mk_python import GameEngine
    engine = GameEngine(seed=42, hero="arythea")
    engine.set_rl_mode(True)

    py_enc = engine.encode_step_v2()
    step = EncodedStepV2.from_py_encoded(py_enc)

    print(f"Tactic selection: {step.action_count()} actions")
    for i, a_ids in enumerate(step.action_ids):
        print(f"  Action {i}: type={a_ids[0]} src={a_ids[1]} card={a_ids[2]}")

    # Verify distinct encodings
    sigs = {(int(a_ids[0]), int(a_ids[1]), int(a_ids[2])) for a_ids in step.action_ids}
    assert len(sigs) == step.action_count(), (
        f"Only {len(sigs)} unique sigs for {step.action_count()} actions — "
        f"tactic vocab fix didn't work!"
    )

    # Use first 2 for the bandit test
    return step.slice_actions(2)


def get_gameplay_step() -> EncodedStepV2:
    """Step past tactic selection into gameplay for a state with distinct actions."""
    from mk_python import GameEngine
    engine = GameEngine(seed=42, hero="arythea")
    engine.set_rl_mode(True)

    for _ in range(20):
        engine.apply_action(0)
        if engine.is_game_ended():
            break

    py_enc = engine.encode_step_v2()
    step = EncodedStepV2.from_py_encoded(py_enc)

    assert step.action_count() >= 2, f"Need >=2 actions, got {step.action_count()}"
    a0, a1 = step.action_ids[0], step.action_ids[1]
    sig0 = (int(a0[0]), int(a0[1]), int(a0[2]))
    sig1 = (int(a1[0]), int(a1[1]), int(a1[2]))
    print(f"Action 0: type={sig0[0]} src={sig0[1]} card={sig0[2]}")
    print(f"Action 1: type={sig1[0]} src={sig1[1]} card={sig1[2]}")
    assert sig0 != sig1, "Actions have identical encodings — can't test learning"

    return step.slice_actions(2)


def run_sanity_check(mode: str = "tactic"):
    config = PolicyGradientConfig(
        gamma=0.99,
        learning_rate=3e-4,
        entropy_coefficient=0.01,
        critic_coefficient=0.5,
        device="auto",
        embedding_dim=16,
        d_model=64,
        n_heads=4,
        n_layers=1,
        ffn_mult=2,
    )
    policy = ReinforcePolicy(config)
    rng = random.Random(42)

    if mode == "tactic":
        print("=== Testing TACTIC SELECTION actions ===")
        template_step = get_tactic_step()
    else:
        print("=== Testing GAMEPLAY actions ===")
        template_step = get_gameplay_step()

    batch_size = 16
    episode_length = 10
    num_updates = 200

    print(f"Sanity check: {num_updates} PPO updates, {batch_size} episodes/batch, {episode_length} steps/ep")
    print(f"Action 0 = +1 reward, Action 1 = 0 reward (2 actions from real game state)")
    print("-" * 70)

    for update in range(num_updates):
        episodes_data = []
        terminated_flags = []
        action_0_count = 0
        total_actions = 0

        for _ in range(batch_size):
            transitions = []
            for _ in range(episode_length):
                action_idx = policy.choose_action_from_encoded(template_step, rng)
                info = policy.last_step_info

                reward = 1.0 if action_idx == 0 else 0.0
                action_0_count += (1 if action_idx == 0 else 0)
                total_actions += 1

                if info is not None:
                    transitions.append(Transition(
                        encoded_step=info.encoded_step,
                        action_index=info.action_index,
                        log_prob=info.log_prob,
                        value=info.value,
                        reward=reward,
                    ))

            episodes_data.append(transitions)
            terminated_flags.append(True)
            policy._reset_episode_buffers()

        # PPO update
        transitions_flat, advantages, returns = compute_gae(
            episodes_data, gamma=0.99, gae_lambda=0.95, terminated=terminated_flags,
        )
        opt_stats = policy.optimize_ppo(
            transitions_flat, advantages, returns,
            clip_epsilon=0.2, ppo_epochs=4, max_grad_norm=0.5, mini_batch_size=64,
        )

        action_0_pct = 100 * action_0_count / total_actions
        if (update + 1) % 20 == 0 or update == 0:
            print(
                f"update={update+1:3d}  action_0={action_0_pct:5.1f}%  "
                f"loss={opt_stats.loss:>8.4f}  entropy={opt_stats.entropy:>6.4f}  "
                f"critic_loss={opt_stats.critic_loss:>8.4f}"
            )

    print("-" * 70)
    final_pct = action_0_pct
    if final_pct > 90:
        print(f"PASS: action_0 at {final_pct:.1f}% — PPO is learning")
    elif final_pct > 70:
        print(f"SLOW: action_0 at {final_pct:.1f}% — learning but slow")
    else:
        print(f"FAIL: action_0 at {final_pct:.1f}% — PPO is NOT learning")

    return 0 if final_pct > 90 else 1


if __name__ == "__main__":
    mode = sys.argv[1] if len(sys.argv) > 1 else "tactic"
    raise SystemExit(run_sanity_check(mode))
