#!/usr/bin/env python3
"""Train a policy-gradient agent against the native Rust Mage Knight engine."""

from __future__ import annotations

import argparse
import json
import signal
import subprocess

import numpy as np
from collections.abc import Callable, Sequence
from dataclasses import asdict, fields, replace
from datetime import UTC, datetime
from pathlib import Path
import sys
import time
from typing import Any

from mage_knight_sdk.sim.hero_selection import ALL_HEROES, resolve_hero
from mage_knight_sdk.sim.native_runner import DEFAULT_SCENARIO_ID

DEFAULT_ROLLOUT_STEPS = 128

_TILE_FAME_SCENARIOS: frozenset[str] = frozenset({
    DEFAULT_SCENARIO_ID,  # first_reconnaissance awards +1 fame per tile explored
    "lost_relic_solo",    # lost_relic_solo also awards +1 fame per tile explored
})


def _fame_per_tile_explored(scenario_id: str) -> int:
    """Return exploration fame per revealed tile (1 for First Recon, 0 for Solo Conquest)."""
    return 1 if scenario_id in _TILE_FAME_SCENARIOS else 0


class RunningMeanStd:
    """Track running reward statistics and scale rewards by uncentered RMS.

    WHY: Subtracting the running mean injects a constant per-step reward bias
    that distorts optimal episode length in variable-horizon games. Scaling by
    uncentered RMS sqrt(var + mean^2) preserves 0.0 -> 0.0, sign, and exact
    component additivity while avoiding 1/1e-8 explosions on constant non-zero
    batches where var == 0.
    """

    def __init__(self) -> None:
        self.mean: float = 0.0
        self.var: float = 1.0
        self.count: int = 0

    def update(self, batch: list[float]) -> None:
        for x in batch:
            self.count += 1
            delta = x - self.mean
            self.mean += delta / self.count
            delta2 = x - self.mean
            # Use Welford's M2 update; var = M2 / count
            self.var += (delta * delta2 - self.var) / self.count

    def _scale(self) -> float:
        if self.count == 0:
            return 1.0
        return max((max(self.var, 0.0) + self.mean ** 2) ** 0.5, 1e-8)

    def normalize(self, values: list[float]) -> list[float]:
        return [self.normalize_component(v) for v in values]

    def normalize_component(self, value: float) -> float:
        """Scale one additive reward component by running RMS without mean subtraction."""
        return value / self._scale()

    def state_dict(self) -> dict[str, float | int]:
        return {"mean": self.mean, "var": self.var, "count": self.count}

    def load_state_dict(self, state: dict[str, Any]) -> None:
        self.mean = float(state["mean"])
        self.var = float(state["var"])
        self.count = int(state["count"])


_METRIC_DESCRIPTIONS: dict[str, str] = {
    "reward/total": "Total shaped reward for the episode. Includes fame, step penalty, end bonus, and victory bonuses.",
    "reward/fame": "Actual fame earned this episode, independent of shaped or terminal reward terms.",
    "reward/fame_max": "Running max fame across all episodes. Tracks the best game so far.",
    "episode/steps": "Number of game steps (actions taken) in the episode. Longer = surviving more turns.",
    "episode/fame_binary": "1.0 if actual fame is positive, else 0.0.",
    "optimization/loss": "PPO clipped surrogate policy loss. Negative = policy improving. Should hover near zero, not diverge.",
    "optimization/entropy": "Action distribution entropy. High = exploring, low = exploiting. Should gradually decline, not collapse to zero.",
    "optimization/critic_loss": "Cross-entropy loss between distributional critic logits and symlog two-hot return targets. Lower = better state value distribution fit.",
    "optimization/action_count": "Total actions across all games in the sync batch. More = longer games = more training signal.",
    "optimization/approx_kl": "Approximate KL divergence between rollout and updated policy for the last PPO epoch.",
    "optimization/epochs_used": "Number of PPO epochs completed before hitting --ppo-epochs or --target-kl early stop.",
    "optimization/clip_fraction": "Fraction of PPO samples whose probability ratio fell outside [1 - clip, 1 + clip].",
    "optimization/learning_rate": "Active optimizer learning rate during the PPO/REINFORCE update.",
    "episode/scenario_ended": "1.0 if the game ended naturally (scenario complete), 0.0 if hit max steps or error. Tracks completion rate.",
    "episode/cities_conquered": "Number of cities conquered during the episode.",
}


class _TBWriter:
    """Thin wrapper around TensorBoard SummaryWriter. No-op if tensorboard is unavailable."""

    def __init__(self, log_dir: Path | None, initial_max_fame: float = 0.0) -> None:
        self._writer = None
        self._max_fame: float = initial_max_fame
        self._wrote_guide = False
        if log_dir is None:
            return
        try:
            from torch.utils.tensorboard import SummaryWriter
            self._writer = SummaryWriter(log_dir=str(log_dir))
        except ImportError:
            print("tensorboard not installed — skipping TensorBoard logging", file=sys.stderr)

    def _write_metric_guide(self) -> None:
        """Write a markdown guide to the TEXT tab (once per run)."""
        if self._wrote_guide or self._writer is None:
            return
        self._wrote_guide = True
        rows = "\n".join(
            f"| `{tag}` | {desc} |" for tag, desc in _METRIC_DESCRIPTIONS.items()
        )
        md = f"| Metric | Description |\n|--------|-------------|\n{rows}"
        self._writer.add_text("metric_guide", md, 0)

    def log_episode(
        self,
        episode: int,
        stats: Any,
        fame: float,
        game_score: int | None = None,
        reward_breakdown: Any = None,
        normalized_terminal_fame: float = 0.0,
        cities_conquered: int | None = None,
    ) -> None:
        if self._writer is None:
            return
        self._write_metric_guide()
        self._max_fame = max(self._max_fame, fame)
        self._writer.add_scalar("reward/total", stats.total_reward, episode)
        self._writer.add_scalar("reward/fame", fame, episode)
        self._writer.add_scalar("reward/fame_max", self._max_fame, episode)
        self._writer.add_scalar("episode/steps", stats.steps, episode)
        self._writer.add_scalar("episode/fame_binary", 1.0 if fame > 0 else 0.0, episode)
        if game_score is not None:
            self._writer.add_scalar("episode/game_score", game_score, episode)
        if cities_conquered is not None:
            self._writer.add_scalar("episode/cities_conquered", cities_conquered, episode)
        self._writer.add_scalar("episode/scenario_ended", 1.0 if getattr(stats, "scenario_triggered", False) else 0.0, episode)
        self._writer.add_scalar("optimization/loss", stats.optimization.loss, episode)
        self._writer.add_scalar("optimization/entropy", stats.optimization.entropy, episode)
        self._writer.add_scalar("optimization/critic_loss", stats.optimization.critic_loss, episode)
        self._writer.add_scalar("optimization/action_count", stats.optimization.action_count, episode)
        self._writer.add_scalar("optimization/approx_kl", getattr(stats.optimization, "approx_kl", 0.0), episode)
        self._writer.add_scalar("optimization/epochs_used", getattr(stats.optimization, "epochs_used", 0), episode)
        self._writer.add_scalar("optimization/clip_fraction", getattr(stats.optimization, "clip_fraction", 0.0), episode)
        self._writer.add_scalar("optimization/learning_rate", getattr(stats.optimization, "learning_rate", 0.0), episode)
        if hasattr(stats.optimization, "effective_entropy_coef") and stats.optimization.effective_entropy_coef > 0:
            self._writer.add_scalar("optimization/effective_entropy_coef", stats.optimization.effective_entropy_coef, episode)
        if reward_breakdown is not None:
            self._writer.add_scalar("reward_breakdown/fame", reward_breakdown.fame, episode)
            self._writer.add_scalar("reward_breakdown/wound_penalty", reward_breakdown.wound_penalty, episode)
            self._writer.add_scalar("reward_breakdown/cards_remaining", reward_breakdown.cards_remaining_bonus, episode)
            self._writer.add_scalar("reward_breakdown/new_hex", reward_breakdown.new_hex_bonus, episode)
            self._writer.add_scalar("reward_breakdown/step_penalty", reward_breakdown.step_penalty, episode)
            self._writer.add_scalar("reward_breakdown/terminal", reward_breakdown.terminal_bonus, episode)
            self._writer.add_scalar("reward_breakdown/terminal_fame_raw", reward_breakdown.terminal_fame, episode)
            self._writer.add_scalar("reward_breakdown/terminal_fame_normalized", normalized_terminal_fame, episode)
            self._writer.add_scalar("reward_breakdown/scenario_trigger", reward_breakdown.scenario_trigger_bonus, episode)
            self._writer.add_scalar("reward_breakdown/wasted_move", reward_breakdown.wasted_move_penalty, episode)
            self._writer.add_scalar("reward_breakdown/backtrack", reward_breakdown.backtrack_penalty, episode)
            self._writer.add_scalar("reward_breakdown/wound_shaping", reward_breakdown.wound_shaping, episode)
            self._writer.add_scalar("reward_breakdown/achievement", reward_breakdown.achievement, episode)
            self._writer.add_scalar("reward_breakdown/tile_explore", reward_breakdown.tile_explore, episode)
            self._writer.add_scalar("reward_breakdown/game_score_delta", reward_breakdown.game_score_delta, episode)
            self._writer.add_scalar("reward_breakdown/objective_score_delta", reward_breakdown.objective_score_delta, episode)

    def log_explained_variance(self, episode: int, returns: list[float], values: list[float]) -> None:
        if self._writer is None or not returns:
            return
        ret = np.array(returns)
        val = np.array(values)
        var_ret = np.var(ret)
        if var_ret < 1e-8:
            ev = 0.0
        else:
            ev = 1.0 - np.var(ret - val) / var_ret
        self._writer.add_scalar("optimization/explained_variance", float(ev), episode)

    def log_achievement_score(self, episode: int, total_achievement_delta: int) -> None:
        if self._writer is None:
            return
        self._writer.add_scalar("episode/achievement_score", total_achievement_delta, episode)

    def log_game_score(self, episode: int, game_score: int) -> None:
        if self._writer is None:
            return
        self._writer.add_scalar("episode/game_score", game_score, episode)

    def log_achievement_breakdown(self, episode: int, breakdown: dict[str, int]) -> None:
        if self._writer is None:
            return
        for category, points in breakdown.items():
            self._writer.add_scalar(f"achievements/{category}", points, episode)

    def log_wound_metrics(self, episode: int, total_wounds: float, turns_resting: float, wounds_per_combat: float) -> None:
        if self._writer is None:
            return
        self._writer.add_scalar("wounds/total_per_episode", total_wounds, episode)
        self._writer.add_scalar("wounds/turns_resting_per_episode", turns_resting, episode)
        self._writer.add_scalar("wounds/per_combat", wounds_per_combat, episode)

    def log_perf_metrics(
        self,
        episode: int,
        *,
        total_steps: int,
        rollout_s: float,
        ppo_s: float,
        timings: Any | None = None,
    ) -> None:
        if self._writer is None:
            return
        iter_s = rollout_s + ppo_s
        if iter_s > 0.0:
            self._writer.add_scalar("perf/steps_per_sec", total_steps / iter_s, episode)
        self._writer.add_scalar("perf/rollout_ms", rollout_s * 1000.0, episode)
        self._writer.add_scalar("perf/ppo_ms", ppo_s * 1000.0, episode)
        if timings is not None:
            self._writer.add_scalar("perf/encode_ms", timings.encode_s * 1000.0, episode)
            self._writer.add_scalar("perf/choose_actions_ms", timings.choose_actions_s * 1000.0, episode)
            self._writer.add_scalar("perf/step_ms", timings.step_s * 1000.0, episode)
            self._writer.add_scalar("perf/bootstrap_ms", timings.bootstrap_s * 1000.0, episode)
            self._writer.add_scalar("perf/final_value_ms", timings.final_value_s * 1000.0, episode)
            self._writer.add_scalar("perf/record_step_ms", timings.record_step_s * 1000.0, episode)

    def close(self) -> None:
        if self._writer is not None:
            self._writer.close()


def _build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description="Train a policy-gradient agent using the native Rust engine")
    parser.add_argument("--episodes", type=int, default=None, help="Number of episodes to train (default: 100; overrides phase episodes under --curriculum when set)")
    parser.add_argument("--seed", type=int, default=1, help="Base seed for game creation")
    parser.add_argument("--fixed-seed", action="store_true", help="Use the same seed every episode (for memorization tests)")
    parser.add_argument("--max-steps", type=int, default=None, help="Max steps per episode (default: 10000; overrides phase max_steps under --curriculum when set)")
    parser.add_argument("--hero", default="random", help="Hero to play, or 'random' for seeded rotation (default: random)")
    parser.add_argument("--scenario-id", default=DEFAULT_SCENARIO_ID, help=f"Solo scenario ID for Rust engine (default: {DEFAULT_SCENARIO_ID})")
    parser.add_argument("--expansions", nargs="*", default=None, help="Optional expansion names to enable on top of scenario defaults (e.g. lost_legion krang)")

    parser.add_argument("--learning-rate", type=float, default=None, help="Adam learning rate (default: 3e-4; preserved on --resume unless explicitly overridden)")
    parser.add_argument("--gamma", type=float, default=None, help="Discount factor: applied at turn boundaries in vectorized --curriculum training and per-action in native PPO / sequential REINFORCE (default: 0.99)")
    parser.add_argument("--gamma-intra", type=float, default=None, help="Intra-turn discount factor for vectorized --curriculum training (default: 1.0)")
    parser.add_argument("--entropy-coef", type=float, default=None, help="Entropy regularization coefficient (default: 0.03; preserved on --resume unless explicitly overridden)")
    parser.add_argument("--critic-coef", type=float, default=None, help="Critic (value) loss coefficient (default: 0.5; preserved on --resume unless explicitly overridden)")
    parser.add_argument("--device", default="auto", help="Torch device (auto, cpu, cuda, mps)")
    parser.add_argument("--bf16", action=argparse.BooleanOptionalAction, default=None, help="Enable/disable bfloat16 mixed precision autocast on CUDA (fails fast if unsupported; --no-bf16 disables on --resume)")
    parser.add_argument("--compile", action=argparse.BooleanOptionalAction, default=None, help="Enable/disable torch.compile(dynamic=True) + bucket padding on CUDA (--no-compile disables on --resume)")
    parser.add_argument("--embedding-dim", type=int, default=32, help="Embedding dimension for entity IDs (default: 32)")
    parser.add_argument("--d-model", type=int, default=192, help="Transformer model width (default: 192)")
    parser.add_argument("--n-heads", type=int, default=6, help="Number of attention heads in Transformer trunk and cross-attention (default: 6)")
    parser.add_argument("--n-layers", type=int, default=3, help="Number of Pre-LN Transformer encoder layers (default: 3)")
    parser.add_argument("--ffn-mult", type=int, default=4, help="FFN expansion multiplier inside Transformer blocks (default: 4)")
    parser.add_argument("--num-value-bins", type=int, default=65, help="Number of symlog value bins for distributional critic (odd >= 3, default: 65)")
    parser.add_argument("--value-symlog-max", type=float, default=6.5, help="Symmetric log bound for distributional value bins (default: 6.5 -> [-664, +664])")
    parser.add_argument("--reward-norm", choices=("none", "rms"), default=None, help="Per-step reward scaling before GAE: 'none' (default, direct score scale; preserved on --resume unless overridden) or 'rms' (opt-in uncentered RunningMeanStd)")

    parser.add_argument("--fame-delta-scale", type=float, default=None, help="Reward multiplier for fame deltas (default: 1.0)")
    parser.add_argument("--step-penalty", type=float, default=None, help="Per-step reward penalty (default: 0.0)")
    parser.add_argument("--terminal-end-bonus", type=float, default=None, help="Bonus when game ends normally (default: 0.0)")
    parser.add_argument("--terminal-fame-scale", type=float, default=None, help="Final-fame multiplier applied only when a game ends naturally (default: 0.0)")
    parser.add_argument("--terminal-max-steps-penalty", type=float, default=None, help="Penalty when episode hits max steps (default: -0.5)")
    parser.add_argument("--terminal-failure-penalty", type=float, default=None, help="Penalty for engine failures (default: -1.0)")
    parser.add_argument("--scenario-trigger-bonus", type=float, default=None, help="One-time bonus when scenario end trigger fires (default: 0.0)")
    parser.add_argument("--new-hex-bonus", type=float, default=None, help="One-time bonus for each new hex visited (default: 0.0)")
    parser.add_argument("--wound-penalty", type=float, default=None, help="Penalty per wound gained (default: 0.0)")
    parser.add_argument("--cards-remaining-bonus", type=float, default=None, help="Terminal bonus per non-wound card remaining in hand (default: 0.0)")
    parser.add_argument("--wasted-move-penalty", type=float, default=None, help="Quadratic penalty per wasted move point at end of turn (default: 0.0; vectorized only)")
    parser.add_argument("--backtrack-penalty", type=float, default=None, help="Penalty for moving to a hex already visited this turn (default: 0.0; vectorized only)")
    parser.add_argument("--wound-shaping-k", type=float, default=None, help="Potential-based wound shaping coefficient (default: 0.0)")
    parser.add_argument("--achievement-reward-scale", type=float, default=None, help="Reward scale for achievement deltas (default: 0.0; vectorized only)")
    parser.add_argument("--tile-explore-bonus", type=float, default=None, help="Progressive tile exploration bonus: Nth tile gives N * this value (default: 0.0)")
    parser.add_argument("--game-score-delta-scale", type=float, default=None, help="Reward scale for official SoloLiveScore game_score_deltas (default: 0.0; vectorized only)")
    parser.add_argument("--objective-score-delta-scale", type=float, default=None, help="Reward scale for SoloLiveScore objective_score_deltas (default: 0.0; vectorized only)")

    parser.add_argument("--checkpoint-dir", default=None, help="Run directory for checkpoints + logs (default: auto-generated under training/runs/)")
    parser.add_argument("--checkpoint-every", type=int, default=25, help="Save checkpoint every N episodes")
    parser.add_argument("--no-final-checkpoint", action="store_true", help="Do not save a final checkpoint at the end")
    checkpoint_source = parser.add_mutually_exclusive_group()
    checkpoint_source.add_argument("--resume", metavar="PATH", help="Resume from checkpoint (load policy + optimizer + curriculum progress)")
    checkpoint_source.add_argument("--init-weights", metavar="PATH", help="Initialize model weights only from checkpoint for cross-stage transfer (fresh optimizer, LR, Phase 0)")

    # PPO flags
    parser.add_argument("--ppo", action="store_true", help="Use PPO instead of REINFORCE")
    parser.add_argument("--batch-episodes", type=int, default=64, help="Episodes per PPO update batch (default: 64; also fallback for --num-envs)")
    parser.add_argument("--num-envs", type=int, default=None, help="Number of parallel environments for vectorized --curriculum training (default: falls back to --batch-episodes)")
    parser.add_argument("--rollout-steps", type=int, default=None, help=f"Fixed rollout horizon T per PPO update for vectorized --curriculum training (default: {DEFAULT_ROLLOUT_STEPS})")
    parser.add_argument("--ppo-epochs", type=int, default=4, help="PPO optimization epochs per batch (default: 4)")
    parser.add_argument("--clip-epsilon", type=float, default=0.2, help="PPO clip ratio (default: 0.2)")
    parser.add_argument("--gae-lambda", type=float, default=0.95, help="GAE lambda (default: 0.95)")
    parser.add_argument("--max-grad-norm", type=float, default=0.5, help="Gradient clipping max norm (default: 0.5)")
    parser.add_argument("--mini-batch-size", type=int, default=256, help="PPO mini-batch size (default: 256)")
    parser.add_argument("--target-kl", type=float, default=None, help="KL divergence target for PPO early stopping (default: None = disabled; <= 0 or --no-target-kl disables, recommended: 0.02)")
    parser.add_argument("--no-target-kl", dest="target_kl", action="store_const", const=None, help="Disable KL divergence early stopping (overrides launcher defaults)")
    parser.add_argument("--lr-decay", action="store_true", help="Decay learning rate over training using --lr-schedule down to --min-lr-ratio * lr")
    parser.add_argument("--min-lr-ratio", type=float, default=0.0, help="Minimum LR floor as a fraction of base --learning-rate under --lr-decay (in [0, 1], default: 0.0)")
    parser.add_argument("--lr-schedule", choices=("linear", "cosine"), default="linear", help="Learning-rate decay curve under --lr-decay: 'linear' (default) or 'cosine'")
    parser.add_argument("--entropy-floor", type=float, default=0.0, help="Minimum entropy threshold; entropy_coef is boosted when entropy drops below this (default: 0 = disabled, recommended: 0.6)")
    parser.add_argument("--max-critic-loss", type=float, default=0.0, help="DEPRECATED (ignored): distributional cross-entropy critic gradients are naturally bounded")

    # Curriculum learning
    curriculum_source = parser.add_mutually_exclusive_group()
    curriculum_source.add_argument("--curriculum", default=None, help="Built-in curriculum schedule name (e.g. 'default'). Uses per-phase episodes, max_steps, and reward defaults unless explicitly overridden via CLI flags.")
    curriculum_source.add_argument("--curriculum-plan", default=None, help="Evaluation-derived adaptive curriculum JSON plan")

    # Combat oracle
    parser.add_argument("--combat-oracle", action="store_true", default=True, help="Auto-resolve combat via exhaustive search oracle (agent skips combat actions)")
    parser.add_argument("--no-combat-oracle", dest="combat_oracle", action="store_false", help="Disable combat oracle — agent handles combat actions")

    # Commerce oracle
    parser.add_argument("--commerce-oracle", action="store_true", default=True, help="Auto-resolve commerce interactions via search oracle (agent skips influence/purchase actions)")
    parser.add_argument("--no-commerce-oracle", dest="commerce_oracle", action="store_false", help="Disable commerce oracle")

    # Early termination
    parser.add_argument("--early-term-fame-step", type=int, default=60, help="Fallback zero-fame cutoff for curriculum phases without their own setting (0 to disable)")
    parser.add_argument("--profile-phases", action="store_true", help="Print per-rollout phase timing breakdown (encode, choose_actions, step, PPO) to stdout")
    return parser


def _extract_explicit_reward_overrides(args: argparse.Namespace) -> dict[str, float]:
    """Return reward fields explicitly supplied on the CLI (including explicit zeros)."""
    from mage_knight_sdk.sim.rl.rewards import RewardConfig

    return {
        f.name: getattr(args, f.name)
        for f in fields(RewardConfig)
        if getattr(args, f.name, None) is not None
    }


def _resolve_reward_config(explicit_overrides: dict[str, float]) -> Any:
    """Build a RewardConfig starting from defaults and applying explicit CLI values."""
    from mage_knight_sdk.sim.rl.rewards import RewardConfig

    return replace(RewardConfig(), **explicit_overrides)


def _resolve_expansions(raw: list[str] | None) -> list[str] | None:
    """Normalize space- or comma-separated --expansions CLI arguments."""
    if not raw:
        return None
    parsed: list[str] = []
    for item in raw:
        for token in str(item).split(","):
            stripped = token.strip()
            if stripped:
                parsed.append(stripped)
    return parsed or None


def _apply_curriculum_reward_overrides(
    schedule: Any,
    explicit_overrides: dict[str, float],
    *,
    explicit_episodes: int | None = None,
    explicit_max_steps: int | None = None,
) -> Any:
    """Apply explicit CLI reward, episode, and max_steps overrides across curriculum phases."""
    if not explicit_overrides and explicit_episodes is None and explicit_max_steps is None:
        return schedule
    updated_phases = []
    for phase in schedule.phases:
        phase_kwargs: dict[str, Any] = {}
        if explicit_overrides:
            phase_kwargs["reward_config"] = replace(phase.reward_config, **explicit_overrides)
        if explicit_episodes is not None:
            phase_kwargs["episodes"] = explicit_episodes
        if explicit_max_steps is not None:
            phase_kwargs["max_steps"] = explicit_max_steps
        updated_phases.append(replace(phase, **phase_kwargs))
    return replace(schedule, phases=updated_phases)


def _merge_expansions(
    phase_expansions: Sequence[str] | None,
    cli_expansions: Sequence[str] | None,
) -> list[str] | None:
    """Merge phase-required and CLI expansions in order without duplicates."""
    merged: list[str] = []
    for group in (phase_expansions, cli_expansions):
        if not group:
            continue
        for item in group:
            if item not in merged:
                merged.append(item)
    return merged or None


def _extract_resume_curriculum_state(resume_meta: dict[str, Any]) -> dict[str, int] | None:
    """Validate and extract preemption-resume curriculum progress from checkpoint metadata."""
    if "phase_index" not in resume_meta or "phase_episodes_done" not in resume_meta:
        return None
    phase_index = resume_meta["phase_index"]
    phase_episodes_done = resume_meta["phase_episodes_done"]
    if isinstance(phase_index, bool) or not isinstance(phase_index, int) or phase_index < 0:
        raise ValueError(f"Invalid checkpoint metadata phase_index: {phase_index!r}")
    if (
        isinstance(phase_episodes_done, bool)
        or not isinstance(phase_episodes_done, int)
        or phase_episodes_done < 0
    ):
        raise ValueError(
            f"Invalid checkpoint metadata phase_episodes_done: {phase_episodes_done!r}"
        )
    state: dict[str, int] = {
        "phase_index": phase_index,
        "phase_episodes_done": phase_episodes_done,
    }
    lr_total = resume_meta.get("lr_total_episodes")
    if lr_total is not None:
        if isinstance(lr_total, bool) or not isinstance(lr_total, int) or lr_total < 1:
            raise ValueError(f"Invalid checkpoint metadata lr_total_episodes: {lr_total!r}")
        state["lr_total_episodes"] = lr_total
    lr_completed = resume_meta.get("lr_completed_episodes")
    if lr_completed is not None:
        if isinstance(lr_completed, bool) or not isinstance(lr_completed, int) or lr_completed < 0:
            raise ValueError(f"Invalid checkpoint metadata lr_completed_episodes: {lr_completed!r}")
        state["lr_completed_episodes"] = lr_completed
    return state


def _curriculum_effective_episodes(
    schedule: Any,
    phase_idx: int,
    phase_episodes_done: int,
) -> int:
    """Count scheduled curriculum progress without letting earlier-phase rollout overshoot
    exhaust the LR decay budget for later phases."""
    if not schedule.phases or phase_idx < 0:
        return 0
    if phase_idx >= len(schedule.phases):
        return sum(p.episodes for p in schedule.phases)
    prior_budget = sum(p.episodes for p in schedule.phases[:phase_idx])
    current_cap = min(max(0, phase_episodes_done), schedule.phases[phase_idx].episodes)
    return prior_budget + current_cap


def _resolve_curriculum_hero(schedule: Any, hero_arg: str) -> str:
    """Resolve and validate the hero selection for vectorized curriculum training.

    Both built-in curricula and adaptive plans accept either a concrete hero in
    ``ALL_HEROES`` or ``"random"`` (handled natively by Rust ``PyVecEnv``
    deterministic 7-hero rotation).
    """
    normalized_arg = hero_arg.strip().lower()
    if schedule.hero is not None:
        schedule_hero = str(schedule.hero).strip().lower()
        if schedule_hero == "random":
            if normalized_arg == "random":
                return "random"
            if not normalized_arg or normalized_arg not in ALL_HEROES:
                raise ValueError(
                    f"Unknown --hero {hero_arg!r}. Expected 'random' or one of: {', '.join(ALL_HEROES)}"
                )
            return normalized_arg
        if not schedule_hero or schedule_hero not in ALL_HEROES:
            raise ValueError(
                f"Invalid adaptive plan hero {schedule.hero!r}. "
                f"Expected 'random' or one of: {', '.join(ALL_HEROES)}"
            )
        if normalized_arg != "random" and normalized_arg != schedule_hero:
            raise ValueError(
                f"--hero {hero_arg!r} conflicts with adaptive plan hero "
                f"{schedule.hero!r}"
            )
        return schedule_hero
    if normalized_arg == "random":
        return "random"
    if not normalized_arg or normalized_arg not in ALL_HEROES:
        raise ValueError(
            f"Unknown --hero {hero_arg!r}. Expected 'random' or one of: {', '.join(ALL_HEROES)}"
        )
    return normalized_arg


def _load_curriculum_schedule(args: argparse.Namespace) -> tuple[Any, str]:
    """Load and hero-validate a curriculum schedule from parsed CLI arguments."""
    from mage_knight_sdk.sim.rl.curriculum import (
        CURRICULA,
        load_adaptive_curriculum_plan,
    )

    if args.curriculum_plan:
        try:
            schedule = load_adaptive_curriculum_plan(args.curriculum_plan)
        except (KeyError, TypeError, ValueError, json.JSONDecodeError) as error:
            raise ValueError(f"Invalid curriculum plan: {error}") from error
        curriculum_label = f"adaptive:{Path(args.curriculum_plan).resolve()}"
    else:
        schedule_factory = CURRICULA.get(args.curriculum)
        if schedule_factory is None:
            raise ValueError(
                f"Unknown curriculum: {args.curriculum!r}. Available: {', '.join(CURRICULA)}"
            )
        schedule = schedule_factory()
        curriculum_label = args.curriculum

    curriculum_hero = _resolve_curriculum_hero(schedule, args.hero)
    return replace(schedule, hero=curriculum_hero), curriculum_label


def main(argv: list[str] | None = None) -> int:
    parser = _build_parser()
    args = parser.parse_args(argv)
    explicit_episodes = args.episodes
    explicit_max_steps = args.max_steps
    explicit_rollout_steps = args.rollout_steps
    explicit_gamma = args.gamma
    explicit_gamma_intra = args.gamma_intra
    explicit_learning_rate = args.learning_rate
    explicit_entropy_coef = args.entropy_coef
    explicit_critic_coef = args.critic_coef
    explicit_reward_norm = args.reward_norm
    args.episodes = explicit_episodes if explicit_episodes is not None else 100
    args.max_steps = explicit_max_steps if explicit_max_steps is not None else 10000
    args.rollout_steps = explicit_rollout_steps if explicit_rollout_steps is not None else DEFAULT_ROLLOUT_STEPS
    args.gamma = explicit_gamma if explicit_gamma is not None else 0.99
    args.gamma_intra = explicit_gamma_intra if explicit_gamma_intra is not None else 1.0
    args.learning_rate = explicit_learning_rate if explicit_learning_rate is not None else 3e-4
    args.entropy_coef = explicit_entropy_coef if explicit_entropy_coef is not None else 0.03
    args.critic_coef = explicit_critic_coef if explicit_critic_coef is not None else 0.5

    if not (0 <= args.seed < 2**31):
        print(
            f"--seed must be in [0, {2**31 - 1}] "
            f"(seeds >= 2**31 are reserved for held-out evaluation suites), got {args.seed}",
            file=sys.stderr,
        )
        return 2
    if args.episodes < 1:
        print("--episodes must be >= 1", file=sys.stderr)
        return 2
    if args.max_steps < 1:
        print("--max-steps must be >= 1", file=sys.stderr)
        return 2
    if args.batch_episodes < 1:
        print("--batch-episodes must be >= 1", file=sys.stderr)
        return 2
    if args.rollout_steps < 1:
        print("--rollout-steps must be >= 1", file=sys.stderr)
        return 2
    if args.num_envs is not None and args.num_envs < 1:
        print("--num-envs must be >= 1", file=sys.stderr)
        return 2
    if args.learning_rate < 0.0:
        print("--learning-rate must be >= 0", file=sys.stderr)
        return 2
    if args.entropy_coef < 0.0:
        print("--entropy-coef must be >= 0", file=sys.stderr)
        return 2
    if args.critic_coef < 0.0:
        print("--critic-coef must be >= 0", file=sys.stderr)
        return 2
    if not (0.0 <= args.min_lr_ratio <= 1.0):
        print("--min-lr-ratio must be in [0, 1]", file=sys.stderr)
        return 2
    if args.target_kl is not None and args.target_kl <= 0.0:
        args.target_kl = None

    if args.max_critic_loss > 0:
        print(
            "warning: --max-critic-loss is deprecated and ignored for distributional critic loss",
            file=sys.stderr,
        )

    components = _load_rl_components()
    if components is None:
        return 2

    PolicyGradientConfig = components["PolicyGradientConfig"]
    ReinforcePolicy = components["ReinforcePolicy"]
    validate_reward_config_for_native = components["validate_reward_config_for_native"]

    explicit_reward_overrides = _extract_explicit_reward_overrides(args)
    reward_config = _resolve_reward_config(explicit_reward_overrides)

    is_curriculum = bool(args.curriculum or args.curriculum_plan)
    if not is_curriculum:
        if args.num_envs is not None or explicit_rollout_steps is not None:
            print(
                "--num-envs and --rollout-steps require vectorized --curriculum training",
                file=sys.stderr,
            )
            return 2
        if explicit_gamma_intra is not None:
            print(
                "--gamma-intra requires vectorized --curriculum training",
                file=sys.stderr,
            )
            return 2
        if explicit_reward_norm == "rms" and not args.ppo:
            print(
                "--reward-norm rms requires --ppo (sequential REINFORCE does not normalize rewards)",
                file=sys.stderr,
            )
            return 2
        try:
            validate_reward_config_for_native(reward_config)
        except ValueError as error:
            print(str(error), file=sys.stderr)
            return 2

    resolved_schedule: Any | None = None
    curriculum_label: str | None = None
    if is_curriculum:
        try:
            schedule, curriculum_label = _load_curriculum_schedule(args)
        except (FileNotFoundError, ValueError) as error:
            print(str(error), file=sys.stderr)
            return 2

        if args.curriculum_plan:
            requirements = schedule.source.get("requirements", {})
            if "combat_oracle" in requirements:
                args.combat_oracle = bool(requirements["combat_oracle"])
            if "commerce_oracle" in requirements:
                args.commerce_oracle = bool(requirements["commerce_oracle"])

        resolved_schedule = _apply_curriculum_reward_overrides(
            schedule,
            explicit_reward_overrides,
            explicit_episodes=explicit_episodes,
            explicit_max_steps=explicit_max_steps,
        )

    resume_episode_offset = 0
    resume_reward_normalizer_state: dict[str, Any] | None = None
    resume_curriculum_state: dict[str, int] | None = None
    init_weights_meta: dict[str, Any] | None = None
    if args.resume:
        try:
            policy, resume_meta = ReinforcePolicy.load_checkpoint(
                args.resume,
                device_override=args.device,
                use_bf16_override=args.bf16,
                use_compile_override=args.compile,
            )
            resume_curriculum_state = _extract_resume_curriculum_state(resume_meta)
            if resume_curriculum_state is not None and resolved_schedule is not None:
                current_phase_names = [p.name for p in resolved_schedule.phases]
                saved_phase_names = resume_meta.get("curriculum_phase_names")
                if isinstance(saved_phase_names, list) and list(saved_phase_names) != current_phase_names:
                    raise ValueError(
                        f"Checkpoint curriculum phases {saved_phase_names!r} do not match "
                        f"current curriculum phases {current_phase_names!r}; "
                        "use --init-weights to transfer weights to a different curriculum"
                    )
                saved_phase = resume_meta.get("phase")
                saved_idx = resume_curriculum_state["phase_index"]
                if (
                    isinstance(saved_phase, str)
                    and saved_idx < len(current_phase_names)
                    and current_phase_names[saved_idx] != saved_phase
                ):
                    raise ValueError(
                        f"Checkpoint phase {saved_idx} ({saved_phase!r}) does not match "
                        f"current curriculum phase {saved_idx} ({current_phase_names[saved_idx]!r}); "
                        "use --init-weights to transfer weights to a different curriculum"
                    )
        except (FileNotFoundError, ValueError, RuntimeError) as error:
            print(f"error: {error}", file=sys.stderr)
            return 2
        if any(
            v is not None
            for v in (
                explicit_gamma,
                explicit_gamma_intra,
                explicit_learning_rate,
                explicit_entropy_coef,
                explicit_critic_coef,
            )
        ):
            try:
                policy.config = replace(
                    policy.config,
                    gamma=explicit_gamma if explicit_gamma is not None else policy.config.gamma,
                    gamma_intra=(
                        explicit_gamma_intra
                        if explicit_gamma_intra is not None
                        else policy.config.gamma_intra
                    ),
                    learning_rate=(
                        explicit_learning_rate
                        if explicit_learning_rate is not None
                        else policy.config.learning_rate
                    ),
                    entropy_coefficient=(
                        explicit_entropy_coef
                        if explicit_entropy_coef is not None
                        else policy.config.entropy_coefficient
                    ),
                    critic_coefficient=(
                        explicit_critic_coef
                        if explicit_critic_coef is not None
                        else policy.config.critic_coefficient
                    ),
                )
            except ValueError as error:
                print(f"error: {error}", file=sys.stderr)
                return 2
            if explicit_learning_rate is not None:
                for pg in policy._optimizer.param_groups:
                    pg["lr"] = explicit_learning_rate
        args.gamma = policy.config.gamma
        args.gamma_intra = policy.config.gamma_intra
        args.learning_rate = policy.config.learning_rate
        args.entropy_coef = policy.config.entropy_coefficient
        args.critic_coef = policy.config.critic_coefficient
        resume_episode_offset = resume_meta.get("episode", 0)
        saved_reward_normalizer = resume_meta.get("reward_normalizer")
        if isinstance(saved_reward_normalizer, dict):
            resume_reward_normalizer_state = saved_reward_normalizer
        if explicit_reward_norm is not None:
            args.reward_norm = explicit_reward_norm
        elif resume_reward_normalizer_state is not None:
            args.reward_norm = "rms"
        else:
            args.reward_norm = "none"
        if resume_curriculum_state is not None:
            print(
                f"Resumed from {args.resume} "
                f"(episode {resume_episode_offset}, "
                f"phase_index={resume_curriculum_state['phase_index']}, "
                f"phase_episodes_done={resume_curriculum_state['phase_episodes_done']})"
            )
        else:
            print(f"Resumed from {args.resume} (episode {resume_episode_offset})")
    elif args.init_weights:
        args.reward_norm = explicit_reward_norm if explicit_reward_norm is not None else "none"
        try:
            policy, init_source_meta = ReinforcePolicy.load_weights(
                args.init_weights,
                gamma=args.gamma,
                gamma_intra=args.gamma_intra,
                learning_rate=args.learning_rate,
                entropy_coefficient=args.entropy_coef,
                critic_coefficient=args.critic_coef,
                device_override=args.device,
                use_bf16_override=bool(args.bf16),
                use_compile_override=bool(args.compile),
            )
        except (FileNotFoundError, ValueError, RuntimeError) as error:
            print(f"error: {error}", file=sys.stderr)
            return 2
        init_weights_meta = {
            "path": str(Path(args.init_weights).resolve()),
            "source_episode": init_source_meta.get("episode"),
            "source_phase": init_source_meta.get("phase"),
            "source_phase_index": init_source_meta.get("phase_index"),
            "source_reward_config": init_source_meta.get("reward_config"),
        }
        print(
            f"Initialized weights from {args.init_weights} "
            f"(fresh optimizer, lr={policy.config.learning_rate}, episode 0, Phase 0)"
        )
    else:
        args.reward_norm = explicit_reward_norm if explicit_reward_norm is not None else "none"
        from mage_knight_sdk.sim.rl.policy_gradient import verify_mk_python_versions

        try:
            verify_mk_python_versions()
            policy_config = PolicyGradientConfig(
                gamma=args.gamma,
                gamma_intra=args.gamma_intra,
                learning_rate=args.learning_rate,
                entropy_coefficient=args.entropy_coef,
                critic_coefficient=args.critic_coef,
                device=args.device,
                embedding_dim=args.embedding_dim,
                d_model=args.d_model,
                n_heads=args.n_heads,
                n_layers=args.n_layers,
                ffn_mult=args.ffn_mult,
                use_bf16=bool(args.bf16),
                use_compile=bool(args.compile),
                num_value_bins=args.num_value_bins,
                value_symlog_max=args.value_symlog_max,
            )
            policy = ReinforcePolicy(policy_config)
        except (ValueError, RuntimeError) as error:
            print(f"error: {error}", file=sys.stderr)
            return 2

    policy_dev = getattr(policy, "_device", None)
    if policy_dev is not None and policy_dev.type == "cuda":
        import torch

        torch.set_float32_matmul_precision("high")

    if not args.fixed_seed:
        if resolved_schedule is not None:
            effective_envs = args.num_envs if args.num_envs is not None else args.batch_episodes
            resume_phase_idx = (
                resume_curriculum_state["phase_index"]
                if resume_curriculum_state is not None
                else 0
            )
            resume_phase_done = (
                resume_curriculum_state["phase_episodes_done"]
                if resume_curriculum_state is not None
                else 0
            )
            remaining_episodes = sum(
                max(0, p.episodes - (resume_phase_done if idx == resume_phase_idx else 0))
                for idx, p in enumerate(resolved_schedule.phases)
                if idx >= resume_phase_idx
            )
            max_seed = args.seed + resume_episode_offset + max(remaining_episodes, 1) + effective_envs - 1
        else:
            max_seed = args.seed + resume_episode_offset + args.episodes - 1
        if max_seed >= 2**31:
            print(
                f"training seed range [{args.seed}, {max_seed}] overlaps reserved "
                f"held-out evaluation seeds (>= {2**31}); lower --seed or episode budget",
                file=sys.stderr,
            )
            return 2

    run_dir = _resolve_run_dir(args.checkpoint_dir, args.resume)
    run_dir.mkdir(parents=True, exist_ok=True)
    checkpoint_dir = run_dir / "checkpoints"
    checkpoint_dir.mkdir(exist_ok=True)
    metrics_path = run_dir / "training_log.ndjson"

    algo = "PPO" if args.ppo else "REINFORCE"
    if resolved_schedule is not None:
        hero_display = (
            "random (seeded rotation)"
            if resolved_schedule.hero == "random"
            else resolved_schedule.hero
        )
    elif args.hero.lower() != "random":
        hero_display = args.hero
    else:
        hero_display = "random (seeded rotation)"
    seed_display = f"{args.seed} (FIXED)" if args.fixed_seed else str(args.seed)
    print(f"Training episodes={args.episodes} seed={seed_display} max_steps={args.max_steps} algorithm={algo} hero={hero_display}")
    effective_combat_oracle = bool(args.combat_oracle) if resolved_schedule is not None else False
    effective_commerce_oracle = bool(args.commerce_oracle) if resolved_schedule is not None else False
    print(
        f"Oracles: combat_oracle={effective_combat_oracle} "
        f"commerce_oracle={effective_commerce_oracle}"
    )

    if resolved_schedule is not None:
        if args.curriculum_plan:
            print(
                "  Adaptive plan engine requirements: "
                f"combat_oracle={args.combat_oracle} "
                f"commerce_oracle={args.commerce_oracle}"
            )
        if explicit_reward_overrides:
            print(f"  CLI reward overrides: {explicit_reward_overrides}")
        total_episodes = sum(p.episodes for p in resolved_schedule.phases)
        phase_names = [p.name for p in resolved_schedule.phases]
        print(f"Curriculum: {curriculum_label} ({len(resolved_schedule.phases)} phases, {total_episodes} total episodes)")
        print(f"  Phases: {' → '.join(phase_names)}")
    else:
        print(
            "Rewards: "
            f"fame_delta_scale={reward_config.fame_delta_scale} "
            f"step_penalty={reward_config.step_penalty} "
            f"end_bonus={reward_config.terminal_end_bonus} "
            f"terminal_fame_scale={reward_config.terminal_fame_scale} "
            f"max_steps_penalty={reward_config.terminal_max_steps_penalty} "
            f"failure_penalty={reward_config.terminal_failure_penalty} "
            f"cards_remaining_bonus={reward_config.cards_remaining_bonus} "
            f"scenario_trigger_bonus={reward_config.scenario_trigger_bonus}"
        )

    if args.ppo or resolved_schedule is not None:
        bf16_active = getattr(policy, "_use_bf16", False)
        if resolved_schedule is not None:
            effective_envs = args.num_envs if args.num_envs is not None else args.batch_episodes
            print(
                f"PPO: num_envs={effective_envs} rollout_steps={args.rollout_steps} "
                f"ppo_epochs={args.ppo_epochs} clip={args.clip_epsilon} "
                f"gamma={policy.config.gamma} gamma_intra={policy.config.gamma_intra} "
                f"gae_lambda={args.gae_lambda} reward_norm={args.reward_norm} "
                f"value_bins={policy.config.num_value_bins} bf16={bf16_active}"
            )
        else:
            print(
                f"PPO: batch_episodes={args.batch_episodes} ppo_epochs={args.ppo_epochs} "
                f"clip={args.clip_epsilon} gae_lambda={args.gae_lambda} "
                f"reward_norm={args.reward_norm} value_bins={policy.config.num_value_bins} "
                f"bf16={bf16_active}"
            )

    if not args.resume or not (run_dir / "run_config.json").exists():
        _write_run_manifest(
            run_dir,
            args,
            policy,
            reward_config,
            curriculum_name=curriculum_label,
            curriculum_schedule=resolved_schedule,
            reward_overrides=explicit_reward_overrides,
            init_weights=init_weights_meta,
        )

    # Recover running max fame from existing NDJSON so fame_max doesn't reset on resume.
    initial_max_fame = 0.0
    if args.resume and metrics_path.exists():
        try:
            with open(metrics_path, encoding="utf-8") as mf:
                for line in mf:
                    rec = json.loads(line)
                    initial_max_fame = max(initial_max_fame, rec.get("fame", 0.0))
            initial_max_fame = max(0.0, initial_max_fame)
        except Exception:
            pass  # best-effort

    tb = _TBWriter(run_dir / "tensorboard", initial_max_fame=initial_max_fame)
    print(f"TensorBoard: tensorboard --logdir {run_dir / 'tensorboard'}")

    print("-" * 88)

    global _ACTIVE_STOP_REQUESTED
    sigterm_requested = False
    previous_sigterm_handler = signal.getsignal(signal.SIGTERM)
    previous_stop_requested = _ACTIVE_STOP_REQUESTED

    def _handle_sigterm(_signum: int, _frame: Any) -> None:
        nonlocal sigterm_requested
        sigterm_requested = True

    def _is_sigterm_requested() -> bool:
        return sigterm_requested

    _ACTIVE_STOP_REQUESTED = _is_sigterm_requested
    signal.signal(signal.SIGTERM, _handle_sigterm)
    try:
        if args.curriculum or args.curriculum_plan:
            return _train_curriculum(
                args, policy, checkpoint_dir, metrics_path, tb,
                resume_episode_offset, resume_reward_normalizer_state,
                resolved_schedule,
                resume_curriculum_state=resume_curriculum_state,
            )
        if args.ppo:
            return _train_ppo_native(
                args, policy, reward_config, checkpoint_dir, metrics_path, tb,
                resume_episode_offset, resume_reward_normalizer_state,
            )
        return _train_native_sequential(
            args, policy, reward_config, checkpoint_dir, metrics_path, tb,
            resume_episode_offset,
        )
    finally:
        _ACTIVE_STOP_REQUESTED = previous_stop_requested
        signal.signal(signal.SIGTERM, previous_sigterm_handler)
        tb.close()


_ACTIVE_STOP_REQUESTED: Callable[[], bool] | None = None


def _resolve_stop_requested(
    explicit: Callable[[], bool] | None,
) -> Callable[[], bool] | None:
    return explicit if explicit is not None else _ACTIVE_STOP_REQUESTED


# ---------------------------------------------------------------------------
# REINFORCE native training loop
# ---------------------------------------------------------------------------


def _train_native_sequential(
    args: argparse.Namespace,
    policy: Any,
    reward_config: Any,
    checkpoint_dir: Path,
    metrics_path: Path,
    tb: _TBWriter | None = None,
    resume_episode_offset: int = 0,
    stop_requested: Callable[[], bool] | None = None,
) -> int:
    """Native Rust engine training loop — no WebSocket server needed."""
    from mage_knight_sdk.sim.rl.native_rl_runner import run_native_rl_game

    scenario_id = str(getattr(args, "scenario_id", DEFAULT_SCENARIO_ID))
    enabled_expansions = _resolve_expansions(getattr(args, "expansions", None))
    stop_requested = _resolve_stop_requested(stop_requested)
    last_saved_ep = resume_episode_offset
    last_completed_ep = resume_episode_offset

    def _save_episode_checkpoint(ep: int) -> Path:
        checkpoint_path = checkpoint_dir / f"policy_ep_{ep:06d}.pt"
        policy.save_checkpoint(
            checkpoint_path,
            metadata={
                "episode": ep,
                "seed": _episode_seed(args, ep - 1),
                "timestamp": datetime.now(UTC).isoformat(),
            },
            reward_config=reward_config,
        )
        return checkpoint_path

    for episode in range(args.episodes):
        global_ep = resume_episode_offset + episode + 1
        seed = _episode_seed(args, global_ep - 1)
        hero = resolve_hero(args.hero, seed)

        result, stats = run_native_rl_game(
            seed=seed,
            hero=hero,
            policy=policy,
            reward_config=reward_config,
            max_steps=args.max_steps,
            scenario_id=scenario_id,
            enabled_expansions=enabled_expansions,
        )

        if stats is None:
            print(f"ep={global_ep:04d} seed={seed} hero={hero} ERROR: {result.reason}", file=sys.stderr)
            if stop_requested is not None and stop_requested():
                if last_completed_ep > last_saved_ep:
                    checkpoint_path = _save_episode_checkpoint(last_completed_ep)
                    print(f"SIGTERM flush checkpoint: {checkpoint_path}", flush=True)
                else:
                    print(
                        f"SIGTERM received at episode {last_completed_ep} (already checkpointed) — exiting cleanly.",
                        flush=True,
                    )
                return 143
            continue

        last_completed_ep = global_ep
        _append_metrics_log(
            path=metrics_path,
            episode=global_ep - 1,
            seed=seed,
            stats=stats,
            fame=result.fame,
            tiles_explored=result.tiles_explored,
            reward_breakdown=result.reward_breakdown,
            scenario_id=scenario_id,
        )

        print(
            f"ep={global_ep:04d} steps={result.steps:<4} "
            f"R={stats.total_reward:>7.1f}  fame={result.fame:<3} "
            f"ent={stats.optimization.entropy:.2f}"
        )

        if tb is not None:
            tb.log_episode(
                global_ep,
                stats,
                fame=result.fame,
                reward_breakdown=result.reward_breakdown,
            )

        if args.checkpoint_every > 0 and global_ep % args.checkpoint_every == 0:
            _save_episode_checkpoint(global_ep)
            last_saved_ep = global_ep

        if stop_requested is not None and stop_requested():
            if global_ep > last_saved_ep:
                checkpoint_path = _save_episode_checkpoint(global_ep)
                print(f"SIGTERM flush checkpoint: {checkpoint_path}", flush=True)
            else:
                print(
                    f"SIGTERM received at episode {global_ep} (already checkpointed) — exiting cleanly.",
                    flush=True,
                )
            return 143

    if not args.no_final_checkpoint:
        final_ep = resume_episode_offset + args.episodes
        final_path = checkpoint_dir / "policy_final.pt"
        policy.save_checkpoint(
            final_path,
            metadata={
                "episode": final_ep,
                "seed": _episode_seed(args, final_ep - 1),
                "timestamp": datetime.now(UTC).isoformat(),
            },
            reward_config=reward_config,
        )
        print(f"Final checkpoint: {final_path}")

    print(f"Metrics log: {metrics_path}")
    return 0


# ---------------------------------------------------------------------------
# PPO native training loop
# ---------------------------------------------------------------------------


def _train_ppo_native(
    args: argparse.Namespace,
    policy: Any,
    reward_config: Any,
    checkpoint_dir: Path,
    metrics_path: Path,
    tb: _TBWriter | None = None,
    resume_episode_offset: int = 0,
    resume_reward_normalizer_state: dict[str, Any] | None = None,
    stop_requested: Callable[[], bool] | None = None,
) -> int:
    """Native PPO training: collect batch of episodes, compute GAE, optimize, repeat."""
    from mage_knight_sdk.sim.rl.native_rl_runner import EpisodeTrainingStats, run_native_rl_game_ppo
    from mage_knight_sdk.sim.rl.policy_gradient import OptimizationStats, Transition, compute_gae

    episode_num = 0
    last_saved_ep = resume_episode_offset
    stop_requested = _resolve_stop_requested(stop_requested)
    reward_normalizer = (
        RunningMeanStd() if getattr(args, "reward_norm", "none") == "rms" else None
    )
    if reward_normalizer is not None and resume_reward_normalizer_state is not None:
        reward_normalizer.load_state_dict(resume_reward_normalizer_state)
    scenario_id = str(getattr(args, "scenario_id", DEFAULT_SCENARIO_ID))
    enabled_expansions = _resolve_expansions(getattr(args, "expansions", None))

    def _save_episode_checkpoint(ep: int) -> Path:
        checkpoint_path = checkpoint_dir / f"policy_ep_{ep:06d}.pt"
        policy.save_checkpoint(
            checkpoint_path,
            metadata={
                "episode": ep,
                "seed": _episode_seed(args, ep - 1),
                "timestamp": datetime.now(UTC).isoformat(),
            },
            reward_normalizer_state=(
                reward_normalizer.state_dict() if reward_normalizer is not None else None
            ),
            reward_config=reward_config,
        )
        return checkpoint_path

    while episode_num < args.episodes:
        batch_size = min(args.batch_episodes, args.episodes - episode_num)

        # Collect batch_size episodes
        episodes_data: list[list[Any]] = []
        batch_terminated: list[bool] = []
        batch_stats: list[EpisodeTrainingStats] = []
        batch_results: list[Any] = []
        batch_discarded: list[bool] = []

        for i in range(batch_size):
            seed = _episode_seed(args, resume_episode_offset + episode_num + i)
            hero = resolve_hero(args.hero, seed)

            result, transitions, terminated = run_native_rl_game_ppo(
                seed=seed,
                hero=hero,
                policy=policy,
                reward_config=reward_config,
                max_steps=args.max_steps,
                scenario_id=scenario_id,
                enabled_expansions=enabled_expansions,
            )

            if result.outcome == "engine_error" or not transitions:
                print(f"  seed={seed} hero={hero} ERROR: {result.reason}", file=sys.stderr)
                # Still count toward episode_num to avoid infinite loop
                batch_stats.append(EpisodeTrainingStats(
                    outcome=result.outcome,
                    steps=result.steps,
                    total_reward=0.0,
                    optimization=OptimizationStats(
                        loss=0.0, total_reward=0.0, mean_reward=0.0,
                        entropy=0.0, action_count=0,
                    ),
                    scenario_triggered=result.scenario_end_triggered,
                ))
                batch_results.append(result)
                batch_discarded.append(True)
                continue

            episode_total_reward = sum(t.reward for t in transitions)
            episodes_data.append(transitions)
            batch_terminated.append(terminated)
            batch_stats.append(EpisodeTrainingStats(
                outcome=result.outcome,
                steps=result.steps,
                total_reward=episode_total_reward,
                optimization=OptimizationStats(
                    loss=0.0, total_reward=episode_total_reward,
                    mean_reward=episode_total_reward / max(len(transitions), 1),
                    entropy=0.0, action_count=len(transitions),
                ),
                scenario_triggered=result.scenario_end_triggered,
            ))
            batch_results.append(result)
            batch_discarded.append(False)

        # PPO optimization
        if episodes_data:
            if reward_normalizer is not None:
                # Opt-in RMS reward scaling for GAE computation (keep raw rewards for logging)
                all_raw_rewards = [t.reward for ep in episodes_data for t in ep]
                reward_normalizer.update(all_raw_rewards)
                gae_episodes: list[list[Any]] = []
                for ep in episodes_data:
                    raw_rewards = [t.reward for t in ep]
                    norm_rewards = reward_normalizer.normalize(raw_rewards)
                    gae_episodes.append([
                        Transition(
                            encoded_step=t.encoded_step,
                            action_index=t.action_index,
                            log_prob=t.log_prob,
                            value=t.value,
                            reward=nr,
                            bootstrap_value=t.bootstrap_value,
                        )
                        for t, nr in zip(ep, norm_rewards)
                    ])
            else:
                gae_episodes = episodes_data

            transitions_flat, advantages, returns = compute_gae(
                gae_episodes, args.gamma, args.gae_lambda,
                terminated=batch_terminated,
            )

            # LR decay
            if getattr(args, "lr_decay", False):
                progress_remaining = 1.0 - (resume_episode_offset + episode_num) / (resume_episode_offset + args.episodes)
                policy.update_learning_rate(
                    progress_remaining,
                    min_lr_ratio=float(getattr(args, "min_lr_ratio", 0.0)),
                    schedule=str(getattr(args, "lr_schedule", "linear")),
                )

            opt_stats = policy.optimize_ppo(
                transitions_flat, advantages, returns,
                clip_epsilon=args.clip_epsilon,
                ppo_epochs=args.ppo_epochs,
                max_grad_norm=args.max_grad_norm,
                mini_batch_size=args.mini_batch_size,
                target_kl=getattr(args, "target_kl", None),
                entropy_floor=getattr(args, "entropy_floor", 0.0),
            )
        else:
            opt_stats = OptimizationStats(
                loss=0.0, total_reward=0.0, mean_reward=0.0,
                entropy=0.0, action_count=0,
            )

        # Log each episode in the batch
        for i, stats in enumerate(batch_stats):
            global_ep = resume_episode_offset + episode_num + i + 1
            seed = _episode_seed(args, global_ep - 1)
            ep_result = batch_results[i]
            is_discarded = batch_discarded[i]
            reward_breakdown = None if is_discarded else ep_result.reward_breakdown
            tiles_explored = 0 if is_discarded else ep_result.tiles_explored
            normalized_terminal_fame = (
                0.0
                if reward_breakdown is None
                else (
                    reward_normalizer.normalize_component(reward_breakdown.terminal_fame)
                    if reward_normalizer is not None
                    else reward_breakdown.terminal_fame
                )
            )

            logged_stats = _with_opt(stats, opt_stats)
            _append_metrics_log(
                path=metrics_path,
                episode=global_ep - 1,
                seed=seed,
                stats=logged_stats,
                fame=ep_result.fame,
                tiles_explored=tiles_explored,
                reward_breakdown=reward_breakdown,
                normalized_terminal_fame=normalized_terminal_fame,
                scenario_id=scenario_id,
            )

            print(
                f"ep={global_ep:04d} steps={stats.steps:<4} "
                f"R={stats.total_reward:>7.1f}  fame={ep_result.fame:<3} "
                f"ent={opt_stats.entropy:.2f}"
            )

            if tb is not None:
                tb.log_episode(
                    global_ep,
                    logged_stats,
                    fame=ep_result.fame,
                    reward_breakdown=reward_breakdown,
                    normalized_terminal_fame=normalized_terminal_fame,
                )

        # Log explained variance for the batch
        if tb is not None and episodes_data:
            batch_values = [t.value for t in transitions_flat]
            tb.log_explained_variance(
                resume_episode_offset + episode_num + len(batch_stats),
                returns, batch_values,
            )

        episode_num += len(batch_stats)

        # Checkpoint
        global_ep_end = resume_episode_offset + episode_num
        if args.checkpoint_every > 0 and global_ep_end % args.checkpoint_every < len(batch_stats):
            _save_episode_checkpoint(global_ep_end)
            last_saved_ep = global_ep_end

        if stop_requested is not None and stop_requested():
            if global_ep_end > last_saved_ep:
                checkpoint_path = _save_episode_checkpoint(global_ep_end)
                print(f"SIGTERM flush checkpoint: {checkpoint_path}", flush=True)
            else:
                print(
                    f"SIGTERM received at episode {global_ep_end} (already checkpointed) — exiting cleanly.",
                    flush=True,
                )
            return 143

    if not args.no_final_checkpoint:
        final_ep = resume_episode_offset + args.episodes
        final_path = checkpoint_dir / "policy_final.pt"
        policy.save_checkpoint(
            final_path,
            metadata={
                "episode": final_ep,
                "seed": _episode_seed(args, final_ep - 1),
                "timestamp": datetime.now(UTC).isoformat(),
            },
            reward_normalizer_state=(
                reward_normalizer.state_dict() if reward_normalizer is not None else None
            ),
            reward_config=reward_config,
        )
        print(f"Final checkpoint: {final_path}")

    print(f"Metrics log: {metrics_path}")
    return 0


# ---------------------------------------------------------------------------
# Curriculum training loop (VecEnv-based PPO)
# ---------------------------------------------------------------------------


def _train_curriculum(
    args: argparse.Namespace,
    policy: Any,
    checkpoint_dir: Path,
    metrics_path: Path,
    tb: _TBWriter | None = None,
    resume_episode_offset: int = 0,
    resume_reward_normalizer_state: dict[str, Any] | None = None,
    resolved_schedule: Any | None = None,
    resume_curriculum_state: dict[str, int] | None = None,
    stop_requested: Callable[[], bool] | None = None,
) -> int:
    """Train with curriculum learning: iterate phases using fixed-horizon CSR PPO."""
    from mk_python import PyVecEnv

    from mage_knight_sdk.sim.rl.curriculum import CURRICULA
    from mage_knight_sdk.sim.rl.native_rl_runner import EpisodeTrainingStats
    from mage_knight_sdk.sim.rl.policy_gradient import OptimizationStats
    from mage_knight_sdk.sim.rl.vec_env_runner import (
        EpisodeTracker,
        collect_fixed_horizon_rollout,
        compute_gae_matrix,
    )

    schedule = (
        resolved_schedule
        if resolved_schedule is not None
        else CURRICULA[args.curriculum]()
    )
    global_ep = resume_episode_offset
    last_saved_ep = resume_episode_offset
    has_unsaved_updates = False
    stop_requested = _resolve_stop_requested(stop_requested)
    reward_normalizer = (
        RunningMeanStd() if getattr(args, "reward_norm", "none") == "rms" else None
    )
    if reward_normalizer is not None and resume_reward_normalizer_state is not None:
        reward_normalizer.load_state_dict(resume_reward_normalizer_state)
    hero = _resolve_curriculum_hero(schedule, args.hero)
    rollout_steps = int(getattr(args, "rollout_steps", DEFAULT_ROLLOUT_STEPS))
    num_envs_arg = getattr(args, "num_envs", None)
    num_envs = int(num_envs_arg) if num_envs_arg is not None else int(args.batch_episodes)
    scenario_id = str(getattr(args, "scenario_id", DEFAULT_SCENARIO_ID))
    enabled_expansions = _resolve_expansions(getattr(args, "expansions", None))

    schedule_total_episodes = sum(p.episodes for p in schedule.phases)
    schedule_phase_names = [p.name for p in schedule.phases]
    if resume_curriculum_state is not None:
        resume_phase_index = resume_curriculum_state["phase_index"]
        resume_phase_episodes_done = resume_curriculum_state["phase_episodes_done"]
        saved_lr_total = resume_curriculum_state.get("lr_total_episodes")
        resumed_effective_ep = _curriculum_effective_episodes(
            schedule,
            resume_phase_index,
            resume_phase_episodes_done,
        )
        remaining_scheduled_episodes = max(0, schedule_total_episodes - resumed_effective_ep)
        if "lr_completed_episodes" in resume_curriculum_state:
            lr_completed_base = resume_curriculum_state["lr_completed_episodes"]
        elif saved_lr_total is not None:
            # WHY: Pre-PR curriculum checkpoints lack lr_completed_episodes; bounding the
            # inferred legacy offset by (resume_episode_offset - resumed_effective_ep) avoids
            # inflating progress when resuming with a shorter --episodes override while still
            # preserving true legacy-resume offsets.
            inferred_legacy_offset = min(
                max(0, saved_lr_total - schedule_total_episodes),
                max(0, resume_episode_offset - resumed_effective_ep),
            )
            lr_completed_base = inferred_legacy_offset + resumed_effective_ep
        else:
            lr_completed_base = resumed_effective_ep
        lr_total_episodes = max(
            saved_lr_total if saved_lr_total is not None else 0,
            lr_completed_base + remaining_scheduled_episodes,
        )
    else:
        resume_phase_index = 0
        resume_phase_episodes_done = 0
        lr_completed_base = resume_episode_offset
        lr_total_episodes = lr_completed_base + schedule_total_episodes

    ran_any_phase = False
    last_phase_idx = 0
    last_phase_name = ""
    last_phase_episodes_done = 0
    last_reward_config = schedule.phases[-1].reward_config if schedule.phases else None

    for phase_idx, phase in enumerate(schedule.phases):
        if phase_idx < resume_phase_index:
            continue
        phase_start_done = (
            resume_phase_episodes_done if phase_idx == resume_phase_index else 0
        )
        phase_episodes_done = phase_start_done
        if phase_episodes_done >= phase.episodes:
            continue
        if stop_requested is not None and stop_requested():
            print(
                f"SIGTERM received before phase {phase.name} at episode {global_ep} — exiting cleanly.",
                flush=True,
            )
            return 143
        phase_remaining_budget = max(0, phase.episodes - phase_start_done)

        def _save_phase_episode_checkpoint() -> Path:
            nonlocal last_saved_ep, has_unsaved_updates
            cp_path = checkpoint_dir / f"policy_ep_{global_ep:06d}.pt"
            ckpt_lr_completed = lr_completed_base + min(
                max(0, phase_episodes_done - phase_start_done),
                phase_remaining_budget,
            )
            policy.save_checkpoint(
                cp_path,
                metadata={
                    "episode": global_ep,
                    "phase": phase.name,
                    "phase_index": phase_idx,
                    "phase_episodes_done": phase_episodes_done,
                    "lr_completed_episodes": ckpt_lr_completed,
                    "lr_total_episodes": lr_total_episodes,
                    "curriculum_phase_names": schedule_phase_names,
                    "timestamp": datetime.now(UTC).isoformat(),
                },
                reward_normalizer_state=(
                    reward_normalizer.state_dict() if reward_normalizer is not None else None
                ),
                reward_config=phase.reward_config,
            )
            last_saved_ep = global_ep
            has_unsaved_updates = False
            return cp_path

        ran_any_phase = True
        phase_scenario_id = phase.scenario_id if phase.scenario_id is not None else scenario_id
        phase_expansions = _merge_expansions(phase.enabled_expansions, enabled_expansions)

        full_game_overrides: list[str] = []
        if phase.scenario.kind == "full_game":
            if phase.scenario.params.get("starting_level") is not None:
                full_game_overrides.append(
                    f"starting_level={phase.scenario.params['starting_level']}"
                )
            if phase.scenario.params.get("higher_level_influence_per_level") is not None:
                full_game_overrides.append(
                    f"inf_per_level={phase.scenario.params['higher_level_influence_per_level']}"
                )
            if phase.scenario.params.get("city_levels") is not None:
                full_game_overrides.append(
                    f"city_levels={phase.scenario.params['city_levels']}"
                )
        override_suffix = f" [{', '.join(full_game_overrides)}]" if full_game_overrides else ""
        print(f"\n{'=' * 88}")
        print(f"Phase {phase_idx + 1}/{len(schedule.phases)}: {phase.name}")
        print(
            f"  Scenario: {phase.scenario.kind} ({phase_scenario_id}){override_suffix} | "
            f"Envs: {num_envs} × T={rollout_steps} | "
            f"Episodes: {phase_episodes_done}/{phase.episodes} | Max steps: {phase.max_steps}"
        )
        print(
            "  Rewards: "
            f"fame_scale={phase.reward_config.fame_delta_scale} "
            f"game_score_scale={phase.reward_config.game_score_delta_scale} "
            f"objective_scale={phase.reward_config.objective_score_delta_scale} "
            f"step_penalty={phase.reward_config.step_penalty} "
            f"end_bonus={phase.reward_config.terminal_end_bonus} "
            f"terminal_fame_scale={phase.reward_config.terminal_fame_scale}"
        )
        print(
            "  Early zero-fame cutoff: "
            f"{phase.resolve_early_term_fame_step(args.early_term_fame_step)}"
        )
        print(f"{'=' * 88}")

        scenario_json = phase.scenario.to_rust_json()
        vec_env = PyVecEnv(
            num_envs=num_envs,
            base_seed=args.seed + global_ep,
            hero=hero,
            max_steps=phase.max_steps,
            scenario=scenario_json,
            combat_oracle=args.combat_oracle,
            commerce_oracle=args.commerce_oracle,
            early_term_fame_step=phase.resolve_early_term_fame_step(
                args.early_term_fame_step,
            ),
            scenario_id=phase_scenario_id,
            enabled_expansions=phase_expansions,
            encoder_version=2,
        )

        tracker = EpisodeTracker()

        while phase_episodes_done < phase.episodes:
            prev_global_ep = global_ep
            rollout_t0 = time.perf_counter()
            result = collect_fixed_horizon_rollout(
                vec_env,
                policy,
                phase.reward_config,
                rollout_steps=rollout_steps,
                tracker=tracker,
                gamma_intra=policy.config.gamma_intra,
            )
            rollout_s = time.perf_counter() - rollout_t0

            for failed_meta in result.failed_episode_metas:
                global_ep += 1
                phase_episodes_done += 1
                failure_stats = EpisodeTrainingStats(
                    outcome="engine_error",
                    steps=failed_meta.steps or len(failed_meta.action_indices),
                    total_reward=0.0,
                    optimization=OptimizationStats(
                        loss=0.0,
                        total_reward=0.0,
                        mean_reward=0.0,
                        entropy=0.0,
                        action_count=0,
                    ),
                )
                _append_metrics_log(
                    path=metrics_path,
                    episode=global_ep - 1,
                    seed=failed_meta.seed,
                    stats=failure_stats,
                    phase_name=phase.name,
                    phase_index=phase_idx,
                    termination_cause=failed_meta.termination_cause,
                    hero=failed_meta.hero or None,
                    cities_conquered=failed_meta.cities_conquered,
                )

            rollout_batch = result.batch
            valid_mask = rollout_batch.valid_mask
            returns: np.ndarray | None = None
            if bool(valid_mask.any()):
                if reward_normalizer is not None:
                    valid_raw_rewards = rollout_batch.rewards[valid_mask]
                    reward_normalizer.update(valid_raw_rewards.tolist())
                    scale = reward_normalizer.normalize_component(1.0)
                    gae_rewards: np.ndarray | None = (
                        rollout_batch.rewards.astype(np.float64) * scale
                    ).astype(np.float32)
                else:
                    gae_rewards = None

                advantages, returns = compute_gae_matrix(
                    rollout_batch,
                    policy.config.gamma,
                    args.gae_lambda,
                    rewards=gae_rewards,
                    gamma_intra=policy.config.gamma_intra,
                )

                # Monotonic LR decay anchored to scheduled phase budgets so earlier-phase
                # rollout overshoot cannot exhaust LR before later phases finish, and
                # completed work stays preserved across --episodes overrides on resume.
                if getattr(args, "lr_decay", False):
                    lr_completed_episodes = lr_completed_base + min(
                        max(0, phase_episodes_done - phase_start_done),
                        phase_remaining_budget,
                    )
                    progress_remaining = 1.0 - lr_completed_episodes / max(lr_total_episodes, 1)
                    policy.update_learning_rate(
                        progress_remaining,
                        min_lr_ratio=float(getattr(args, "min_lr_ratio", 0.0)),
                        schedule=str(getattr(args, "lr_schedule", "linear")),
                    )

                ppo_t0 = time.perf_counter()
                opt_stats = policy.optimize_ppo_batch(
                    rollout_batch,
                    advantages=advantages,
                    returns=returns,
                    clip_epsilon=args.clip_epsilon,
                    ppo_epochs=args.ppo_epochs,
                    max_grad_norm=args.max_grad_norm,
                    mini_batch_size=args.mini_batch_size,
                    target_kl=getattr(args, "target_kl", None),
                    entropy_floor=getattr(args, "entropy_floor", 0.0),
                )
                ppo_s = time.perf_counter() - ppo_t0
                has_unsaved_updates = True
            else:
                ppo_s = 0.0
                opt_stats = OptimizationStats(
                    loss=0.0, total_reward=0.0, mean_reward=0.0,
                    entropy=0.0, action_count=0,
                )

            # Log each completed episode from this rollout horizon
            for meta in result.episode_metas:
                global_ep += 1
                phase_episodes_done += 1
                total_reward = meta.total_reward
                steps = meta.steps or len(meta.action_indices)

                stats = EpisodeTrainingStats(
                    outcome="ended" if not meta.truncated else "max_steps",
                    steps=steps,
                    total_reward=total_reward,
                    optimization=opt_stats,
                    scenario_triggered=meta.scenario_end_triggered,
                )

                norm_term_fame = (
                    reward_normalizer.normalize_component(meta.reward_breakdown.terminal_fame)
                    if reward_normalizer is not None
                    else meta.reward_breakdown.terminal_fame
                )
                _append_metrics_log(
                    path=metrics_path, episode=global_ep - 1,
                    seed=meta.seed, stats=stats, fame=meta.total_fame_delta,
                    tiles_explored=meta.tiles_explored,
                    phase_name=phase.name, phase_index=phase_idx,
                    reward_breakdown=meta.reward_breakdown,
                    game_score=meta.game_score,
                    achievement_breakdown=meta.achievement_breakdown,
                    termination_cause=meta.termination_cause,
                    normalized_terminal_fame=norm_term_fame,
                    hero=meta.hero or None,
                    cities_conquered=meta.cities_conquered,
                    scenario_id=phase_scenario_id,
                )

                if tb is not None:
                    tb.log_episode(
                        global_ep,
                        stats,
                        fame=meta.total_fame_delta,
                        game_score=meta.game_score,
                        reward_breakdown=meta.reward_breakdown,
                        normalized_terminal_fame=norm_term_fame,
                        cities_conquered=meta.cities_conquered,
                    )
                    wounds_per_combat = (
                        meta.total_wounds / meta.combats_entered
                        if meta.combats_entered > 0 else 0.0
                    )
                    tb.log_wound_metrics(
                        global_ep,
                        total_wounds=float(meta.total_wounds),
                        turns_resting=float(meta.turns_resting),
                        wounds_per_combat=wounds_per_combat,
                    )
                    tb.log_achievement_score(global_ep, meta.total_achievement_delta)
                    if meta.achievement_breakdown is not None:
                        tb.log_achievement_breakdown(global_ep, meta.achievement_breakdown)

                bd = meta.reward_breakdown
                tiles = meta.tiles_explored
                explore_fame = tiles * _fame_per_tile_explored(phase_scenario_id)
                combat_fame = max(0, meta.total_fame_delta - explore_fame)
                cities_str = (
                    f"  cities={meta.cities_conquered}"
                    if phase_scenario_id == "solo_conquest" or meta.cities_conquered > 0
                    else ""
                )
                print(
                    f"ep={global_ep:04d} [{phase.name}] steps={steps:<4} "
                    f"R={total_reward:>7.1f}  "
                    f"fame={meta.total_fame_delta:>3}(t{tiles}/c{combat_fame})  "
                    f"score={meta.game_score:>3}{cities_str}  "
                    f"wounds={bd.wound_penalty:>5.1f}  "
                    f"ent={opt_stats.entropy:.2f}"
                )

            # Log explained variance for the rollout batch when episodes advanced
            if tb is not None and returns is not None and result.episode_metas:
                tb.log_explained_variance(
                    global_ep,
                    returns[valid_mask].tolist(),
                    rollout_batch.values[valid_mask].tolist(),
                )
            if tb is not None and global_ep > prev_global_ep:
                tb.log_perf_metrics(
                    global_ep,
                    total_steps=result.total_steps,
                    rollout_s=rollout_s,
                    ppo_s=ppo_s,
                    timings=result.phase_timings,
                )
            if getattr(args, "profile_phases", False):
                pt = result.phase_timings
                effective_rollout_s = pt.total_s if pt is not None and pt.total_s > 0.0 else rollout_s
                iter_s = effective_rollout_s + ppo_s
                sps = (result.total_steps / iter_s) if iter_s > 0.0 else 0.0
                detail = (
                    f" (enc={pt.encode_s * 1000:.0f}ms act={pt.choose_actions_s * 1000:.0f}ms "
                    f"step={pt.step_s * 1000:.0f}ms boot={pt.bootstrap_s * 1000:.0f}ms "
                    f"fv={pt.final_value_s * 1000:.0f}ms rew={pt.reward_loop_s * 1000:.0f}ms "
                    f"rec={pt.record_step_s * 1000:.0f}ms)"
                    if pt is not None
                    else ""
                )
                print(
                    f"[perf ep={global_ep}] {sps:.0f} steps/s | "
                    f"total={iter_s * 1000:.0f}ms rollout={effective_rollout_s * 1000:.0f}ms"
                    f"{detail} ppo={ppo_s * 1000:.0f}ms (epochs={opt_stats.epochs_used})",
                    flush=True,
                )

            # Checkpoint at interval
            if (
                args.checkpoint_every > 0
                and (global_ep // args.checkpoint_every) > (prev_global_ep // args.checkpoint_every)
            ):
                _save_phase_episode_checkpoint()

            if stop_requested is not None and stop_requested():
                if has_unsaved_updates or global_ep > last_saved_ep:
                    cp_path = _save_phase_episode_checkpoint()
                    print(f"SIGTERM flush checkpoint: {cp_path}", flush=True)
                else:
                    print(
                        f"SIGTERM received at episode {global_ep} (already checkpointed) — exiting cleanly.",
                        flush=True,
                    )
                return 143

        # Phase boundary checkpoint
        lr_completed_base += phase_remaining_budget
        cp_path = checkpoint_dir / f"policy_phase_{phase_idx}_{phase.name}.pt"
        policy.save_checkpoint(
            cp_path,
            metadata={
                "episode": global_ep,
                "phase": phase.name,
                "phase_index": phase_idx,
                "phase_episodes_done": phase_episodes_done,
                "lr_completed_episodes": lr_completed_base,
                "lr_total_episodes": lr_total_episodes,
                "curriculum_phase_names": schedule_phase_names,
                "timestamp": datetime.now(UTC).isoformat(),
            },
            reward_normalizer_state=(
                reward_normalizer.state_dict() if reward_normalizer is not None else None
            ),
            reward_config=phase.reward_config,
        )
        last_saved_ep = global_ep
        has_unsaved_updates = False
        print(f"Phase checkpoint: {cp_path}")
        last_phase_idx = phase_idx
        last_phase_name = phase.name
        last_phase_episodes_done = phase_episodes_done
        last_reward_config = phase.reward_config

    if not ran_any_phase:
        print(
            "All curriculum phases already completed at checkpoint "
            f"(episode={global_ep}, phase_index={resume_phase_index}, "
            f"phase_episodes_done={resume_phase_episodes_done}); "
            "pass --init-weights to start a new stage from Phase 0."
        )
    elif not args.no_final_checkpoint:
        final_path = checkpoint_dir / "policy_final.pt"
        policy.save_checkpoint(
            final_path,
            metadata={
                "episode": global_ep,
                "phase": last_phase_name,
                "phase_index": last_phase_idx,
                "phase_episodes_done": last_phase_episodes_done,
                "lr_completed_episodes": lr_completed_base,
                "lr_total_episodes": lr_total_episodes,
                "curriculum_phase_names": schedule_phase_names,
                "timestamp": datetime.now(UTC).isoformat(),
            },
            reward_normalizer_state=(
                reward_normalizer.state_dict() if reward_normalizer is not None else None
            ),
            reward_config=last_reward_config,
        )
        print(f"Final checkpoint: {final_path}")

    print(f"Metrics log: {metrics_path}")
    return 0


# ---------------------------------------------------------------------------
# Helpers
# ---------------------------------------------------------------------------


def _episode_seed(args: argparse.Namespace, zero_based_episode: int) -> int:
    """Return the seed for a 0-based global episode index, respecting --fixed-seed."""
    return args.seed if args.fixed_seed else args.seed + zero_based_episode


def _with_opt(stats: Any, opt: Any) -> Any:
    """Return EpisodeTrainingStats with updated optimization info."""
    from mage_knight_sdk.sim.rl.native_rl_runner import EpisodeTrainingStats
    return EpisodeTrainingStats(
        outcome=stats.outcome,
        steps=stats.steps,
        total_reward=stats.total_reward,
        optimization=opt,
        scenario_triggered=getattr(stats, "scenario_triggered", False),
        achievement_bonus=getattr(stats, "achievement_bonus", 0.0),
    )


def _resolve_run_dir(explicit_dir: str | None, resume_path: str | None) -> Path:
    """Determine the run directory.

    Priority:
    1. Explicit --checkpoint-dir: use as-is.
    2. --resume: derive from the .pt file (if parent is ``checkpoints/``, go one more level up).
    3. Neither: auto-generate ``training/runs/run-YYYYMMDDTHHMMSS``.
    """
    if explicit_dir is not None:
        return Path(explicit_dir)
    if resume_path is not None:
        pt = Path(resume_path).resolve()
        parent = pt.parent
        if parent.name == "checkpoints":
            return parent.parent
        return parent
    stamp = datetime.now(UTC).strftime("%Y%m%dT%H%M%S")
    return Path(f"./training/runs/run-{stamp}")


def _get_git_info() -> dict[str, Any]:
    """Capture git commit, dirty status, and uncommitted file list for reproducibility."""
    info: dict[str, Any] = {}
    try:
        info["commit"] = subprocess.check_output(
            ["git", "rev-parse", "HEAD"], text=True, stderr=subprocess.DEVNULL,
        ).strip()
        info["branch"] = subprocess.check_output(
            ["git", "rev-parse", "--abbrev-ref", "HEAD"],
            text=True,
            stderr=subprocess.DEVNULL,
        ).strip()
        dirty = subprocess.check_output(
            ["git", "status", "--porcelain"], text=True, stderr=subprocess.DEVNULL,
        ).strip()
        info["dirty"] = bool(dirty)
        if dirty:
            info["dirty_files"] = dirty.splitlines()
    except (subprocess.CalledProcessError, FileNotFoundError):
        info["commit"] = "unknown"
        info["dirty"] = False
    return info


def _write_run_manifest(
    checkpoint_dir: Path,
    args: argparse.Namespace,
    policy: Any,
    reward_config: Any,
    curriculum_name: str | None = None,
    curriculum_schedule: Any | None = None,
    reward_overrides: dict[str, float] | None = None,
    init_weights: dict[str, Any] | None = None,
) -> None:
    """Write run_config.json with policy/reward config and CLI args for reproducibility."""
    manifest: dict[str, Any] = {
        "started_at": datetime.now(UTC).isoformat(),
        "git": _get_git_info(),
        "policy_config": asdict(policy.config),
        "reward": None if curriculum_name else asdict(reward_config),
        "cli": vars(args),
    }
    if init_weights is not None:
        manifest["init_weights"] = init_weights
    if curriculum_name:
        from mage_knight_sdk.sim.rl.curriculum import CURRICULA
        schedule = curriculum_schedule
        if schedule is None:
            schedule_fn = CURRICULA.get(curriculum_name)
            schedule = schedule_fn() if schedule_fn is not None else None
        if schedule is not None:
            cli_scenario_id = str(getattr(args, "scenario_id", DEFAULT_SCENARIO_ID))
            cli_expansions = _resolve_expansions(getattr(args, "expansions", None))
            manifest["curriculum"] = {
                "name": curriculum_name,
                "hero": schedule.hero,
                "source": schedule.source,
                "reward_overrides": dict(reward_overrides or {}),
                "phases": [
                    {
                        "name": p.name,
                        "scenario": {"kind": p.scenario.kind, **p.scenario.params},
                        "scenario_id": p.scenario_id if p.scenario_id is not None else cli_scenario_id,
                        "enabled_expansions": _merge_expansions(p.enabled_expansions, cli_expansions),
                        "episodes": p.episodes,
                        "max_steps": p.max_steps,
                        "early_term_fame_step": p.resolve_early_term_fame_step(
                            args.early_term_fame_step,
                        ),
                        "reward_config": asdict(p.reward_config),
                    }
                    for p in schedule.phases
                ],
            }
    path = checkpoint_dir / "run_config.json"
    path.write_text(json.dumps(manifest, indent=2, sort_keys=True), encoding="utf-8")


def _load_rl_components() -> dict[str, Any] | None:
    try:
        from mage_knight_sdk.sim.rl.policy_gradient import (
            PolicyGradientConfig,
            ReinforcePolicy,
        )
        from mage_knight_sdk.sim.rl.rewards import (
            RewardConfig,
            validate_reward_config_for_native,
        )
    except ModuleNotFoundError as error:
        if error.name == "torch":
            print(
                "PyTorch is not installed. Install RL extras first:\n"
                "  python3 -m pip install -e '.[rl]'",
                file=sys.stderr,
            )
            return None
        raise

    return {
        "PolicyGradientConfig": PolicyGradientConfig,
        "ReinforcePolicy": ReinforcePolicy,
        "RewardConfig": RewardConfig,
        "validate_reward_config_for_native": validate_reward_config_for_native,
    }


def _append_metrics_log(
    path: Path,
    episode: int,
    seed: int,
    stats: Any,
    fame: int = 0,
    tiles_explored: int = 0,
    phase_name: str | None = None,
    phase_index: int | None = None,
    reward_breakdown: Any = None,
    game_score: int | None = None,
    achievement_breakdown: dict[str, int] | None = None,
    termination_cause: str | None = None,
    normalized_terminal_fame: float = 0.0,
    hero: str | None = None,
    cities_conquered: int | None = None,
    scenario_id: str = DEFAULT_SCENARIO_ID,
) -> None:
    """Write metrics from EpisodeTrainingStats."""
    explore_fame = tiles_explored * _fame_per_tile_explored(scenario_id)
    combat_fame = max(0, fame - explore_fame)
    record: dict[str, Any] = {
        "episode": episode + 1,
        "seed": seed,
        "fame": fame,
        "tiles_explored": tiles_explored,
        "combat_fame": combat_fame,
        "outcome": stats.outcome,
        "termination_cause": termination_cause or (
            "natural_end" if stats.outcome == "ended" else
            "engine_failure" if stats.outcome == "engine_error" else
            "hard_limit"
        ),
        "steps": stats.steps,
        "reason": None,
        "scenario_triggered": getattr(stats, "scenario_triggered", False),
        "timestamp": datetime.now(UTC).isoformat(),
        "total_reward": stats.total_reward,
        "optimization": {
            "loss": stats.optimization.loss,
            "total_reward": stats.optimization.total_reward,
            "mean_reward": stats.optimization.mean_reward,
            "entropy": stats.optimization.entropy,
            "action_count": stats.optimization.action_count,
            "critic_loss": stats.optimization.critic_loss,
            "epochs_used": getattr(stats.optimization, "epochs_used", 0),
            "approx_kl": getattr(stats.optimization, "approx_kl", 0.0),
            "effective_entropy_coef": getattr(stats.optimization, "effective_entropy_coef", 0.0),
            "clip_fraction": getattr(stats.optimization, "clip_fraction", 0.0),
            "learning_rate": getattr(stats.optimization, "learning_rate", 0.0),
        },
    }
    if hero is not None:
        record["hero"] = hero
    if cities_conquered is not None:
        record["cities_conquered"] = cities_conquered
    if game_score is not None:
        record["game_score"] = game_score
    if achievement_breakdown is not None:
        record["achievement_breakdown"] = achievement_breakdown
    if phase_name is not None:
        record["phase"] = phase_name
        record["phase_index"] = phase_index
    if reward_breakdown is not None:
        record["reward_breakdown"] = {
            "fame": reward_breakdown.fame,
            "wound_penalty": reward_breakdown.wound_penalty,
            "cards_remaining": reward_breakdown.cards_remaining_bonus,
            "new_hex": reward_breakdown.new_hex_bonus,
            "step_penalty": reward_breakdown.step_penalty,
            "terminal": reward_breakdown.terminal_bonus,
            "terminal_fame": reward_breakdown.terminal_fame,
            "terminal_fame_normalized": normalized_terminal_fame,
            "scenario_trigger": reward_breakdown.scenario_trigger_bonus,
            "wasted_move": reward_breakdown.wasted_move_penalty,
            "backtrack": reward_breakdown.backtrack_penalty,
            "wound_shaping": reward_breakdown.wound_shaping,
            "achievement": reward_breakdown.achievement,
            "tile_explore": reward_breakdown.tile_explore,
            "game_score_delta": reward_breakdown.game_score_delta,
            "objective_score_delta": reward_breakdown.objective_score_delta,
        }
    with open(path, "a", encoding="utf-8") as f:
        f.write(json.dumps(record, sort_keys=True) + "\n")


if __name__ == "__main__":
    raise SystemExit(main())
