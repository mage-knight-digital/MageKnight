//! Advanced Action card effect handlers.

use mk_data::cards::{CARD_FORCE_OF_NATURE, CARD_RUSH_OF_ADRENALINE, CARD_WOUND};
use mk_types::effect::*;
use mk_types::enums::*;
use mk_types::ids::CardId;
use mk_types::modifier::*;
use mk_types::pending::{
    ChoiceResolution, EffectMode,
};
use mk_types::state::*;

use super::ResolveResult;
use super::utils::*;
use crate::undo::UndoStack;

// =============================================================================
// Advanced Action effect handlers
// =============================================================================

pub(super) fn apply_select_unit_for_modifier(
    state: &mut GameState,
    player_idx: usize,
    modifier: &ModifierEffect,
    duration: &ModifierDuration,
) -> ResolveResult {
    // Find eligible units (all units are either Ready or Spent — no Destroyed state)
    let eligible: Vec<usize> = state.players[player_idx]
        .units
        .iter()
        .enumerate()
        .filter(|(_, u)| {
            crate::unit_eligibility::is_unit_allowed_by_maze_restriction(
                state,
                player_idx,
                u.instance_id.as_str(),
            )
        })
        .map(|(i, _)| i)
        .collect();

    resolve_eligible_noop_choice(
        eligible,
        |unit_idx| {
            // Auto-apply to the single unit
            let player_id = state.players[player_idx].id.clone();
            let source_card = state.players[player_idx].play_area.last().cloned()
                .unwrap_or_else(|| CardId::from(CARD_FORCE_OF_NATURE));
            crate::modifiers::push_modifier(
                state,
                player_idx,
                "select_unit_mod",
                ModifierSource::Card {
                    card_id: source_card,
                    player_id,
                },
                *duration,
                ModifierScope::OneUnit { unit_index: unit_idx as u32 },
                modifier.clone(),
            );
            ResolveResult::Applied
        },
        |eligible_unit_indices| ChoiceResolution::SelectUnitModifier { eligible_unit_indices },
    )
}

pub(super) fn apply_song_of_wind_powered(
    state: &mut GameState,
    player_idx: usize,
    source_card_id: Option<&CardId>,
) -> ResolveResult {
    // Apply Move 2 and Plains/Desert/Wasteland -2 terrain cost modifiers immediately.
    super::atomic::apply_gain_move(state, player_idx, 2);
    for terrain in [Terrain::Plains, Terrain::Desert, Terrain::Wasteland] {
        super::atomic::apply_modifier(
            state,
            player_idx,
            &ModifierEffect::TerrainCost {
                terrain: TerrainOrAll::Specific(terrain),
                amount: -2,
                minimum: 0,
                replace_cost: None,
                coordinate: None,
            },
            &ModifierDuration::Turn,
            &ModifierScope::SelfScope,
            None,
        );
    }

    // When holding an Immediate Blue token, auto-pay Lake cost 0 with no decline escape hatch
    // (mirrors Secret Ways).
    if state.players[player_idx].has_immediate_spend_mana()
        && crate::mana::can_pay_color_using_immediate_mana(state, player_idx, ManaColor::Blue)
    {
        if let Some(consumed_color) = super::utils::consume_blue_lake_mana(state, player_idx) {
            super::atomic::apply_modifier(
                state,
                player_idx,
                &ModifierEffect::TerrainCost {
                    terrain: TerrainOrAll::Specific(Terrain::Lake),
                    amount: 0,
                    minimum: 0,
                    replace_cost: Some(0),
                    coordinate: None,
                },
                &ModifierDuration::Turn,
                &ModifierScope::SelfScope,
                source_card_id,
            );
            return ResolveResult::AppliedWithManaSpent(consumed_color);
        }
    }

    // Check if player can pay Blue mana (including wild Gold when allowed)
    if can_pay_blue_lake_mana(state, player_idx) {
        // Offer choice: skip or pay Blue mana for Lake cost 0
        ResolveResult::NeedsChoiceWith(
            vec![
                CardEffect::Noop,
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::TerrainCost {
                        terrain: TerrainOrAll::Specific(Terrain::Lake),
                        amount: 0,
                        minimum: 0,
                        replace_cost: Some(0),
                        coordinate: None,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
            ],
            ChoiceResolution::SongOfWindLake,
        )
    } else {
        ResolveResult::Applied
    }
}

pub(super) fn apply_rush_of_adrenaline(
    state: &mut GameState,
    player_idx: usize,
    mode: EffectMode,
    undo: &mut Option<&mut UndoStack>,
) -> ResolveResult {
    let player = &mut state.players[player_idx];
    let mut drew_card = false;

    match mode {
        EffectMode::Basic => {
            // Retroactive: draw 1 card per wound already taken this turn (up to 3)
            let wounds_taken = player.wounds_received_this_turn.hand.min(3);
            let remaining = 3 - wounds_taken;

            // Draw retroactive cards
            for _ in 0..wounds_taken {
                drew_card |= draw_one_card(player);
            }

            // Apply modifier for future wounds
            if remaining > 0 {
                let player_id = state.players[player_idx].id.clone();
                crate::modifiers::push_modifier(
                    state,
                    player_idx,
                    CARD_RUSH_OF_ADRENALINE,
                    ModifierSource::Card {
                        card_id: CardId::from(CARD_RUSH_OF_ADRENALINE),
                        player_id,
                    },
                    ModifierDuration::Turn,
                    ModifierScope::SelfScope,
                    ModifierEffect::RushOfAdrenalineActive {
                        mode: mk_types::modifier::RushOfAdrenalineMode::Basic,
                        remaining_draws: remaining,
                        thrown_first_wound: false,
                    },
                );
            }
            if drew_card {
                if let Some(stack) = undo.as_mut() {
                    stack.set_checkpoint();
                }
            }
            ResolveResult::Applied
        }
        EffectMode::Powered => {
            // Powered: throw away first wound + draw 1, then retroactive for remaining (up to 3)
            let wounds_taken = player.wounds_received_this_turn.hand;

            // Throw away first wound (remove from hand if any wound exists)
            let mut thrown = false;
            if wounds_taken > 0 {
                if let Some(wound_idx) = player.hand.iter().position(|c| c.as_str() == CARD_WOUND) {
                    player.hand.remove(wound_idx);
                    player.removed_cards.push(CardId::from(CARD_WOUND));
                    thrown = true;
                    // Draw 1 card for the thrown wound
                    drew_card |= draw_one_card(player);
                }
            }

            // Retroactive draws for remaining wounds
            let already_handled = if thrown { 1 } else { 0 };
            let retroactive = wounds_taken.saturating_sub(already_handled).min(3);
            for _ in 0..retroactive {
                drew_card |= draw_one_card(player);
            }

            // Apply modifier for future wounds
            let remaining = 3u32.saturating_sub(retroactive);
            if remaining > 0 {
                let player_id = state.players[player_idx].id.clone();
                crate::modifiers::push_modifier(
                    state,
                    player_idx,
                    CARD_RUSH_OF_ADRENALINE,
                    ModifierSource::Card {
                        card_id: CardId::from(CARD_RUSH_OF_ADRENALINE),
                        player_id,
                    },
                    ModifierDuration::Turn,
                    ModifierScope::SelfScope,
                    ModifierEffect::RushOfAdrenalineActive {
                        mode: mk_types::modifier::RushOfAdrenalineMode::Powered,
                        remaining_draws: remaining,
                        thrown_first_wound: thrown,
                    },
                );
            }
            if drew_card {
                if let Some(stack) = undo.as_mut() {
                    stack.set_checkpoint();
                }
            }
            ResolveResult::Applied
        }
    }
}

pub(super) fn apply_power_of_crystals_basic(state: &mut GameState, player_idx: usize) -> ResolveResult {
    let eligible = eligible_crystal_gain_colors(
        &state.players[player_idx].crystals,
        CrystalGainEligibility::AnyBelowMaximum,
    );
    resolve_eligible_noop_choice(
        eligible,
        |color| {
            gain_crystal_color(state, player_idx, color);
            ResolveResult::Applied
        },
        |eligible_colors| ChoiceResolution::PowerOfCrystalsGainColor { eligible_colors },
    )
}

pub(super) fn apply_power_of_crystals_powered(state: &mut GameState, player_idx: usize) -> ResolveResult {
    // Cannot use in combat
    if crate::pvp::is_in_any_combat(state) {
        return ResolveResult::Skipped;
    }

    let crystals = &state.players[player_idx].crystals;
    let complete_sets = [crystals.red, crystals.blue, crystals.green, crystals.white]
        .iter()
        .copied()
        .min()
        .unwrap_or(0) as u32;

    let options = vec![
        CardEffect::GainMove { amount: 4 + 2 * complete_sets },
        CardEffect::GainHealing { amount: 2 + complete_sets },
        CardEffect::DrawCards { count: 2 + complete_sets },
    ];
    ResolveResult::NeedsChoice(options)
}

pub(super) fn apply_crystal_mastery_basic(state: &mut GameState, player_idx: usize) -> ResolveResult {
    let eligible = eligible_crystal_gain_colors(
        &state.players[player_idx].crystals,
        CrystalGainEligibility::ExistingBelowMaximum,
    );
    resolve_eligible_noop_choice(
        eligible,
        |color| {
            gain_crystal_color(state, player_idx, color);
            ResolveResult::Applied
        },
        |eligible_colors| ChoiceResolution::CrystalMasteryGainColor { eligible_colors },
    )
}

pub(super) fn apply_crystal_mastery_powered(state: &mut GameState, player_idx: usize) -> ResolveResult {
    state.players[player_idx].flags.insert(PlayerFlags::CRYSTAL_MASTERY_POWERED_ACTIVE);
    ResolveResult::Applied
}
