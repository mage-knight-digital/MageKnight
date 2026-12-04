"""Native RL runner — drives the Rust engine directly via PyO3.

Eliminates WebSocket round-trips, JSON serialization, and Python-side
feature encoding. The entire game loop runs in-process.
"""

from __future__ import annotations

import logging
import random
from dataclasses import dataclass, field
from typing import Any

from .features import ActionFeatures, EncodedStep, StateFeatures
from .policy_gradient import OptimizationStats, ReinforcePolicy, Transition
from .rewards import (
    EpisodeRewardTracker,
    RewardBreakdown,
    RewardConfig,
    StepRewardSignals,
    TerminalRewardSignals,
    validate_sequential_reward_config,
)

logger = logging.getLogger(__name__)


@dataclass(frozen=True)
class EpisodeTrainingStats:
    outcome: str
    steps: int
    total_reward: float
    optimization: OptimizationStats
    scenario_triggered: bool = False
    achievement_bonus: float = 0.0
    reward_breakdown: RewardBreakdown | None = None


# Lazy-import mk_python to avoid import errors when Rust module isn't built.
_GameEngine: type | None = None


def _get_engine_class() -> type:
    global _GameEngine
    if _GameEngine is None:
        from mk_python import GameEngine
        _GameEngine = GameEngine
    return _GameEngine


@dataclass(frozen=True)
class NativeRunResult:
    """Result of a single native RL game."""

    seed: int
    outcome: str  # "ended" | "max_steps" | "engine_error"
    steps: int
    fame: int
    level: int
    round: int
    scenario_end_triggered: bool = False
    reason: str | None = None
    reward_breakdown: RewardBreakdown = field(default_factory=RewardBreakdown)
    tiles_explored: int = 0


def py_encoded_to_encoded_step(py_encoded: Any) -> EncodedStep:
    """Convert PyO3 PyEncodedStep → Python EncodedStep dataclass."""
    state = StateFeatures(
        scalars=py_encoded.state_scalars(),
        mode_id=py_encoded.mode_id(),
        hand_card_ids=py_encoded.hand_card_ids(),
        deck_card_ids=py_encoded.deck_card_ids(),
        discard_card_ids=py_encoded.discard_card_ids(),
        unit_ids=py_encoded.unit_ids(),
        unit_scalars=py_encoded.unit_scalars(),
        current_terrain_id=py_encoded.current_terrain_id(),
        current_site_type_id=py_encoded.current_site_type_id(),
        combat_enemy_ids=py_encoded.combat_enemy_ids(),
        combat_enemy_scalars=py_encoded.combat_enemy_scalars(),
        skill_ids=py_encoded.skill_ids(),
        visible_site_ids=py_encoded.visible_site_ids(),
        visible_site_scalars=py_encoded.visible_site_scalars(),
        map_enemy_ids=py_encoded.map_enemy_ids(),
        map_enemy_scalars=py_encoded.map_enemy_scalars(),
        revealed_hex_terrain_ids=py_encoded.revealed_hex_terrain_ids(),
        revealed_hex_scalars=py_encoded.revealed_hex_scalars(),
    )
    type_ids = py_encoded.action_type_ids()
    source_ids = py_encoded.action_source_ids()
    card_ids = py_encoded.action_card_ids()
    unit_ids = py_encoded.action_unit_ids()
    enemy_ids = py_encoded.action_enemy_ids()
    skill_ids = py_encoded.action_skill_ids()
    all_scalars = py_encoded.action_scalars()
    n = py_encoded.action_count()

    actions = []
    for i in range(n):
        actions.append(ActionFeatures(
            action_type_id=type_ids[i],
            source_id=source_ids[i],
            card_id=card_ids[i],
            unit_id=unit_ids[i],
            enemy_id=enemy_ids[i],
            skill_id=skill_ids[i],
            target_enemy_ids=py_encoded.action_target_enemy_ids(i),
            scalars=all_scalars[i],
        ))
    return EncodedStep(state=state, actions=actions)


def _compute_native_step_reward(
    engine: Any,
    reward_tracker: EpisodeRewardTracker,
    visited_hexes: set[tuple[int, int]],
    fame_before: int,
    wounds_before: int,
    hexes_before: int,
    hexes_after: int,
    reward_config: RewardConfig,
    gamma: float,
) -> float:
    """Extract post-step signals from GameEngine and compute shared step reward."""
    pos = engine.player_position()
    new_hexes = 0
    if pos is not None and pos not in visited_hexes:
        visited_hexes.add(pos)
        new_hexes = 1

    signals = StepRewardSignals(
        fame_delta=int(engine.fame()) - int(fame_before),
        new_hexes=new_hexes,
        wound_delta=int(engine.wound_count()) - int(wounds_before),
        full_deck_wound_count=int(engine.full_deck_wound_count()),
        full_deck_card_count=int(engine.full_deck_card_count()),
        new_tiles=1 if hexes_after > hexes_before else 0,
        scenario_end_triggered=bool(engine.scenario_end_triggered()),
    )
    return reward_tracker.compute_step_reward(signals, reward_config, gamma=gamma)


def _compute_native_terminal_reward(
    engine: Any,
    encoded_step: EncodedStep,
    reward_tracker: EpisodeRewardTracker,
    reward_config: RewardConfig,
    outcome: str,
) -> float:
    """Compute shared terminal reward from the final GameEngine state."""
    non_wound_hand_size = max(
        0, len(encoded_step.state.hand_card_ids) - int(engine.wound_count()),
    )
    is_truncated = outcome != "ended"
    return reward_tracker.compute_terminal_reward(
        TerminalRewardSignals(
            final_fame=int(engine.fame()),
            non_wound_hand_size=non_wound_hand_size,
            is_truncated=is_truncated,
            is_hard_limit=is_truncated,
        ),
        reward_config,
    )


def run_native_rl_game(
    seed: int,
    hero: str,
    policy: ReinforcePolicy,
    reward_config: RewardConfig | None = None,
    max_steps: int = 10000,
    rng: random.Random | None = None,
) -> tuple[NativeRunResult, EpisodeTrainingStats | None]:
    """Run a single RL training game using the native Rust engine.

    Returns (result, training_stats). Training stats may be None on error.
    """
    if reward_config is None:
        reward_config = RewardConfig()
    validate_sequential_reward_config(reward_config)
    if rng is None:
        rng = random.Random(seed)

    GameEngine = _get_engine_class()
    engine = GameEngine(seed=seed, hero=hero)
    engine.set_rl_mode(True)

    step = 0
    outcome = "max_steps"
    reason = None
    stats: EpisodeTrainingStats | None = None
    episode_total_reward = 0.0
    visited_hexes: set[tuple[int, int]] = set()
    start_pos = engine.player_position()
    if start_pos is not None:
        visited_hexes.add(start_pos)
    reward_tracker = EpisodeRewardTracker()
    encoded_step: EncodedStep | None = None

    try:
        if step < max_steps and not engine.is_game_ended():
            encoded_step = py_encoded_to_encoded_step(engine.encode_step())

        while step < max_steps and not engine.is_game_ended():
            assert encoded_step is not None
            fame_before = engine.fame()
            wounds_before = engine.wound_count()
            hexes_before = len(encoded_step.state.revealed_hex_terrain_ids)

            # Policy forward pass (takes EncodedStep directly)
            action_index = policy.choose_action_from_encoded(encoded_step, rng)

            # Apply action in Rust engine
            game_ended = engine.apply_action(action_index)
            next_encoded_step = py_encoded_to_encoded_step(engine.encode_step())

            reward = _compute_native_step_reward(
                engine=engine,
                reward_tracker=reward_tracker,
                visited_hexes=visited_hexes,
                fame_before=fame_before,
                wounds_before=wounds_before,
                hexes_before=hexes_before,
                hexes_after=len(next_encoded_step.state.revealed_hex_terrain_ids),
                reward_config=reward_config,
                gamma=policy.config.gamma,
            )

            policy.record_step_reward(reward)
            episode_total_reward += reward
            encoded_step = next_encoded_step
            step += 1

            if game_ended:
                outcome = "ended"
                break

        if step > 0 and encoded_step is not None:
            terminal = _compute_native_terminal_reward(
                engine=engine,
                encoded_step=encoded_step,
                reward_tracker=reward_tracker,
                reward_config=reward_config,
                outcome=outcome,
            )
            policy.add_terminal_reward(terminal)
            episode_total_reward += terminal

        # Optimize episode
        optimization = policy.optimize_episode()
        breakdown = reward_tracker.breakdown()
        stats = EpisodeTrainingStats(
            outcome=outcome,
            steps=step,
            total_reward=episode_total_reward,
            optimization=optimization,
            scenario_triggered=engine.scenario_end_triggered(),
            reward_breakdown=breakdown,
        )

    except Exception as e:
        outcome = "engine_error"
        reason = str(e)
        logger.warning("Engine error in seed %d at step %d: %s", seed, step, e)
        policy._reset_episode_buffers()

    result = NativeRunResult(
        seed=seed,
        outcome=outcome,
        steps=step,
        fame=engine.fame(),
        level=engine.level(),
        round=engine.round(),
        scenario_end_triggered=engine.scenario_end_triggered(),
        reason=reason,
        reward_breakdown=reward_tracker.breakdown(),
        tiles_explored=reward_tracker.tiles_explored,
    )
    return result, stats


def run_native_rl_game_ppo(
    seed: int,
    hero: str,
    policy: ReinforcePolicy,
    reward_config: RewardConfig | None = None,
    max_steps: int = 10000,
    rng: random.Random | None = None,
) -> tuple[NativeRunResult, list[Transition], bool]:
    """Run a single game, collecting PPO transitions instead of optimizing.

    Returns (result, transitions, terminated). terminated is True if the episode
    ended naturally (game over), False if truncated (hit max_steps) or errored.
    """
    if reward_config is None:
        reward_config = RewardConfig()
    validate_sequential_reward_config(reward_config)
    if rng is None:
        rng = random.Random(seed)

    GameEngine = _get_engine_class()
    engine = GameEngine(seed=seed, hero=hero)
    engine.set_rl_mode(True)

    step = 0
    outcome = "max_steps"
    reason = None
    transitions: list[Transition] = []
    visited_hexes: set[tuple[int, int]] = set()
    start_pos = engine.player_position()
    if start_pos is not None:
        visited_hexes.add(start_pos)
    reward_tracker = EpisodeRewardTracker()
    encoded_step: EncodedStep | None = None

    try:
        if step < max_steps and not engine.is_game_ended():
            encoded_step = py_encoded_to_encoded_step(engine.encode_step())

        while step < max_steps and not engine.is_game_ended():
            assert encoded_step is not None
            fame_before = engine.fame()
            wounds_before = engine.wound_count()
            hexes_before = len(encoded_step.state.revealed_hex_terrain_ids)

            action_index = policy.choose_action_from_encoded(encoded_step, rng)
            step_info = policy.last_step_info

            game_ended = engine.apply_action(action_index)
            next_encoded_step = py_encoded_to_encoded_step(engine.encode_step())

            reward = _compute_native_step_reward(
                engine=engine,
                reward_tracker=reward_tracker,
                visited_hexes=visited_hexes,
                fame_before=fame_before,
                wounds_before=wounds_before,
                hexes_before=hexes_before,
                hexes_after=len(next_encoded_step.state.revealed_hex_terrain_ids),
                reward_config=reward_config,
                gamma=policy.config.gamma,
            )

            if step_info is not None:
                transitions.append(Transition(
                    encoded_step=step_info.encoded_step,
                    action_index=step_info.action_index,
                    log_prob=step_info.log_prob,
                    value=step_info.value,
                    reward=reward,
                ))

            encoded_step = next_encoded_step
            step += 1

            if game_ended:
                outcome = "ended"
                break

        if transitions and encoded_step is not None:
            bootstrap_value = (
                policy.evaluate_encoded_value(encoded_step)
                if outcome != "ended"
                else None
            )
            terminal = _compute_native_terminal_reward(
                engine=engine,
                encoded_step=encoded_step,
                reward_tracker=reward_tracker,
                reward_config=reward_config,
                outcome=outcome,
            )
            last = transitions[-1]
            transitions[-1] = Transition(
                encoded_step=last.encoded_step,
                action_index=last.action_index,
                log_prob=last.log_prob,
                value=last.value,
                reward=last.reward + terminal,
                bootstrap_value=bootstrap_value,
            )

    except Exception as e:
        outcome = "engine_error"
        reason = str(e)
        logger.warning("Engine error in seed %d at step %d: %s", seed, step, e)
        # Apply failure penalty to last transition and record in breakdown
        if transitions:
            failure_penalty = reward_tracker.record_failure_penalty(
                reward_config.terminal_failure_penalty,
            )
            last = transitions[-1]
            transitions[-1] = Transition(
                encoded_step=last.encoded_step,
                action_index=last.action_index,
                log_prob=last.log_prob,
                value=last.value,
                reward=last.reward + failure_penalty,
            )

    # Reset policy buffers (PPO doesn't optimize per-episode)
    policy._reset_episode_buffers()

    terminated = outcome == "ended"
    result = NativeRunResult(
        seed=seed,
        outcome=outcome,
        steps=step,
        fame=engine.fame(),
        level=engine.level(),
        round=engine.round(),
        scenario_end_triggered=engine.scenario_end_triggered(),
        reason=reason,
        reward_breakdown=reward_tracker.breakdown(),
        tiles_explored=reward_tracker.tiles_explored,
    )
    return result, transitions, terminated
