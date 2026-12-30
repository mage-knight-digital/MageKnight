"""Curriculum learning for RL training.

Two abstractions:
- TrainingScenario: Python mirror of Rust enum, serializes to JSON for PyO3 boundary.
- CurriculumPhase + CurriculumSchedule: building blocks pairing scenario with reward config.

Same neural network throughout — EncodedStepV2 dimensions are identical regardless of scenario.
"""

from __future__ import annotations

import hashlib
import json
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

from .rewards import RewardConfig


# =============================================================================
# TrainingScenario — Python mirror of Rust TrainingScenario enum
# =============================================================================


@dataclass(frozen=True)
class TrainingScenario:
    """Python mirror of the Rust TrainingScenario enum.

    Serializes to JSON for the PyO3 boundary. The Rust side deserializes
    via serde with `#[serde(tag = "type")]`.
    """

    kind: str = "full_game"
    params: dict = field(default_factory=dict)

    @staticmethod
    def full_game() -> TrainingScenario:
        return TrainingScenario(kind="full_game")

    @staticmethod
    def from_rust_dict(payload: dict[str, Any] | None) -> TrainingScenario:
        """Construct a scenario from the tagged JSON accepted by ``PyVecEnv``."""
        if payload is None:
            return TrainingScenario.full_game()
        scenario_type = payload.get("type")
        if scenario_type == "CombatDrill":
            return TrainingScenario(
                kind="combat_drill",
                params={key: value for key, value in payload.items() if key != "type"},
            )
        if scenario_type == "ExplorationDrill":
            return TrainingScenario(
                kind="exploration_drill",
                params={key: value for key, value in payload.items() if key != "type"},
            )
        raise ValueError(f"Unsupported adaptive-plan scenario type: {scenario_type!r}")

    @staticmethod
    def combat_drill(
        enemy_tokens: list[str] | None = None,
        is_fortified: bool = False,
        hand_override: list[str] | None = None,
        extra_cards: list[str] | None = None,
        units: list[str] | None = None,
        skills: list[str] | None = None,
        crystals: dict | None = None,
        player_level: int | None = None,
        city_color: str | None = None,
    ) -> TrainingScenario:
        if enemy_tokens is None:
            enemy_tokens = ["diggers_1"]
        params: dict = {"enemy_tokens": enemy_tokens, "is_fortified": is_fortified}
        for key, value in [
            ("hand_override", hand_override),
            ("extra_cards", extra_cards),
            ("units", units),
            ("skills", skills),
            ("crystals", crystals),
            ("player_level", player_level),
            ("city_color", city_color),
        ]:
            if value is not None:
                params[key] = value
        return TrainingScenario(
            kind="combat_drill",
            params=params,
        )

    @staticmethod
    def exploration_drill(
        countryside_count: int | None = None,
        hand_override: list[str] | None = None,
        extra_cards: list[str] | None = None,
    ) -> TrainingScenario:
        params: dict = {}
        if countryside_count is not None:
            params["countryside_count"] = countryside_count
        if hand_override is not None:
            params["hand_override"] = hand_override
        if extra_cards is not None:
            params["extra_cards"] = extra_cards
        return TrainingScenario(kind="exploration_drill", params=params)

    def to_rust_json(self) -> str | None:
        """Serialize to JSON for PyVecEnv(scenario=...).

        Returns None for full_game (Rust default), JSON string otherwise.
        """
        if self.kind == "full_game":
            return None
        if self.kind == "combat_drill":
            obj: dict = {
                "type": "CombatDrill",
                "enemy_tokens": self.params.get("enemy_tokens", ["diggers_1"]),
                "is_fortified": self.params.get("is_fortified", False),
            }
            for key in (
                "hand_override", "extra_cards", "units", "skills", "crystals",
                "player_level", "city_color",
            ):
                value = self.params.get(key)
                if value is not None:
                    obj[key] = value
            return json.dumps(obj)
        if self.kind == "exploration_drill":
            obj: dict = {"type": "ExplorationDrill"}
            for key in (
                "countryside_count", "core_tile_count", "starting_move_points",
                "hand_override", "extra_cards",
            ):
                value = self.params.get(key)
                if value is not None:
                    obj[key] = value
            return json.dumps(obj)
        raise ValueError(f"Unknown scenario kind: {self.kind}")


# =============================================================================
# CurriculumPhase + CurriculumSchedule
# =============================================================================


@dataclass(frozen=True)
class CurriculumPhase:
    """One building block: scenario + reward config + episode count."""

    name: str
    scenario: TrainingScenario
    reward_config: RewardConfig
    episodes: int
    max_steps: int = 2000
    early_term_fame_step: int | None = None
    scenario_id: str | None = None
    enabled_expansions: tuple[str, ...] | None = None

    def __post_init__(self) -> None:
        if self.enabled_expansions is not None:
            if isinstance(self.enabled_expansions, str):
                raise ValueError("enabled_expansions must be a sequence of expansion names, not a string")
            normalized = tuple(
                str(item).strip()
                for item in self.enabled_expansions
                if str(item).strip()
            )
            object.__setattr__(self, "enabled_expansions", normalized or None)

    def resolve_early_term_fame_step(self, global_default: int) -> int:
        """Return the phase cutoff, falling back to the legacy CLI default."""
        if self.early_term_fame_step is None:
            return global_default
        return self.early_term_fame_step


@dataclass(frozen=True)
class CurriculumSchedule:
    """Ordered list of phases. Same network throughout."""

    phases: list[CurriculumPhase]
    hero: str | None = None
    source: dict[str, Any] = field(default_factory=dict)


def load_adaptive_curriculum_plan(path: str | Path) -> CurriculumSchedule:
    """Load an offline evaluation-derived plan into the standard trainer format."""
    source_path = Path(path).resolve()
    plan_bytes = source_path.read_bytes()
    payload = json.loads(plan_bytes)
    if payload.get("schema_version") != 1:
        raise ValueError("Unsupported adaptive curriculum schema")
    if payload.get("plan_type") != "adaptive_curriculum":
        raise ValueError("Curriculum plan must have plan_type='adaptive_curriculum'")
    raw_phases = payload.get("phases")
    if not isinstance(raw_phases, list) or not raw_phases:
        raise ValueError("Adaptive curriculum must contain at least one phase")

    phases: list[CurriculumPhase] = []
    heroes: set[str] = set()
    for raw_phase in raw_phases:
        episodes = int(raw_phase["episodes"])
        max_steps = int(raw_phase["max_steps"])
        if episodes < 1 or max_steps < 1:
            raise ValueError("Adaptive phase episodes and max_steps must be positive")
        heroes.add(str(raw_phase["hero"]))
        raw_scenario_id = raw_phase.get("scenario_id")
        if raw_scenario_id is not None:
            if not isinstance(raw_scenario_id, str) or not raw_scenario_id.strip():
                raise ValueError("Adaptive phase scenario_id must be a non-empty string")
            phase_scenario_id: str | None = raw_scenario_id.strip()
        else:
            phase_scenario_id = None
        raw_expansions = raw_phase.get("enabled_expansions")
        if raw_expansions is not None:
            if not isinstance(raw_expansions, list) or not all(
                isinstance(exp, str) and exp.strip() for exp in raw_expansions
            ):
                raise ValueError(
                    "Adaptive phase enabled_expansions must be a list of non-empty strings"
                )
            phase_expansions: tuple[str, ...] | None = tuple(exp.strip() for exp in raw_expansions) or None
        else:
            phase_expansions = None
        phases.append(CurriculumPhase(
            name=str(raw_phase["name"]),
            scenario=TrainingScenario.from_rust_dict(raw_phase.get("scenario")),
            reward_config=RewardConfig(**raw_phase.get("reward_config", {})),
            episodes=episodes,
            max_steps=max_steps,
            early_term_fame_step=int(raw_phase.get("early_term_fame_step", 0)),
            scenario_id=phase_scenario_id,
            enabled_expansions=phase_expansions,
        ))
    if len(heroes) != 1:
        raise ValueError("One adaptive curriculum plan cannot mix heroes")
    return CurriculumSchedule(
        phases=phases,
        hero=next(iter(heroes)),
        source={
            "path": str(source_path),
            "sha256": hashlib.sha256(plan_bytes).hexdigest(),
            "suite_id": payload.get("source_suite_id"),
            "suite_hash": payload.get("source_suite_hash"),
            "target_success_band": payload.get("target_success_band"),
            "requirements": payload.get("requirements", {}),
        },
    )


# =============================================================================
# Built-in schedules
# =============================================================================


def default_combat_curriculum() -> CurriculumSchedule:
    """Default curriculum — straight to full game with combat oracle.

    Combat drill phases are no longer needed because the combat oracle
    auto-resolves combat optimally during FullGame training. The agent
    learns strategic decisions (movement, when to fight, site interactions)
    while combat tactics are handled by the oracle.
    """
    return CurriculumSchedule(phases=[
        CurriculumPhase(
            name="full_game",
            scenario=TrainingScenario.full_game(),
            reward_config=RewardConfig(
                fame_delta_scale=1.0,
                new_hex_bonus=0.0,
                wound_penalty=-0.5,
                wound_shaping_k=10.0,
                scenario_trigger_bonus=2.0,
                achievement_reward_scale=1.0,
                wasted_move_penalty=-0.02,
                tile_explore_bonus=0.0,
            ),
            episodes=500000,
            max_steps=2000,
        ),
    ])


def guardsmen_combat_curriculum() -> CurriculumSchedule:
    """Guardsmen-based curriculum forcing basic/powered card play.

    Guardsmen have 7 armor — sideways-only (5 attack max) can't kill them.
    The agent must discover basic plays (Rage basic = 2) and powered plays
    (Rage powered = 4) to reach the 7-attack threshold.
    """
    fame_efficient = RewardConfig(
        fame_delta_scale=5.0,
        wound_penalty=-4.0,
        cards_remaining_bonus=0.3,
    )
    return CurriculumSchedule(phases=[
        CurriculumPhase(
            name="guardsmen_fixed",
            scenario=TrainingScenario.combat_drill(
                enemy_tokens=["guardsmen_1"],
                hand_override=["rage", "arythea_battle_versatility",
                               "determination", "stamina", "concentration"],
            ),
            reward_config=fame_efficient,
            episodes=20000,
            max_steps=200,
        ),
        CurriculumPhase(
            name="guardsmen_random",
            scenario=TrainingScenario.combat_drill(
                enemy_tokens=["guardsmen_1"],
            ),
            reward_config=fame_efficient,
            episodes=40000,
            max_steps=200,
        ),
    ])


def progressive_combat_curriculum() -> CurriculumSchedule:
    """6-phase linear curriculum building combat skills incrementally.

    Phase 1: Sideways warmup — fixed hand, diggers, no wound penalty
    Phase 2: Basic plays — random hand, prowlers, cards_remaining_bonus
    Phase 3: Powered plays — wolf riders (4 armor), 3 red crystals
    Phase 4: Unit combat — prowlers + peasants unit
    Phase 5: Harder enemies — swordsmen (5 armor, 6 attack), all tools
    Phase 6: Multi-enemy — 2x prowlers, resource allocation
    """
    fame_only = RewardConfig(
        fame_delta_scale=5.0,
    )
    fame_efficient = RewardConfig(
        fame_delta_scale=5.0,
        cards_remaining_bonus=0.5,
    )
    fame_wound = RewardConfig(
        fame_delta_scale=5.0,
        wound_penalty=-1.0,
        cards_remaining_bonus=0.3,
    )
    fame_wound_heavy = RewardConfig(
        fame_delta_scale=5.0,
        wound_penalty=-2.0,
        cards_remaining_bonus=0.3,
    )
    red_crystals = {"red": 3, "blue": 0, "green": 0, "white": 0}

    return CurriculumSchedule(phases=[
        # Phase 1: sideways warmup — every episode solvable
        CurriculumPhase(
            name="sideways_warmup",
            scenario=TrainingScenario.combat_drill(
                enemy_tokens=["diggers_1"],
                hand_override=[
                    "rage", "arythea_battle_versatility",
                    "determination", "stamina", "concentration",
                ],
            ),
            reward_config=fame_only,
            episodes=5000,
            max_steps=200,
        ),
        # Phase 2: basic plays — cards_remaining_bonus rewards efficiency
        CurriculumPhase(
            name="basic_plays",
            scenario=TrainingScenario.combat_drill(
                enemy_tokens=["prowlers_1"],
            ),
            reward_config=fame_efficient,
            episodes=15000,
            max_steps=200,
        ),
        # Phase 3: powered plays — 4 armor needs powered rage/battle_versatility
        CurriculumPhase(
            name="powered_plays",
            scenario=TrainingScenario.combat_drill(
                enemy_tokens=["wolf_riders_1"],
                crystals=red_crystals,
            ),
            reward_config=fame_wound,
            episodes=20000,
            max_steps=200,
        ),
        # Phase 4: unit combat — peasants provide free attack value
        CurriculumPhase(
            name="unit_combat",
            scenario=TrainingScenario.combat_drill(
                enemy_tokens=["prowlers_1"],
                units=["peasants"],
            ),
            reward_config=fame_wound,
            episodes=15000,
            max_steps=200,
        ),
        # Phase 5: harder enemies — must combine all skills to survive
        CurriculumPhase(
            name="harder_enemies",
            scenario=TrainingScenario.combat_drill(
                enemy_tokens=["swordsmen_1"],
                units=["peasants"],
                crystals=red_crystals,
            ),
            reward_config=fame_wound_heavy,
            episodes=20000,
            max_steps=200,
        ),
        # Phase 6: multi-enemy — resource allocation across 2 targets
        CurriculumPhase(
            name="multi_enemy",
            scenario=TrainingScenario.combat_drill(
                enemy_tokens=["prowlers_1", "prowlers_2"],
                units=["peasants"],
                crystals=red_crystals,
            ),
            reward_config=fame_wound_heavy,
            episodes=25000,
            max_steps=300,
        ),
    ])


def combat_to_full_game_curriculum() -> CurriculumSchedule:
    """Full game curriculum with short → long horizon ramp.

    Combat oracle handles combat automatically, so no combat drill phases needed.
    Two phases: short horizon for dense exploration feedback, then scale up.
    """
    # Full game: dense rewards for exploration + fame
    explore_dense = RewardConfig(
        fame_delta_scale=2.0,
        new_hex_bonus=1.0,
        wound_penalty=-0.5,
    )
    # Full game: longer horizon, dial back exploration bonus
    explore_scaled = RewardConfig(
        fame_delta_scale=2.0,
        new_hex_bonus=0.5,
        wound_penalty=-1.0,
    )

    return CurriculumSchedule(phases=[
        # Phase 1: full game, short horizon — learn to move and explore
        CurriculumPhase(
            name="explore_short",
            scenario=TrainingScenario.full_game(),
            reward_config=explore_dense,
            episodes=50000,
            max_steps=500,
        ),
        # Phase 2: full game, longer horizon — scale up
        CurriculumPhase(
            name="explore_long",
            scenario=TrainingScenario.full_game(),
            reward_config=explore_scaled,
            episodes=100000,
            max_steps=2000,
        ),
    ])


def exploration_curriculum() -> CurriculumSchedule:
    """Exploration-only diagnostic — no enemies, just map traversal.

    Tests whether the agent can learn pure movement/exploration without
    combat distractions. Two phases: tiny map for fast iteration, then
    default-sized map.
    """
    explore_reward = RewardConfig(
        fame_delta_scale=0.0,
        new_hex_bonus=0.5,
        tile_explore_bonus=5.0,
        scenario_trigger_bonus=20.0,
        wasted_move_penalty=-0.05,
    )
    return CurriculumSchedule(phases=[
        # Phase 1: tiny map (2 countryside + city) — easy to solve
        CurriculumPhase(
            name="explore_tiny",
            scenario=TrainingScenario.exploration_drill(countryside_count=2),
            reward_config=explore_reward,
            episodes=50000,
            max_steps=500,
        ),
        # Phase 2: default map (4 countryside + city) — full exploration
        CurriculumPhase(
            name="explore_default",
            scenario=TrainingScenario.exploration_drill(countryside_count=4),
            reward_config=explore_reward,
            episodes=200000,
            max_steps=2000,
        ),
    ])


_CITY_L5_WHITE_EXTRA_CARDS = [
    "fireball", "fireball", "snowstorm", "snowstorm",
    "sword_of_justice", "horn_of_wrath", "blood_rage", "blood_rage", "blood_rage",
    "fire_bolt", "fire_bolt", "ice_bolt", "ice_bolt",
    "crushing_bolt", "crushing_bolt", "swift_bolt", "swift_bolt",
    "into_the_heat", "into_the_heat", "ambush", "ambush", "ritual_attack",
]
_CITY_L5_BLUE_EXTRA_CARDS = [
    "fireball", "fireball", "fireball", "snowstorm", "snowstorm",
    "sword_of_justice", "horn_of_wrath", "flame_wall", "flame_wall",
    "fire_bolt", "fire_bolt", "into_the_heat", "into_the_heat",
    "crushing_bolt", "crushing_bolt", "blood_rage", "blood_rage",
    "ambush", "ambush", "ritual_attack",
]
_CITY_L8_WHITE_CARDS = [
    "fireball", "snowstorm", "horn_of_wrath", "sword_of_justice",
    "blood_rage", "crushing_bolt",
]
_CITY_L8_BLUE_CARDS = [
    "snowstorm", "fireball", "horn_of_wrath", "sword_of_justice",
    "blood_rage", "crushing_bolt",
]


def _city_l5_white_drill() -> TrainingScenario:
    return TrainingScenario.combat_drill(
        enemy_tokens=["guardsmen_1", "thugs_1", "shocktroops_1"],
        is_fortified=True,
        player_level=5,
        city_color="white",
        units=["catapults", "utem_swordsmen", "red_cape_monks"],
        extra_cards=list(_CITY_L5_WHITE_EXTRA_CARDS),
        crystals={"red": 3, "blue": 3, "green": 1, "white": 2},
    )


def _city_l5_blue_drill() -> TrainingScenario:
    return TrainingScenario.combat_drill(
        enemy_tokens=["monks_1", "ice_mages_1", "gunners_1"],
        is_fortified=True,
        player_level=5,
        city_color="blue",
        units=["red_cape_monks", "fire_mages", "catapults"],
        extra_cards=list(_CITY_L5_BLUE_EXTRA_CARDS),
        crystals={"red": 3, "blue": 3, "green": 1, "white": 2},
    )


def _city_l8_white_drill() -> TrainingScenario:
    # WHY: Every card in hand_override is injected via extra_cards first so all 7 heroes
    # draw the exact assault hand with zero missing-card deck warnings.
    return TrainingScenario.combat_drill(
        enemy_tokens=["crossbowmen_1", "thugs_1", "gunners_1", "fire_catapult_1"],
        is_fortified=True,
        player_level=8,
        city_color="white",
        units=["catapults", "amotep_gunners", "altem_guardians", "utem_swordsmen"],
        extra_cards=list(_CITY_L8_WHITE_CARDS),
        hand_override=list(_CITY_L8_WHITE_CARDS),
        crystals={"red": 3, "blue": 3, "green": 2, "white": 2},
    )


def _city_l8_blue_drill() -> TrainingScenario:
    return TrainingScenario.combat_drill(
        enemy_tokens=["monks_1", "fire_mages_1", "freezers_1", "altem_guardsmen_1"],
        is_fortified=True,
        player_level=8,
        city_color="blue",
        units=["altem_mages", "catapults", "altem_guardians", "fire_mages"],
        extra_cards=list(_CITY_L8_BLUE_CARDS),
        hand_override=list(_CITY_L8_BLUE_CARDS),
        crystals={"red": 3, "blue": 3, "green": 2, "white": 2},
    )


def _solo_conquest_official_reward() -> RewardConfig:
    """Official SoloLiveScore delta reward with zero double-counting."""
    return RewardConfig(
        fame_delta_scale=0.0,
        achievement_reward_scale=0.0,
        wound_penalty=0.0,
        game_score_delta_scale=1.0,
        objective_score_delta_scale=0.0,
    )


def pure_neural_skill_curriculum() -> CurriculumSchedule:
    """7-hero pure-neural skill curriculum (combat drills -> exploration -> First Recon).

    Uses hero-agnostic starting hands (no hero-exclusive hand_override cards) and
    explicitly disables early zero-fame truncation on every phase.
    """
    red_crystals = {"red": 3, "blue": 0, "green": 0, "white": 0}
    fame_only = RewardConfig(fame_delta_scale=5.0)
    fame_efficient = RewardConfig(fame_delta_scale=5.0, cards_remaining_bonus=0.5)
    fame_wound = RewardConfig(fame_delta_scale=5.0, wound_penalty=-1.0, cards_remaining_bonus=0.3)
    fame_wound_heavy = RewardConfig(
        fame_delta_scale=5.0, wound_penalty=-2.0, cards_remaining_bonus=0.3,
    )
    explore_reward = RewardConfig(
        fame_delta_scale=0.0,
        new_hex_bonus=0.5,
        tile_explore_bonus=5.0,
        scenario_trigger_bonus=20.0,
        wasted_move_penalty=-0.05,
    )
    first_recon_official = RewardConfig(
        fame_delta_scale=0.0,
        achievement_reward_scale=0.0,
        wound_penalty=0.0,
        game_score_delta_scale=1.0,
        scenario_trigger_bonus=2.0,
    )
    return CurriculumSchedule(phases=[
        CurriculumPhase(
            name="combat_warmup",
            scenario=TrainingScenario.combat_drill(enemy_tokens=["diggers_1"]),
            reward_config=fame_only,
            episodes=5000,
            max_steps=200,
            early_term_fame_step=0,
            scenario_id="first_reconnaissance",
        ),
        CurriculumPhase(
            name="combat_basic",
            scenario=TrainingScenario.combat_drill(enemy_tokens=["prowlers_1"]),
            reward_config=fame_efficient,
            episodes=10000,
            max_steps=200,
            early_term_fame_step=0,
            scenario_id="first_reconnaissance",
        ),
        CurriculumPhase(
            name="combat_powered",
            scenario=TrainingScenario.combat_drill(
                enemy_tokens=["wolf_riders_1"],
                crystals=red_crystals,
            ),
            reward_config=fame_wound,
            episodes=15000,
            max_steps=200,
            early_term_fame_step=0,
            scenario_id="first_reconnaissance",
        ),
        CurriculumPhase(
            name="combat_fortified",
            scenario=TrainingScenario.combat_drill(
                enemy_tokens=["guardsmen_1"],
                is_fortified=True,
                crystals=red_crystals,
            ),
            reward_config=fame_wound_heavy,
            episodes=20000,
            max_steps=240,
            early_term_fame_step=0,
            scenario_id="first_reconnaissance",
        ),
        CurriculumPhase(
            name="combat_units_multi",
            scenario=TrainingScenario.combat_drill(
                enemy_tokens=["prowlers_1", "prowlers_2"],
                units=["peasants"],
                crystals=red_crystals,
            ),
            reward_config=fame_wound_heavy,
            episodes=20000,
            max_steps=300,
            early_term_fame_step=0,
            scenario_id="first_reconnaissance",
        ),
        CurriculumPhase(
            name="explore_standard",
            scenario=TrainingScenario.exploration_drill(countryside_count=4),
            reward_config=explore_reward,
            episodes=15000,
            max_steps=320,
            early_term_fame_step=0,
            scenario_id="first_reconnaissance",
        ),
        CurriculumPhase(
            name="first_recon_full",
            scenario=TrainingScenario.full_game(),
            reward_config=first_recon_official,
            episodes=100000,
            max_steps=2000,
            early_term_fame_step=0,
            scenario_id="first_reconnaissance",
        ),
    ])


def solo_conquest_curriculum() -> CurriculumSchedule:
    """7-hero pure-neural 6-round Solo Conquest curriculum on official score deltas."""
    return CurriculumSchedule(phases=[
        CurriculumPhase(
            name="solo_conquest",
            scenario=TrainingScenario.full_game(),
            reward_config=_solo_conquest_official_reward(),
            episodes=200000,
            max_steps=2000,
            early_term_fame_step=0,
            scenario_id="solo_conquest",
        ),
    ])


def solo_conquest_mixed_curriculum() -> CurriculumSchedule:
    """7-hero Solo Conquest with interleaved L5/L8 fortified City Assault refreshers.

    WHY: Full 6-round Solo Conquest episodes rarely reach City 2 early in training;
    interleaving fortified L5/L8 City Assault and multi-enemy combat drills prevents
    catastrophic forgetting of fortified siege/melee tactics while keeping every phase
    on the same official SoloLiveScore delta scale.
    """
    official_reward = _solo_conquest_official_reward()
    multi_enemy_drill = TrainingScenario.combat_drill(
        enemy_tokens=["prowlers_1", "prowlers_2"],
        units=["peasants"],
        crystals={"red": 3, "blue": 0, "green": 0, "white": 0},
    )
    return CurriculumSchedule(phases=[
        CurriculumPhase(
            name="solo_conquest_1",
            scenario=TrainingScenario.full_game(),
            reward_config=official_reward,
            episodes=25000,
            max_steps=2000,
            early_term_fame_step=0,
            scenario_id="solo_conquest",
        ),
        CurriculumPhase(
            name="refresher_city_l5_white",
            scenario=_city_l5_white_drill(),
            reward_config=official_reward,
            episodes=2500,
            max_steps=350,
            early_term_fame_step=0,
            scenario_id="solo_conquest",
        ),
        CurriculumPhase(
            name="solo_conquest_2",
            scenario=TrainingScenario.full_game(),
            reward_config=official_reward,
            episodes=25000,
            max_steps=2000,
            early_term_fame_step=0,
            scenario_id="solo_conquest",
        ),
        CurriculumPhase(
            name="refresher_multi_enemy",
            scenario=multi_enemy_drill,
            reward_config=official_reward,
            episodes=2000,
            max_steps=300,
            early_term_fame_step=0,
            scenario_id="solo_conquest",
        ),
        CurriculumPhase(
            name="refresher_city_l5_blue",
            scenario=_city_l5_blue_drill(),
            reward_config=official_reward,
            episodes=2500,
            max_steps=350,
            early_term_fame_step=0,
            scenario_id="solo_conquest",
        ),
        CurriculumPhase(
            name="solo_conquest_3",
            scenario=TrainingScenario.full_game(),
            reward_config=official_reward,
            episodes=30000,
            max_steps=2000,
            early_term_fame_step=0,
            scenario_id="solo_conquest",
        ),
        CurriculumPhase(
            name="refresher_city_l8_white",
            scenario=_city_l8_white_drill(),
            reward_config=official_reward,
            episodes=2500,
            max_steps=350,
            early_term_fame_step=0,
            scenario_id="solo_conquest",
        ),
        CurriculumPhase(
            name="solo_conquest_4",
            scenario=TrainingScenario.full_game(),
            reward_config=official_reward,
            episodes=30000,
            max_steps=2000,
            early_term_fame_step=0,
            scenario_id="solo_conquest",
        ),
        CurriculumPhase(
            name="refresher_city_l8_blue",
            scenario=_city_l8_blue_drill(),
            reward_config=official_reward,
            episodes=2500,
            max_steps=350,
            early_term_fame_step=0,
            scenario_id="solo_conquest",
        ),
        CurriculumPhase(
            name="solo_conquest_final",
            scenario=TrainingScenario.full_game(),
            reward_config=official_reward,
            episodes=50000,
            max_steps=2000,
            early_term_fame_step=0,
            scenario_id="solo_conquest",
        ),
    ])


CURRICULA: dict[str, callable] = {
    "default": default_combat_curriculum,
    "guardsmen": guardsmen_combat_curriculum,
    "progressive": progressive_combat_curriculum,
    "full_game": combat_to_full_game_curriculum,
    "exploration": exploration_curriculum,
    "pure_neural_skill": pure_neural_skill_curriculum,
    "solo_conquest": solo_conquest_curriculum,
    "solo_conquest_mixed": solo_conquest_mixed_curriculum,
}
