//! Artifact card effect handlers and terrain cost reduction.

use mk_data::cards::{CARD_DRUIDIC_STAFF, CARD_WOUND};
use mk_types::effect::*;
use mk_types::enums::*;
use mk_types::ids::{CardId, SkillId};
use mk_types::modifier::*;
use mk_types::pending::{
    ActivePending, ChoiceResolution, EffectMode,
};
use mk_types::state::*;

use super::{
    hand_card_effect_choices, ResolveResult,
};
use super::atomic::apply_gain_block;
use crate::undo::UndoStack;

// =============================================================================
// Artifact effect handlers
// =============================================================================

pub(super) fn apply_ready_all_units(state: &mut GameState, player_idx: usize) -> ResolveResult {
    let indices = crate::unit_eligibility::allowed_unit_indices(state, player_idx, |u| {
        u.state == UnitState::Spent
    });
    for unit_idx in indices {
        state.players[player_idx].units[unit_idx].state = UnitState::Ready;
    }
    ResolveResult::Applied
}

pub(super) fn apply_heal_all_units(state: &mut GameState, player_idx: usize) -> ResolveResult {
    let indices =
        crate::unit_eligibility::allowed_unit_indices(state, player_idx, |u| u.wounded);
    let player = &mut state.players[player_idx];
    for unit_idx in indices {
        let unit = &mut player.units[unit_idx];
        unit.heal_completely();
        let iid = unit.instance_id.clone();
        if !player.units_healed_this_turn.contains(&iid) {
            player.units_healed_this_turn.push(iid);
        }
    }
    ResolveResult::Applied
}

pub(super) fn apply_fame_per_enemy_defeated(
    state: &mut GameState,
    player_idx: usize,
    amount: u32,
    exclude_summoned: bool,
) -> ResolveResult {
    // Credit retroactive bonus fame for non-summoned enemies already defeated by this player this turn.
    let retroactive_bonus =
        amount.saturating_mul(state.players[player_idx].enemies_defeated_this_turn);
    if retroactive_bonus > 0 {
        let gained = crate::fame::award_fame(state, player_idx, retroactive_bonus);
        if let Some(combat) = state.combat.as_deref_mut() {
            combat.fame_gained += gained;
        }
    }

    // Apply as a combat-duration modifier that tracks fame per enemy defeated.
    let player_id = state.players[player_idx].id.clone();
    let source_card = state.players[player_idx]
        .play_area
        .last()
        .cloned()
        .unwrap_or_else(|| CardId::from(super::UNKNOWN_SOURCE_CARD_ID));
    crate::modifiers::push_modifier(
        state,
        player_idx,
        "fame_per_defeat",
        ModifierSource::Card {
            card_id: source_card,
            player_id,
        },
        ModifierDuration::Combat,
        ModifierScope::SelfScope,
        ModifierEffect::FamePerEnemyDefeated {
            fame_per_enemy: amount,
            exclude_summoned,
        },
    );
    ResolveResult::Applied
}

pub(super) fn apply_roll_die_for_wound(
    state: &mut GameState,
    _player_idx: usize,
    die_count: u32,
    undo: &mut Option<&mut UndoStack>,
) -> ResolveResult {
    // Roll dice: for each black or red result, take a wound.
    let mut wounds = 0u32;
    for _ in 0..die_count {
        let color = ManaColor::roll(&mut state.rng);
        if matches!(color, ManaColor::Black | ManaColor::Red) {
            wounds += 1;
        }
    }
    if die_count > 0 {
        if let Some(stack) = undo.as_mut() {
            stack.set_checkpoint();
        }
    }
    if wounds > 0 {
        // Decompose into wound effects
        let effects: Vec<CardEffect> = (0..wounds).map(|_| CardEffect::TakeWound).collect();
        ResolveResult::Decomposed(effects)
    } else {
        ResolveResult::Applied
    }
}

pub(super) struct BonusWithRiskParams {
    pub bonus_per_roll: u32,
    pub combat_type: CombatType,
    pub element: Element,
    pub accumulated: u32,
    pub rolled: bool,
}

pub(super) fn apply_choose_bonus_with_risk(
    state: &mut GameState,
    params: BonusWithRiskParams,
    undo: &mut Option<&mut UndoStack>,
) -> ResolveResult {
    let BonusWithRiskParams {
        bonus_per_roll,
        combat_type,
        element,
        accumulated,
        rolled,
    } = params;
    if !rolled {
        // First call: present choice to roll or skip (if accumulated > 0)
        let roll_option = CardEffect::ChooseBonusWithRisk {
            bonus_per_roll,
            combat_type,
            element,
            accumulated,
            rolled: true,
        };
        if accumulated > 0 {
            // Can stop: take what we have so far
            let stop_option = CardEffect::GainAttack {
                amount: accumulated,
                combat_type,
                element,
            };
            ResolveResult::NeedsChoice(vec![roll_option, stop_option])
        } else {
            // First roll: must roll at least once
            ResolveResult::Decomposed(vec![CardEffect::ChooseBonusWithRisk {
                bonus_per_roll,
                combat_type,
                element,
                accumulated: 0,
                rolled: true,
            }])
        }
    } else {
        // Execute the roll
        let color = ManaColor::roll(&mut state.rng);
        if let Some(stack) = undo.as_mut() {
            stack.set_checkpoint();
        }
        if matches!(color, ManaColor::Black | ManaColor::Red) {
            // Wound! Lose all accumulated bonus.
            ResolveResult::Decomposed(vec![CardEffect::TakeWound])
        } else {
            let new_accumulated = accumulated + bonus_per_roll;
            // Offer choice: roll again or take current bonus
            ResolveResult::Decomposed(vec![CardEffect::ChooseBonusWithRisk {
                bonus_per_roll,
                combat_type,
                element,
                accumulated: new_accumulated,
                rolled: false,
            }])
        }
    }
}

pub(super) fn apply_roll_for_crystals(
    state: &mut GameState,
    _player_idx: usize,
    die_count: u32,
    undo: &mut Option<&mut UndoStack>,
) -> ResolveResult {
    let mut effects = Vec::new();
    for _ in 0..die_count {
        let color = ManaColor::roll(&mut state.rng);
        match color {
            ManaColor::Red => effects.push(CardEffect::GainCrystal {
                color: Some(BasicManaColor::Red),
            }),
            ManaColor::Blue => effects.push(CardEffect::GainCrystal {
                color: Some(BasicManaColor::Blue),
            }),
            ManaColor::Green => effects.push(CardEffect::GainCrystal {
                color: Some(BasicManaColor::Green),
            }),
            ManaColor::White => effects.push(CardEffect::GainCrystal {
                color: Some(BasicManaColor::White),
            }),
            ManaColor::Gold => effects.push(CardEffect::GainCrystal {
                color: Some(BasicManaColor::White), // Gold → White crystal
            }),
            ManaColor::Black => effects.push(CardEffect::GainFame { amount: 1 }),
        }
    }
    if die_count > 0 {
        if let Some(stack) = undo.as_mut() {
            stack.set_checkpoint();
        }
    }
    if effects.is_empty() {
        ResolveResult::Applied
    } else {
        ResolveResult::Decomposed(effects)
    }
}

/// Build the list of skills eligible to be borrowed via Circlet of Proficiency (basic).
pub(super) fn circlet_basic_available_skills(
    state: &GameState,
    player_idx: usize,
    excluded_hand_index: Option<usize>,
) -> Vec<SkillId> {
    let mut available_skills: Vec<SkillId> = Vec::new();

    for skill_id in &state.offers.common_skills {
        if crate::skills::activation::can_borrow_skill(
            state,
            player_idx,
            skill_id,
            excluded_hand_index,
        ) && !available_skills.contains(skill_id)
        {
            available_skills.push(skill_id.clone());
        }
    }

    for skill_id in &state.players[player_idx].skills {
        if crate::skills::activation::can_borrow_skill(
            state,
            player_idx,
            skill_id,
            excluded_hand_index,
        ) && !available_skills.contains(skill_id)
        {
            available_skills.push(skill_id.clone());
        }
    }

    available_skills
}

/// Build the list of skills eligible to be permanently acquired via Circlet of Proficiency (powered).
///
/// WHY: Powered Circlet validates candidates with `get_skill(id).is_some()` rather than filtering
/// by `SkillUsageType` or `def.effect.is_some()`. Card text grants any skill from the Common Skills
/// offer as if acquired via Level Up, and all 70 hero skills are implemented — including
/// `SKILL_KRANG_MANA_ENHANCEMENT`, which is passive-triggered and intentionally carries `effect: None`.
/// Checking `def.effect.is_some()` was rejected because it silently excludes a valid implemented
/// interactive skill and diverges from `ChooseLevelUpSkill` and `TomeOfRelearning`.
pub(super) fn circlet_powered_available_skills(
    state: &GameState,
    player_idx: usize,
) -> Vec<SkillId> {
    let mut available_skills: Vec<SkillId> = Vec::new();
    let owned = &state.players[player_idx].skills;

    for skill_id in &state.offers.common_skills {
        if mk_data::skills::get_skill(skill_id.as_str()).is_some()
            && !owned.contains(skill_id)
            && !available_skills.contains(skill_id)
        {
            available_skills.push(skill_id.clone());
        }
    }

    available_skills
}

pub(super) fn apply_circlet_of_proficiency(
    state: &mut GameState,
    player_idx: usize,
    mode: EffectMode,
) -> ResolveResult {
    use mk_types::pending::PendingCircletOfProficiency;

    let available_skills: Vec<SkillId> = match mode {
        EffectMode::Basic => circlet_basic_available_skills(state, player_idx, None),
        EffectMode::Powered => circlet_powered_available_skills(state, player_idx),
    };

    if available_skills.is_empty() {
        return ResolveResult::Skipped;
    }

    state.players[player_idx].pending.active =
        Some(ActivePending::CircletOfProficiency(PendingCircletOfProficiency {
            mode,
            available_skills,
        }));
    ResolveResult::PendingSet
}

pub(super) fn apply_mysterious_box(
    state: &mut GameState,
    player_idx: usize,
    undo: &mut Option<&mut UndoStack>,
) -> ResolveResult {
    // Reveal top artifact from artifact deck/offer.
    if state.offers.artifacts.is_empty() {
        return ResolveResult::Skipped;
    }

    // Reveal the top artifact (first in offer)
    let artifact_id = state.offers.artifacts.remove(0);

    // Look up the revealed artifact's definition
    let card_def = match mk_data::cards::get_card(artifact_id.as_str()) {
        Some(def) => def,
        None => return ResolveResult::Skipped,
    };

    if let Some(stack) = undo.as_mut() {
        stack.set_checkpoint();
    }

    // Initialize mysterious_box_state with the revealed artifact
    state.players[player_idx].mysterious_box_state = Some(MysteriousBoxState {
        revealed_artifact_id: artifact_id.clone(),
        used_as: MysteriousBoxUsage::Unused,
        played_card_from_hand_before_play: state.players[player_idx]
            .flags
            .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN),
    });

    // Build choice options:
    // Option 0: basic effect + Fame +1
    // Option 1: powered effect + Fame +1
    // Option 2: don't use (Noop)
    let options = vec![
        CardEffect::Compound {
            effects: vec![card_def.basic_effect, CardEffect::GainFame { amount: 1 }],
        },
        CardEffect::Compound {
            effects: vec![card_def.powered_effect, CardEffect::GainFame { amount: 1 }],
        },
        CardEffect::Noop,
    ];

    ResolveResult::NeedsChoiceWith(
        options,
        ChoiceResolution::MysteriousBoxUse {
            revealed_artifact_id: artifact_id,
        },
    )
}

pub(super) fn apply_druidic_staff_basic(
    state: &mut GameState,
    player_idx: usize,
) -> ResolveResult {
    // Discard a non-wound card from hand → effect based on card color.
    // White → Move 2 + all terrain replace_cost=1, Blue → 2 crystals (any color),
    // Red → ReadyUnit, Green → Heal 3.
    let (eligible_indices, options) = hand_card_effect_choices(
        &state.players[player_idx].hand,
        |card_id| {
            card_id.as_str() != CARD_WOUND && card_id.as_str() != CARD_DRUIDIC_STAFF
        },
        |card_id| {
            let color = mk_data::cards::get_card_color(card_id.as_str());
            match color {
                Some(BasicManaColor::White) => CardEffect::Compound {
                    effects: vec![
                        CardEffect::GainMove { amount: 2 },
                        CardEffect::ApplyModifier {
                            effect: ModifierEffect::TerrainCost {
                                terrain: TerrainOrAll::All,
                                amount: 0,
                                minimum: 0,
                                replace_cost: Some(1),
                                coordinate: None,
                            },
                            duration: ModifierDuration::Turn,
                            scope: ModifierScope::SelfScope,
                        },
                        CardEffect::ApplyModifier {
                            effect: ModifierEffect::RuleOverride {
                                rule: RuleOverride::IgnoreWallCost,
                            },
                            duration: ModifierDuration::Turn,
                            scope: ModifierScope::SelfScope,
                        },
                    ],
                },
                Some(BasicManaColor::Blue) => CardEffect::Compound {
                    effects: vec![
                        CardEffect::GainCrystal { color: None },
                        CardEffect::GainCrystal { color: None },
                    ],
                },
                Some(BasicManaColor::Red) => CardEffect::ReadyUnit { max_level: 255 },
                Some(BasicManaColor::Green) => CardEffect::GainHealing { amount: 3 },
                None => CardEffect::Noop,
            }
        },
    );

    if eligible_indices.is_empty() {
        return ResolveResult::Skipped;
    }

    ResolveResult::NeedsChoiceWith(
        options,
        ChoiceResolution::DiscardThenContinue {
            eligible_indices,
        },
    )
}

pub(super) fn apply_druidic_staff_powered(
    _state: &mut GameState,
    _player_idx: usize,
) -> ResolveResult {
    // Choice of 6 dual-color combinations:
    // White+Blue: Move 4 + crystals, White+Red: Move 4 + ReadyUnit,
    // White+Green: Move 4 + Heal 3, Blue+Red: 2 crystals + ReadyUnit,
    // Blue+Green: 2 crystals + Heal 3, Red+Green: ReadyUnit + Heal 3
    ResolveResult::NeedsChoice(vec![
        // White+Blue
        CardEffect::Compound {
            effects: vec![
                CardEffect::GainMove { amount: 4 },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::TerrainCost {
                        terrain: TerrainOrAll::All,
                        amount: -1,
                        minimum: 1,
                        replace_cost: None,
                        coordinate: None,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::RuleOverride {
                        rule: RuleOverride::IgnoreWallCost,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
                CardEffect::GainCrystal { color: None },
                CardEffect::GainCrystal { color: None },
            ],
        },
        // White+Red
        CardEffect::Compound {
            effects: vec![
                CardEffect::GainMove { amount: 4 },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::TerrainCost {
                        terrain: TerrainOrAll::All,
                        amount: -1,
                        minimum: 1,
                        replace_cost: None,
                        coordinate: None,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::RuleOverride {
                        rule: RuleOverride::IgnoreWallCost,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
                CardEffect::ReadyUnit { max_level: 255 },
            ],
        },
        // White+Green
        CardEffect::Compound {
            effects: vec![
                CardEffect::GainMove { amount: 4 },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::TerrainCost {
                        terrain: TerrainOrAll::All,
                        amount: -1,
                        minimum: 1,
                        replace_cost: None,
                        coordinate: None,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::RuleOverride {
                        rule: RuleOverride::IgnoreWallCost,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
                CardEffect::GainHealing { amount: 3 },
            ],
        },
        // Blue+Red
        CardEffect::Compound {
            effects: vec![
                CardEffect::GainCrystal { color: None },
                CardEffect::GainCrystal { color: None },
                CardEffect::ReadyUnit { max_level: 255 },
            ],
        },
        // Blue+Green
        CardEffect::Compound {
            effects: vec![
                CardEffect::GainCrystal { color: None },
                CardEffect::GainCrystal { color: None },
                CardEffect::GainHealing { amount: 3 },
            ],
        },
        // Red+Green
        CardEffect::Compound {
            effects: vec![
                CardEffect::ReadyUnit { max_level: 255 },
                CardEffect::GainHealing { amount: 3 },
            ],
        },
    ])
}

// =============================================================================
// Terrain-based block (Braevalar One With The Land powered)
// =============================================================================

/// Block equal to the unmodified move cost of the player's current hex.
/// Fire Block by day, Ice Block by night.
pub(super) fn apply_terrain_based_block(
    state: &mut GameState,
    player_idx: usize,
) -> ResolveResult {
    if !crate::pvp::is_in_any_combat(state) {
        return ResolveResult::Skipped;
    }

    let terrain = state.players[player_idx]
        .position
        .as_ref()
        .and_then(|pos| state.map.hexes.get(&pos.key()))
        .map(|hex| hex.terrain);

    let Some(terrain) = terrain else {
        return ResolveResult::Skipped;
    };

    let cost = match state.time_of_day {
        TimeOfDay::Day => terrain.day_cost(),
        TimeOfDay::Night => terrain.night_cost(),
    };

    let Some(cost) = cost else {
        return ResolveResult::Skipped;
    };

    let element = match state.time_of_day {
        TimeOfDay::Day => Element::Fire,
        TimeOfDay::Night => Element::Ice,
    };

    apply_gain_block(state, player_idx, cost as u32, element, None)
}

// =============================================================================
// Terrain cost reduction handlers (Druidic Paths)
// =============================================================================

pub(super) fn apply_select_hex_for_cost_reduction(
    state: &mut GameState,
    player_idx: usize,
    reduction: i32,
    minimum_cost: u32,
    source_card_id: Option<&CardId>,
) -> ResolveResult {
    use mk_types::pending::{PendingTerrainCostReduction, TerrainCostReductionMode};

    // Collect reachable hexes from current position — any hex the player
    // could potentially move to with current move_points
    let player_pos = match state.players[player_idx].position {
        Some(pos) => pos,
        None => return ResolveResult::Skipped,
    };

    // Gather all map hexes that are adjacent or nearby
    let available_coordinates: Vec<_> = state
        .map
        .hexes
        .values()
        .filter(|h| {
            h.coord != player_pos
                && h.terrain != Terrain::Ocean
                && h.terrain != Terrain::Lake
        })
        .map(|h| h.coord)
        .collect();

    if available_coordinates.is_empty() {
        return ResolveResult::Skipped;
    }

    state.players[player_idx].pending.active =
        Some(ActivePending::TerrainCostReduction(PendingTerrainCostReduction {
            mode: TerrainCostReductionMode::Hex,
            reduction,
            minimum_cost,
            source_card_id: source_card_id.cloned(),
            available_coordinates,
            available_terrains: Vec::new(),
        }));

    ResolveResult::PendingSet
}

pub(super) fn apply_select_terrain_for_cost_reduction(
    state: &mut GameState,
    player_idx: usize,
    reduction: i32,
    minimum_cost: u32,
    source_card_id: Option<&CardId>,
) -> ResolveResult {
    use mk_types::pending::{PendingTerrainCostReduction, TerrainCostReductionMode};

    let available_terrains = vec![
        Terrain::Plains,
        Terrain::Hills,
        Terrain::Forest,
        Terrain::Desert,
        Terrain::Swamp,
        Terrain::Wasteland,
    ];

    state.players[player_idx].pending.active =
        Some(ActivePending::TerrainCostReduction(PendingTerrainCostReduction {
            mode: TerrainCostReductionMode::Terrain,
            reduction,
            minimum_cost,
            source_card_id: source_card_id.cloned(),
            available_coordinates: Vec::new(),
            available_terrains,
        }));

    ResolveResult::PendingSet
}
