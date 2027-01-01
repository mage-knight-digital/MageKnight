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
    if crate::pvp::is_in_any_combat(state) {
        return ResolveResult::Skipped;
    }
    let indices = crate::unit_eligibility::allowed_unit_indices(state, player_idx, |u| {
        u.state == UnitState::Spent
    });
    for unit_idx in indices {
        state.players[player_idx].units[unit_idx].state = UnitState::Ready;
    }
    ResolveResult::Applied
}

pub(super) fn apply_heal_all_units(state: &mut GameState, player_idx: usize) -> ResolveResult {
    if crate::pvp::is_in_any_combat(state) {
        return ResolveResult::Skipped;
    }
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

    // Apply as a turn-duration modifier that tracks fame per enemy defeated.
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
        ModifierDuration::Turn,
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
            ManaColor::Gold => effects.push(CardEffect::GainCrystal { color: None }),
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
    crate::setup::ensure_artifact_deck_initialized(state);
    // Reveal top artifact from the Artifact deck.
    if state.decks.artifact_deck.is_empty() {
        return ResolveResult::Skipped;
    }

    // Validate the top artifact definition before removing it so an unknown ID
    // cannot silently drop a card from the deck.
    let Some(card_def) = mk_data::cards::get_card(state.decks.artifact_deck[0].as_str()) else {
        return ResolveResult::Skipped;
    };
    let artifact_id = state.decks.artifact_deck.remove(0);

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

const DRUIDIC_STAFF_POWERED_PAIRS: [(BasicManaColor, BasicManaColor); 6] = [
    (BasicManaColor::White, BasicManaColor::Blue),
    (BasicManaColor::White, BasicManaColor::Red),
    (BasicManaColor::White, BasicManaColor::Green),
    (BasicManaColor::Blue, BasicManaColor::Red),
    (BasicManaColor::Blue, BasicManaColor::Green),
    (BasicManaColor::Red, BasicManaColor::Green),
];

fn is_druidic_staff_move_flags_allowed(state: &GameState, player_idx: usize) -> bool {
    if crate::pvp::is_in_any_combat(state) {
        return false;
    }
    let player = &state.players[player_idx];
    !player.flags.contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN)
        && !player.flags.contains(PlayerFlags::IS_INTERACTING)
        && !player.flags.contains(PlayerFlags::IS_RESTING)
        && !player.flags.contains(PlayerFlags::HAS_RESTED_THIS_TURN)
        && !player.flags.contains(PlayerFlags::PURSUIT_RESOLVED_THIS_TURN)
        && !player.flags.contains(PlayerFlags::MOVEMENT_ENDED_THIS_TURN)
}

pub(super) fn is_druidic_staff_move_allowed(state: &GameState, player_idx: usize) -> bool {
    is_druidic_staff_move_flags_allowed(state, player_idx)
        && !crate::skills::skills_complex::safe_space_move_destinations(
            state,
            player_idx,
            Some(0),
            true,
        )
        .is_empty()
}

fn is_druidic_staff_color_allowed(
    state: &GameState,
    player_idx: usize,
    color: BasicManaColor,
) -> bool {
    let in_combat = crate::pvp::is_in_any_combat(state);
    match color {
        BasicManaColor::White => !in_combat && is_druidic_staff_move_allowed(state, player_idx),
        BasicManaColor::Green => !in_combat,
        BasicManaColor::Blue | BasicManaColor::Red => true,
    }
}

pub(super) fn is_druidic_staff_basic_card_eligible(
    state: &GameState,
    player_idx: usize,
    card_id: &CardId,
) -> bool {
    if card_id.as_str() == CARD_WOUND || card_id.as_str() == CARD_DRUIDIC_STAFF {
        return false;
    }
    let colors = mk_data::cards::action_card_colors(card_id.as_str());
    if colors.is_empty() {
        !crate::pvp::is_in_any_combat(state)
    } else {
        colors
            .into_iter()
            .any(|color| is_druidic_staff_color_allowed(state, player_idx, color))
    }
}

fn druidic_staff_color_effect(color: BasicManaColor) -> CardEffect {
    match color {
        BasicManaColor::White => CardEffect::DruidicStaffMove,
        BasicManaColor::Blue => CardEffect::Choice {
            options: [
                BasicManaColor::Red,
                BasicManaColor::Blue,
                BasicManaColor::Green,
                BasicManaColor::White,
            ]
            .into_iter()
            .map(|c| CardEffect::Compound {
                effects: vec![
                    CardEffect::GainCrystal { color: Some(c) },
                    CardEffect::GainCrystal { color: Some(c) },
                ],
            })
            .collect(),
        },
        BasicManaColor::Red => CardEffect::ReadyUnit { max_level: 3 },
        BasicManaColor::Green => CardEffect::GainHealing { amount: 3 },
    }
}

pub(super) fn apply_druidic_staff_move(
    state: &mut GameState,
    player_idx: usize,
    undo: Option<&mut UndoStack>,
) -> ResolveResult {
    if !is_druidic_staff_move_flags_allowed(state, player_idx) {
        return ResolveResult::Skipped;
    }
    let options = crate::skills::skills_complex::safe_space_move_destinations(
        state,
        player_idx,
        Some(0),
        true,
    );
    if options.is_empty() {
        return ResolveResult::Skipped;
    }
    if options.len() == 1 {
        return match crate::skills::skills_complex::execute_flight_destination(
            state,
            player_idx,
            &options[0],
            undo,
        ) {
            Ok(()) => ResolveResult::Applied,
            Err(_) => ResolveResult::Skipped,
        };
    }
    let placeholders = vec![CardEffect::Noop; options.len()];
    ResolveResult::NeedsChoiceWith(
        placeholders,
        ChoiceResolution::FlightDestination { options },
    )
}

pub(super) fn apply_druidic_staff_basic(
    state: &mut GameState,
    player_idx: usize,
) -> ResolveResult {
    // Discard an eligible card from hand → effect based on card color (choice for dual-color AAs).
    let (eligible_indices, options) = hand_card_effect_choices(
        &state.players[player_idx].hand,
        |card_id| is_druidic_staff_basic_card_eligible(state, player_idx, card_id),
        |card_id| {
            let allowed_effects: Vec<CardEffect> =
                mk_data::cards::action_card_colors(card_id.as_str())
                    .into_iter()
                    .filter(|&color| is_druidic_staff_color_allowed(state, player_idx, color))
                    .map(druidic_staff_color_effect)
                    .collect();
            match allowed_effects.len() {
                0 => CardEffect::Noop,
                1 => allowed_effects.into_iter().next().expect("checked len == 1"),
                _ => CardEffect::Choice {
                    options: allowed_effects,
                },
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
            destination: HandCardDestination::Discard,
        },
    )
}

pub(super) fn apply_druidic_staff_powered(
    state: &mut GameState,
    player_idx: usize,
) -> ResolveResult {
    // Dual-color combinations filtered by combat / move-state gating.
    let options: Vec<CardEffect> = DRUIDIC_STAFF_POWERED_PAIRS
        .into_iter()
        .filter(|&(c1, c2)| {
            is_druidic_staff_color_allowed(state, player_idx, c1)
                && is_druidic_staff_color_allowed(state, player_idx, c2)
        })
        .map(|(c1, c2)| CardEffect::Compound {
            effects: vec![
                druidic_staff_color_effect(c1),
                druidic_staff_color_effect(c2),
            ],
        })
        .collect();

    match options.len() {
        0 => ResolveResult::Skipped,
        1 => ResolveResult::Decomposed(options),
        _ => ResolveResult::NeedsChoice(options),
    }
}

// =============================================================================
// Terrain-based block (Braevalar One With The Land powered)
// =============================================================================

/// Block equal to the unmodified move cost of the player's current hex
/// (5 on Mountain, 2 on Lake; Fire Block by day, Ice Block by night), plus any `CardBoost` bonus.
pub(super) fn apply_terrain_based_block(
    state: &mut GameState,
    player_idx: usize,
    bonus: u32,
    source_card_id: Option<&CardId>,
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

    let cost = match terrain {
        Terrain::Mountain => Some(5),
        Terrain::Lake => Some(2),
        _ => match state.time_of_day {
            TimeOfDay::Day => terrain.day_cost(),
            TimeOfDay::Night => terrain.night_cost(),
        },
    };

    let Some(cost) = cost else {
        return ResolveResult::Skipped;
    };

    let element = match state.time_of_day {
        TimeOfDay::Day => Element::Fire,
        TimeOfDay::Night => Element::Ice,
    };

    apply_gain_block(state, player_idx, cost as u32 + bonus, element, source_card_id)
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
