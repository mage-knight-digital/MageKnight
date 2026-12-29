"""Native RL runner — drives the Rust engine directly via PyO3.

Eliminates WebSocket round-trips, JSON serialization, and Python-side
feature encoding. The entire game loop runs in-process.
"""

from __future__ import annotations

import logging
import random
from dataclasses import dataclass, field
from typing import Any

from ..native_runner import DEFAULT_SCENARIO_ID
from .features import ActionFeatures, EncodedStep, StateFeatures
from .policy_gradient import OptimizationStats, ReinforcePolicy, Transition
from .rewards import (
    TERMINATION_ENGINE_FAILURE,
    TERMINATION_HARD_LIMIT,
    TERMINATION_NATURAL_END,
    EpisodeRewardAccumulator,
    RewardBreakdown,
    RewardConfig,
    StepRewardSignals,
    validate_reward_config_for_native,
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
    tiles_explored: int = 0
    reward_breakdown: RewardBreakdown = field(default_factory=RewardBreakdown)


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
    accumulator: EpisodeRewardAccumulator,
    reward_config: RewardConfig,
    gamma: float,
    visited_hexes: set[tuple[int, int]],
    prev_hexes_count: int,
    fame_before: int,
    wounds_before: int,
) -> tuple[Any, int, float]:
    """Encode post-step state and compute shared per-step reward."""
    next_py_encoded = engine.encode_step()

    pos = engine.player_position()
    new_hexes = 0
    if pos is not None and pos not in visited_hexes:
        visited_hexes.add(pos)
        new_hexes = 1

    next_hexes_count = len(next_py_encoded.revealed_hex_terrain_ids())
    new_tiles = 1 if next_hexes_count > prev_hexes_count else 0

    reward = accumulator.record_step(
        reward_config,
        gamma,
        StepRewardSignals(
            fame_delta=engine.fame() - fame_before,
            new_hexes=new_hexes,
            wound_delta=engine.wound_count() - wounds_before,
            full_deck_wound_count=engine.full_deck_wound_count(),
            full_deck_card_count=engine.full_deck_card_count(),
            new_tiles=new_tiles,
            scenario_end_triggered=engine.scenario_end_triggered(),
        ),
    )
    return next_py_encoded, next_hexes_count, reward


def _non_wound_hand_size(engine: Any, py_encoded: Any) -> int:
    """Count non-wound cards in hand using the latest encoded observation."""
    return max(0, len(py_encoded.hand_card_ids()) - engine.wound_count())


def run_native_rl_game(
    seed: int,
    hero: str,
    policy: ReinforcePolicy,
    reward_config: RewardConfig | None = None,
    max_steps: int = 10000,
    rng: random.Random | None = None,
    scenario_id: str = DEFAULT_SCENARIO_ID,
    enabled_expansions: list[str] | None = None,
) -> tuple[NativeRunResult, EpisodeTrainingStats | None]:
    """Run a single RL training game using the native Rust engine.

    Returns (result, training_stats). Training stats may be None on error.
    """
    if reward_config is None:
        reward_config = RewardConfig()
    validate_reward_config_for_native(reward_config)
    if rng is None:
        rng = random.Random(seed)

    GameEngine = _get_engine_class()
    engine = GameEngine(
        seed=seed,
        hero=hero,
        scenario_id=scenario_id,
        enabled_expansions=enabled_expansions,
    )
    engine.set_rl_mode(True)

    step = 0
    outcome = "max_steps"
    reason = None
    stats: EpisodeTrainingStats | None = None
    episode_total_reward = 0.0
    accumulator = EpisodeRewardAccumulator()
    visited_hexes: set[tuple[int, int]] = set()
    start_pos = engine.player_position()
    if start_pos is not None:
        visited_hexes.add(start_pos)

    try:
        py_encoded = engine.encode_step()
        hexes_count = len(py_encoded.revealed_hex_terrain_ids())
        while step < max_steps and not engine.is_game_ended():
            encoded_step = py_encoded_to_encoded_step(py_encoded)

            fame_before = engine.fame()
            wounds_before = engine.wound_count()

            # Policy forward pass (takes EncodedStep directly)
            action_index = policy.choose_action_from_encoded(encoded_step, rng)

            # Apply action in Rust engine
            game_ended = engine.apply_action(action_index)

            py_encoded, hexes_count, reward = _compute_native_step_reward(
                engine=engine,
                accumulator=accumulator,
                reward_config=reward_config,
                gamma=policy.config.gamma,
                visited_hexes=visited_hexes,
                prev_hexes_count=hexes_count,
                fame_before=fame_before,
                wounds_before=wounds_before,
            )

            policy.record_step_reward(reward)
            episode_total_reward += reward

            step += 1

            if game_ended:
                outcome = "ended"
                break

        # Terminal reward
        if step > 0:
            termination_cause = (
                TERMINATION_NATURAL_END if outcome == "ended" else TERMINATION_HARD_LIMIT
            )
            terminal = accumulator.record_terminal(
                reward_config,
                termination_cause,
                final_fame=engine.fame(),
                non_wound_hand_size=_non_wound_hand_size(engine, py_encoded),
            )
            policy.add_terminal_reward(terminal)
            episode_total_reward += terminal

        # Optimize episode
        optimization = policy.optimize_episode()
        stats = EpisodeTrainingStats(
            outcome=outcome,
            steps=step,
            total_reward=episode_total_reward,
            optimization=optimization,
            scenario_triggered=engine.scenario_end_triggered(),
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
        tiles_explored=accumulator.tiles_explored,
        reward_breakdown=accumulator.breakdown(),
    )
    return result, stats


def run_native_rl_game_ppo(
    seed: int,
    hero: str,
    policy: ReinforcePolicy,
    reward_config: RewardConfig | None = None,
    max_steps: int = 10000,
    rng: random.Random | None = None,
    scenario_id: str = DEFAULT_SCENARIO_ID,
    enabled_expansions: list[str] | None = None,
) -> tuple[NativeRunResult, list[Transition], bool]:
    """Run a single game, collecting PPO transitions instead of optimizing.

    Returns (result, transitions, terminated). terminated is True if the episode
    ended naturally (game over), False if truncated (hit max_steps) or errored.
    """
    if reward_config is None:
        reward_config = RewardConfig()
    validate_reward_config_for_native(reward_config)
    if rng is None:
        rng = random.Random(seed)

    GameEngine = _get_engine_class()
    engine = GameEngine(
        seed=seed,
        hero=hero,
        scenario_id=scenario_id,
        enabled_expansions=enabled_expansions,
    )
    engine.set_rl_mode(True)

    step = 0
    outcome = "max_steps"
    reason = None
    transitions: list[Transition] = []
    accumulator = EpisodeRewardAccumulator()
    visited_hexes: set[tuple[int, int]] = set()
    start_pos = engine.player_position()
    if start_pos is not None:
        visited_hexes.add(start_pos)

    try:
        py_encoded = engine.encode_step()
        hexes_count = len(py_encoded.revealed_hex_terrain_ids())
        while step < max_steps and not engine.is_game_ended():
            encoded_step = py_encoded_to_encoded_step(py_encoded)

            fame_before = engine.fame()
            wounds_before = engine.wound_count()

            action_index = policy.choose_action_from_encoded(encoded_step, rng)
            step_info = policy.last_step_info

            game_ended = engine.apply_action(action_index)

            py_encoded, hexes_count, reward = _compute_native_step_reward(
                engine=engine,
                accumulator=accumulator,
                reward_config=reward_config,
                gamma=policy.config.gamma,
                visited_hexes=visited_hexes,
                prev_hexes_count=hexes_count,
                fame_before=fame_before,
                wounds_before=wounds_before,
            )

            if step_info is not None:
                transitions.append(Transition(
                    encoded_step=step_info.encoded_step,
                    action_index=step_info.action_index,
                    log_prob=step_info.log_prob,
                    value=step_info.value,
                    reward=reward,
                ))

            step += 1

            if game_ended:
                outcome = "ended"
                break

        # Terminal reward added to last transition
        if transitions:
            termination_cause = (
                TERMINATION_NATURAL_END if outcome == "ended" else TERMINATION_HARD_LIMIT
            )
            bootstrap_value = None
            if outcome != "ended":
                final_encoded = py_encoded_to_encoded_step(py_encoded)
                bootstrap_value = policy.evaluate_encoded_value(final_encoded)
            terminal = accumulator.record_terminal(
                reward_config,
                termination_cause,
                final_fame=engine.fame(),
                non_wound_hand_size=_non_wound_hand_size(engine, py_encoded),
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
        if transitions:
            failure_penalty = accumulator.record_terminal(
                reward_config,
                TERMINATION_ENGINE_FAILURE,
                final_fame=engine.fame(),
                non_wound_hand_size=0,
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
        tiles_explored=accumulator.tiles_explored,
        reward_breakdown=accumulator.breakdown(),
    )
    return result, transitions, terminated
