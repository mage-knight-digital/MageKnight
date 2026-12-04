"""Reward configuration and shared episode reward calculation for RL training.

Both sequential (`native_rl_runner`) and vectorized (`vec_env_runner`)
collectors compute per-step and terminal rewards through `EpisodeRewardTracker`
so shared reward terms behave identically.
"""

from __future__ import annotations

from dataclasses import dataclass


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


@dataclass(frozen=True)
class StepRewardSignals:
    """Per-step signals needed to compute shaped step rewards."""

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


@dataclass(frozen=True)
class TerminalRewardSignals:
    """End-of-episode signals needed to compute terminal rewards."""

    final_fame: int = 0
    non_wound_hand_size: int = 0
    is_truncated: bool = False
    is_hard_limit: bool = False


SEQUENTIAL_UNSUPPORTED_REWARD_FIELDS: tuple[str, ...] = (
    "wasted_move_penalty",
    "backtrack_penalty",
    "achievement_reward_scale",
)


def unsupported_sequential_reward_fields(reward_config: RewardConfig) -> list[str]:
    """Return configured reward fields unavailable in sequential GameEngine mode."""
    return [
        field_name
        for field_name in SEQUENTIAL_UNSUPPORTED_REWARD_FIELDS
        if getattr(reward_config, field_name) != 0.0
    ]


def validate_sequential_reward_config(reward_config: RewardConfig) -> None:
    """Reject reward terms that require PyVecEnv-only signals."""
    unsupported = unsupported_sequential_reward_fields(reward_config)
    if unsupported:
        names = ", ".join(unsupported)
        raise ValueError(
            f"Sequential runner does not support non-zero {names}; "
            "use a curriculum/VecEnv run or set these terms to 0.0."
        )


class EpisodeRewardTracker:
    """Accumulates per-step and terminal reward terms for one episode."""

    def __init__(self) -> None:
        self.reset()

    def reset(self) -> None:
        self.prev_wound_potential: float = 0.0
        self.tiles_explored: int = 0
        self.scenario_end_triggered: bool = False
        self._fame: float = 0.0
        self._wound_penalty: float = 0.0
        self._cards_remaining_bonus: float = 0.0
        self._new_hex_bonus: float = 0.0
        self._step_penalty: float = 0.0
        self._terminal_bonus: float = 0.0
        self._terminal_fame: float = 0.0
        self._scenario_trigger_bonus: float = 0.0
        self._wasted_move_penalty: float = 0.0
        self._backtrack_penalty: float = 0.0
        self._wound_shaping: float = 0.0
        self._achievement: float = 0.0
        self._tile_explore: float = 0.0

    def compute_step_reward(
        self,
        signals: StepRewardSignals,
        reward_config: RewardConfig,
        gamma: float,
    ) -> float:
        fame_reward = reward_config.fame_delta_scale * float(signals.fame_delta)
        reward = fame_reward + reward_config.step_penalty
        self._fame += fame_reward
        self._step_penalty += reward_config.step_penalty

        if signals.new_hexes > 0 and reward_config.new_hex_bonus != 0.0:
            hex_bonus = reward_config.new_hex_bonus * float(signals.new_hexes)
            reward += hex_bonus
            self._new_hex_bonus += hex_bonus

        if signals.wound_delta != 0 and reward_config.wound_penalty != 0.0:
            wound_pen = reward_config.wound_penalty * float(signals.wound_delta)
            reward += wound_pen
            self._wound_penalty += wound_pen

        wasted = int(signals.wasted_move_points)
        if wasted > 0 and reward_config.wasted_move_penalty != 0.0:
            wasted_pen = reward_config.wasted_move_penalty * float(wasted * wasted)
            reward += wasted_pen
            self._wasted_move_penalty += wasted_pen

        if signals.backtrack_moves > 0 and reward_config.backtrack_penalty != 0.0:
            bt_pen = reward_config.backtrack_penalty
            reward += bt_pen
            self._backtrack_penalty += bt_pen

        if reward_config.wound_shaping_k != 0.0:
            tc = max(int(signals.full_deck_card_count), 1)
            ratio = int(signals.full_deck_wound_count) / tc
            phi_new = -reward_config.wound_shaping_k * (ratio * ratio)
            shaping = gamma * phi_new - self.prev_wound_potential
            reward += shaping
            self._wound_shaping += shaping
            self.prev_wound_potential = phi_new

        ach_delta = int(signals.achievement_delta)
        if ach_delta != 0 and reward_config.achievement_reward_scale != 0.0:
            ach_reward = reward_config.achievement_reward_scale * float(ach_delta)
            reward += ach_reward
            self._achievement += ach_reward

        if signals.new_tiles > 0:
            tiles_before = self.tiles_explored
            self.tiles_explored += int(signals.new_tiles)
            if reward_config.tile_explore_bonus != 0.0:
                tile_reward = 0.0
                for offset in range(1, int(signals.new_tiles) + 1):
                    tile_reward += reward_config.tile_explore_bonus * float(tiles_before + offset)
                reward += tile_reward
                self._tile_explore += tile_reward

        if signals.scenario_end_triggered and not self.scenario_end_triggered:
            reward += reward_config.scenario_trigger_bonus
            self._scenario_trigger_bonus += reward_config.scenario_trigger_bonus
            self.scenario_end_triggered = True

        return reward

    def compute_terminal_reward(
        self,
        signals: TerminalRewardSignals,
        reward_config: RewardConfig,
    ) -> float:
        if signals.is_hard_limit:
            terminal_base = reward_config.terminal_max_steps_penalty
        elif signals.is_truncated:
            terminal_base = 0.0
        else:
            terminal_base = reward_config.terminal_end_bonus

        terminal_fame = (
            0.0
            if signals.is_truncated
            else reward_config.terminal_fame_scale * float(signals.final_fame)
        )
        cards_bonus = (
            reward_config.cards_remaining_bonus * float(signals.non_wound_hand_size)
            if reward_config.cards_remaining_bonus != 0.0
            else 0.0
        )

        self._terminal_bonus += terminal_base
        self._terminal_fame += terminal_fame
        self._cards_remaining_bonus += cards_bonus
        return terminal_base + terminal_fame + cards_bonus

    def record_failure_penalty(self, penalty: float) -> float:
        """Record a terminal failure penalty applied on engine error."""
        self._terminal_bonus += penalty
        return penalty

    def breakdown(self) -> RewardBreakdown:
        return RewardBreakdown(
            fame=self._fame,
            wound_penalty=self._wound_penalty,
            cards_remaining_bonus=self._cards_remaining_bonus,
            new_hex_bonus=self._new_hex_bonus,
            step_penalty=self._step_penalty,
            terminal_bonus=self._terminal_bonus,
            terminal_fame=self._terminal_fame,
            scenario_trigger_bonus=self._scenario_trigger_bonus,
            wasted_move_penalty=self._wasted_move_penalty,
            backtrack_penalty=self._backtrack_penalty,
            wound_shaping=self._wound_shaping,
            achievement=self._achievement,
            tile_explore=self._tile_explore,
        )
