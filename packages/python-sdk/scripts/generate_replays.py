#!/usr/bin/env python3
"""Generate replay files from a trained checkpoint.

Usage:
  python scripts/generate_replays.py <checkpoint_path> [--seeds 1-10] [--output-dir eval_replays/v16]

  # Generate UI-viewable artifacts:
  python scripts/generate_replays.py <checkpoint_path> --artifact [--combat-oracle]
"""
from __future__ import annotations

import argparse
import json
import shlex
import sys
from pathlib import Path

# Add src to path so we can import mage_knight_sdk
sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "src"))

from mage_knight_sdk.cli.train_rl import _resolve_expansions
from mage_knight_sdk.sim.native_runner import DEFAULT_SCENARIO_ID
from mage_knight_sdk.sim.reporting import (
    build_replay_artifact,
    build_state_update_frame,
)
from mage_knight_sdk.sim.rl.policy_gradient import ReinforcePolicy
from mage_knight_sdk.sim.rl.native_rl_runner import _get_engine_class
from mage_knight_sdk.sim.hero_selection import resolve_hero


def _record_frame(
    engine, player_id: str, message_log: list[dict],
    policy_info: dict | None = None,
) -> None:
    """Record a state_update frame from the engine's current state.

    Args:
        policy_info: optional dict with action probabilities for this step.
            Keys: "chosen_index", "chosen_action", "entropy", "actions" (list of {action, prob, logit}).
            Only present on RL-decided steps (not oracle steps).
    """
    events = json.loads(engine.events_json())
    state = json.loads(engine.client_state_json())
    message_log.append(
        build_state_update_frame(player_id, events, state, policy_info=policy_info)
    )


def run_game_for_replay(
    seed: int,
    hero: str,
    policy: ReinforcePolicy,
    max_steps: int = 10000,
    combat_oracle: bool = False,
    commerce_oracle: bool = False,
    artifact: bool = False,
    greedy: bool = False,
    scenario_id: str = DEFAULT_SCENARIO_ID,
    enabled_expansions: list[str] | None = None,
) -> dict:
    """Run a single game with the policy and record action indices."""
    import torch

    GameEngine = _get_engine_class()
    engine = GameEngine(
        seed=seed,
        hero=hero,
        scenario_id=scenario_id,
        enabled_expansions=enabled_expansions,
    )
    engine.set_rl_mode(True)

    action_indices: list[int] = []
    message_log: list[dict] = []
    player_id = "player_0"
    step = 0
    outcome = "max_steps"

    policy._network.eval()

    # Record initial frame
    if artifact:
        _record_frame(engine, player_id, message_log)

    try:
        while step < max_steps and not engine.is_game_ended():
            # If in combat and oracle is enabled, auto-resolve
            if combat_oracle and engine.in_combat():
                if artifact:
                    # Apply oracle actions one at a time for per-step frames.
                    # combat_oracle_action() re-runs search each step but
                    # that's fine for offline replay generation.
                    while engine.in_combat() and not engine.is_game_ended():
                        oracle_idx = engine.combat_oracle_action()
                        if oracle_idx is None:
                            break
                        action_indices.append(oracle_idx)
                        engine.apply_action(oracle_idx)
                        step += 1
                        _record_frame(engine, player_id, message_log)
                else:
                    oracle_indices = engine.auto_resolve_combat()
                    action_indices.extend(oracle_indices)
                    step += len(oracle_indices)
                if engine.is_game_ended():
                    outcome = "ended"
                    break
                continue

            # If interacting and commerce oracle is enabled, auto-resolve
            if commerce_oracle and engine.is_interacting():
                if artifact:
                    while engine.is_interacting() and not engine.is_game_ended() and not engine.in_combat():
                        oracle_idx = engine.commerce_oracle_action()
                        if oracle_idx is None:
                            break
                        action_indices.append(oracle_idx)
                        engine.apply_action(oracle_idx)
                        step += 1
                        _record_frame(engine, player_id, message_log)
                else:
                    oracle_indices = engine.auto_resolve_commerce()
                    action_indices.extend(oracle_indices)
                    step += len(oracle_indices)
                if engine.is_game_ended():
                    outcome = "ended"
                    break
                continue

            py_encoded = engine.encode_step_v2()

            # Get action descriptions before applying (for artifact policy_info)
            policy_info = None
            if artifact:
                legal_actions = json.loads(engine.legal_actions_json())

            with torch.no_grad():
                logits, _ = policy._network.forward(py_encoded, torch.device('cpu'))
                probs = torch.softmax(logits, dim=0)
                if greedy:
                    action_index = int(logits.argmax().item())
                else:
                    action_index = int(torch.multinomial(probs, 1).item())

            if artifact:
                actions_with_probs = []
                for idx in range(len(legal_actions)):
                    actions_with_probs.append({
                        "action": legal_actions[idx],
                        "prob": round(float(probs[idx].item()), 4),
                        "logit": round(float(logits[idx].item()), 2),
                    })
                # Sort by probability descending for readability
                actions_with_probs.sort(key=lambda x: x["prob"], reverse=True)
                policy_info = {
                    "chosen_index": action_index,
                    "chosen_action": legal_actions[action_index],
                    "entropy": round(float(torch.distributions.Categorical(probs=probs).entropy().item()), 4),
                    "actions": actions_with_probs,
                }

            action_indices.append(action_index)

            game_ended = engine.apply_action(action_index)
            step += 1

            if artifact:
                _record_frame(engine, player_id, message_log, policy_info=policy_info)

            if game_ended:
                outcome = "ended"
                break
    except Exception as e:
        outcome = f"error: {e}"

    # Parse final scores
    scores = json.loads(engine.final_scores_json())
    player_result = scores["playerResults"][0]
    game_score = player_result["totalScore"]

    result = {
        "seed": seed,
        "hero": hero,
        "scenario_id": scenario_id,
        "actions": action_indices,
        "steps": step,
        "fame": engine.fame(),
        "score": game_score,
        "level": engine.level(),
        "round": engine.round(),
        "outcome": outcome,
        "combat_oracle": combat_oracle,
        "commerce_oracle": commerce_oracle,
    }
    if enabled_expansions:
        result["enabled_expansions"] = list(enabled_expansions)

    if artifact:
        return build_replay_artifact(
            run={
                "seed": seed,
                "outcome": outcome,
                "steps": step,
            },
            message_log=message_log,
            extra=result,
        )

    return result


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Generate replay files from a trained checkpoint")
    parser.add_argument("checkpoint", help="Path to checkpoint .pt file")
    parser.add_argument("--seeds", default="1-10", help="Seed range (e.g. '1-10' or '1,5,42')")
    parser.add_argument("--output-dir", default=None, help="Output directory (default: eval_replays/<run_name>)")
    parser.add_argument("--hero", default="random", help="Hero name or 'random' for seeded rotation")
    parser.add_argument("--scenario-id", default=DEFAULT_SCENARIO_ID, help=f"Solo scenario ID for Rust engine (default: {DEFAULT_SCENARIO_ID})")
    parser.add_argument("--expansions", nargs="*", default=None, help="Optional expansion names to enable on top of scenario defaults (e.g. lost_legion krang)")
    parser.add_argument("--max-steps", type=int, default=10000, help="Max steps per game")
    parser.add_argument("--combat-oracle", action="store_true", default=False, help="Auto-resolve combat via search oracle")
    parser.add_argument("--commerce-oracle", action="store_true", default=False, help="Auto-resolve commerce via search oracle")
    parser.add_argument("--greedy", action="store_true", default=False, help="Use greedy (argmax) action selection instead of sampling")
    parser.add_argument("--artifact", action="store_true", default=False, help="Generate UI-viewable artifact files (with full state snapshots)")
    args = parser.parse_args(argv)

    # Parse seeds
    if "-" in args.seeds and "," not in args.seeds:
        start, end = args.seeds.split("-")
        seeds = list(range(int(start), int(end) + 1))
    elif "," in args.seeds:
        seeds = [int(s.strip()) for s in args.seeds.split(",")]
    else:
        seeds = [int(args.seeds)]

    # Resolve output dir
    if args.output_dir:
        output_dir = Path(args.output_dir)
    else:
        checkpoint_path = Path(args.checkpoint)
        run_name = checkpoint_path.parent.parent.name
        output_dir = Path("eval_replays") / run_name

    output_dir.mkdir(parents=True, exist_ok=True)

    # Load checkpoint
    print(f"Loading checkpoint: {args.checkpoint}")
    policy, metadata = ReinforcePolicy.load_checkpoint(args.checkpoint, device_override="cpu")
    print(
        f"  Config: d_model={policy.config.d_model}, heads={policy.config.n_heads}, "
        f"layers={policy.config.n_layers}, ffn_mult={policy.config.ffn_mult}, "
        f"embed={policy.config.embedding_dim}"
    )

    enabled_expansions = _resolve_expansions(args.expansions)

    # Generate replays
    suffix = "artifacts" if args.artifact else "replays"
    print(f"Generating {len(seeds)} {suffix} (scenario={args.scenario_id}) → {output_dir}/")
    first_out_path: Path | None = None
    for seed in seeds:
        hero = resolve_hero(args.hero, seed)
        replay = run_game_for_replay(
            seed, hero, policy,
            max_steps=args.max_steps,
            combat_oracle=args.combat_oracle,
            commerce_oracle=args.commerce_oracle,
            artifact=args.artifact,
            greedy=args.greedy,
            scenario_id=args.scenario_id,
            enabled_expansions=enabled_expansions,
        )

        out_path = output_dir / f"seed_{seed}_{hero}_{replay['score']}score.json"
        with open(out_path, "w") as f:
            json.dump(replay, f)
        if first_out_path is None:
            first_out_path = out_path

        print(f"  seed={seed:>4d}  hero={hero:<12s}  steps={replay['steps']:>4d}  fame={replay['fame']:>3d}  score={replay['score']:>3d}  lv={replay['level']}  r={replay['round']}  {replay['outcome']}")

    print("\nDone!")
    if args.artifact:
        print(f"Load in UI: drag & drop any artifact from {output_dir}/ into the replay viewer")
    elif first_out_path is not None:
        if args.scenario_id == DEFAULT_SCENARIO_ID and not enabled_expansions:
            print("Step through with:")
            print("  cd packages/engine-rs")
            print(
                "  cargo run --release -p mk-cli -- "
                f"--replay {shlex.quote(str(first_out_path.resolve()))} --step"
            )
        else:
            print(
                f"Note: mk-cli --replay currently only supports scenario={DEFAULT_SCENARIO_ID!r} "
                "without extra expansions. Re-run with --artifact to inspect "
                f"scenario={args.scenario_id!r} in the replay viewer."
            )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
