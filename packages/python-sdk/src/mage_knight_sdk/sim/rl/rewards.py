"""Reward configuration and shared reward accounting for RL training.

Provides the scalar reward parameters, native-runner capability validation,
and a single shared per-episode reward accumulator used by both sequential
(`native_rl_runner`) and vectorized (`vec_env_runner`) collectors.
"""

from __future__ import annotations

from dataclasses import dataclass

from ...termination_codes import (
    TERMINATION_EARLY_ZERO_FAME,
    TERMINATION_ENGINE_FAILURE,
    TERMINATION_HARD_LIMIT,
    TERMINATION_NATURAL_END,
)

UNSUPPORTED_NATIVE_REWARD_FIELDS: tuple[str, ...] = (
    "wasted_move_penalty",
    "backtrack_penalty",
    "achievement_reward_scale",
    "game_score_delta_scale",
    "objective_score_delta_scale",
)


@dataclass(frozen=True)
class RewardConfig:
    fame_delta_scale: float = 1.0
    step_penalty: float = 0.0
    terminal_end_bonus: float = 0.0
    terminal_fame_scale: float = 0.0
    terminal_max_steps_penalty: float = -0.5
    terminal_failure_penalty: float = -1.0
    scenario_trigger_bonus: float = 0.0
    new_hex_bonus: float = 0.0
    wound_penalty: float = 0.0
    cards_remaining_bonus: float = 0.0
    wasted_move_penalty: float = 0.0
    backtrack_penalty: float = 0.0
    wound_shaping_k: float = 0.0
    achievement_reward_scale: float = 0.0
    tile_explore_bonus: float = 0.0  # Progressive tile bonus: Nth tile = N * this value (0 = disabled)
    game_score_delta_scale: float = 0.0
    objective_score_delta_scale: float = 0.0


@dataclass(frozen=True)
class RewardBreakdown:
    """Per-component reward totals for a completed episode."""

    fame: float = 0.0
    wound_penalty: float = 0.0
    cards_remaining_bonus: float = 0.0
    new_hex_bonus: float = 0.0
    step_penalty: float = 0.0
    terminal_bonus: float = 0.0
    terminal_fame: float = 0.0
    scenario_trigger_bonus: float = 0.0
    wasted_move_penalty: float = 0.0
    backtrack_penalty: float = 0.0
    wound_shaping: float = 0.0
    achievement: float = 0.0
    tile_explore: float = 0.0
    game_score_delta: float = 0.0
    objective_score_delta: float = 0.0


@dataclass(frozen=True)
class StepRewardSignals:
    """Per-step environment signals consumed by ``EpisodeRewardAccumulator``."""

    fame_delta: int = 0
    new_hexes: int = 0
    wound_delta: int = 0
    wasted_move_points: int = 0
    backtrack_moves: int = 0
    full_deck_wound_count: int = 0
    full_deck_card_count: int = 0
    achievement_delta: int = 0
    new_tiles: int = 0
    scenario_end_triggered: bool = False
    game_score_delta: int = 0
    objective_score_delta: int = 0


def validate_reward_config_for_native(reward_config: RewardConfig) -> None:
    """Reject reward terms that require signals only exposed by ``PyVecEnv``."""
    unsupported = [
        field_name
        for field_name in UNSUPPORTED_NATIVE_REWARD_FIELDS
        if getattr(reward_config, field_name) != 0.0
    ]
    if unsupported:
        details = ", ".join(
            f"{name} (--{name.replace('_', '-')})={getattr(reward_config, name)}"
            for name in unsupported
        )
        raise ValueError(
            "Unsupported reward setting(s) for sequential native runner "
            f"(requires vectorized PyVecEnv / --curriculum): {details}"
        )


@dataclass
class EpisodeRewardAccumulator:
    """Mutable per-episode reward state and component breakdown accumulator."""

    fame: float = 0.0
    wound_penalty: float = 0.0
    cards_remaining_bonus: float = 0.0
    new_hex_bonus: float = 0.0
    step_penalty: float = 0.0
    terminal_bonus: float = 0.0
    terminal_fame: float = 0.0
    scenario_trigger_bonus: float = 0.0
    wasted_move_penalty: float = 0.0
    backtrack_penalty: float = 0.0
    wound_shaping: float = 0.0
    achievement: float = 0.0
    tile_explore: float = 0.0
    game_score_delta: float = 0.0
    objective_score_delta: float = 0.0
    prev_wound_potential: float = 0.0
    scenario_end_triggered: bool = False
    tiles_explored: int = 0
    total_fame_delta: int = 0
    total_achievement_delta: int = 0
    total_game_score_delta: int = 0
    total_objective_score_delta: int = 0
    total_wounds: int = 0

    def record_step(
        self,
        reward_config: RewardConfig,
        gamma: float,
        signals: StepRewardSignals,
    ) -> float:
        """Compute and accumulate one step's shaped reward."""
        fame_reward = reward_config.fame_delta_scale * float(signals.fame_delta)
        step_pen = reward_config.step_penalty
        reward = fame_reward + step_pen

        self.fame += fame_reward
        self.step_penalty += step_pen
        self.total_fame_delta += int(signals.fame_delta)

        if signals.new_hexes > 0 and reward_config.new_hex_bonus != 0.0:
            hex_bonus = reward_config.new_hex_bonus * float(signals.new_hexes)
            reward += hex_bonus
            self.new_hex_bonus += hex_bonus

        # Intentional net hand-wound tracking (gains and healing/discards) so
        # cycling an existing wound out of and back into hand stays net-zero.
        if signals.wound_delta != 0:
            self.total_wounds += int(signals.wound_delta)
            if reward_config.wound_penalty != 0.0:
                wound_pen = reward_config.wound_penalty * float(signals.wound_delta)
                reward += wound_pen
                self.wound_penalty += wound_pen

        wasted = int(signals.wasted_move_points)
        if wasted > 0 and reward_config.wasted_move_penalty != 0.0:
            wasted_pen = reward_config.wasted_move_penalty * float(wasted * wasted)
            reward += wasted_pen
            self.wasted_move_penalty += wasted_pen

        if signals.backtrack_moves > 0 and reward_config.backtrack_penalty != 0.0:
            bt_pen = reward_config.backtrack_penalty
            reward += bt_pen
            self.backtrack_penalty += bt_pen

        if reward_config.wound_shaping_k != 0.0:
            tc = max(int(signals.full_deck_card_count), 1)
            ratio = int(signals.full_deck_wound_count) / tc
            phi_new = -reward_config.wound_shaping_k * (ratio * ratio)
            shaping = gamma * phi_new - self.prev_wound_potential
            reward += shaping
            self.wound_shaping += shaping
            self.prev_wound_potential = phi_new

        ach_delta = int(signals.achievement_delta)
        if ach_delta != 0:
            self.total_achievement_delta += ach_delta
            if reward_config.achievement_reward_scale != 0.0:
                ach_reward = reward_config.achievement_reward_scale * float(ach_delta)
                reward += ach_reward
                self.achievement += ach_reward

        if signals.new_tiles > 0:
            tiles_before = self.tiles_explored
            self.tiles_explored += int(signals.new_tiles)
            if reward_config.tile_explore_bonus != 0.0:
                tile_reward = reward_config.tile_explore_bonus * float(
                    sum(range(tiles_before + 1, self.tiles_explored + 1))
                )
                reward += tile_reward
                self.tile_explore += tile_reward

        if signals.scenario_end_triggered and not self.scenario_end_triggered:
            scenario_reward = reward_config.scenario_trigger_bonus
            reward += scenario_reward
            self.scenario_trigger_bonus += scenario_reward
            self.scenario_end_triggered = True

        gs_delta = int(signals.game_score_delta)
        if gs_delta != 0:
            self.total_game_score_delta += gs_delta
            if reward_config.game_score_delta_scale != 0.0:
                gs_reward = reward_config.game_score_delta_scale * float(gs_delta)
                reward += gs_reward
                self.game_score_delta += gs_reward

        obj_delta = int(signals.objective_score_delta)
        if obj_delta != 0:
            self.total_objective_score_delta += obj_delta
            if reward_config.objective_score_delta_scale != 0.0:
                obj_reward = reward_config.objective_score_delta_scale * float(obj_delta)
                reward += obj_reward
                self.objective_score_delta += obj_reward

        return reward

    def record_terminal(
        self,
        reward_config: RewardConfig,
        termination_cause: str,
        final_fame: int,
        non_wound_hand_size: int,
    ) -> float:
        """Compute and accumulate terminal reward terms for a finished episode."""
        if termination_cause == TERMINATION_NATURAL_END:
            terminal_base = reward_config.terminal_end_bonus
            terminal_fame = reward_config.terminal_fame_scale * float(final_fame)
            cards_bonus = (
                reward_config.cards_remaining_bonus * float(non_wound_hand_size)
                if reward_config.cards_remaining_bonus != 0.0
                else 0.0
            )
        elif termination_cause == TERMINATION_HARD_LIMIT:
            terminal_base = reward_config.terminal_max_steps_penalty
            terminal_fame = 0.0
            cards_bonus = (
                reward_config.cards_remaining_bonus * float(non_wound_hand_size)
                if reward_config.cards_remaining_bonus != 0.0
                else 0.0
            )
        elif termination_cause == TERMINATION_EARLY_ZERO_FAME:
            terminal_base = 0.0
            terminal_fame = 0.0
            cards_bonus = (
                reward_config.cards_remaining_bonus * float(non_wound_hand_size)
                if reward_config.cards_remaining_bonus != 0.0
                else 0.0
            )
        elif termination_cause == TERMINATION_ENGINE_FAILURE:
            terminal_base = reward_config.terminal_failure_penalty
            terminal_fame = 0.0
            cards_bonus = 0.0
        else:
            raise ValueError(f"unknown termination cause: {termination_cause!r}")

        self.terminal_bonus += terminal_base
        self.terminal_fame += terminal_fame
        self.cards_remaining_bonus += cards_bonus
        return terminal_base + terminal_fame + cards_bonus

    def breakdown(self) -> RewardBreakdown:
        """Return an immutable snapshot of accumulated per-component rewards."""
        return RewardBreakdown(
            fame=self.fame,
            wound_penalty=self.wound_penalty,
            cards_remaining_bonus=self.cards_remaining_bonus,
            new_hex_bonus=self.new_hex_bonus,
            step_penalty=self.step_penalty,
            terminal_bonus=self.terminal_bonus,
            terminal_fame=self.terminal_fame,
            scenario_trigger_bonus=self.scenario_trigger_bonus,
            wasted_move_penalty=self.wasted_move_penalty,
            backtrack_penalty=self.backtrack_penalty,
            wound_shaping=self.wound_shaping,
            achievement=self.achievement,
            tile_explore=self.tile_explore,
            game_score_delta=self.game_score_delta,
            objective_score_delta=self.objective_score_delta,
        )

    def reset(self) -> None:
        """Clear all accumulated per-episode totals."""
        self.fame = 0.0
        self.wound_penalty = 0.0
        self.cards_remaining_bonus = 0.0
        self.new_hex_bonus = 0.0
        self.step_penalty = 0.0
        self.terminal_bonus = 0.0
        self.terminal_fame = 0.0
        self.scenario_trigger_bonus = 0.0
        self.wasted_move_penalty = 0.0
        self.backtrack_penalty = 0.0
        self.wound_shaping = 0.0
        self.achievement = 0.0
        self.tile_explore = 0.0
        self.game_score_delta = 0.0
        self.objective_score_delta = 0.0
        self.prev_wound_potential = 0.0
        self.scenario_end_triggered = False
        self.tiles_explored = 0
        self.total_fame_delta = 0
        self.total_achievement_delta = 0
        self.total_game_score_delta = 0
        self.total_objective_score_delta = 0
        self.total_wounds = 0
