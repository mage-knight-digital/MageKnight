//! End turn and round management.
//!
//! Matches the TS end turn flow in:
//! - `packages/core/src/engine/commands/endTurn/index.ts`
//! - `packages/core/src/engine/commands/endTurn/cardFlow.ts`
//! - `packages/core/src/engine/commands/endTurn/playerReset.ts`
//! - `packages/core/src/engine/commands/endTurn/turnAdvancement.ts`
//! - `packages/core/src/engine/commands/endRound/index.ts`
//! - `packages/core/src/engine/commands/endRound/playerRoundReset.ts`
//! - `packages/core/src/engine/commands/endRound/timeTransition.ts`

use arrayvec::ArrayVec;
use mk_data::cards::{CARD_MYSTERIOUS_BOX, CARD_SPACE_BENDING, CARD_WOUND};
use mk_data::enemy_piles::rampaging_enemy_color;
use mk_data::levels::{get_level_from_fame, get_level_stats, is_skill_level_up};
use mk_data::pile_helpers::TokenPileStore;
use mk_data::sites::{acts_as_magical_glade, is_dark_magic_site};
use mk_data::skills::SKILL_KRANG_MASTER_OF_CHAOS;
use mk_data::tactics::{
    get_tactics_for_time, LONG_NIGHT_DECK_REFILL_COUNT, TACTIC_LONG_NIGHT, TACTIC_PLANNING,
    TACTIC_SPARING_POWER,
};
use mk_data::units::UNIT_MAGIC_FAMILIARS;
use mk_types::enums::*;
use mk_types::events::{
    GameEvent, GAME_ENDED_REASON_ALL_PLAYERS_ELIMINATED, GAME_ENDED_REASON_GAME_OVER,
    GAME_ENDED_REASON_PORTAL_RETURN_NO_WINNER, GAME_ENDED_REASON_PORTAL_RETURN_VICTORY,
};
pub use mk_types::events::GAME_ENDED_REASON_CONCEDED;
use mk_types::hex::HexCoord;
use mk_types::ids::*;
use mk_types::modifier::{ModifierEffect, ModifierSource, RuleOverride};
use mk_types::pending::{
    ActivePending, DeferredPending, PendingLevelUpReward, PendingQueue, PendingTacticDecision,
    MAX_DEEP_MINE_COLORS, MAX_DRAWN_SKILLS,
};
use mk_types::state::*;

use crate::card_play::is_rule_active;
use crate::mana;
use crate::mana::return_player_dice;
use crate::setup::create_mana_source;
use crate::undo::UndoStack;

// =============================================================================
// End turn result
// =============================================================================

/// Outcome of the end-of-Day two-die roll for the "Darkness is Coming" variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DarknessCheckOutcome {
    pub die_1: ManaColor,
    pub die_2: ManaColor,
    pub darkness_fallen: bool,
}

/// Result of ending a turn.
#[derive(Debug)]
pub enum EndTurnResult {
    /// Volkare's turn is paused for an out-of-turn response.
    VolkareInteraction,
    /// Turn ended, next player's turn.
    NextPlayer { next_player_idx: usize },
    /// Turn ended, round ended, new round starting (tactics selection).
    RoundEnded {
        new_round: u32,
        darkness_check: Option<DarknessCheckOutcome>,
    },
    /// Turn ended, game is over.
    GameEnded,
    /// Level-up rewards pending — player must resolve before card draw + turn advance.
    AwaitingLevelUpRewards,
    /// End-turn artifact choice pending (Crystal Joy, Steady Tempo, Banner Protection).
    AwaitingEndTurnChoice,
    /// Cooperative round ended; host player must remove one human-used tactic (`VoteOne`).
    AwaitingTacticRemoval,
}

/// Errors from end turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EndTurnError {
    /// Player hasn't played or discarded any card this turn (minimum turn requirement).
    MinimumTurnRequirementNotMet,
    /// Invalid player index.
    InvalidPlayerIndex,
    /// Pursuit resolution failed before ending turn.
    PursuitFailed(String),
    /// Player shares a non-exempt hex with an eligible PvP target and must move away or initiate PvP.
    MustInitiatePvp,
}

// =============================================================================
// End turn — main entry point
// =============================================================================

/// End the current player's turn, or resume at the stage saved before a choice.
pub fn end_turn(state: &mut GameState, player_idx: usize) -> Result<EndTurnResult, EndTurnError> {
    if player_idx >= state.players.len() {
        return Err(EndTurnError::InvalidPlayerIndex);
    }

    loop {
        let player = &mut state.players[player_idx];
        let next_stage = match player.end_turn_step {
            EndTurnStage::Start => {
                // Rule 5a: an empty hand with cards in the deck meets the minimum requirement.
                let rule_5a_exception = player.hand.is_empty() && !player.deck.is_empty();
                if !rule_5a_exception
                    && !player.flags.intersects(
                        PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN
                            | PlayerFlags::HAS_RESTED_THIS_TURN
                            | PlayerFlags::HAS_COMBATTED_THIS_TURN
                            | PlayerFlags::DISCARDED_CARD_THIS_TURN,
                    )
                {
                    return Err(EndTurnError::MinimumTurnRequirementNotMet);
                }
                // Mandatory PvP: if sharing a non-exempt hex with an eligible rival, the
                // player must either move off the hex or initiate PvP before ending their turn.
                if !crate::pvp::eligible_pvp_targets(state, player_idx).is_empty() {
                    return Err(EndTurnError::MustInitiatePvp);
                }
                // Rulebook "End of the Turn" step 2 (Forced Withdrawal) runs before
                // Pursuit / step 4 site benefits and before `expire_modifiers_turn_end`
                // so `TerrainSafe` is honored and site benefits apply to the destination space.
                crate::movement::apply_forced_withdrawal(state, player_idx);

                let is_coop_step8_invitee = state
                    .pending_cooperative_assault_end_turn
                    .as_ref()
                    .is_some_and(|coop| coop.proposer_idx != player_idx);
                if !is_coop_step8_invitee {
                    match crate::pursuit::resolve_pursuit_end_of_movement(
                        state, player_idx, false, false, true, None,
                    ) {
                        Ok(crate::pursuit::PursuitResolutionOutcome::Completed {
                            entered_combat: true,
                            ..
                        })
                        | Ok(crate::pursuit::PursuitResolutionOutcome::AwaitingMoveChoice {
                            ..
                        }) => {
                            return Ok(EndTurnResult::AwaitingEndTurnChoice);
                        }
                        Ok(crate::pursuit::PursuitResolutionOutcome::NotApplicable)
                        | Ok(crate::pursuit::PursuitResolutionOutcome::Completed {
                            entered_combat: false,
                            ..
                        }) => {}
                        Err(e) => {
                            return Err(EndTurnError::PursuitFailed(format!("{:?}", e)));
                        }
                    }
                }
                let player = &mut state.players[player_idx];

                player.end_turn_step = EndTurnStage::ScheduledEffects;
                // Any unanswered cooperative assault proposal expires when the proposer ends turn.
                state.pending_cooperative_assault = None;
                clear_unanswered_volkare_coop_assault(state);
                if apply_magical_glade_wound(state, player_idx) {
                    return Ok(EndTurnResult::AwaitingEndTurnChoice);
                }
                apply_mine_crystal(state, player_idx);
                if apply_deep_mine_choice(state, player_idx) {
                    return Ok(EndTurnResult::AwaitingEndTurnChoice);
                }
                EndTurnStage::ScheduledEffects
            }
            EndTurnStage::ScheduledEffects => {
                while !player.scheduled_card_effects.is_empty() {
                    let scheduled = player.scheduled_card_effects.remove(0);
                    if matches!(
                        scheduled.effect,
                        mk_types::effect::CardEndTurnEffect::OfferDeckPlacement { .. }
                            | mk_types::effect::CardEndTurnEffect::OfferDiscardReclaim { .. }
                    ) && !player.play_area.contains(&scheduled.source_card_id)
                    {
                        continue;
                    }
                    player.pending.active = Some(ActivePending::CardEndTurnEffect(
                        mk_types::pending::PendingCardEndTurnEffect {
                            source_card_id: scheduled.source_card_id,
                            effect: scheduled.effect,
                        },
                    ));
                    return Ok(EndTurnResult::AwaitingEndTurnChoice);
                }
                EndTurnStage::BannerProtection
            }
            EndTurnStage::BannerProtection => {
                player.end_turn_step = EndTurnStage::SourceOpening;
                if apply_banner_protection_choice(state, player_idx) {
                    return Ok(EndTurnResult::AwaitingEndTurnChoice);
                }
                EndTurnStage::SourceOpening
            }
            EndTurnStage::SourceOpening => {
                if check_source_opening_crystal(state, player_idx) {
                    return Ok(EndTurnResult::AwaitingEndTurnChoice);
                }
                EndTurnStage::IncantationCrystalRolls
            }
            EndTurnStage::IncantationCrystalRolls => {
                // Set next stage before rolling so pausing on CrystalRollColorChoice
                // resumes directly at PrepareLevelUps (even when KNOCKED_OUT per rulebook p.25).
                player.end_turn_step = EndTurnStage::PrepareLevelUps;
                let rolls = std::mem::take(&mut player.pending_incantation_crystal_rolls);
                if rolls > 0 {
                    crate::action_pipeline::sites::resolve_crystal_rolls(state, player_idx, rolls);
                    if state.players[player_idx].pending.active.is_some() {
                        return Ok(EndTurnResult::AwaitingEndTurnChoice);
                    }
                }
                EndTurnStage::PrepareLevelUps
            }
            EndTurnStage::PrepareLevelUps => {
                apply_mysterious_box_cleanup(state, player_idx);
                apply_crystal_mastery_return(state, player_idx);
                apply_ring_fame_bonus(state, player_idx);
                process_level_ups(state, player_idx);

                // Return the Source dice before reward selection, retaining turn effects for draw.
                return_player_dice(state, player_idx);
                reset_player_turn_mana(&mut state.players[player_idx]);
                EndTurnStage::CombatRewards
            }
            EndTurnStage::CombatRewards => {
                // Re-run level-ups in case a CrystalRoll black die (or all-capped gold die)
                // granted +1 Fame crossing a threshold before the next Unit reward or draw-up.
                process_level_ups(state, player_idx);
                if state.players[player_idx].pending.active.is_none() {
                    crate::action_pipeline::sites::promote_site_reward(state, player_idx);
                    if state.players[player_idx].pending.active.is_some() {
                        return Ok(EndTurnResult::AwaitingEndTurnChoice);
                    }
                }
                // Clear overflow mana tokens created by crystal rewards during this stage so
                // they cannot leak into the next turn.
                state.players[player_idx].pure_mana.clear();
                EndTurnStage::LevelUpRewards
            }
            EndTurnStage::LevelUpRewards => {
                return Ok(finish_end_turn_after_level_ups(state, player_idx));
            }
            EndTurnStage::AfterLongNight => {
                player.end_turn_step = EndTurnStage::Start;
                return Ok(complete_player_end_turn(state, player_idx, false));
            }
        };
        state.players[player_idx].end_turn_step = next_stage;
    }
}

/// Promote the next reward or finish the draw and advance once all rewards are resolved.
pub(crate) fn finish_end_turn_after_level_ups(
    state: &mut GameState,
    player_idx: usize,
) -> EndTurnResult {
    if promote_level_up_reward(&mut state.players[player_idx]) {
        return EndTurnResult::AwaitingLevelUpRewards;
    }

    // A legacy level-up snapshot has stage Start because the old flow already reset the turn.
    let needs_turn_reset = state.players[player_idx].end_turn_step == EndTurnStage::LevelUpRewards;
    let is_time_bending = if needs_turn_reset
        && !crate::cooperative_assault::is_extra_turn_forbidden(state, player_idx)
    {
        is_rule_active(state, player_idx, RuleOverride::TimeBendingActive)
    } else {
        false
    };
    let is_final_turn_of_round = state.end_of_round_announced_by.is_some();
    let (awaiting_long_night, cards_drawn) = if is_time_bending {
        process_time_bending_card_flow(state, player_idx);
        (false, 0)
    } else if is_final_turn_of_round {
        // End of round already announced: cards are not drawn until next round reset.
        let player = &mut state.players[player_idx];
        player.discard.append(&mut player.play_area);
        (false, 0)
    } else {
        let outcome = process_card_flow(state, player_idx);
        (outcome.awaiting_long_night, outcome.cards_drawn)
    };

    if needs_turn_reset {
        let player_id = &state.players[player_idx].id;
        crate::modifiers::expire_modifiers_turn_end(&mut state.active_modifiers, player_id);
        // Compendium Meditation S1 / Trance S1: only consume the hand-limit bonus
        // when at least one card is actually drawn; otherwise preserve it until the next draw.
        let clear_hand_limit_bonus = cards_drawn > 0;
        reset_player_turn_inner(
            &mut state.players[player_idx],
            &mut state.enemy_tokens,
            clear_hand_limit_bonus,
            true,
        );
    }

    if awaiting_long_night {
        state.players[player_idx].end_turn_step = EndTurnStage::AfterLongNight;
        return EndTurnResult::AwaitingEndTurnChoice;
    }
    complete_player_end_turn(state, player_idx, is_time_bending)
}

// =============================================================================
// Artifact end-turn steps
// =============================================================================

/// Banner of Protection: offer to remove wounds received this turn.
/// Returns true if a pending choice was created.
fn apply_banner_protection_choice(state: &mut GameState, player_idx: usize) -> bool {
    if !state.players[player_idx]
        .flags
        .contains(PlayerFlags::BANNER_OF_PROTECTION_ACTIVE)
    {
        return false;
    }
    let wounds = state.players[player_idx].wounds_received_this_turn;
    if wounds.hand == 0 && wounds.discard == 0 {
        return false;
    }
    state.players[player_idx].pending.active = Some(ActivePending::BannerProtectionChoice);
    true
}

/// Source Opening: settle any returned Source Opening for the ending player.
/// When the returner spent an extra die, auto-settles directly into `SourceOpeningReroll`
/// (granting the owner a crystal) if only 1 distinct basic color was spent, or pauses on
/// `SourceOpeningDieChoice` when 2+ distinct basic colors are eligible. Never clears
/// unreturned center placements or another player's pending Source Opening settlement.
pub(crate) fn check_source_opening_crystal(state: &mut GameState, player_idx: usize) -> bool {
    let player_id = state.players[player_idx].id.clone();
    let base_allowance = crate::mana::normal_source_dice_allowance(state, player_idx) as u32;

    while let Some(idx) = state
        .pending_source_opening_returns
        .iter()
        .rposition(|r| r.returning_player_id == player_id)
    {
        let returned = state.pending_source_opening_returns.remove(idx);

        // Require dice spent beyond both the return-time baseline and the player's
        // non-Source-Opening Source allowance so ordinary Source dice are never settled
        // as Source Opening dice even when multiple returns happen before spending.
        let required_baseline = returned.used_die_count_at_return.max(base_allowance);
        let extra_dice_used = (state.players[player_idx].used_die_ids.len() as u32)
            .saturating_sub(required_baseline);

        if extra_dice_used > 0 {
            let eligible = crate::mana::eligible_source_opening_dice(state, player_idx);
            match eligible.as_slice() {
                [] => {}
                [only] => {
                    crate::skills::skills_interactive::settle_source_opening_die(
                        state,
                        player_idx,
                        &returned.owner_id,
                        only.die_id.clone(),
                        only.color,
                    );
                    return true;
                }
                _ => {
                    state.players[player_idx].pending.active =
                        Some(ActivePending::SourceOpeningDieChoice {
                            owner_id: returned.owner_id,
                            options: eligible,
                        });
                    return true;
                }
            }
        }
    }

    false
}

/// Release the borrowed artifact even when the Box gets no end-turn effect.
fn return_box_artifact(state: &mut GameState, player_idx: usize) -> Option<MysteriousBoxUsage> {
    let box_state = state.players[player_idx].mysterious_box_state.take()?;

    // Return revealed artifact to bottom of artifact deck
    state
        .decks
        .artifact_deck
        .push(box_state.revealed_artifact_id);

    // Remove any temporary banner attachment for mysterious_box
    state.players[player_idx]
        .attached_banners
        .retain(|b| b.banner_id.as_str() != CARD_MYSTERIOUS_BOX);

    Some(box_state.used_as)
}

pub(crate) fn apply_mysterious_box_cleanup(state: &mut GameState, player_idx: usize) {
    let Some(usage) = return_box_artifact(state, player_idx) else {
        return;
    };
    let player = &mut state.players[player_idx];
    match usage {
        MysteriousBoxUsage::Unused => {
            // Return mysterious_box from play_area to hand
            if let Some(idx) = player
                .play_area
                .iter()
                .position(|c| c.as_str() == CARD_MYSTERIOUS_BOX)
            {
                player.play_area.remove(idx);
                player.hand.push(CardId::from(CARD_MYSTERIOUS_BOX));
            }
        }
        MysteriousBoxUsage::Powered => {
            // Remove mysterious_box from play_area to removed_cards
            if let Some(idx) = player
                .play_area
                .iter()
                .position(|c| c.as_str() == CARD_MYSTERIOUS_BOX)
            {
                player.play_area.remove(idx);
                player.removed_cards.push(CardId::from(CARD_MYSTERIOUS_BOX));
            }
        }
        MysteriousBoxUsage::Banner => {
            // Move mysterious_box from play_area to discard
            if let Some(idx) = player
                .play_area
                .iter()
                .position(|c| c.as_str() == CARD_MYSTERIOUS_BOX)
            {
                player.play_area.remove(idx);
                player.discard.push(CardId::from(CARD_MYSTERIOUS_BOX));
            }
        }
        MysteriousBoxUsage::Basic => {
            // Basic: stays in play_area, normal card flow moves it to discard
        }
    }
}

/// Crystal Mastery return: return spent crystals if powered was active.
fn apply_crystal_mastery_return(state: &mut GameState, player_idx: usize) {
    let player = &mut state.players[player_idx];
    if !player
        .flags
        .contains(PlayerFlags::CRYSTAL_MASTERY_POWERED_ACTIVE)
    {
        return;
    }
    let spent = player.spent_crystals_this_turn;
    player.crystals.red = (player.crystals.red + spent.red).min(mana::MAX_CRYSTALS_PER_COLOR);
    player.crystals.blue = (player.crystals.blue + spent.blue).min(mana::MAX_CRYSTALS_PER_COLOR);
    player.crystals.green =
        (player.crystals.green + spent.green).min(mana::MAX_CRYSTALS_PER_COLOR);
    player.crystals.white =
        (player.crystals.white + spent.white).min(mana::MAX_CRYSTALS_PER_COLOR);
}

/// Ring artifact fame bonus: +1 fame per spell cast of the ring's color.
fn apply_ring_fame_bonus(state: &mut GameState, player_idx: usize) {
    let player_id = state.players[player_idx].id.clone();
    let mut total_fame: u32 = 0;

    for m in &state.active_modifiers {
        if m.created_by_player_id != player_id {
            continue;
        }
        if !matches!(m.duration, mk_types::modifier::ModifierDuration::Turn) {
            continue;
        }
        if let ModifierEffect::EndlessMana { ref colors } = m.effect {
            // Find the ring's color (first non-Black color)
            let ring_color = colors.iter().find(|c| **c != ManaColor::Black);
            if let Some(color) = ring_color {
                let spell_count = state.players[player_idx]
                    .spells_cast_by_color_this_turn
                    .get(color)
                    .copied()
                    .unwrap_or(0);
                total_fame += spell_count;
            }
        }
    }

    if total_fame > 0 {
        crate::fame::award_fame(state, player_idx, total_fame);
    }
}

/// Mountain Lore hand limit bonus: +1 on hills, +2 on mountains.
fn compute_mountain_lore_bonus(state: &GameState, player_idx: usize) -> usize {
    let Some(terrain) = player_hex(state, player_idx).map(|h| h.terrain) else {
        return 0;
    };

    let player_id = &state.players[player_idx].id;
    let mut bonus: u32 = 0;

    for m in &state.active_modifiers {
        if m.created_by_player_id != *player_id {
            continue;
        }
        if let ModifierEffect::MountainLoreHandLimit {
            hills_bonus,
            mountain_bonus,
        } = m.effect
        {
            match terrain {
                Terrain::Mountain => bonus += mountain_bonus,
                Terrain::Hills => bonus += hills_bonus,
                _ => {}
            }
        }
    }

    bonus as usize
}

// =============================================================================
// Level-up processing
// =============================================================================

/// Public wrapper for `process_level_ups` (retained for test setup only).
pub fn process_level_ups_pub(state: &mut GameState, player_idx: usize) {
    process_level_ups(state, player_idx);
}

/// Advance after a turn whose card flow and cleanup are complete.
pub fn advance_turn_pub(state: &mut GameState, player_idx: usize) -> EndTurnResult {
    advance_turn(state, player_idx, false)
}

/// Forfeit turn: minimal reset (return dice, clear turn state) WITHOUT site benefits
/// (no mine crystal, no magical glade mana, no artifact end-turn steps).
///
/// Used when a player has no cards (hand + deck empty) and end of round was already
/// announced by another player. Forfeiting blocks site benefits for that turn.
pub fn forfeit_turn(state: &mut GameState, player_idx: usize) -> Result<EndTurnResult, EndTurnError> {
    if player_idx >= state.players.len() {
        return Err(EndTurnError::InvalidPlayerIndex);
    }

    // Mandatory PvP: mirror `end_turn`'s guard so a depleted player sharing a non-exempt
    // hex with an eligible rival cannot dodge PvP via ForfeitTurn.
    if !crate::pvp::eligible_pvp_targets(state, player_idx).is_empty() {
        return Err(EndTurnError::MustInitiatePvp);
    }

    // Clear any unanswered cooperative assault proposal or lingering PvP state before forfeiting turn.
    state.pending_cooperative_assault = None;
    clear_unanswered_volkare_coop_assault(state);
    state.pvp_combat = None;

    // Rulebook "End of the Turn" step 2 (Forced Withdrawal) still applies when a turn
    // ends via ForfeitTurn after moving onto an unsafe space earlier in the turn
    // (e.g., hand and deck emptied during combat after assaulting from an unsafe hex).
    crate::movement::apply_forced_withdrawal(state, player_idx);

    // If Banner of Protection is active and wounds were received this turn (including from
    // Forced Withdrawal), pause for BannerProtectionChoice while `play_area` and turn flags
    // are still intact. Leaving `end_turn_step == EndTurnStage::Start` signals
    // `apply_resolve_banner_protection` to resume via `finish_forfeit_turn_after_banner`.
    if apply_banner_protection_choice(state, player_idx) {
        return Ok(EndTurnResult::AwaitingEndTurnChoice);
    }

    finish_forfeit_turn_after_banner(state, player_idx)
}

/// Complete turn forfeiture after any pending `BannerProtectionChoice` resolves,
/// preserving `ForfeitTurn`'s no-draw and no-site-benefits cleanup.
pub(crate) fn finish_forfeit_turn_after_banner(
    state: &mut GameState,
    player_idx: usize,
) -> Result<EndTurnResult, EndTurnError> {
    // In Solo (or lone survivor), forfeiting at turn start with empty hand & deck is
    // the sole human End-of-Round announcement path (Rulebook Round Flow §4b & §3b).
    // Defer when this is the final scenario turn so the +5 "End of Round not announced"
    // Time Efficiency bonus is preserved.
    let solo_just_announced = active_player_count(state) == 1
        && state.end_of_round_announced_by.is_none()
        && state.players[player_idx].hand.is_empty()
        && state.players[player_idx].deck.is_empty()
        && crate::legal_actions::turn_options::is_at_turn_start(state, player_idx)
        && !(state.scenario_end_triggered && state.final_turns_remaining == Some(1));

    // Flush any cards played earlier this turn to discard so they never linger in
    // play_area if Forced Withdrawal added Wound(s) to hand.
    let player = &mut state.players[player_idx];
    player.discard.append(&mut player.play_area);

    // Reveal any Ghostly Attack token(s) triggered this turn before advancing.
    crate::ghostly_attacks::reveal_and_replenish_for_player(state, player_idx);

    // Minimal turn cleanup (return dice, expire Turn modifiers, reset flags/mana) —
    // no site benefits and no card draw.
    cleanup_turn_without_draw(state, player_idx);

    if solo_just_announced {
        let player_id = state.players[player_idx].id.clone();
        state.end_of_round_announced_by = Some(player_id);
        if consume_final_turn(state) {
            return Ok(EndTurnResult::GameEnded);
        }
        // Per the printed rulebook, let the Dummy take its one final turn when it
        // hasn't already announced and scenario end hasn't triggered.
        if !state.scenario_end_triggered
            && state.dummy_player.is_some()
            && !state.turn_order.is_empty()
        {
            let mut next_turn_idx =
                (state.current_player_index as usize + 1) % state.turn_order.len();
            advance_past_non_player_turns(state, &mut next_turn_idx, None);
            if state.game_ended || state.turn_order.is_empty() {
                return Ok(EndTurnResult::GameEnded);
            }
        }
        return Ok(finish_round(state));
    }

    // Advance to next player
    Ok(advance_turn(state, player_idx, false))
}

/// Award any uncollected Blitz `fame_per_level_crossed` bonus Fame (including cascades)
/// without advancing `player.level`, stats, or skill rewards.
///
/// Tracks the highest processed level in `player.blitz_bonus_level` (floored by `player.level`)
/// so subsequent flushes and `process_level_ups` never double-award, including when a
/// Magical Seal clamps the awarded Fame.
pub(crate) fn flush_blitz_level_bonus(state: &mut GameState, player_idx: usize) {
    let bonus_per_line = state.scenario_config.fame_per_level_crossed;
    if bonus_per_line == 0 {
        return;
    }
    loop {
        let player = &state.players[player_idx];
        let old_bonus_level = player.level.max(player.blitz_bonus_level);
        let new_level = get_level_from_fame(player.fame);
        if new_level <= old_bonus_level {
            break;
        }
        let lines_crossed = new_level - old_bonus_level;
        state.players[player_idx].blitz_bonus_level = new_level;
        crate::fame::award_fame(state, player_idx, bonus_per_line * lines_crossed);
    }
}

/// Process any level-ups earned by the player based on current fame.
///
/// Updates level, armor, hand_limit, and command_tokens from the level stats table.
/// For even levels (2, 4, 6, 8, 10), draws hero skills and queues level-up rewards
/// as deferred pending entries.
fn process_level_ups(state: &mut GameState, player_idx: usize) {
    flush_blitz_level_bonus(state, player_idx);

    let old_level = state.players[player_idx].level;
    let new_level = get_level_from_fame(state.players[player_idx].fame);
    if new_level <= old_level {
        if state.players[player_idx].blitz_bonus_level <= old_level {
            state.players[player_idx].blitz_bonus_level = 0;
        }
        return;
    }

    let stats = get_level_stats(new_level);
    let player = &mut state.players[player_idx];
    player.level = new_level;
    if player.blitz_bonus_level <= new_level {
        player.blitz_bonus_level = 0;
    }
    player.armor = stats.armor;
    player.hand_limit = stats.hand_limit;
    player.command_tokens = stats.command_slots;

    queue_level_up_rewards(player, old_level, new_level, &mut state.rng);
    crate::ghostly_attacks::record_level_up_trigger(state, player_idx, new_level);
}

/// Draw after scenario skill exclusions, using the same order at setup and during play.
pub(crate) fn queue_level_up_rewards(
    player: &mut PlayerState,
    old_level: u32,
    new_level: u32,
    rng: &mut mk_types::rng::RngState,
) {
    let mut rewards = Vec::new();
    for level in (old_level + 1)..=new_level {
        if !is_skill_level_up(level) {
            continue;
        }
        rng.shuffle(&mut player.remaining_hero_skills);
        let drawn_skills = std::iter::from_fn(|| player.remaining_hero_skills.pop())
            .take(MAX_DRAWN_SKILLS)
            .collect();
        rewards.push(PendingLevelUpReward {
            level: level as u8,
            drawn_skills,
            phase: mk_types::pending::LevelUpRewardPhase::SelectSkill,
        });
    }
    if !rewards.is_empty() {
        player.pending.deferred.push(DeferredPending::LevelUpRewards(rewards));
    }
}

/// Promote the first deferred level-up reward to active pending.
/// Returns true if a reward was promoted (caller should defer card draw).
pub(crate) fn promote_level_up_reward(player: &mut PlayerState) -> bool {

    // Find the LevelUpRewards entry in deferred
    let deferred_idx = player
        .pending
        .deferred
        .iter()
        .position(|d| matches!(d, DeferredPending::LevelUpRewards(_)));

    let Some(idx) = deferred_idx else {
        return false;
    };

    // Extract the rewards vec
    let DeferredPending::LevelUpRewards(ref mut rewards) =
        player.pending.deferred[idx]
    else {
        return false;
    };

    if rewards.is_empty() {
        player.pending.deferred.remove(idx);
        return false;
    }

    // Pop the first reward and set as active pending
    let reward = rewards.remove(0);
    if rewards.is_empty() {
        player.pending.deferred.remove(idx);
    }

    player.pending.active = Some(ActivePending::LevelUpReward(reward));
    true
}

// =============================================================================
// Card flow
// =============================================================================

/// Count hand limit bonus from adjacent conquered Cities, Keeps, and Volkare's Camp.
///
/// - **Keep**: when on or adjacent to an owned conquered Keep (or allied Keep in team/coop
///   scenarios), bonus equals the number of conquered Keeps owned by this player anywhere on
///   the map (rulebook p. 10).
/// - **Volkare's Camp** (city-replacement variant): when on or adjacent to a conquered Camp
///   where this player has at least one Shield token, bonus equals `owned_keep_count` plus
///   `+1` if this player is the Camp leader (does not double-count an adjacent owned Keep).
/// - **City**: +2 if player is the leader (most shield tokens; tie-break = first placed),
///   +1 if player has shield tokens but is not the leader (or +1 in friendly-city scenarios).
/// - When multiple bonuses apply (Keep/Camp and City, or multiple Cities), only the highest
///   bonus is used (rulebook p. 4 & p. 10).
pub(crate) fn count_adjacent_site_hand_bonus(state: &GameState, player_idx: usize) -> usize {
    let player_pos = match state.players[player_idx].position {
        Some(pos) => pos,
        None => return 0,
    };
    let player_id = &state.players[player_idx].id;

    // Collect the player's hex + 6 neighbors
    let mut hexes_to_check = vec![player_pos];
    hexes_to_check.extend_from_slice(&player_pos.neighbors());

    let is_coop = mk_data::scenarios::is_cooperative_scenario(&state.scenario_config);
    let is_team_or_coop = is_coop || state.scenario_config.teams_enabled;
    let is_owned_keep = |hex_state: &HexState, site: &Site| -> bool {
        site.owner.as_ref() == Some(player_id)
            || (site.owner.is_none() && hex_state.shield_tokens.contains(player_id))
    };
    let is_qualifying_keep = |hex_state: &HexState, site: &Site| -> bool {
        if is_team_or_coop {
            if let Some(owner) = site.owner.as_ref() {
                owner == player_id || crate::teams::are_allies(state, player_id, owner)
            } else {
                hex_state
                    .shield_tokens
                    .iter()
                    .any(|owner| owner == player_id || crate::teams::are_allies(state, player_id, owner))
            }
        } else {
            is_owned_keep(hex_state, site)
        }
    };
    let owned_keep_count = state
        .map
        .hexes
        .values()
        .filter(|h| {
            h.site.as_ref().is_some_and(|s| {
                s.site_type == SiteType::Keep && s.is_conquered && is_owned_keep(h, s)
            })
        })
        .count();
    let camp_hand_info = crate::volkare::conquered_volkare_camp_at_or_adjacent(state, player_pos)
        .and_then(|camp| {
            let camp_hex = state.map.hexes.get(&camp.coord.key())?;
            if !camp_hex.shield_tokens.contains(player_id) {
                return None;
            }
            let is_camp_leader = resolve_city_leader(&camp_hex.shield_tokens) == Some(player_id);
            Some(owned_keep_count + usize::from(is_camp_leader))
        });
    let mut adjacent_to_qualifying_keep = false;
    let mut max_city_bonus = 0usize;

    let mut visited_city_anchors = std::collections::BTreeSet::new();
    for coord in &hexes_to_check {
        let key = coord.key();
        if let Some(hex_state) = state.map.hexes.get(&key) {
            if let Some(ref site) = hex_state.site {
                if !site.is_conquered {
                    continue;
                }
                match site.site_type {
                    SiteType::Keep if is_qualifying_keep(hex_state, site) => {
                        adjacent_to_qualifying_keep = true;
                    }
                    SiteType::City
                        if !site.is_burned
                            && !state.scenario_config.is_destroyed_city(site.site_type) =>
                    {
                        let anchor = crate::movement::city_anchor_coord(state, *coord);
                        if !visited_city_anchors.insert((anchor.q, anchor.r)) {
                            continue;
                        }
                        let Some(anchor_hex) = state.map.hexes.get(&anchor.key()) else {
                            continue;
                        };
                        let anchor_site = anchor_hex.site.as_ref();
                        if anchor_site.is_some_and(|s| s.is_burned)
                            || !anchor_hex.shield_tokens.contains(player_id)
                        {
                            continue;
                        }
                        let city_bonus = if state.scenario_config.cities_friendly_no_leader
                            || (state.scenario_config.faction_tile_rules
                                != mk_types::enums::FactionTileRules::None
                                && anchor_site.is_some_and(|s| s.owner.is_none()))
                        {
                            1
                        } else {
                            city_leader_bonus(player_id, &anchor_hex.shield_tokens)
                        };
                        max_city_bonus = max_city_bonus.max(city_bonus);
                    }
                    _ => {}
                }
            }
        }
    }

    let keep_bonus = match camp_hand_info {
        Some(camp_bonus) => camp_bonus,
        None if adjacent_to_qualifying_keep => owned_keep_count,
        None => 0,
    };
    // Rulebook p. 4 & p. 10: when near both Keep/Camp and City, apply only the higher bonus.
    keep_bonus.max(max_city_bonus)
}

/// Resolve the City Leader from a city hex's chronological `shield_tokens` slice.
///
/// The player with the most shield tokens is the leader. Ties are broken by earliest
/// placement order (the first player among those tied to have placed a shield in
/// `shield_tokens`, matching rulebook p.10 "City Leader"). Returns `None` when empty.
pub(crate) fn resolve_city_leader(
    shield_tokens: &[mk_types::ids::PlayerId],
) -> Option<&mk_types::ids::PlayerId> {
    let mut best: Option<(&mk_types::ids::PlayerId, usize)> = None;
    for (idx, token) in shield_tokens.iter().enumerate() {
        // Count each player on first occurrence so ties preserve earliest placement order.
        if shield_tokens[..idx].contains(token) {
            continue;
        }
        let count = shield_tokens[idx..].iter().filter(|id| *id == token).count();
        if best.is_none_or(|(_, best_count)| count > best_count) {
            best = Some((token, count));
        }
    }
    best.map(|(id, _)| id)
}

/// Determine the hand limit bonus for a player with at least one shield at a conquered city.
///
/// The City Leader gets +2; other players with tokens get +1.
fn city_leader_bonus(
    player_id: &mk_types::ids::PlayerId,
    shield_tokens: &[mk_types::ids::PlayerId],
) -> usize {
    if resolve_city_leader(shield_tokens) == Some(player_id) {
        2
    } else {
        1
    }
}

/// Returns true when the player has Long Night unflipped, an empty Deed deck, and a non-empty discard pile.
pub(crate) fn can_activate_long_night(player: &PlayerState) -> bool {
    !player.flags.contains(PlayerFlags::TACTIC_FLIPPED)
        && player.selected_tactic.as_ref().map(|t| t.as_str()) == Some(TACTIC_LONG_NIGHT)
        && player.deck.is_empty()
        && !player.discard.is_empty()
}

/// Execute Long Night: flip the tactic, shuffle discard pile, and move up to 3 cards into the Deed deck.
pub(crate) fn execute_long_night(state: &mut GameState, player_idx: usize) {
    state.players[player_idx]
        .flags
        .insert(PlayerFlags::TACTIC_FLIPPED);
    let discard = &mut state.players[player_idx].discard;
    state.rng.shuffle(discard);
    let player = &mut state.players[player_idx];
    let move_count = LONG_NIGHT_DECK_REFILL_COUNT.min(player.discard.len());
    for _ in 0..move_count {
        let card = player.discard.remove(0);
        player.deck.push(card);
    }
}

/// Draw cards from the player's Deed deck until reaching `draw_limit` or emptying the deck.
/// Returns the number of cards actually drawn.
pub(crate) fn draw_up_to_limit(player: &mut PlayerState, draw_limit: usize) -> usize {
    let mut drawn = 0;
    while player.hand.len() < draw_limit {
        if player.deck.is_empty() {
            break;
        }
        let card = player.deck.remove(0);
        player.hand.push(card);
        drawn += 1;
    }
    drawn
}

struct CardFlowOutcome {
    awaiting_long_night: bool,
    cards_drawn: usize,
}

/// Move play area to discard, draw up to hand limit.
///
/// If the Deed deck empties before reaching `draw_limit` and Long Night can be activated,
/// creates `PendingTacticDecision::LongNight` and sets `awaiting_long_night = true`
/// so the player can activate Long Night mid-draw and continue drawing.
fn process_card_flow(state: &mut GameState, player_idx: usize) -> CardFlowOutcome {
    // Compute bonuses before mutable borrow (needs shared access to map and modifiers)
    let site_bonus = count_adjacent_site_hand_bonus(state, player_idx);
    let mountain_lore_bonus = compute_mountain_lore_bonus(state, player_idx);

    let player = &mut state.players[player_idx];

    // Move play area → discard
    player.discard.append(&mut player.play_area);

    // Draw up to hand limit (base hand_limit from level stats)
    // Planning tactic: +1 hand limit when drawing up (if hand has ≥2 cards)
    let planning_bonus = if player.selected_tactic.as_ref().map(|t| t.as_str()) == Some(TACTIC_PLANNING)
        && player.hand.len() >= 2
    {
        1
    } else {
        0
    };
    let draw_limit = (player.hand_limit as usize)
        + planning_bonus
        + (player.meditation_hand_limit_bonus as usize)
        + site_bonus
        + mountain_lore_bonus;

    let cards_drawn = draw_up_to_limit(player, draw_limit);

    if player.hand.len() < draw_limit && can_activate_long_night(player) {
        player.pending.active = Some(ActivePending::TacticDecision(
            PendingTacticDecision::LongNight { draw_limit },
        ));
        return CardFlowOutcome {
            awaiting_long_night: true,
            cards_drawn,
        };
    }

    CardFlowOutcome {
        awaiting_long_night: false,
        cards_drawn,
    }
}

/// Resolve the card ID to set aside for an active `TimeBendingActive` modifier,
/// falling back to `CARD_SPACE_BENDING` if no card-sourced modifier is found.
fn time_bending_set_aside_card_id(state: &GameState, player_idx: usize) -> &str {
    let target = crate::modifiers::ModifierTarget::Player(&state.players[player_idx].id);
    state
        .active_modifiers
        .iter()
        .rev()
        .find_map(|m| {
            if !crate::modifiers::modifier_applies_to_in_state(state, m, target) {
                return None;
            }
            if matches!(
                m.effect,
                ModifierEffect::RuleOverride {
                    rule: RuleOverride::TimeBendingActive
                }
            ) {
                if let ModifierSource::Card { ref card_id, .. } = m.source {
                    return Some(card_id.as_str());
                }
            }
            None
        })
        .unwrap_or(CARD_SPACE_BENDING)
}

/// Time Bending card flow: return played cards to hand (except the casting card),
/// set aside at most one matching copy of the casting card, skip draw phase.
///
/// Matches TS `processTimeBendingCardFlow()` in `cardFlow.ts`.
fn process_time_bending_card_flow(state: &mut GameState, player_idx: usize) {
    let set_aside_card_id = time_bending_set_aside_card_id(state, player_idx).to_owned();
    let player = &mut state.players[player_idx];

    // Separate at most one matching casting card from other play area cards
    let mut return_to_hand = Vec::new();
    let mut set_aside = Vec::new();
    for card in player.play_area.drain(..) {
        if set_aside.is_empty() && card.as_str() == set_aside_card_id {
            set_aside.push(card);
        } else {
            return_to_hand.push(card);
        }
    }

    // Return other played cards to hand
    player.hand.append(&mut return_to_hand);

    // Set aside the casting card (returned at round end)
    player.time_bending_set_aside_cards.append(&mut set_aside);

    // No draw phase — player keeps their current hand
}

// =============================================================================
// Player turn reset
// =============================================================================

pub(crate) fn reset_player_turn_mana(player: &mut PlayerState) {
    player.pure_mana.clear();
    player.used_die_ids.clear();
    player.mana_draw_die_ids.clear();
    player.mana_used_this_turn.clear();
}

/// Reset all turn-specific state on a player.
///
/// Matches TS `createResetPlayer()` in `playerReset.ts`.
/// Fields that persist across turns (fame, level, crystals, skills, units, etc.)
/// are left unchanged.
#[cfg(test)]
pub(crate) fn reset_player_turn(state: &mut GameState, player_idx: usize) {
    let player = &mut state.players[player_idx];
    reset_player_turn_mana(player);
    reset_player_turn_inner(player, &mut state.enemy_tokens, true, true);
}

/// Clean up a turn that ends without drawing cards (forfeit or flipped-token skip).
/// Returns held Source dice and expires `Turn`-duration modifiers before wiping per-turn
/// mana tracking so `taken_by_player_id` and `ExtraSourceDie`/`SourceBlocked` never leak.
fn cleanup_turn_without_draw(state: &mut GameState, player_idx: usize) {
    return_player_dice(state, player_idx);
    let player_id = state.players[player_idx].id.clone();
    state
        .pending_source_opening_returns
        .retain(|r| r.returning_player_id != player_id);
    crate::modifiers::expire_modifiers_turn_end(&mut state.active_modifiers, &player_id);
    flush_blitz_level_bonus(state, player_idx);
    let player = &mut state.players[player_idx];
    reset_player_turn_mana(player);
    reset_player_turn_inner(player, &mut state.enemy_tokens, false, false);
}

pub(crate) fn cleanup_limited_combat_turn(state: &mut GameState, player_idx: usize) {
    return_box_artifact(state, player_idx);
    let player = &mut state.players[player_idx];
    player.discard.append(&mut player.play_area);
    player.flags.remove(PlayerFlags::IS_OUT_OF_TURN_LIMITED_COMBAT);
    cleanup_turn_without_draw(state, player_idx);
}

fn reset_player_turn_inner(
    player: &mut PlayerState,
    enemy_tokens: &mut EnemyTokenPiles,
    clear_hand_limit_bonus: bool,
    open_master_of_chaos_free_rotate: bool,
) {
    player.move_points = 0;
    player.influence_points = 0;
    player.healing_points = 0;
    crate::combat::clear_attack_defeat_trackers(player);

    // Clear all turn flags (preserve non-turn flags)
    player.flags.remove(PlayerFlags::USED_MANA_FROM_SOURCE);
    player.flags.remove(PlayerFlags::HAS_MOVED_THIS_TURN);
    player.flags.remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    player.flags.remove(PlayerFlags::HAS_COMBATTED_THIS_TURN);
    player.flags.remove(PlayerFlags::PURSUIT_RESOLVED_THIS_TURN);
    player.flags.remove(PlayerFlags::MOVEMENT_ENDED_THIS_TURN);
    player
        .flags
        .remove(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    player.flags.remove(PlayerFlags::HAS_PLUNDERED_THIS_TURN);
    player
        .flags
        .remove(PlayerFlags::HAS_RECRUITED_UNIT_THIS_TURN);
    player.flags.remove(PlayerFlags::IS_RESTING);
    player.flags.remove(PlayerFlags::HAS_RESTED_THIS_TURN);
    player.flags.remove(PlayerFlags::KNOCKED_OUT);
    player.flags.remove(PlayerFlags::WOUND_IMMUNITY_ACTIVE);
    player
        .flags
        .remove(PlayerFlags::BANNER_OF_PROTECTION_ACTIVE);
    player
        .flags
        .remove(PlayerFlags::CRYSTAL_MASTERY_POWERED_ACTIVE);
    player
        .flags
        .remove(PlayerFlags::REPUTATION_BONUS_APPLIED_THIS_TURN);
    player.flags.remove(PlayerFlags::IS_INTERACTING);
    player
        .flags
        .remove(PlayerFlags::IS_PEACEFUL_MOMENT_HEALING);
    player
        .flags
        .remove(PlayerFlags::PEACEFUL_MOMENT_ALLOW_REFRESH);
    player
        .flags
        .remove(PlayerFlags::DISCARDED_CARD_THIS_TURN);
    player
        .flags
        .remove(PlayerFlags::CARD_BOOST_COMBO_ACTIVE);
    player.flags.remove(PlayerFlags::SPARING_POWER_USED_THIS_TURN);
    player.flags.remove(PlayerFlags::HAS_LEFT_TURN_START);
    player.last_move_from = None;

    // Clear combat accumulator
    player.combat_accumulator = CombatAccumulator::default();
    player.maze_entry = None;

    // Clear turn tracking
    player.enemies_defeated_this_turn = 0;
    crate::combat::flush_keepable_enemy_tokens(player, enemy_tokens);
    player.cards_played_this_turn = 0;
    player.wounds_healed_from_hand_this_turn = 0;
    player.units_healed_this_turn.clear();
    player.units_attacked_or_blocked_this_turn.clear();
    player.units_recruited_this_interaction.clear();
    player.units_recruited_this_turn.clear();
    player.spell_colors_cast_this_turn.clear();
    player.spells_cast_by_color_this_turn.clear();
    if clear_hand_limit_bonus {
        player.meditation_hand_limit_bonus = 0;
    }
    player.wounds_received_this_turn = WoundsReceived::default();
    player.spent_crystals_this_turn = Crystals::default();

    // Clear tactic per-turn state (but preserve stored_mana_die across turns)
    player.tactic_state.mana_steal_used_this_turn = false;
    player.tactic_state.mana_search_used_this_turn = false;

    // Master of Chaos: set free_rotate_available if skill was NOT used this turn
    // (only after an actual turn, never on forfeit/skipped/limited-combat cleanup).
    // Must check BEFORE clearing used_this_turn cooldowns.
    if open_master_of_chaos_free_rotate {
        if let Some(ref mut moc) = player.master_of_chaos_state {
            let skill_id = SkillId::from(SKILL_KRANG_MASTER_OF_CHAOS);
            if !player.skill_cooldowns.used_this_turn.contains(&skill_id) {
                moc.free_rotate_available = true;
            }
        }
    }

    // Clear skill cooldowns (active_until_next_turn expires)
    player.skill_cooldowns.active_until_next_turn.clear();
    player.skill_cooldowns.used_this_turn.clear();

    // Faction tokens: reset per-turn same-name cooldown and unlock newly acquired tokens.
    player.used_faction_tokens_this_turn.clear();
    for token in &mut player.faction_tokens {
        token.acquired_this_turn = false;
    }

    player.mysterious_box_state = None;
    player.end_turn_step = EndTurnStage::Start;
    player.scheduled_card_effects.clear();
    player.turn_move_history.clear();
}

// =============================================================================
// Turn advancement
// =============================================================================

/// Refresh or clear a deferred turn-start tactic pending (`Rethink`, `Preparation`,
/// `ManaSteal`) against the player's live hand, deck, and Mana Source using the shared
/// builder in `action_pipeline::tactics`.
pub(crate) fn refresh_or_clear_turn_start_tactic_pending(state: &mut GameState, player_idx: usize) {
    use mk_data::tactics::{TACTIC_MANA_STEAL, TACTIC_PREPARATION, TACTIC_RETHINK};
    use mk_types::pending::{SubsetSelectionKind, SubsetSelectionState};

    let tactic_id = match state.players[player_idx].pending.active.as_ref() {
        Some(ActivePending::SubsetSelection(SubsetSelectionState {
            kind: SubsetSelectionKind::Rethink,
            ..
        })) => TACTIC_RETHINK,
        Some(ActivePending::TacticDecision(PendingTacticDecision::Preparation { .. })) => {
            TACTIC_PREPARATION
        }
        Some(ActivePending::TacticDecision(PendingTacticDecision::ManaSteal)) => TACTIC_MANA_STEAL,
        _ => return,
    };
    state.players[player_idx].pending.active =
        crate::action_pipeline::build_turn_start_tactic_pending(state, player_idx, tactic_id);
}

/// Finish a player's `EndTurn`: either advance cooperative assault Step 8 to the
/// next participant in cyclic Round Order, or run normal turn/round advancement.
fn complete_player_end_turn(
    state: &mut GameState,
    player_idx: usize,
    is_time_bending: bool,
) -> EndTurnResult {
    let finishing_id = state.players[player_idx].id.clone();
    if state.pending_ghostly_attack.as_ref().is_some_and(|attack| {
        attack.phase == GhostlyAttackPhase::InFullTurn && attack.target_player_idx == player_idx
    }) {
        state.pending_ghostly_attack = None;
    }
    crate::ghostly_attacks::reveal_and_replenish_for_player(state, player_idx);
    if state.pending_volkare_attack.as_ref().is_some_and(|attack| {
        attack.phase == VolkareAttackPhase::InFullTurn && attack.target_player_idx == player_idx
    }) {
        // The skipped regular slot consumes the defender's final turn exactly once.
        if check_round_end(state, player_idx) {
            let outcome = take_volkare_attack_outcome(state);
            let step = crate::volkare::on_volkare_attack_finished(state, outcome);
            if state.game_ended {
                return EndTurnResult::GameEnded;
            }
            if step == crate::volkare::VolkareTurnOutcome::PausedForInteraction {
                return EndTurnResult::VolkareInteraction;
            }
            return finish_round(state);
        }
        return finish_volkare_turn_and_advance(state);
    }
    let is_current_step8_participant = state
        .pending_cooperative_assault_end_turn
        .as_ref()
        .and_then(|step8| step8.participant_order.first())
        .is_some_and(|first_id| *first_id == finishing_id);

    if is_current_step8_participant {
        // Restore any turn-start tactic pending that was stashed while this invitee
        // took their Step 8 window. Defer refreshing/clearing against Source/hand/deck
        // until the player's own turn actually begins (`advance_turn`)
        // so a temporarily depleted Source during Step 8 doesn't prematurely drop ManaSteal
        // before earlier players reroll Source dice.
        state.players[player_idx]
            .pending
            .restore_stashed_turn_start_pending();

        let has_more = state
            .pending_cooperative_assault_end_turn
            .as_ref()
            .is_some_and(|step8| step8.participant_order.len() > 1);

        if has_more {
            let next_id = {
                let step8 = state
                    .pending_cooperative_assault_end_turn
                    .as_mut()
                    .expect("pending_cooperative_assault_end_turn verified present");
                if player_idx == step8.proposer_idx && is_time_bending {
                    step8.proposer_time_bending = true;
                }
                let finished = step8.participant_order.remove(0);
                step8.completed_participants.push(finished);
                step8.participant_order[0].clone()
            };

            let next_player_idx = state
                .players
                .iter()
                .position(|p| p.id == next_id)
                .expect("Step 8 participant not found in players");

            // Stash any deferred turn-start tactic pending (e.g., Rethink/ManaSteal/Preparation)
            // on the incoming invitee so Step 8 runs cleanly without trapping or clobbering it.
            state.players[next_player_idx]
                .pending
                .stash_turn_start_pending();

            state.players[next_player_idx].flags.insert(
                PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN | PlayerFlags::HAS_COMBATTED_THIS_TURN,
            );

            return EndTurnResult::NextPlayer { next_player_idx };
        }

        let step8 = state
            .pending_cooperative_assault_end_turn
            .take()
            .expect("pending_cooperative_assault_end_turn verified present");
        let proposer_idx = step8.proposer_idx;
        let proposer_time_bending =
            step8.proposer_time_bending || (player_idx == proposer_idx && is_time_bending);

        if let Some(defense_outcome) = step8.volkare_defense_outcome {
            if check_round_end(state, player_idx) {
                let step = crate::volkare_coop::on_volkare_coop_finished(state, defense_outcome);
                if state.game_ended {
                    return EndTurnResult::GameEnded;
                }
                if step == crate::volkare::VolkareTurnOutcome::PausedForInteraction {
                    return EndTurnResult::VolkareInteraction;
                }
                return finish_round(state);
            }
            return finish_volkare_coop_turn_and_advance(state, defense_outcome);
        }

        return advance_turn(state, proposer_idx, proposer_time_bending);
    }

    advance_turn(state, player_idx, is_time_bending)
}

/// Iterate over players who have not been eliminated.
pub(crate) fn active_players(state: &GameState) -> impl Iterator<Item = &PlayerState> {
    state
        .players
        .iter()
        .filter(|p| !p.flags.contains(PlayerFlags::ELIMINATED))
}

/// Count players who have not been eliminated.
pub(crate) fn active_player_count(state: &GameState) -> usize {
    active_players(state).count()
}

/// Locate the starting Portal coordinate on the map (if placed).
pub(crate) fn find_portal_coord(map: &MapState) -> Option<HexCoord> {
    map.hexes
        .values()
        .find(|h| h.site.as_ref().is_some_and(|s| s.site_type == SiteType::Portal))
        .map(|h| h.coord)
}

/// Canonical `GameEvent::GameEnded::reason` for the current finalized `state`.
pub(crate) fn game_ended_reason(state: &GameState) -> &'static str {
    if state.scenario_config.end_trigger == ScenarioEndTrigger::PortalReturn {
        if active_player_count(state) == 0 {
            GAME_ENDED_REASON_ALL_PLAYERS_ELIMINATED
        } else if state.winning_player_id.is_some() {
            GAME_ENDED_REASON_PORTAL_RETURN_VICTORY
        } else {
            GAME_ENDED_REASON_PORTAL_RETURN_NO_WINNER
        }
    } else {
        GAME_ENDED_REASON_GAME_OVER
    }
}

/// Close the starting Portal (One to Return end of Day 1, or Volkare's Quest at distance <= 3)
/// and eliminate every active player still standing on it while preserving `state.players` slots.
pub(crate) fn close_portal_and_eliminate_occupants(state: &mut GameState) {
    state.portal_closed = true;
    let Some(portal_coord) = find_portal_coord(&state.map) else {
        return;
    };

    let mut eliminated_ids = Vec::new();
    for player in &mut state.players {
        if !player.flags.contains(PlayerFlags::ELIMINATED)
            && player.position == Some(portal_coord)
        {
            player.flags.insert(PlayerFlags::ELIMINATED);
            player.flags.remove(
                PlayerFlags::IS_RESTING
                    | PlayerFlags::IS_INTERACTING
                    | PlayerFlags::BEFORE_TURN_TACTIC_PENDING
                    | PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED
                    | PlayerFlags::TOOK_TURN_IN_ADVANCE
                    | PlayerFlags::IS_OUT_OF_TURN_LIMITED_COMBAT,
            );
            player.position = None;
            player.selected_tactic = None;
            player.tactic_state = TacticState::default();
            player.pending = PendingQueue::new();
            eliminated_ids.push(player.id.clone());
        }
    }

    if !eliminated_ids.is_empty() {
        let active_actor = state
            .turn_order
            .get(state.current_player_index as usize)
            .cloned();
        state.turn_order.retain(|id| !eliminated_ids.contains(id));
        state
            .players_with_final_turn
            .retain(|id| !eliminated_ids.contains(id));
        state
            .tactics_selection_order
            .retain(|id| !eliminated_ids.contains(id));
        if state
            .current_tactic_selector
            .as_ref()
            .is_some_and(|id| eliminated_ids.contains(id))
        {
            state.current_tactic_selector = None;
        }
        state.current_player_index = active_actor
            .and_then(|id| state.turn_order.iter().position(|t| t == &id))
            .unwrap_or(0) as u32;
    }
}

/// Auto-execute any consecutive non-player turns (dummy player or moving Volkare)
/// starting at `*next_turn_idx`.
/// A resumed attack completes the current Volkare slot without repeating its Deed.
pub(crate) fn advance_past_non_player_turns(
    state: &mut GameState,
    next_turn_idx: &mut usize,
    mut finished_attack: Option<VolkareAttackOutcome>,
) {
    if state.turn_order.is_empty() {
        return;
    }
    let mut safety = 0;
    while safety < state.turn_order.len() {
        *next_turn_idx %= state.turn_order.len();
        let actor_id = state.turn_order[*next_turn_idx].as_str();
        if crate::dummy_player::is_dummy_player(actor_id) {
            // The Dummy player never takes final turns after the scenario end is
            // triggered (Solo Conquest: "you have one last turn, the Dummy does not").
            if !state.scenario_end_triggered {
                if let Some(ref mut dummy) = state.dummy_player {
                    if crate::dummy_player::execute_dummy_turn(dummy).is_none()
                        && state.end_of_round_announced_by.is_none()
                    {
                        // Dummy deck exhausted → announce end of round
                        state.end_of_round_announced_by =
                            Some(PlayerId::from(crate::dummy_player::DUMMY_PLAYER_ID));
                        state.players_with_final_turn =
                            active_players(state).map(|p| p.id.clone()).collect();
                    }
                }
            }
            *next_turn_idx = (*next_turn_idx + 1) % state.turn_order.len();
            safety += 1;
        } else if crate::volkare::is_volkare_actor(actor_id) {
            // Sync current_player_index before Volkare executes so Portal-close elimination
            // and cyclic tie-breaking operate against Volkare's live slot.
            state.current_player_index = *next_turn_idx as u32;
            // Volkare neither announces End of Round nor takes turns after a player
            // announces End of Round or scenario end triggers (#506).
            let outcome = if let Some(attack) = finished_attack.take() {
                crate::volkare::on_volkare_attack_finished(state, attack)
            } else if state.scenario_end_triggered || state.end_of_round_announced_by.is_some() {
                crate::volkare::VolkareTurnOutcome::Completed
            } else {
                crate::volkare::execute_volkare_turn(state)
            };
            if state.turn_order.is_empty() {
                return;
            }
            *next_turn_idx =
                (state.current_player_index as usize).min(state.turn_order.len() - 1);
            if state.game_ended
                || outcome == crate::volkare::VolkareTurnOutcome::PausedForInteraction
            {
                return;
            }
            *next_turn_idx = (*next_turn_idx + 1) % state.turn_order.len();
            safety += 1;
        } else {
            break;
        }
    }
}

/// Consume one scenario final turn if `scenario_end_triggered` is active.
/// Finalizes the game and returns `true` when the countdown reaches `0`.
fn consume_final_turn(state: &mut GameState) -> bool {
    if state.scenario_end_triggered {
        if let Some(ref mut remaining) = state.final_turns_remaining {
            *remaining = remaining.saturating_sub(1);
            if *remaining == 0 {
                finalize_game_end(state);
                return true;
            }
        }
    }
    false
}

/// Finalize the current round, entering `RoundPhase::TacticRemoval` first under
/// `TacticRemovalMode::VoteOne` on rounds `1..=(total_rounds - 2)`.
pub(crate) fn finish_round(state: &mut GameState) -> EndTurnResult {
    let reached_round_limit = state.round >= state.scenario_config.total_rounds;
    let should_end_from_final_turns =
        state.scenario_end_triggered && state.final_turns_remaining.is_some_and(|r| r > 0);

    if !reached_round_limit
        && !should_end_from_final_turns
        && state.scenario_config.tactic_removal_mode == TacticRemovalMode::VoteOne
        && state.round <= state.scenario_config.total_rounds.saturating_sub(2)
        && !crate::action_pipeline::eligible_removable_tactics(state).is_empty()
    {
        state.round_phase = RoundPhase::TacticRemoval;
        let next_selector = active_players(state).next().map(|p| p.id.clone());
        state.current_tactic_selector = next_selector;
        return EndTurnResult::AwaitingTacticRemoval;
    }

    finish_round_after_tactic_removal(state)
}

/// Complete the round transition after tactic removal (or immediately when skipped).
pub(crate) fn finish_round_after_tactic_removal(state: &mut GameState) -> EndTurnResult {
    let reached_round_limit = state.round >= state.scenario_config.total_rounds;
    let should_end_from_final_turns =
        state.scenario_end_triggered && state.final_turns_remaining.is_some_and(|r| r > 0);

    if reached_round_limit || should_end_from_final_turns {
        finalize_game_end(state);
        return EndTurnResult::GameEnded;
    }

    if state.scenario_config.control_over_offers && state.players.len() == 1 {
        let can_remove_middle_aa =
            state.offers.advanced_actions.len() >= mk_data::offers::AA_OFFER_SIZE;
        let can_remove_middle_spell =
            state.offers.spells.len() >= mk_data::offers::SPELL_OFFER_SIZE;
        if can_remove_middle_aa || can_remove_middle_spell {
            state.players[0].pending.active = Some(ActivePending::ControlOverOffers {
                can_remove_middle_aa,
                can_remove_middle_spell,
            });
            return EndTurnResult::AwaitingEndTurnChoice;
        }
    }

    let darkness_check = end_round(state);
    if state.game_ended {
        EndTurnResult::GameEnded
    } else {
        EndTurnResult::RoundEnded {
            new_round: state.round,
            darkness_check,
        }
    }
}

/// Determine next player or trigger round end.
///
/// End of Round is never auto-announced here (Rulebook Round Flow §4b & §3a–3b).
/// Immediate extra turns (`The Right Moment` / `Time Bending`) run before
/// `check_round_end` and `consume_final_turn` so they are never skipped.
fn advance_turn(
    state: &mut GameState,
    current_player_idx: usize,
    is_time_bending: bool,
) -> EndTurnResult {
    // Extra turn check (The Right Moment tactic) — an immediate extra turn must not
    // consume another player's final turn in `final_turns_remaining`.
    if state.players[current_player_idx].tactic_state.extra_turn_pending {
        state.players[current_player_idx].tactic_state.extra_turn_pending = false;
        state.turn_number += 1;
        let owner_id = state.players[current_player_idx].id.clone();
        crate::skills::skills_interactive::expire_interactive_skills_for_player(state, &owner_id);
        if !crate::ghostly_attacks::maybe_trigger_for_turn_slot(state, current_player_idx, true) {
            grant_mana_claim_sustained_tokens(state, current_player_idx);
            apply_turn_start_site_mana(state, current_player_idx);
        }
        return EndTurnResult::NextPlayer {
            next_player_idx: current_player_idx,
        };
    }

    // Time Bending extra turn: same player takes another turn (also preserves
    // `final_turns_remaining` so other players still get their final turns).
    if is_time_bending {
        state.turn_number += 1;
        // Expire center interactive skills before the extra turn (rules: "interactive
        // Skills used during the first turn expire before the start of the second turn")
        let owner_id = state.players[current_player_idx].id.clone();
        crate::skills::skills_interactive::expire_interactive_skills_for_player(state, &owner_id);
        let player = &mut state.players[current_player_idx];
        player.flags.insert(PlayerFlags::IS_TIME_BENT_TURN);
        // Refresh once-per-turn skill cooldowns (but NOT once-per-round)
        player.skill_cooldowns.used_this_turn.clear();
        player.skill_cooldowns.used_this_combat.clear();
        if !crate::ghostly_attacks::maybe_trigger_for_turn_slot(state, current_player_idx, true) {
            grant_mana_claim_sustained_tokens(state, current_player_idx);
            apply_turn_start_site_mana(state, current_player_idx);
            maybe_offer_sparing_power(state, current_player_idx);
        }
        return EndTurnResult::NextPlayer {
            next_player_idx: current_player_idx,
        };
    }

    // Check if an already-announced round should end.
    if check_round_end(state, current_player_idx) {
        return finish_round(state);
    }

    // Final turns countdown (scenario end was triggered, e.g. city conquered / city revealed)
    if consume_final_turn(state) {
        return EndTurnResult::GameEnded;
    }

    advance_from_turn_slot(state, None)
}

fn clear_unanswered_volkare_coop_assault(state: &mut GameState) {
    if state.pending_volkare_coop.as_ref().is_some_and(|coop| {
        coop.mode == VolkareCoopMode::Assault
            && coop.phase == VolkareCoopPhase::AwaitingResponses
    }) {
        state.pending_volkare_coop = None;
    }
}

/// Resume after Volkare without charging a player for an additional turn.
pub(crate) fn finish_volkare_turn_and_advance(state: &mut GameState) -> EndTurnResult {
    let outcome = take_volkare_attack_outcome(state);
    advance_from_turn_slot(state, Some(outcome))
}

/// Resume after a Volkare Cooperative Defense without re-running Volkare's Deed.
pub(crate) fn finish_volkare_coop_turn_and_advance(
    state: &mut GameState,
    outcome: VolkareCoopOutcome,
) -> EndTurnResult {
    let step = crate::volkare_coop::on_volkare_coop_finished(state, outcome);
    if state.game_ended {
        return EndTurnResult::GameEnded;
    }
    if step == crate::volkare::VolkareTurnOutcome::PausedForInteraction {
        return EndTurnResult::VolkareInteraction;
    }
    let turn_order_len = state.turn_order.len();
    let next_turn_idx = (state.current_player_index as usize + 1) % turn_order_len.max(1);
    advance_from_turn_idx(state, next_turn_idx, None)
}

fn take_volkare_attack_outcome(state: &mut GameState) -> VolkareAttackOutcome {
    let attack = state
        .pending_volkare_attack
        .take()
        .expect("finishing a pending Volkare attack");
    state.players[attack.target_player_idx]
        .pending
        .restore_stashed_turn_start_pending();
    VolkareAttackOutcome {
        target_player_idx: attack.target_player_idx,
        fled: attack.phase == VolkareAttackPhase::AwaitingResponse,
        took_full_turn: attack.phase == VolkareAttackPhase::InFullTurn,
        combat_outcome: attack.combat_outcome,
    }
}

fn advance_from_turn_slot(
    state: &mut GameState,
    finished_attack: Option<VolkareAttackOutcome>,
) -> EndTurnResult {
    let turn_order_len = state.turn_order.len();
    let current = state.current_player_index as usize;
    let next_turn_idx = if finished_attack.is_some() {
        current
    } else {
        (current + 1) % turn_order_len
    };
    advance_from_turn_idx(state, next_turn_idx, finished_attack)
}

fn advance_from_turn_idx(
    state: &mut GameState,
    mut next_turn_idx: usize,
    finished_attack: Option<VolkareAttackOutcome>,
) -> EndTurnResult {
    advance_past_non_player_turns(state, &mut next_turn_idx, finished_attack);
    if state.game_ended || state.turn_order.is_empty() {
        return EndTurnResult::GameEnded;
    }
    if state.pending_volkare_attack.is_some() || state.pending_volkare_coop.is_some() {
        state.current_player_index = next_turn_idx as u32;
        return EndTurnResult::VolkareInteraction;
    }

    // Auto-skip players with flipped round-order tokens (from cooperative assaults)
    {
        let mut safety = 0;
        while safety < state.turn_order.len() {
            next_turn_idx %= state.turn_order.len();
            let candidate_id = &state.turn_order[next_turn_idx];
            let candidate_idx = state
                .players
                .iter()
                .position(|p| &p.id == candidate_id);

            if let Some(pidx) = candidate_idx {
                // Ghostly Attacks interrupt before a player's next turn slot, including
                // before a flipped Round Order token skip (forced LimitedCombat, then skip).
                if crate::ghostly_attacks::maybe_trigger_for_turn_slot(state, pidx, false) {
                    state.current_player_index = next_turn_idx as u32;
                    return EndTurnResult::NextPlayer {
                        next_player_idx: pidx,
                    };
                }
                if state.players[pidx]
                    .flags
                    .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED)
                {
                    let flags = &mut state.players[pidx].flags;
                    let already_played = flags.contains(PlayerFlags::TOOK_TURN_IN_ADVANCE);
                    flags.remove(
                        PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED | PlayerFlags::TOOK_TURN_IN_ADVANCE,
                    );
                    let skipped_id = state.players[pidx].id.clone();
                    // A Full Turn defense already ran turn-start expiry and EndTurn.
                    // Its new placements must survive until the next actual turn.
                    if !already_played {
                        crate::modifiers::expire_modifiers_turn_start(
                            &mut state.active_modifiers,
                            &skipped_id,
                        );
                        crate::skills::skills_interactive::expire_interactive_skills_for_player(
                            state,
                            &skipped_id,
                        );
                        cleanup_turn_without_draw(state, pidx);
                    }

                    // Remove from players_with_final_turn if present, consume one
                    //    scenario final turn when scenario_end_triggered (FAQ S17: a flipped
                    //    Round Order token forfeits the player's next turn, even their final turn),
                    //    and end the announced round if skipping emptied players_with_final_turn.
                    state.players_with_final_turn.retain(|id| *id != skipped_id);
                    if consume_final_turn(state) {
                        return EndTurnResult::GameEnded;
                    }
                    if state.end_of_round_announced_by.is_some()
                        && active_player_count(state) > 1
                        && state.players_with_final_turn.is_empty()
                    {
                        return finish_round(state);
                    }

                    // Advance past this player, skip any non-player actors
                    next_turn_idx = (next_turn_idx + 1) % state.turn_order.len();
                    advance_past_non_player_turns(state, &mut next_turn_idx, None);
                    if state.game_ended || state.turn_order.is_empty() {
                        return EndTurnResult::GameEnded;
                    }
                    if state.pending_volkare_attack.is_some()
                        || state.pending_volkare_coop.is_some()
                    {
                        state.current_player_index = next_turn_idx as u32;
                        return EndTurnResult::VolkareInteraction;
                    }

                    safety += 1;
                    continue;
                }
            }
            break;
        }
    }

    state.current_player_index = next_turn_idx as u32;
    if crate::volkare::is_volkare_actor(state.turn_order[next_turn_idx].as_str()) {
        return EndTurnResult::VolkareInteraction;
    }

    // Find the player index in state.players for this turn_order entry
    let next_player_id = &state.turn_order[next_turn_idx];
    let next_player_idx = state
        .players
        .iter()
        .position(|p| &p.id == next_player_id)
        .expect("Turn order entry not found in players");

    begin_player_turn_at_slot(state, next_player_idx);

    EndTurnResult::NextPlayer {
        next_player_idx,
    }
}

/// Initialize a player's regular turn at their active `turn_order` slot.
pub(crate) fn begin_player_turn_at_slot(state: &mut GameState, next_player_idx: usize) {
    start_player_turn(state, next_player_idx);

    // Refresh or clear any deferred turn-start tactic pending (Rethink/Preparation/ManaSteal)
    // against the player's current hand, deck, and Mana Source BEFORE plunder setup so a
    // cleared pending does not suppress PlunderDecision while a valid pending still blocks it.
    refresh_or_clear_turn_start_tactic_pending(state, next_player_idx);

    // Setup next player: Plunder decision at unconquered inhabited sites
    apply_plunder_decision(state, next_player_idx);

    // Sparing Power before-turn setup: if next player has sparing_power and hasn't flipped
    maybe_offer_sparing_power(state, next_player_idx);
}

/// Resume turn flow after a Ghostly Attack resolved in `LimitedCombat`.
pub(crate) fn finish_ghostly_limited_combat(
    state: &mut GameState,
    player_idx: usize,
    turn_slot_initialized: bool,
) -> EndTurnResult {
    if state.players[player_idx]
        .flags
        .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED)
    {
        return advance_from_turn_idx(state, state.current_player_index as usize, None);
    }
    if !turn_slot_initialized {
        begin_player_turn_at_slot(state, player_idx);
    } else {
        refresh_or_clear_turn_start_tactic_pending(state, player_idx);
        grant_mana_claim_sustained_tokens(state, player_idx);
        apply_turn_start_site_mana(state, player_idx);
        maybe_offer_sparing_power(state, player_idx);
    }
    EndTurnResult::NextPlayer {
        next_player_idx: player_idx,
    }
}

/// Offer Sparing Power before-turn prompt when the player holds an unflipped, unused
/// Sparing Power tactic and has no active blocking pending choice (e.g., Village plunder
/// or deferred turn-start tactic pending).
pub(crate) fn maybe_offer_sparing_power(state: &mut GameState, player_idx: usize) {
    let should_offer = {
        let player = &state.players[player_idx];
        !player.pending.has_active()
            && player.selected_tactic.as_ref().map(|t| t.as_str()) == Some(TACTIC_SPARING_POWER)
            && !player.flags.contains(PlayerFlags::TACTIC_FLIPPED)
            && !player
                .flags
                .contains(PlayerFlags::SPARING_POWER_USED_THIS_TURN)
    };
    if should_offer {
        let player = &mut state.players[player_idx];
        player.flags.insert(PlayerFlags::BEFORE_TURN_TACTIC_PENDING);
        player.pending.active = Some(mk_types::pending::ActivePending::TacticDecision(
            mk_types::pending::PendingTacticDecision::SparingPower,
        ));
    }
}

/// Check if an already-announced round should end after `current_player_idx`'s turn.
///
/// End of Round is never auto-announced at turn completion (Rulebook Round Flow §4b &
/// A Player's Turn §1e/§3a–3b); it is announced solely at turn start (via
/// `AnnounceEndOfRound` in multiplayer, start-of-turn `ForfeitTurn` in solo, or Dummy
/// deck exhaustion).
fn check_round_end(state: &mut GameState, current_player_idx: usize) -> bool {
    if state.end_of_round_announced_by.is_none() {
        return false;
    }

    // With a single active player, the round ends after their final turn completes.
    if active_player_count(state) == 1 {
        return true;
    }

    let player_id = state.players[current_player_idx].id.clone();
    state.players_with_final_turn.retain(|id| *id != player_id);
    state.players_with_final_turn.is_empty()
}

// =============================================================================
// Game end finalization
// =============================================================================

/// Finalize game end: set game_ended, phase, winning_player_id, final_score_result.
///
/// Uses the full scoring system (achievements, modules) from the scenario config.
fn finalize_game_end(state: &mut GameState) {
    state.game_ended = true;
    state.phase = GamePhase::End;
    state.final_turns_remaining = Some(0);
    state.pvp_combat = None;

    // One to Return resolves victory strictly by closed-Portal occupancy (no Fame/tie ranking).
    if state.scenario_config.end_trigger == ScenarioEndTrigger::PortalReturn {
        let occupant_ids: Vec<PlayerId> = match find_portal_coord(&state.map) {
            Some(coord) => active_players(state)
                .filter(|p| p.position == Some(coord))
                .map(|p| p.id.clone())
                .collect(),
            None => Vec::new(),
        };
        debug_assert!(
            occupant_ids.len() <= 1,
            "at most one active player may occupy the closed portal, found {}",
            occupant_ids.len()
        );
        state.winning_player_id = (occupant_ids.len() == 1).then(|| occupant_ids[0].clone());
        state.final_score_result = None;
        crate::skills::skills_interactive::clear_interactive_skill_center_for_round(state);
        return;
    }

    for player_idx in 0..state.players.len() {
        flush_blitz_level_bonus(state, player_idx);
    }

    // Calculate full scoring result
    let result = crate::scoring::calculate_final_scores(state);

    // Determine winning player from rankings.
    // In solo or cooperative scenarios with a pass/fail objective, failing the objective is a
    // defeat even though the score is still calculated.
    let objective_failed = (mk_data::scenarios::is_cooperative_scenario(&state.scenario_config)
        || state.players.len() == 1)
        && result.objective_completed == Some(false);
    state.winning_player_id = if result.is_tied || objective_failed {
        None
    } else {
        result
            .rankings
            .first()
            .map(|id| PlayerId::from(id.as_str()))
    };

    state.final_score_result = Some(result);
    crate::skills::skills_interactive::clear_interactive_skill_center_for_round(state);
}

// =============================================================================
// Early concession (out-of-band, two-sided competitive matches)
// =============================================================================

/// Reason a player cannot currently concede the match.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConcedeError {
    GameAlreadyEnded,
    GameNotActive,
    NotAllowedInScenario,
    RequiresTwoSides,
    InvalidPlayer,
    InCombat,
}

impl std::fmt::Display for ConcedeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::GameAlreadyEnded => f.write_str("Game has already ended."),
            Self::GameNotActive => f.write_str("Game is not currently active."),
            Self::NotAllowedInScenario => {
                f.write_str("Conceding is not enabled for this scenario.")
            }
            Self::RequiresTwoSides => {
                f.write_str("Conceding is only supported in two-sided games.")
            }
            Self::InvalidPlayer => f.write_str("Player index is not valid for this game."),
            Self::InCombat => f.write_str("Cannot concede while combat is active."),
        }
    }
}

/// Resolve the winning player when `conceding_player_idx` concedes.
///
/// In 2v2 Team Game mode (`teams_enabled`), resolves to the first player on the
/// opposing team.
pub fn resolve_concede_winner(
    state: &GameState,
    conceding_player_idx: usize,
) -> Result<PlayerId, ConcedeError> {
    if conceding_player_idx >= state.players.len() {
        return Err(ConcedeError::InvalidPlayer);
    }
    if state.scenario_config.teams_enabled {
        return crate::teams::opposing_team_on_concede(state, conceding_player_idx)
            .map(|(_, pid)| pid)
            .ok_or(ConcedeError::RequiresTwoSides);
    }
    if state.players.len() != 2 {
        return Err(ConcedeError::RequiresTwoSides);
    }
    Ok(state.players[1 - conceding_player_idx].id.clone())
}

/// Check whether `player_idx` may currently concede the match.
pub fn can_concede(state: &GameState, player_idx: usize) -> Result<(), ConcedeError> {
    if state.game_ended || state.phase == GamePhase::End {
        return Err(ConcedeError::GameAlreadyEnded);
    }
    if state.phase != GamePhase::Round {
        return Err(ConcedeError::GameNotActive);
    }
    if !state.scenario_config.allows_concede {
        return Err(ConcedeError::NotAllowedInScenario);
    }
    if player_idx >= state.players.len() {
        return Err(ConcedeError::InvalidPlayer);
    }
    if state.combat.is_some() || state.pvp_combat.is_some() {
        return Err(ConcedeError::InCombat);
    }
    resolve_concede_winner(state, player_idx).map(|_| ())
}

/// Concede the match on behalf of `conceding_player_idx`.
///
/// Validates via [`can_concede`] before mutating `state` or `undo_stack`.
pub fn concede_game(
    state: &mut GameState,
    undo_stack: &mut UndoStack,
    conceding_player_idx: usize,
) -> Result<Vec<GameEvent>, ConcedeError> {
    can_concede(state, conceding_player_idx)?;
    let winner_id = resolve_concede_winner(state, conceding_player_idx)?;
    let winning_team = crate::teams::opposing_team_on_concede(state, conceding_player_idx)
        .map(|(team, _)| team);
    let conceder_id = state.players[conceding_player_idx].id.clone();

    undo_stack.clear();
    state.pending_cooperative_assault = None;
    state.cooperative_assault = None;
    state.pending_volkare_coop = None;
    state.pending_ghostly_attack = None;
    state.pending_cooperative_assault_end_turn = None;
    for player in &mut state.players {
        player.pending = PendingQueue::new();
    }

    finalize_game_end(state);
    state.winning_player_id = Some(winner_id);
    if let Some(score_result) = state.final_score_result.as_mut() {
        score_result.is_tied = false;
        score_result.conceded_by_player_id = Some(conceder_id.as_str().to_string());
        if winning_team.is_some() {
            score_result.winning_team = winning_team;
        }
    }
    state.action_epoch += 1;

    Ok(vec![GameEvent::GameEnded {
        reason: GAME_ENDED_REASON_CONCEDED.to_string(),
        winning_player_id: state.winning_player_id.clone(),
    }])
}

// =============================================================================
// End round helpers
// =============================================================================

/// Finalize an immediate scenario defeat for Volkare's Return (#506) / Blitz (#507).
///
/// Always records `winning_player_id = None` and calculates team scores.
pub(crate) fn finalize_volkare_loss(state: &mut GameState) {
    finalize_game_end(state);
    state.winning_player_id = None;
    if let Some(ref mut result) = state.final_score_result {
        result.is_tied = false;
        result.objective_completed = Some(false);
    }
}

/// Check if any Core tile has been revealed on the map.
///
/// In Volkare's Return (`volkare_camp_tile == Excluded`), the starting `CoreVolkare`
/// camp tile does NOT count as a revealed Core tile for Elite Unit offer dealing.
fn has_core_tile_revealed(state: &GameState) -> bool {
    let exclude_camp =
        state.scenario_config.volkare_camp_tile == VolkareCampTileMode::Excluded;
    state.map.tiles.iter().any(|tp| {
        tp.revealed
            && mk_data::tiles::is_core_tile(tp.tile_id)
            && !(exclude_camp && tp.tile_id == TileId::CoreVolkare)
    })
}

/// Whether the upcoming round (`state.round + 1`) should alternate Elite and Regular units.
fn should_deal_elite_units(state: &GameState) -> bool {
    if !state.scenario_config.elite_units_enabled {
        return false;
    }
    match state.scenario_config.elite_unlock_round {
        Some(unlock_round) => state.round + 1 >= unlock_round,
        None => has_core_tile_revealed(state),
    }
}

/// Count unburned monasteries on the map.
fn count_unburned_monasteries(
    hexes: &std::collections::BTreeMap<String, HexState>,
) -> usize {
    hexes
        .values()
        .filter(|hex| {
            hex.site
                .as_ref()
                .is_some_and(|s| s.site_type == SiteType::Monastery && !s.is_burned)
        })
        .count()
}

// =============================================================================
// End round
// =============================================================================

/// Resolve and apply `state.time_of_day` for the upcoming round (`state.round + 1`).
///
/// Extension point shared by Day/Night scheduling variants (`DayNightSequence`).
/// Returns `Some(DarknessCheckOutcome)` when the "Darkness is Coming" variant rolls
/// two mana dice at the end of a Day round (before Night has permanently fallen).
pub(crate) fn resolve_next_round_time_of_day(
    state: &mut GameState,
) -> Option<DarknessCheckOutcome> {
    match state.scenario_config.day_night_sequence {
        DayNightSequence::DarknessIsComing => {
            if state.darkness_fallen {
                state.time_of_day = TimeOfDay::Night;
                return None;
            }
            let die_1 = ManaColor::roll(&mut state.rng);
            let die_2 = ManaColor::roll(&mut state.rng);
            let darkness_fallen = die_1 == ManaColor::Black || die_2 == ManaColor::Black;
            if darkness_fallen {
                state.darkness_fallen = true;
                state.time_of_day = TimeOfDay::Night;
            } else {
                state.time_of_day = TimeOfDay::Day;
            }
            Some(DarknessCheckOutcome {
                die_1,
                die_2,
                darkness_fallen,
            })
        }
        DayNightSequence::Standard
        | DayNightSequence::AllDay
        | DayNightSequence::AllNight
        | DayNightSequence::NightArrival { .. }
        | DayNightSequence::Custom { .. } => {
            let next_round = state.round + 1;
            state.time_of_day = state
                .scenario_config
                .day_night_sequence
                .time_of_day_for_round(next_round);
            None
        }
    }
}

fn respawn_rampaging_enemies(state: &mut GameState, ended_time_of_day: TimeOfDay) {
    let variant = state.scenario_config.rampage_variant;
    if variant == RampageVariant::None || state.map.defeated_rampaging_hexes.is_empty() {
        return;
    }

    // Prune orphaned keys and already-occupied hexes so no die is rolled for them.
    state.map.defeated_rampaging_hexes.retain(|hex_key, _| {
        state
            .map
            .hexes
            .get(hex_key)
            .is_some_and(|hex| hex.enemies.is_empty())
    });

    if state.map.defeated_rampaging_hexes.is_empty() {
        return;
    }

    let mut targets: Vec<(
        HexCoord,
        String,
        ArrayVec<RampagingEnemyType, MAX_RAMPAGING_PER_HEX>,
    )> = state
        .map
        .defeated_rampaging_hexes
        .iter()
        .filter_map(|(hex_key, ramp_types)| {
            let hex = state.map.hexes.get(hex_key)?;
            Some((hex.coord, hex_key.clone(), ramp_types.clone()))
        })
        .collect();
    // Numeric (q, r) order matches movement helpers and guarantees seed determinism.
    targets.sort_by_key(|(coord, _, _)| (coord.q, coord.r));

    for (_, hex_key, ramp_types) in targets {
        let rolled_color = ManaColor::roll(&mut state.rng);
        let is_trigger_color = match ended_time_of_day {
            TimeOfDay::Day => matches!(
                rolled_color,
                ManaColor::Red | ManaColor::Green | ManaColor::Gold
            ),
            TimeOfDay::Night => matches!(
                rolled_color,
                ManaColor::White | ManaColor::Blue | ManaColor::Black
            ),
        };
        let is_bonus_trigger_color = match ended_time_of_day {
            TimeOfDay::Day => rolled_color == ManaColor::Gold,
            TimeOfDay::Night => rolled_color == ManaColor::Black,
        };
        let spawn_primary = match variant {
            RampageVariant::Rampage => is_trigger_color,
            RampageVariant::MoreRampage => true,
            RampageVariant::None => false,
        };
        let spawn_brown = match variant {
            RampageVariant::Rampage => is_bonus_trigger_color,
            RampageVariant::MoreRampage => is_trigger_color,
            RampageVariant::None => false,
        };
        if !spawn_primary {
            continue;
        }

        let mut drawn: ArrayVec<HexEnemy, MAX_HEX_ENEMIES> = ArrayVec::new();
        for &ramp_type in &ramp_types {
            if drawn.is_full() {
                break;
            }
            let color = rampaging_enemy_color(ramp_type);
            if let Some(token_id) = state.enemy_tokens.draw_token(color, &mut state.rng) {
                drawn.push(HexEnemy {
                    token_id,
                    color,
                    is_revealed: true,
                });
            }
        }
        if spawn_brown && !drawn.is_full() {
            if let Some(token_id) = state
                .enemy_tokens
                .draw_token(EnemyColor::Brown, &mut state.rng)
            {
                drawn.push(HexEnemy {
                    token_id,
                    color: EnemyColor::Brown,
                    is_revealed: true,
                });
            }
        }

        if drawn.is_empty() {
            continue;
        }

        if let Some(hex) = state.map.hexes.get_mut(&hex_key) {
            for enemy in drawn {
                if hex.enemies.is_full() {
                    break;
                }
                hex.enemies.push(enemy);
            }
            hex.rampaging_enemies = ramp_types;
            state.map.defeated_rampaging_hexes.remove(&hex_key);
        }
    }
}

/// Process end of round: day/night transition, mana reset, deck reshuffle, new tactics.
///
/// Matches TS `createEndRoundCommand()` in `endRound/index.ts`.
pub(crate) fn end_round(state: &mut GameState) -> Option<DarknessCheckOutcome> {
    end_round_with_offer_choices(state, false, false)
}

/// Process end of round with optional middle-card removal for the solo
/// Control Over the Offers variant.
pub(crate) fn end_round_with_offer_choices(
    state: &mut GameState,
    remove_middle_aa: bool,
    remove_middle_spell: bool,
) -> Option<DarknessCheckOutcome> {
    let reached_round_limit = state.round >= state.scenario_config.total_rounds;

    // Rulebook: "If the Round ends during [final turns], the game ends immediately."
    // This matches TS `checkGameEnd()` in `endRound/gameEnd.ts`.
    let should_end_from_final_turns = state.scenario_end_triggered
        && state.final_turns_remaining.is_some_and(|r| r > 0);

    if reached_round_limit || should_end_from_final_turns {
        finalize_game_end(state);
        return None;
    }

    // One to Return: close the Portal at the end of Round 1 (Day 1 in Standard;
    // also closes under AllNight/Custom DayNightSequence overrides so the Portal
    // cannot remain open through finalization).
    if state.scenario_config.end_trigger == ScenarioEndTrigger::PortalReturn
        && !state.portal_closed
        && state.round == 1
    {
        close_portal_and_eliminate_occupants(state);
        if active_player_count(state) == 0 {
            finalize_game_end(state);
            return None;
        }
    }

    // 0. Capture used tactics + per-player tactic turn order (for Gap 4: selection ordering)
    let mut used_tactics_this_round = Vec::new();
    if let Some(ref t) = state.dummy_player_tactic {
        used_tactics_this_round.push(t.clone());
    }
    let mut previous_tactic_orders: Vec<(PlayerId, u8)> = Vec::new();
    for p in &state.players {
        if let Some(ref t) = p.selected_tactic {
            used_tactics_this_round.push(t.clone());
            if let Some(order) = mk_data::tactics::tactic_turn_order(t.as_str()) {
                previous_tactic_orders.push((p.id.clone(), order));
            }
        }
    }

    // 1. Resolve Rampage! respawns for the ending round before changing time of day
    let previous_time = state.time_of_day;
    respawn_rampaging_enemies(state, previous_time);
    let darkness_check = resolve_next_round_time_of_day(state);
    let new_time = state.time_of_day;

    // Druid Nights: reset per-Night incantation tracking every round transition and clear
    // all Magical Glade Shield tokens at the end of each Night (leaves city/keep/site shields).
    state.night_incantation_players.clear();
    if state.scenario_config.glade_activation_enabled && previous_time == TimeOfDay::Night {
        for hex in state.map.hexes.values_mut() {
            if hex
                .site
                .as_ref()
                .is_some_and(|s| s.site_type == SiteType::MagicalGlade)
            {
                hex.shield_tokens.clear();
            }
        }
    }

    // Dawn effect — reveal face-down ruins tokens when transitioning to Day
    if new_time == TimeOfDay::Day {
        for hex in state.map.hexes.values_mut() {
            if let Some(ref mut ruins_token) = hex.ruins_token {
                if !ruins_token.is_revealed {
                    ruins_token.is_revealed = true;
                }
            }
        }
    }

    // Mine Liberation: at the start of Day or Night, each player gains 1 crystal
    // (capped at MAX_CRYSTALS_PER_COLOR) from every mine they liberated anywhere on the map.
    if state.scenario_config.mines_require_liberation {
        let mine_grants: Vec<(PlayerId, BasicManaColor)> = state
            .map
            .hexes
            .values()
            .filter_map(|hex| {
                let site = hex.site.as_ref()?;
                if site.site_type == SiteType::Mine && site.is_conquered {
                    Some((site.owner.clone()?, site.mine_color?))
                } else {
                    None
                }
            })
            .collect();
        for (owner_id, color) in mine_grants {
            if let Some(player) = state.players.iter_mut().find(|p| p.id == owner_id) {
                if mana::crystal_count(&player.crystals, color) < mana::MAX_CRYSTALS_PER_COLOR {
                    mana::gain_crystal(player, color);
                }
            }
        }
    }

    // 2. Reset mana source (reroll all dice for new time of day)
    let player_count = state.players.len() as u32;
    state.source = create_mana_source(
        player_count,
        state.scenario_config.extra_source_dice,
        state.time_of_day,
        false,
        &mut state.rng,
    );

    // 3. Dummy offer gains (solo mode — before offer refresh)
    // Capture offer sizes before `process_dummy_offer_gains` pops the bottom AA.
    let had_aa_middle = state.offers.advanced_actions.len() >= mk_data::offers::AA_OFFER_SIZE;
    let had_spell_middle = state.offers.spells.len() >= mk_data::offers::SPELL_OFFER_SIZE;
    let has_dummy = state.dummy_player.is_some();
    if let Some(ref mut dummy) = state.dummy_player {
        crate::dummy_player::process_dummy_offer_gains(
            dummy,
            &mut state.offers.advanced_actions,
            &state.offers.spells,
        );
    }

    // 4. Offer refresh
    // When dummy player already popped the bottom AA into its discard pile, skip the
    // second bottom pop here so the solo AA offer replenishes back to `AA_OFFER_SIZE`.
    // Return old monastery AAs FIRST and top up the main AA offer now; defer
    // drawing new monastery AAs to `finalize_post_action_upgrades_round_transition`
    // so shortages starve monasteries after main AA offer and (on non-final Night
    // with Action Upgrades) after unpicked upgrade cards return to the deck.
    mk_data::offers::refresh_aa_offer_prioritizing_shortage(
        &mut state.offers.advanced_actions,
        &mut state.offers.monastery_advanced_actions,
        &mut state.decks.advanced_action_deck,
        0,
        !has_dummy,
        remove_middle_aa && had_aa_middle,
    );
    mk_data::offers::refresh_offer_slots(
        &mut state.offers.spells,
        &mut state.decks.spell_deck,
        mk_data::offers::SPELL_OFFER_SIZE,
        true,
        remove_middle_spell && had_spell_middle,
    );
    let unit_offer_size = mk_data::unit_offers::unit_offer_size(
        state.players.len(),
        state.scenario_config.extra_unit_offer_slots,
    );
    let deal_elites = should_deal_elite_units(state);
    mk_data::unit_offers::refresh_unit_offer(
        &mut state.offers.units,
        &mut state.decks.unit_deck,
        &mut state.decks.elite_unit_deck,
        unit_offer_size,
        deal_elites,
        deal_elites,
    );
    crate::volkare::refresh_indecisive_unit_marks(state);

    // 6. Increment round
    state.round += 1;

    // 7. Clear round-end state
    state.end_of_round_announced_by = None;
    state.players_with_final_turn.clear();
    state.pending_cooperative_assault = None;
    state.cooperative_assault = None;
    state.pending_volkare_attack = None;
    state.pending_volkare_coop = None;
    state.pending_ghostly_attack = None;
    if let Some(ref mut ga) = state.ghostly_attacks {
        ga.pending_turn_triggers.clear();
    }
    state.pending_cooperative_assault_end_turn = None;
    state.pvp_combat = None;
    crate::skills::skills_interactive::clear_interactive_skill_center_for_round(state);

    // 8. Set up tactics selection for new round
    let tactic_ids = get_tactics_for_time(new_time);
    state.available_tactics = tactic_ids.iter().map(|&s| TacticId::from(s)).collect();

    // 8a. Remove used tactics based on scenario config
    match state.scenario_config.tactic_removal_mode {
        TacticRemovalMode::AllUsed => {
            state.removed_tactics.extend(used_tactics_this_round);
            state
                .available_tactics
                .retain(|t| !state.removed_tactics.contains(t));
            // Recycle this time of day's tactics when 4+ Day or 4+ Night rounds exhaust all 6.
            if state.available_tactics.is_empty() {
                state
                    .removed_tactics
                    .retain(|t| !tactic_ids.contains(&t.as_str()));
                state.available_tactics =
                    tactic_ids.iter().map(|&s| TacticId::from(s)).collect();
            }
        }
        TacticRemovalMode::VoteOne => {
            state
                .available_tactics
                .retain(|t| !state.removed_tactics.contains(t));
        }
        TacticRemovalMode::None | TacticRemovalMode::RemoveOne | TacticRemovalMode::RemoveTwo => {
            // None: tactics recycled each round
            // RemoveTwo/RemoveOne: handled during tactic selection, not between rounds
        }
    }
    state.dummy_player_tactic = None;
    if state.dummy_player.is_some()
        && state.scenario_config.dummy_tactic_order == DummyTacticOrder::BeforeHumans
    {
        crate::action_pipeline::assign_dummy_tactic(state);
    }
    if let Some(ref mut volkare) = state.volkare {
        volkare.selected_tactic = None;
        volkare.round_order_token_flipped = false;
    }

    for player_idx in 0..state.players.len() {
        flush_blitz_level_bonus(state, player_idx);
    }

    state.round_phase = RoundPhase::TacticsSelection;
    // Rulebook p. 4 ("Players choose Tactic cards for this Round") & p. 16:
    // Lowest Fame picks first; ties break by lower/later position in the previous
    // Round Order (higher previous tactic order, then later `turn_order` index).
    let mut human_entries: Vec<(PlayerId, i32, u8, usize)> = state
        .turn_order
        .iter()
        .enumerate()
        .filter(|(_, pid)| {
            !crate::dummy_player::is_dummy_player(pid.as_str())
                && !crate::volkare::is_volkare_actor(pid.as_str())
        })
        .map(|(idx, pid)| {
            let fame = state
                .players
                .iter()
                .find(|p| &p.id == pid)
                .map(|p| p.fame)
                .unwrap_or(i32::MAX);
            let prev_order = previous_tactic_orders
                .iter()
                .find(|(id, _)| id == pid)
                .map(|(_, order)| *order)
                .unwrap_or(u8::MAX);
            (pid.clone(), fame, prev_order, idx)
        })
        .collect();
    human_entries.sort_by(|a, b| {
        a.1.cmp(&b.1)
            .then_with(|| b.2.cmp(&a.2))
            .then_with(|| b.3.cmp(&a.3))
    });
    state.tactics_selection_order = human_entries.into_iter().map(|(pid, _, _, _)| pid).collect();
    state.current_tactic_selector = state.tactics_selection_order.first().cloned();

    // Expire round-duration modifiers
    crate::modifiers::expire_modifiers_round_end(&mut state.active_modifiers);

    // 9. Action Upgrades (#492) runs at the end of every non-final Night round
    // before Monastery AA replenishment, Envy/Pity, and deck reshuffle.
    if previous_time == TimeOfDay::Night && crate::action_upgrades::start_action_upgrades(state) {
        return darkness_check;
    }

    finalize_post_action_upgrades_round_transition(state, previous_time);
    darkness_check
}

/// Complete the deferred tail of `end_round_with_offer_choices`: deal Monastery
/// AAs (starved first under AA shortage), apply Envy & Pity (#504), reshuffle
/// player decks, and reset the solo dummy player.
pub(crate) fn finalize_post_action_upgrades_round_transition(
    state: &mut GameState,
    previous_time: TimeOfDay,
) {
    let unburned_monastery_count = count_unburned_monasteries(&state.map.hexes);
    for _ in 0..unburned_monastery_count {
        mk_data::offers::draw_monastery_aa(
            &mut state.offers.monastery_advanced_actions,
            &mut state.decks.advanced_action_deck,
        );
    }

    // Envy & Pity (Lost Legion competitive catch-up variant, #504)
    let active_indices: Vec<usize> = (0..state.players.len())
        .filter(|&i| !state.players[i].flags.contains(PlayerFlags::ELIMINATED))
        .collect();
    let is_competitive_multiplayer = state.players.len() >= 2
        && state.dummy_player.is_none()
        && !mk_data::scenarios::is_cooperative_scenario(&state.scenario_config);
    let (apply_envy, apply_pity) = if is_competitive_multiplayer && active_indices.len() >= 2 {
        match state.scenario_config.variants.envy_and_pity {
            None => (false, false),
            Some(EnvyAndPityVariant::Normal) => (
                previous_time == TimeOfDay::Day,
                previous_time == TimeOfDay::Night,
            ),
            Some(EnvyAndPityVariant::Intense) => (true, true),
        }
    } else {
        (false, false)
    };
    if apply_envy {
        if let Some(max_fame) = active_indices.iter().map(|&i| state.players[i].fame).max() {
            let leaders: Vec<usize> = active_indices
                .iter()
                .copied()
                .filter(|&i| state.players[i].fame == max_fame)
                .collect();
            if leaders.len() == 1 {
                let leader_idx = leaders[0];
                let leader_id = state.players[leader_idx].id.clone();
                state.players[leader_idx]
                    .discard
                    .push(CardId::from(CARD_WOUND));
                if let Some(ref mut count) = state.wound_pile_count {
                    *count = count.saturating_sub(1);
                }
                // WHY: Record Envy wound explicitly so EndTurn + Magical Glade auto-heal
                // (net wound change == 0) still emits WoundTaken.
                state.event_buffer.push(GameEvent::WoundTaken {
                    player_id: leader_id,
                });
            }
        }
    }
    let min_fame = apply_pity
        .then(|| active_indices.iter().map(|&i| state.players[i].fame).min())
        .flatten();

    // Player round reset (reshuffle + draw) — skip eliminated players
    let was_day_round = previous_time == TimeOfDay::Day;
    for player_idx in 0..state.players.len() {
        if !state.players[player_idx]
            .flags
            .contains(PlayerFlags::ELIMINATED)
        {
            let eligible_for_pity =
                min_fame.is_some_and(|min| state.players[player_idx].fame == min);
            reset_player_round(state, player_idx, eligible_for_pity, was_day_round);
        }
    }

    // Dummy player reset for new round
    if let Some(ref mut dummy) = state.dummy_player {
        crate::dummy_player::reset_dummy_for_new_round(dummy, &mut state.rng);
    }
}

/// Reset a single player for a new round: gather all cards, reset round-scoped state,
/// and either pause for a Pity wound removal decision or immediately shuffle/draw.
///
/// Matches TS `processPlayerRoundReset()` in `playerRoundReset.ts`.
fn reset_player_round(
    state: &mut GameState,
    player_idx: usize,
    eligible_for_pity: bool,
    was_day_round: bool,
) {
    let player = &mut state.players[player_idx];
    player.pending_drafted_aa_insert = false;

    // Collect all cards: hand + discard + play_area + deck + time_bending_set_aside_cards
    let mut all_cards: Vec<CardId> = Vec::new();
    all_cards.append(&mut player.hand);
    all_cards.append(&mut player.discard);
    all_cards.append(&mut player.play_area);
    all_cards.append(&mut player.deck);
    all_cards.append(&mut player.time_bending_set_aside_cards);

    player.hand.clear();
    player.discard.clear();
    player.play_area.clear();
    player.time_bending_set_aside_cards.clear();
    player.deck = all_cards;

    // Ready all units
    for unit in player.units.iter_mut() {
        unit.state = UnitState::Ready;
        // Note: wounded units stay wounded but become ready
    }

    // Reset round-specific state
    player.selected_tactic = None;
    player.flags.remove(PlayerFlags::TACTIC_FLIPPED);
    player.flags.remove(PlayerFlags::BEFORE_TURN_TACTIC_PENDING);
    player.flags.remove(PlayerFlags::IS_OUT_OF_TURN_LIMITED_COMBAT);
    player.flags.remove(PlayerFlags::TOOK_TURN_IN_ADVANCE);
    player.flags.remove(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);
    player.flags.remove(PlayerFlags::IS_TIME_BENT_TURN);
    player.flags.remove(PlayerFlags::SPARING_POWER_USED_THIS_TURN);
    player.flags.remove(PlayerFlags::HAS_LEFT_TURN_START);
    player.last_move_from = None;
    player.turn_move_history.clear();
    player.tactic_state = TacticState::default();
    if player
        .pending
        .active
        .as_ref()
        .is_some_and(crate::legal_actions::is_turn_start_tactic_pending)
    {
        player.pending.active = None;
    }
    player.pending.stashed_turn_start_pending = None;

    // Reset skill cooldowns
    crate::combat::flush_keepable_enemy_tokens(player, &mut state.enemy_tokens);
    player.skill_cooldowns.used_this_round.clear();
    player.skill_cooldowns.used_this_turn.clear();
    player.skill_cooldowns.used_this_combat.clear();
    player.skill_cooldowns.active_until_next_turn.clear();

    // Reset skill flip state
    player.skill_flip_state.flipped_skills.clear();

    // Reset banner usage
    for banner in player.attached_banners.iter_mut() {
        banner.is_used_this_round = false;
    }

    // WHY: Pity and DraftedAaDeckInsert must both resolve before the player's next-round
    // shuffle/draw and before UnitMaintenance is placed on pending.active (so Magic Familiars
    // maintenance does not overwrite either prompt).
    if eligible_for_pity && player.deck.iter().any(|c| c.as_str() == CARD_WOUND) {
        if was_day_round && !player.drafted_aa_cards.is_empty() {
            player.pending_drafted_aa_insert = true;
        }
        player.pending.active = Some(ActivePending::PityWoundChoice);
        return;
    }

    if was_day_round && !player.drafted_aa_cards.is_empty() {
        crate::draft_at_start::begin_drafted_aa_insert_or_draw(state, player_idx);
        return;
    }

    finish_player_round_draw_and_maintenance(state, player_idx);
}

/// Complete a player's round reset: shuffle `player.deck`, draw up to effective hand
/// limit (preserving and consuming `meditation_hand_limit_bonus`), and queue Magic
/// Familiars `UnitMaintenance` if applicable.
pub(crate) fn finish_player_round_draw_and_maintenance(state: &mut GameState, player_idx: usize) {
    // Compute site bonus before mutable borrow (needs shared access to map)
    let site_bonus = count_adjacent_site_hand_bonus(state, player_idx);

    let player = &mut state.players[player_idx];
    let mut all_cards = std::mem::take(&mut player.deck);

    // Shuffle all cards
    state.rng.shuffle(&mut all_cards);

    // Draw up to effective hand limit (base + carried-over hand limit bonus + site bonus)
    let hand_limit =
        (player.hand_limit as usize) + (player.meditation_hand_limit_bonus as usize) + site_bonus;
    let hand_size = hand_limit.min(all_cards.len());

    player.hand = all_cards.drain(..hand_size).collect();
    player.deck = all_cards;
    player.meditation_hand_limit_bonus = 0;

    // Set pendingUnitMaintenance if Magic Familiars present
    let mut maintenance_entries =
        ArrayVec::<mk_types::pending::UnitMaintenanceEntry, { mk_types::pending::MAX_UNIT_MAINTENANCE }>::new();
    for unit in &player.units {
        if unit.unit_id.as_str() == UNIT_MAGIC_FAMILIARS && unit.mana_token.is_some() {
            maintenance_entries.push(mk_types::pending::UnitMaintenanceEntry {
                unit_instance_id: unit.instance_id.clone(),
                unit_id: unit.unit_id.clone(),
            });
        }
    }
    if !maintenance_entries.is_empty() {
        player.pending.active = Some(ActivePending::UnitMaintenance(maintenance_entries));
    }
}

// =============================================================================
// Site passive effects
// =============================================================================

use crate::movement::{player_hex, player_site_type};

/// Magical Glade: remove a wound at end of turn.
///
/// Checks both hand and discard pile. If wounds in both, sets GladeWoundChoice
/// pending for the player to choose. If only one has wounds, auto-removes.
/// Returns true if a pending choice was created (caller should block).
fn apply_magical_glade_wound(state: &mut GameState, player_idx: usize) -> bool {
    let on_glade = player_site_type(state, player_idx).is_some_and(acts_as_magical_glade)
        && !player_hex(state, player_idx)
            .and_then(|h| h.site.as_ref())
            .is_some_and(|s| s.is_burned);

    if !on_glade || crate::liberation::player_location_unliberated(state, player_idx) {
        return false;
    }

    let player = &mut state.players[player_idx];
    let has_hand_wound = player.hand.iter().any(|c| c.as_str() == CARD_WOUND);
    let has_discard_wound = player.discard.iter().any(|c| c.as_str() == CARD_WOUND);

    if has_hand_wound && has_discard_wound {
        // Both have wounds — player must choose
        player.pending.active = Some(ActivePending::GladeWoundChoice);
        return true;
    } else if has_hand_wound {
        // Only hand — auto-remove
        if let Some(idx) = player.hand.iter().position(|c| c.as_str() == CARD_WOUND) {
            player.hand.remove(idx);
        }
    } else if has_discard_wound {
        // Only discard — auto-remove
        if let Some(idx) = player.discard.iter().position(|c| c.as_str() == CARD_WOUND) {
            player.discard.remove(idx);
        }
    }
    false
}

/// Mine: gain crystal of mine color at end of turn.
pub(crate) fn apply_mine_crystal(state: &mut GameState, player_idx: usize) {
    let mines_require_liberation = state.scenario_config.mines_require_liberation;
    let mine_color = player_hex(state, player_idx).and_then(|h| {
        let s = h.site.as_ref()?;
        if s.site_type != SiteType::Mine || s.is_burned {
            return None;
        }
        if mines_require_liberation && (!s.is_conquered || !h.enemies.is_empty()) {
            return None;
        }
        s.mine_color
    });

    if let Some(color) = mine_color {
        mana::gain_crystal(&mut state.players[player_idx], color);
    }
}

/// Deep Mine: set pending choice if player is on a deep mine.
/// Returns true if a pending choice was created.
fn apply_deep_mine_choice(state: &mut GameState, player_idx: usize) -> bool {
    let colors = player_hex(state, player_idx)
        .and_then(|h| h.site.as_ref())
        .and_then(|s| {
            if s.site_type == SiteType::DeepMine && !s.is_burned {
                s.deep_mine_colors.clone()
            } else {
                None
            }
        });

    if let Some(colors) = colors {
        // Filter out colors where player already has max crystals
        let player = &state.players[player_idx];
        let gainable: ArrayVec<BasicManaColor, MAX_DEEP_MINE_COLORS> = colors
            .iter()
            .filter(|c| {
                let count = match c {
                    BasicManaColor::Red => player.crystals.red,
                    BasicManaColor::Blue => player.crystals.blue,
                    BasicManaColor::Green => player.crystals.green,
                    BasicManaColor::White => player.crystals.white,
                };
                count < mana::MAX_CRYSTALS_PER_COLOR
            })
            .copied()
            .collect();

        if gainable.len() > 1 {
            // Multiple valid colors — player must choose
            state.players[player_idx].pending.active =
                Some(ActivePending::DeepMineChoice { colors: gainable });
            return true;
        } else if gainable.len() == 1 {
            // Single valid color — auto-grant
            mana::gain_crystal(&mut state.players[player_idx], gainable[0]);
        }
        // 0 gainable — all maxed, skip
    }
    false
}

/// Start the player's turn without installing regular-slot tactic or site prompts.
pub(crate) fn start_player_turn(state: &mut GameState, player_idx: usize) {
    state.turn_number += 1;
    let player_id = state.players[player_idx].id.clone();
    crate::modifiers::expire_modifiers_turn_start(&mut state.active_modifiers, &player_id);
    if state.players.len() == 1 {
        crate::skills::skills_interactive::expire_solo_interactive_skills(state, &player_id);
    } else {
        crate::skills::skills_interactive::expire_interactive_skills_for_player(state, &player_id);
    }

    grant_mana_claim_sustained_tokens(state, player_idx);
    apply_turn_start_site_mana(state, player_idx);
}

/// Grant Mana Claim sustained tokens: for each ManaClaimSustained modifier owned by the player,
/// grant 1 mana token of the claimed die's color.
pub(crate) fn grant_mana_claim_sustained_tokens(state: &mut GameState, player_idx: usize) {
    let player_id = &state.players[player_idx].id;

    // Collect colors to grant (to avoid borrowing conflicts)
    let colors_to_grant: Vec<BasicManaColor> = state
        .active_modifiers
        .iter()
        .filter(|m| m.created_by_player_id == *player_id)
        .filter_map(|m| match &m.effect {
            mk_types::modifier::ModifierEffect::ManaClaimSustained { color, .. } => Some(*color),
            _ => None,
        })
        .collect();

    for color in colors_to_grant {
        state.players[player_idx]
            .pure_mana
            .push(mk_types::state::ManaToken {
                color: ManaColor::from(color),
                source: mk_types::state::ManaTokenSource::Die,
                cannot_power_spells: false,
            });
    }
}

/// Grant turn-start mana tokens for the site currently occupied by `player_idx`:
/// - `SiteType::MagicalGlade` / `SiteType::HiddenValley`: Gold (Day) or Black (Night)
/// - `SiteType::Necropolis` / `SiteType::Graveyard`: Black (Night only)
/// - Conquer and Hold (`mage_tower_turn_start_mana`): standing on or adjacent to a
///   self-owned conquered Mage Tower grants 1 Gold (Day) / Black (Night) token per
///   conquered Mage Tower owned by `player_idx` anywhere on the map (stacks with above).
fn has_recoverable_sparing_power(player: &PlayerState) -> bool {
    player.selected_tactic.as_ref().map(|t| t.as_str()) == Some(TACTIC_SPARING_POWER)
        && !player.flags.contains(PlayerFlags::TACTIC_FLIPPED)
        && !player
            .flags
            .contains(PlayerFlags::SPARING_POWER_USED_THIS_TURN)
        && !player.tactic_state.sparing_power_stored.is_empty()
}

pub(crate) fn apply_turn_start_site_mana(state: &mut GameState, player_idx: usize) {
    let player = &state.players[player_idx];
    if crate::legal_actions::utils::must_forfeit_or_announce(state, player)
        && !has_recoverable_sparing_power(player)
    {
        return;
    }
    if let Some(site_type) = player_site_type(state, player_idx) {
        let is_burned = player_hex(state, player_idx)
            .and_then(|h| h.site.as_ref())
            .is_some_and(|s| s.is_burned);
        if !is_burned && !crate::liberation::player_location_unliberated(state, player_idx) {
            let mana_color = match state.time_of_day {
                TimeOfDay::Day if acts_as_magical_glade(site_type) => Some(ManaColor::Gold),
                TimeOfDay::Night
                    if acts_as_magical_glade(site_type) || is_dark_magic_site(site_type) =>
                {
                    Some(ManaColor::Black)
                }
                _ => None,
            };
            if let Some(color) = mana_color {
                state.players[player_idx].pure_mana.push(ManaToken {
                    color,
                    source: ManaTokenSource::Effect,
                    cannot_power_spells: false,
                });
            }
        }
    }

    if state.scenario_config.mage_tower_turn_start_mana {
        let Some(pos) = state.players[player_idx].position else {
            return;
        };
        let player_id = &state.players[player_idx].id;
        let mut near_own_tower = false;
        let mut owned_tower_count = 0usize;
        for hex in state.map.hexes.values() {
            let is_own_tower = hex.site.as_ref().is_some_and(|s| {
                s.site_type == SiteType::MageTower
                    && s.is_conquered
                    && s.owner.as_ref() == Some(player_id)
            });
            if is_own_tower {
                owned_tower_count += 1;
                if pos.distance(hex.coord) <= 1 {
                    near_own_tower = true;
                }
            }
        }
        if near_own_tower && owned_tower_count > 0 {
            let color = match state.time_of_day {
                TimeOfDay::Day => ManaColor::Gold,
                TimeOfDay::Night => ManaColor::Black,
            };
            for _ in 0..owned_tower_count {
                state.players[player_idx].pure_mana.push(ManaToken {
                    color,
                    source: ManaTokenSource::Effect,
                    cannot_power_spells: false,
                });
            }
        }
    }
}

/// Plunder decision: if player starts turn at an unconquered, unburned Village.
/// Only villages can be plundered (rulebook: "You can plunder a village").
pub(crate) fn apply_plunder_decision(state: &mut GameState, player_idx: usize) {
    // Don't set plunder if player already has a pending active, already plundered this
    // turn, or has an empty deck (nothing to draw, pure downside, and would block
    // AnnounceEndOfRound / ForfeitTurn / SparingPower).
    if state.players[player_idx].pending.has_active()
        || state.players[player_idx].deck.is_empty()
        || state.players[player_idx]
            .flags
            .contains(PlayerFlags::HAS_PLUNDERED_THIS_TURN)
    {
        return;
    }

    let should_plunder = player_hex(state, player_idx)
        .and_then(|h| h.site.as_ref())
        .is_some_and(|s| {
            s.site_type == SiteType::Village
                && !s.is_conquered
                && !s.is_burned
        });

    if should_plunder {
        state.players[player_idx].pending.active = Some(ActivePending::PlunderDecision);
    }
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use mk_data::cards::{
        CARD_BANNER_OF_PROTECTION, CARD_GOLDYX_CRYSTAL_JOY, CARD_MANA_STORM, CARD_MARCH,
        CARD_MOUNTAIN_LORE, CARD_PROMISE, CARD_RAGE, CARD_RUBY_RING, CARD_STAMINA,
        CARD_STEADY_TEMPO, CARD_SWIFTNESS, CARD_THREATEN,
    };
    use mk_data::enemies::ENEMY_PROWLERS;
    use mk_data::enemy_piles::format_enemy_token_id;
    use mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE_3P;
    use mk_data::tactics::{
        TACTIC_EARLY_BIRD, TACTIC_FROM_THE_DUSK, TACTIC_MANA_STEAL, TACTIC_THE_RIGHT_MOMENT,
    };
    use mk_data::units::{
        UNIT_FIRE_MAGES, UNIT_FORESTERS, UNIT_HERBALIST, UNIT_ICE_MAGES, UNIT_PEASANTS,
        UNIT_SCOUTS, UNIT_THUGS,
    };
    use crate::card_play::{play_card, play_card_sideways};
    use crate::setup::create_solo_game;
    use mk_types::ids::{CardId, TacticId};

    /// Helper: create a game in player turns phase with specific hand.
    fn setup_playing_game(hand: Vec<&str>) -> GameState {
        let mut state = create_solo_game(42, Hero::Arythea);
        state.round_phase = RoundPhase::PlayerTurns;
        state.players[0].hand = hand.into_iter().map(CardId::from).collect();
        state
    }

    fn schedule_crystal_joy_reclaim(state: &mut GameState, allow_wounds: bool) {
        state.players[0]
            .scheduled_card_effects
            .push(mk_types::effect::ScheduledCardEffect {
                source_card_id: CardId::from(CARD_GOLDYX_CRYSTAL_JOY),
                effect: mk_types::effect::CardEndTurnEffect::OfferDiscardReclaim { allow_wounds },
            });
    }

    fn schedule_test_deck_placement(
        state: &mut GameState,
        source_card_id: &str,
        destination: mk_types::effect::CardDeckPosition,
        requires_non_empty_deck: bool,
    ) {
        state.players[0]
            .scheduled_card_effects
            .push(mk_types::effect::ScheduledCardEffect {
                source_card_id: CardId::from(source_card_id),
                effect: mk_types::effect::CardEndTurnEffect::OfferDeckPlacement {
                    destination,
                    requires_non_empty_deck,
                },
            });
        state.players[0]
            .play_area
            .push(CardId::from(source_card_id));
    }

    // =========================================================================
    // End turn basic flow
    // =========================================================================

    #[test]
    fn end_turn_requires_card_played() {
        let mut state = setup_playing_game(vec![CARD_MARCH, CARD_RAGE]);
        // Haven't played any card
        let result = end_turn(&mut state, 0);
        assert_eq!(
            result.unwrap_err(),
            EndTurnError::MinimumTurnRequirementNotMet
        );
    }

    #[test]
    fn end_turn_rule_5a_empty_hand_with_deck() {
        // Rule 5a: if hand is empty but deed deck has cards, end turn is allowed
        // without playing/discarding a card.
        let mut state = setup_playing_game(vec![CARD_MARCH, CARD_RAGE]);
        state.players[0].hand.clear();
        // Deck still has cards (setup_playing_game puts cards in hand, add some to deck)
        state.players[0].deck.push(CardId::from(CARD_STAMINA));

        let result = end_turn(&mut state, 0);
        assert!(result.is_ok(), "EndTurn should succeed with empty hand and non-empty deck");
    }

    #[test]
    fn end_turn_succeeds_after_card_play() {
        let mut state = setup_playing_game(vec![CARD_MARCH, CARD_RAGE]);
        play_card(&mut state, 0, 0, false, None).unwrap(); // play march

        let result = end_turn(&mut state, 0).unwrap();
        // Solo player with cards remaining → next player (wraps to self)
        // But with 1 player, if deck and hand aren't empty, still loops.
        match result {
            EndTurnResult::NextPlayer { next_player_idx } => {
                assert_eq!(next_player_idx, 0); // wraps to self in solo
            }
            EndTurnResult::RoundEnded { .. } => {
                // Also valid if hand+deck emptied
            }
            _ => panic!("Unexpected result: {:?}", result),
        }
    }

    #[test]
    fn end_turn_moves_play_area_to_discard() {
        let mut state = setup_playing_game(vec![CARD_MARCH, CARD_RAGE]);
        play_card(&mut state, 0, 0, false, None).unwrap(); // march → play area

        assert_eq!(state.players[0].play_area.len(), 1);
        assert_eq!(state.players[0].play_area[0].as_str(), CARD_MARCH);

        end_turn(&mut state, 0).unwrap();

        assert!(state.players[0].play_area.is_empty());
        // march should be in discard now
        assert!(state.players[0]
            .discard
            .iter()
            .any(|c| c.as_str() == CARD_MARCH));
    }

    #[test]
    fn end_turn_draws_up_to_hand_limit() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        // Start with 1 card in hand, deck has ~15 cards
        // Ensure deck has cards
        state.players[0].deck = (0..10)
            .map(|i| CardId::from(format!("card_{}", i)))
            .collect();

        play_card_sideways(&mut state, 0, 0, SidewaysAs::Move).unwrap();
        // Now: hand=0, play_area=1, deck=10

        end_turn(&mut state, 0).unwrap();

        // Should draw up to hand_limit (5 at level 1)
        assert_eq!(state.players[0].hand.len(), 5);
        assert_eq!(state.players[0].deck.len(), 5); // 10 - 5 drawn, + 1 from play area moved to discard
    }

    #[test]
    fn end_turn_doesnt_reshuffle_mid_round() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck = vec![CardId::from("only_card")];
        // hand=1, deck=1

        play_card_sideways(&mut state, 0, 0, SidewaysAs::Move).unwrap();
        // hand=0, play_area=1, deck=1

        end_turn(&mut state, 0).unwrap();

        // play_area(1) → discard, draw 1 from deck → hand has 1, deck empty
        assert_eq!(state.players[0].hand.len(), 1);
        assert!(state.players[0].deck.is_empty());
        assert_eq!(state.players[0].discard.len(), 1); // march
    }

    // =========================================================================
    // Player state reset
    // =========================================================================

    #[test]
    fn end_turn_resets_move_points() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        play_card(&mut state, 0, 0, false, None).unwrap();
        assert_eq!(state.players[0].move_points, 2);

        end_turn(&mut state, 0).unwrap();
        assert_eq!(state.players[0].move_points, 0);
    }

    #[test]
    fn end_turn_resets_influence_points() {
        let mut state = setup_playing_game(vec![CARD_PROMISE]);
        play_card(&mut state, 0, 0, false, None).unwrap();
        assert_eq!(state.players[0].influence_points, 2);

        end_turn(&mut state, 0).unwrap();
        assert_eq!(state.players[0].influence_points, 0);
    }

    #[test]
    fn end_turn_clears_flags() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        play_card(&mut state, 0, 0, false, None).unwrap();
        assert!(state.players[0]
            .flags
            .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));

        end_turn(&mut state, 0).unwrap();
        assert!(!state.players[0]
            .flags
            .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));
        assert!(!state.players[0]
            .flags
            .contains(PlayerFlags::HAS_MOVED_THIS_TURN));
    }

    #[test]
    fn end_turn_clears_used_mana_from_source_flag() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state
            .players[0]
            .flags
            .insert(PlayerFlags::USED_MANA_FROM_SOURCE);
        play_card(&mut state, 0, 0, false, None).unwrap();

        end_turn(&mut state, 0).unwrap();
        assert!(
            !state.players[0]
                .flags
                .contains(PlayerFlags::USED_MANA_FROM_SOURCE),
            "USED_MANA_FROM_SOURCE should be cleared after end of turn"
        );
    }

    #[test]
    fn end_turn_clears_mana_tokens() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        play_card(&mut state, 0, 0, false, None).unwrap();

        end_turn(&mut state, 0).unwrap();
        assert!(state.players[0].pure_mana.is_empty());
    }

    #[test]
    fn end_turn_preserves_crystals() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].crystals.red = 2;
        state.players[0].crystals.blue = 1;

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        assert_eq!(state.players[0].crystals.red, 2);
        assert_eq!(state.players[0].crystals.blue, 1);
    }

    // =========================================================================
    // Dice return
    // =========================================================================

    #[test]
    fn end_turn_returns_dice() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        let die_id = state.source.dice[0].id.clone();
        let player_id = state.players[0].id.clone();

        // Simulate taking a die
        state.source.dice[0].taken_by_player_id = Some(player_id);
        state.players[0].used_die_ids.push(die_id);

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        // Die should be released
        assert!(state.source.dice[0].taken_by_player_id.is_none());
        // Player die tracking should be cleared
        assert!(state.players[0].used_die_ids.is_empty());
    }

    // =========================================================================
    // Level-up processing
    // =========================================================================

    #[test]
    fn end_turn_level_up_from_fame() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].fame = 8; // Level 3 threshold
        state.players[0].level = 1; // But still at level 1

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        assert_eq!(state.players[0].level, 3);
        assert_eq!(state.players[0].armor, 3); // Level 3 armor
        assert_eq!(state.players[0].hand_limit, 5); // Level 3 hand limit
        assert_eq!(state.players[0].command_tokens, 2); // Level 3 command slots
    }

    #[test]
    fn blitz_fame_per_level_crossed_grants_bonus_on_level_up() {
        // Level thresholds: L2=3, L3=8. Start at fame=6 (L2), level=1.
        // Level-up: crosses L2 (lines_crossed=1) → bonus +1 fame → fame=7.
        // 7 < 8, so no further crossing. Final: level=2, fame=7.
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.scenario_config.fame_per_level_crossed = 1;
        state.players[0].fame = 6;
        state.players[0].level = 1;

        process_level_ups_pub(&mut state, 0);

        assert_eq!(state.players[0].level, 2);
        assert_eq!(state.players[0].fame, 7);
    }

    #[test]
    fn blitz_fame_per_level_crossed_cascades() {
        // Level thresholds: L2=3, L3=8, L4=14. Start at fame=13 (L3), level=1.
        // Iteration 1: crosses L2+L3 (lines_crossed=2) → bonus +2 → fame=15.
        // Iteration 2: 15 >= L4=14, crosses L4 (lines_crossed=1) → bonus +1 → fame=16.
        // Iteration 3: get_level_from_fame(16)=4 == level=4 → break.
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.scenario_config.fame_per_level_crossed = 1;
        state.players[0].fame = 13;
        state.players[0].level = 1;

        process_level_ups_pub(&mut state, 0);

        assert_eq!(state.players[0].level, 4);
        assert_eq!(state.players[0].fame, 16);
    }

    #[test]
    fn blitz_zero_bonus_does_not_grant_extra_fame() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.scenario_config.fame_per_level_crossed = 0;
        state.players[0].fame = 6;
        state.players[0].level = 1;

        process_level_ups_pub(&mut state, 0);

        assert_eq!(state.players[0].level, 2);
        assert_eq!(state.players[0].fame, 6); // No bonus
    }

    #[test]
    fn blitz_fame_per_level_crossed_flush_cascades_without_level_up() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.scenario_config.fame_per_level_crossed = 1;
        state.players[0].fame = 2;
        state.players[0].level = 1;
        state.players[0].blitz_bonus_level = 0;

        // 2 -> 7 crosses L2 (3); flush cascades +1 -> 8 (crosses L3 at 8) -> +1 -> 9.
        crate::fame::award_fame(&mut state, 0, 5);
        assert_eq!(state.players[0].fame, 7);

        flush_blitz_level_bonus(&mut state, 0);
        assert_eq!(state.players[0].fame, 9);
        assert_eq!(state.players[0].blitz_bonus_level, 3);
        assert_eq!(state.players[0].level, 1);
        assert_eq!(state.players[0].armor, 2);
        assert_eq!(state.players[0].hand_limit, 5);
        assert_eq!(state.players[0].command_tokens, 1);
        assert!(state.players[0].pending.deferred.is_empty());

        // Subsequent flush is idempotent; subsequent process_level_ups advances stats/skills without double-awarding.
        flush_blitz_level_bonus(&mut state, 0);
        assert_eq!(state.players[0].fame, 9);

        process_level_ups_pub(&mut state, 0);
        assert_eq!(state.players[0].level, 3);
        assert_eq!(state.players[0].blitz_bonus_level, 0);
        assert_eq!(state.players[0].armor, 3);
        assert_eq!(state.players[0].hand_limit, 5);
        assert_eq!(state.players[0].command_tokens, 2);
        assert_eq!(state.players[0].fame, 9);
        assert!(state.players[0]
            .pending
            .deferred
            .iter()
            .any(|d| matches!(d, DeferredPending::LevelUpRewards(_))));
    }

    #[test]
    fn blitz_fame_per_level_crossed_mid_game_round_sorts_tactics_and_no_double_award() {
        let mut state = crate::setup::create_multiplayer_game(
            7,
            &[Hero::Arythea, Hero::Tovak],
            mk_data::scenarios::blitz_conquest_2p(),
            mk_data::scenarios::SCENARIO_BLITZ_CONQUEST_2P,
        );
        crate::setup::place_initial_tiles(&mut state);
        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();
        state.round = 1;
        state.round_phase = RoundPhase::PlayerTurns;
        state.turn_order = vec![p0_id.clone(), p1_id.clone()];
        for p in &mut state.players {
            p.pending = Default::default();
        }

        // P0 is already processed at L3 (Fame 8). P1 is unprocessed at L1 (Fame 7):
        // pre-sort flush cascades P1 to 7 -> 8 -> 9, so P0 (8) MUST pick Tactics before P1 (9).
        state.players[0].fame = 8;
        state.players[0].level = 3;
        state.players[0].blitz_bonus_level = 0;
        state.players[1].fame = 7;
        state.players[1].level = 1;
        state.players[1].blitz_bonus_level = 0;

        end_round(&mut state);
        assert_eq!(state.round, 2);
        assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
        assert_eq!(state.players[1].fame, 9);
        assert_eq!(state.players[1].level, 1);
        assert_eq!(state.tactics_selection_order, vec![p0_id, p1_id]);

        // Subsequent normal EndTurn grants P1's level-up stats/skills WITHOUT double-awarding Blitz bonus.
        state.round_phase = RoundPhase::PlayerTurns;
        state.current_player_index = 1;
        state.players[1].hand = vec![CardId::from(CARD_MARCH)];
        state.players[1].deck = vec![CardId::from(CARD_RAGE)];
        state.players[1]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);

        let res = end_turn(&mut state, 1).unwrap();
        assert!(matches!(res, EndTurnResult::AwaitingLevelUpRewards));
        assert_eq!(state.players[1].level, 3);
        assert_eq!(state.players[1].blitz_bonus_level, 0);
        assert_eq!(state.players[1].armor, 3);
        assert_eq!(state.players[1].command_tokens, 2);
        assert_eq!(state.players[1].fame, 9);
    }

    #[test]
    fn blitz_fame_per_level_crossed_limited_combat_turn_and_non_player_actors() {
        let mut state = crate::setup::create_solo_game_with_scenario(
            13,
            Hero::Arythea,
            mk_data::scenarios::volkares_return_blitz_1p(),
            mk_data::scenarios::SCENARIO_VOLKARES_RETURN_BLITZ_1P,
        );
        crate::setup::place_initial_tiles(&mut state);
        assert!(state.dummy_player.is_none());
        assert!(state
            .turn_order
            .iter()
            .any(|id| crate::volkare::is_volkare_actor(id.as_str())));
        state.players[0].pending = Default::default();
        state.players[0].fame = 9;
        state.players[0].level = 1;
        state.players[0].blitz_bonus_level = 0;
        state.players[0]
            .flags
            .insert(PlayerFlags::IS_OUT_OF_TURN_LIMITED_COMBAT);

        cleanup_limited_combat_turn(&mut state, 0);
        assert_eq!(state.players[0].fame, 11);
        assert_eq!(state.players[0].level, 1);
        assert_eq!(state.players[0].blitz_bonus_level, 3);

        // Round transition skips Volkare safely and does not double-award player_0.
        state.round = 1;
        end_round(&mut state);
        assert_eq!(state.players[0].fame, 11);

        // Game end flushes a new crossing (14 = L4 -> +1 = 15) while skipping Volkare.
        state.players[0].fame = 14;
        finalize_game_end(&mut state);
        assert_eq!(state.players[0].fame, 15);
        let score = state.final_score_result.as_ref().unwrap();
        assert_eq!(score.player_results[0].base_score, 15);

        // Solo Blitz with DummyPlayer in turn_order skips DummyPlayer cleanly too.
        let mut dummy_state = crate::setup::create_solo_game_with_scenario(
            17,
            Hero::Arythea,
            mk_data::scenarios::lost_relic_solo(),
            mk_data::scenarios::SCENARIO_LOST_RELIC_SOLO,
        );
        crate::setup::place_initial_tiles(&mut dummy_state);
        assert_eq!(dummy_state.scenario_config.fame_per_level_crossed, 1);
        assert!(dummy_state
            .turn_order
            .iter()
            .any(|id| crate::dummy_player::is_dummy_player(id.as_str())));
        dummy_state.players[0].pending = Default::default();
        dummy_state.players[0].fame = 14; // L4 from Lost Relic L3 start
        dummy_state.players[0]
            .flags
            .insert(PlayerFlags::IS_OUT_OF_TURN_LIMITED_COMBAT);

        cleanup_limited_combat_turn(&mut dummy_state, 0);
        assert_eq!(dummy_state.players[0].fame, 15);
        assert_eq!(dummy_state.players[0].level, 3);
        assert_eq!(dummy_state.players[0].blitz_bonus_level, 4);

        dummy_state.round = 1;
        end_round(&mut dummy_state);
        assert_eq!(dummy_state.players[0].fame, 15);
        finalize_game_end(&mut dummy_state);
        assert_eq!(dummy_state.players[0].fame, 15);
        assert_eq!(
            dummy_state.final_score_result.as_ref().unwrap().player_results[0].base_score,
            15
        );
    }

    #[test]
    fn blitz_fame_per_level_crossed_lost_relic_start_and_legacy_zero_no_spurious_bonus() {
        let mut state = crate::setup::create_multiplayer_game(
            23,
            &[Hero::Arythea, Hero::Tovak],
            mk_data::scenarios::lost_relic_competitive_2p(),
            mk_data::scenarios::SCENARIO_LOST_RELIC_COMPETITIVE_2P,
        );
        assert_eq!(state.scenario_config.fame_per_level_crossed, 1);
        assert_eq!(state.players[0].level, 3);
        assert_eq!(state.players[0].blitz_bonus_level, 0);
        assert_eq!(state.players[0].fame, 9);

        flush_blitz_level_bonus(&mut state, 0);
        assert_eq!(state.players[0].fame, 9);
        assert_eq!(state.players[0].blitz_bonus_level, 0);
    }

    #[test]
    fn blitz_fame_per_level_crossed_seal_clamp_prevents_re_award_after_removal() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.scenario_config.fame_per_level_crossed = 4;
        state.magical_seals = vec![mk_types::state::MagicalSeal {
            row: 3,
            threshold: mk_data::levels::LEVEL_THRESHOLDS[2], // 8 -> cap 7
            color: ManaColor::White,
        }];
        state.players[0].fame = 2;
        state.players[0].level = 1;
        state.players[0].blitz_bonus_level = 0;

        crate::fame::award_fame(&mut state, 0, 3); // 2 -> 5 (crosses L2 at 3)
        flush_blitz_level_bonus(&mut state, 0); // +4 clamped at 7, blitz_bonus_level advances to 2
        assert_eq!(state.players[0].fame, 7);
        assert_eq!(state.players[0].blitz_bonus_level, 2);
        assert_eq!(state.players[0].level, 1);

        // Removing the seal must NOT allow the clamped bonus to be re-awarded.
        state.magical_seals.clear();
        flush_blitz_level_bonus(&mut state, 0);
        assert_eq!(state.players[0].fame, 7);
        process_level_ups_pub(&mut state, 0);
        assert_eq!(state.players[0].fame, 7);
        assert_eq!(state.players[0].level, 2);
        assert_eq!(state.players[0].blitz_bonus_level, 0);
    }

    #[test]
    fn blitz_fame_per_level_crossed_forfeit_turn_flushes_without_level_up() {
        let mut state = crate::setup::create_multiplayer_game(
            31,
            &[Hero::Arythea, Hero::Tovak],
            mk_data::scenarios::blitz_conquest_2p(),
            mk_data::scenarios::SCENARIO_BLITZ_CONQUEST_2P,
        );
        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();
        state.round_phase = RoundPhase::PlayerTurns;
        state.turn_order = vec![p0_id.clone(), p1_id.clone()];
        state.current_player_index = 1;
        state.end_of_round_announced_by = Some(p0_id);
        state.players_with_final_turn = vec![p1_id];
        state.players[1].hand.clear();
        state.players[1].deck.clear();
        state.players[1].pending = Default::default();
        state.players[1].fame = 9;
        state.players[1].level = 1;
        state.players[1].blitz_bonus_level = 0;

        forfeit_turn(&mut state, 1).unwrap();
        assert_eq!(state.players[1].fame, 11);
        assert_eq!(state.players[1].level, 1);
        assert_eq!(state.players[1].blitz_bonus_level, 3);
    }

    #[test]
    fn end_turn_no_level_down() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].fame = 3; // Level 2
        state.players[0].level = 3; // Already higher (shouldn't happen, but be safe)

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        // Level should stay at 3 (no downgrade)
        assert_eq!(state.players[0].level, 3);
    }

    // =========================================================================
    // Round end
    // =========================================================================

    #[test]
    fn end_turn_triggers_round_end_when_empty() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        // Make deck empty so hand+deck = 0 after card flow
        state.players[0].deck.clear();

        play_card(&mut state, 0, 0, false, None).unwrap();
        // After play: hand=0, play_area=1, deck=0

        // EndTurn must not auto-announce End of Round; start-of-turn forfeit announces and ends round.
        let result = end_turn(&mut state, 0).unwrap();
        assert!(matches!(result, EndTurnResult::NextPlayer { next_player_idx: 0 }));
        assert_eq!(state.round, 1);
        assert!(state.end_of_round_announced_by.is_none());

        let result = forfeit_turn(&mut state, 0).unwrap();
        match result {
            EndTurnResult::RoundEnded { new_round, .. } => {
                assert_eq!(new_round, 2);
            }
            _ => panic!("Expected RoundEnded, got {:?}", result),
        }
    }

    #[test]
    fn round_end_toggles_time_of_day() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck.clear();
        assert_eq!(state.time_of_day, TimeOfDay::Day);

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();
        forfeit_turn(&mut state, 0).unwrap();

        assert_eq!(state.time_of_day, TimeOfDay::Night);
    }

    #[test]
    fn round_end_increments_round() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck.clear();
        assert_eq!(state.round, 1);

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();
        forfeit_turn(&mut state, 0).unwrap();

        assert_eq!(state.round, 2);
    }

    #[test]
    fn round_end_reshuffles_deck() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck.clear();
        state.players[0].discard = vec![
            CardId::from("card_a"),
            CardId::from("card_b"),
            CardId::from("card_c"),
            CardId::from("card_d"),
            CardId::from("card_e"),
            CardId::from("card_f"),
            CardId::from("card_g"),
            CardId::from("card_h"),
        ];
        // hand=1 (march), deck=0, discard=8

        play_card_sideways(&mut state, 0, 0, SidewaysAs::Move).unwrap();
        // hand=0, play_area=1 (march), deck=0, discard=8

        end_turn(&mut state, 0).unwrap();
        forfeit_turn(&mut state, 0).unwrap();

        // After round end: all 9 cards (8 discard + 1 play area) shuffled
        // Draw up to hand_limit (5)
        assert_eq!(state.players[0].hand.len(), 5);
        assert_eq!(state.players[0].deck.len(), 4); // 9 - 5
        assert!(state.players[0].discard.is_empty());
        assert!(state.players[0].play_area.is_empty());
    }

    #[test]
    fn round_end_resets_mana_source() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck.clear();
        // Mark a die as taken
        state.source.dice[0].taken_by_player_id = Some(state.players[0].id.clone());

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();
        forfeit_turn(&mut state, 0).unwrap();

        // All dice should be fresh (none taken)
        for die in &state.source.dice {
            assert!(
                die.taken_by_player_id.is_none(),
                "Die {} should not be taken after round end",
                die.id.as_str()
            );
        }
    }

    #[test]
    fn round_end_night_depletes_gold() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck.clear();
        assert_eq!(state.time_of_day, TimeOfDay::Day);

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();
        forfeit_turn(&mut state, 0).unwrap();

        // Now night: gold should be depleted, black available
        assert_eq!(state.time_of_day, TimeOfDay::Night);
        for die in &state.source.dice {
            if die.color == ManaColor::Gold {
                assert!(die.is_depleted, "Gold die should be depleted at night");
            }
            if die.color == ManaColor::Black {
                assert!(!die.is_depleted, "Black die should be available at night");
            }
        }
    }

    #[test]
    fn round_end_sets_tactics_selection_phase() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck.clear();

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();
        forfeit_turn(&mut state, 0).unwrap();

        assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
    }

    #[test]
    fn round_end_updates_available_tactics() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck.clear();
        // Currently day tactics
        assert_eq!(state.available_tactics[0].as_str(), TACTIC_EARLY_BIRD);

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();
        forfeit_turn(&mut state, 0).unwrap();

        // Now should have night tactics
        assert_eq!(state.available_tactics[0].as_str(), TACTIC_FROM_THE_DUSK);
    }

    #[test]
    fn round_end_clears_announcement() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck.clear();

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();
        forfeit_turn(&mut state, 0).unwrap();

        assert!(state.end_of_round_announced_by.is_none());
        assert!(state.players_with_final_turn.is_empty());
    }

    #[test]
    fn round_end_units_readied() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck.clear();
        state.players[0].units.push(PlayerUnit {
            instance_id: UnitInstanceId::from("unit_0"),
            unit_id: UnitId::from(UNIT_PEASANTS),
            level: 1,
            state: UnitState::Spent,
            wounded: true,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        });

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();
        forfeit_turn(&mut state, 0).unwrap();

        // Unit should be readied but still wounded
        assert_eq!(state.players[0].units[0].state, UnitState::Ready);
        assert!(state.players[0].units[0].wounded);
    }

    #[test]
    fn round_end_clears_selected_tactic() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck.clear();
        state.players[0].selected_tactic = Some(TacticId::from(TACTIC_PLANNING));

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();
        forfeit_turn(&mut state, 0).unwrap();

        assert!(state.players[0].selected_tactic.is_none());
    }

    // =========================================================================
    // Multiple turns within a round
    // =========================================================================

    #[test]
    fn multiple_turns_drain_deck() {
        let mut state = setup_playing_game(vec![CARD_MARCH, CARD_STAMINA]);
        state.players[0].deck = vec![
            CardId::from(CARD_RAGE),
            CardId::from(CARD_PROMISE),
            CardId::from(CARD_THREATEN),
        ];
        // hand=2, deck=3

        // Turn 1: play march, draw up
        play_card(&mut state, 0, 0, false, None).unwrap();
        // hand=1 (stamina), play_area=1 (march), deck=3
        end_turn(&mut state, 0).unwrap();
        // card_flow: play_area→discard, draw 4 from deck (to reach hand_limit=5)
        // but deck only has 3, so hand=1+3=4, deck=0, discard=1(march)
        assert_eq!(state.players[0].hand.len(), 4); // stamina + 3 drawn
        assert_eq!(state.players[0].deck.len(), 0);
        assert_eq!(state.players[0].discard.len(), 1); // march

        // Turn 2: play one card
        play_card_sideways(&mut state, 0, 0, SidewaysAs::Move).unwrap();
        end_turn(&mut state, 0).unwrap();
        // After: hand=3 (was 3 after removing 1), play_area→discard
        // deck empty, can't draw → hand stays at 3
        // But now hand(3)+deck(0) still not empty... hand isn't empty
        // So next turn, not round end yet
        assert_eq!(state.players[0].hand.len(), 3);
    }

    #[test]
    fn two_round_cycle() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck.clear();

        // Round 1, Day
        assert_eq!(state.round, 1);
        assert_eq!(state.time_of_day, TimeOfDay::Day);

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();
        forfeit_turn(&mut state, 0).unwrap(); // start-of-turn forfeit announces EoR and ends round

        // Round 2, Night
        assert_eq!(state.round, 2);
        assert_eq!(state.time_of_day, TimeOfDay::Night);

        // Simulate round 2 — play a card from the reshuffled hand
        state.round_phase = RoundPhase::PlayerTurns;
        // Deck should have march (1 card reshuffled, drawn into hand of 1 since only 1 card)
        assert_eq!(state.players[0].hand.len(), 1);
        state.players[0].deck.clear(); // force empty for round end

        play_card_sideways(&mut state, 0, 0, SidewaysAs::Move).unwrap();
        end_turn(&mut state, 0).unwrap();
        forfeit_turn(&mut state, 0).unwrap(); // start-of-turn forfeit ends round again

        // Round 3, Day again
        assert_eq!(state.round, 3);
        assert_eq!(state.time_of_day, TimeOfDay::Day);
    }

    // =========================================================================
    // Invalid player index
    // =========================================================================

    #[test]
    fn end_turn_invalid_player_index() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        let result = end_turn(&mut state, 5);
        assert_eq!(result.unwrap_err(), EndTurnError::InvalidPlayerIndex);
    }

    // =========================================================================
    // Planning tactic bonus
    // =========================================================================

    #[test]
    fn planning_tactic_gives_plus_one_hand_limit() {
        let mut state = setup_playing_game(vec![CARD_MARCH, CARD_RAGE]);
        state.players[0].selected_tactic = Some(TacticId::from(TACTIC_PLANNING));
        state.players[0].deck = (0..10)
            .map(|i| CardId::from(format!("card_{}", i)))
            .collect();

        play_card_sideways(&mut state, 0, 0, SidewaysAs::Move).unwrap();
        // hand=1 ("rage"), play_area=1 ("march"), deck=10
        // After end turn: play_area→discard, draw up
        // hand.len() = 1 (rage) ≥ 2? No → no planning bonus
        // Actually hand has only 1 card when draw starts → no bonus
        // Let's set up properly: hand has 2 cards
        let mut state2 = setup_playing_game(vec![CARD_MARCH, CARD_RAGE, CARD_SWIFTNESS]);
        state2.players[0].selected_tactic = Some(TacticId::from(TACTIC_PLANNING));
        state2.players[0].deck = (0..10)
            .map(|i| CardId::from(format!("card_{}", i)))
            .collect();

        play_card_sideways(&mut state2, 0, 0, SidewaysAs::Move).unwrap();
        // hand=2 (rage, swiftness), deck=10
        // hand.len() >= 2 → planning bonus applies → draw limit = 5 + 1 = 6
        // Already have 2 in hand, draw 4 more

        end_turn(&mut state2, 0).unwrap();

        assert_eq!(state2.players[0].hand.len(), 6); // 5 (base) + 1 (planning)
    }

    #[test]
    fn planning_no_bonus_when_hand_less_than_two() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].selected_tactic = Some(TacticId::from(TACTIC_PLANNING));
        state.players[0].deck = (0..10)
            .map(|i| CardId::from(format!("card_{}", i)))
            .collect();

        play_card_sideways(&mut state, 0, 0, SidewaysAs::Move).unwrap();
        // hand=0, deck=10

        end_turn(&mut state, 0).unwrap();

        // No planning bonus (hand was 0 < 2)
        assert_eq!(state.players[0].hand.len(), 5); // base hand_limit
    }

    // =========================================================================
    // Extra turn (The Right Moment)
    // =========================================================================

    #[test]
    fn extra_turn_keeps_same_player() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].tactic_state.extra_turn_pending = true;

        play_card(&mut state, 0, 0, false, None).unwrap();
        let result = end_turn(&mut state, 0).unwrap();

        match result {
            EndTurnResult::NextPlayer { next_player_idx } => {
                assert_eq!(next_player_idx, 0, "Extra turn should keep same player");
            }
            _ => panic!("Expected NextPlayer, got {:?}", result),
        }

        // Flag should be cleared after use
        assert!(!state.players[0].tactic_state.extra_turn_pending);
    }

    // =========================================================================
    // Mana Steal cleanup
    // =========================================================================

    #[test]
    fn unused_mana_steal_die_remains_reserved_at_end_turn() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        // Simulate a stolen die
        let die_id = state.source.dice[0].id.clone();
        state.players[0].tactic_state.stored_mana_die = Some(StoredManaDie {
            die_id: die_id.clone(),
            color: ManaColor::Red,
        });
        state.source.dice[0].taken_by_player_id = Some(state.players[0].id.clone());

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        let player = &state.players[0];
        assert_eq!(
            player.tactic_state.stored_mana_die.as_ref().map(|stored| &stored.die_id),
            Some(&die_id),
        );
        let die = state.source.dice.iter().find(|die| die.id == die_id).unwrap();
        assert_eq!(die.taken_by_player_id.as_ref(), Some(&player.id));
        assert!(!player.tactic_state.mana_steal_used_this_turn);
    }

    // =========================================================================
    // Sparing Power before-turn setup
    // =========================================================================

    #[test]
    fn sparing_power_before_turn_sets_pending() {
        // Need 2-player scenario to test advance_turn properly
        // In solo, advance wraps to same player
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].selected_tactic = Some(TacticId::from(TACTIC_SPARING_POWER));

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        // Since solo wraps to same player, sparing power pending should be set
        assert!(state.players[0].flags.contains(PlayerFlags::BEFORE_TURN_TACTIC_PENDING));
        assert!(state.players[0].pending.has_active());
    }

    // =========================================================================
    // Site passive effects
    // =========================================================================

    use arrayvec::ArrayVec;
    use mk_types::hex::HexCoord;
    use mk_types::pending::ActivePending;

    /// Helper: place player on a hex with a specific site.
    fn place_on_site(state: &mut GameState, site_type: SiteType) -> HexCoord {
        let coord = HexCoord { q: 99, r: 99 };
        let hex = HexState {
            coord,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: Some(Site {
                site_type,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: None,
                mine_color: if site_type == SiteType::Mine {
                    Some(BasicManaColor::Red)
                } else {
                    None
                },
                deep_mine_colors: if site_type == SiteType::DeepMine {
                    let mut colors = ArrayVec::new();
                    colors.push(BasicManaColor::Blue);
                    colors.push(BasicManaColor::Green);
                    Some(colors)
                } else {
                    None
                },
            }),
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        };
        state.map.hexes.insert(coord.key(), hex);
        state.players[0].position = Some(coord);
        coord
    }

    #[test]
    fn mine_grants_crystal_at_end_turn() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        place_on_site(&mut state, SiteType::Mine);
        assert_eq!(state.players[0].crystals.red, 0);

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        assert_eq!(state.players[0].crystals.red, 1, "Mine should grant red crystal");
    }

    #[test]
    fn mine_no_crystal_when_burned() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        let coord = place_on_site(&mut state, SiteType::Mine);
        state.map.hexes.get_mut(&coord.key()).unwrap().site.as_mut().unwrap().is_burned = true;

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        assert_eq!(state.players[0].crystals.red, 0, "Burned mine: no crystal");
    }

    #[test]
    fn deep_mine_creates_pending_multiple_colors() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        place_on_site(&mut state, SiteType::DeepMine);

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        assert!(
            matches!(
                state.players[0].pending.active,
                Some(ActivePending::DeepMineChoice { .. })
            ),
            "DeepMine should create pending choice with multiple colors"
        );
    }

    #[test]
    fn deep_mine_auto_grants_single_valid_color() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        place_on_site(&mut state, SiteType::DeepMine);
        // Test helper sets deep mine colors = [Blue, Green]
        // Max out blue, leave green open
        state.players[0].crystals.blue = 3; // maxed

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        // Should auto-grant green crystal, no pending
        assert_eq!(state.players[0].crystals.green, 1, "Should auto-grant green");
        assert!(
            !matches!(
                state.players[0].pending.active,
                Some(ActivePending::DeepMineChoice { .. })
            ),
            "No pending when only 1 valid color"
        );
    }

    #[test]
    fn deep_mine_skips_all_maxed() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        place_on_site(&mut state, SiteType::DeepMine);
        // Test helper sets deep mine colors = [Blue, Green]
        state.players[0].crystals.blue = 3;
        state.players[0].crystals.green = 3;

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        // Should skip — no pending, no new crystals
        assert!(
            !matches!(
                state.players[0].pending.active,
                Some(ActivePending::DeepMineChoice { .. })
            ),
            "No pending when all colors maxed"
        );
    }

    #[test]
    fn glade_discards_wound_from_hand_only() {
        let mut state = setup_playing_game(vec![CARD_WOUND, CARD_MARCH]);
        place_on_site(&mut state, SiteType::MagicalGlade);
        // No wounds in discard — should auto-remove from hand
        assert!(state.players[0].discard.iter().all(|c| c.as_str() != CARD_WOUND));

        play_card_sideways(&mut state, 0, 1, SidewaysAs::Move).unwrap(); // play march sideways
        end_turn(&mut state, 0).unwrap();

        // Wound should be removed from hand (auto — no pending)
        assert!(
            !state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND),
            "Glade should auto-remove wound from hand"
        );
        assert!(!state.players[0].pending.has_active(), "No pending when only hand has wounds");
    }

    #[test]
    fn glade_discards_wound_from_discard_only() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        place_on_site(&mut state, SiteType::MagicalGlade);
        // Put a wound in discard but not hand
        state.players[0].discard.push(CardId::from(CARD_WOUND));

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        // Wound should be auto-removed from discard
        assert!(
            !state.players[0].discard.iter().any(|c| c.as_str() == CARD_WOUND),
            "Glade should auto-remove wound from discard"
        );
        assert!(!state.players[0].pending.has_active(), "No pending when only discard has wounds");
    }

    #[test]
    fn glade_creates_pending_when_both_have_wounds() {
        let mut state = setup_playing_game(vec![CARD_WOUND, CARD_MARCH]);
        place_on_site(&mut state, SiteType::MagicalGlade);
        // Put a wound in discard too
        state.players[0].discard.push(CardId::from(CARD_WOUND));

        play_card_sideways(&mut state, 0, 1, SidewaysAs::Move).unwrap();
        end_turn(&mut state, 0).unwrap();

        // Should create GladeWoundChoice pending
        assert!(
            matches!(
                state.players[0].pending.active,
                Some(ActivePending::GladeWoundChoice)
            ),
            "Should have GladeWoundChoice pending when both hand and discard have wounds"
        );
    }

    #[test]
    fn glade_no_wound_no_op() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        place_on_site(&mut state, SiteType::MagicalGlade);
        play_card(&mut state, 0, 0, false, None).unwrap();
        // After play: hand empty, play_area has march
        end_turn(&mut state, 0).unwrap();

        // No wound to remove — no crash, no pending
        assert!(!state.players[0].pending.has_active());
    }

    #[test]
    fn glade_mana_at_turn_start_day() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        place_on_site(&mut state, SiteType::MagicalGlade);
        state.time_of_day = TimeOfDay::Day;

        // Trigger advance_turn by ending turn (solo wraps)
        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        // Should have gained gold mana token
        assert!(
            state.players[0].pure_mana.iter().any(|t| t.color == ManaColor::Gold),
            "Glade should grant gold mana during day"
        );
    }

    #[test]
    fn glade_mana_at_turn_start_night() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        place_on_site(&mut state, SiteType::MagicalGlade);
        state.time_of_day = TimeOfDay::Night;

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        // Should have gained black mana token
        assert!(
            state.players[0].pure_mana.iter().any(|t| t.color == ManaColor::Black),
            "Glade should grant black mana during night"
        );
    }

    fn place_hidden_valley_overlay_over_ruins(state: &mut GameState, terrain: Terrain) -> HexCoord {
        let coord = place_on_site(state, SiteType::AncientRuins);
        let hex = state.map.hexes.get_mut(&coord.key()).unwrap();
        hex.terrain = terrain;
        hex.ruins_token = Some(mk_types::state::RuinsToken {
            token_id: RuinsTokenId::from("ruins_test"),
            is_revealed: false,
        });
        crate::movement::place_overlay_tile(state, OverlayTileType::HiddenValley, coord).unwrap();
        coord
    }

    #[test]
    fn hidden_valley_overlay_over_mountain_and_ruins_has_fixed_cost_and_clears_ruins() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        let coord = place_hidden_valley_overlay_over_ruins(&mut state, Terrain::Mountain);
        assert!(state.map.hexes.get(&coord.key()).unwrap().ruins_token.is_none());
        assert_eq!(
            crate::movement::get_effective_site_type(&state, coord),
            Some(SiteType::HiddenValley)
        );
        assert_eq!(
            crate::movement::get_effective_hex_move_cost(&state, 0, coord),
            Some(2)
        );
    }

    #[test]
    fn hidden_valley_discards_wound_from_hand_only() {
        let mut state = setup_playing_game(vec![CARD_WOUND, CARD_MARCH]);
        place_hidden_valley_overlay_over_ruins(&mut state, Terrain::Forest);

        play_card_sideways(&mut state, 0, 1, SidewaysAs::Move).unwrap();
        end_turn(&mut state, 0).unwrap();

        assert!(
            !state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND),
            "Hidden Valley should auto-remove wound from hand"
        );
        assert!(!state.players[0].pending.has_active());
    }

    #[test]
    fn hidden_valley_discards_wound_from_discard_only() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        place_hidden_valley_overlay_over_ruins(&mut state, Terrain::Forest);
        state.players[0].discard.push(CardId::from(CARD_WOUND));

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        assert!(
            !state.players[0].discard.iter().any(|c| c.as_str() == CARD_WOUND),
            "Hidden Valley should auto-remove wound from discard"
        );
        assert!(!state.players[0].pending.has_active());
    }

    #[test]
    fn hidden_valley_creates_glade_wound_choice_when_both_piles_have_wounds() {
        let mut state = setup_playing_game(vec![CARD_WOUND, CARD_MARCH]);
        place_hidden_valley_overlay_over_ruins(&mut state, Terrain::Mountain);
        state.players[0].discard.push(CardId::from(CARD_WOUND));

        play_card_sideways(&mut state, 0, 1, SidewaysAs::Move).unwrap();
        end_turn(&mut state, 0).unwrap();

        assert!(
            matches!(
                state.players[0].pending.active,
                Some(ActivePending::GladeWoundChoice)
            ),
            "Hidden Valley should set GladeWoundChoice when both hand and discard have wounds"
        );
    }

    #[test]
    fn hidden_valley_forfeit_turn_skips_wound_removal() {
        let mut state = setup_playing_game(vec![CARD_WOUND, CARD_MARCH]);
        place_hidden_valley_overlay_over_ruins(&mut state, Terrain::Mountain);
        state.players[0].discard.push(CardId::from(CARD_WOUND));

        forfeit_turn(&mut state, 0).unwrap();

        assert!(
            state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND),
            "forfeit_turn on Hidden Valley must not remove hand wound"
        );
        assert!(
            state.players[0].discard.iter().any(|c| c.as_str() == CARD_WOUND),
            "forfeit_turn on Hidden Valley must not remove discard wound"
        );
        assert!(
            !state.players[0].pending.has_active(),
            "forfeit_turn on Hidden Valley must not create GladeWoundChoice"
        );
    }

    #[test]
    fn hidden_valley_mana_at_turn_start_day_and_night() {
        let mut day_state = setup_playing_game(vec![CARD_MARCH]);
        place_hidden_valley_overlay_over_ruins(&mut day_state, Terrain::Mountain);
        day_state.time_of_day = TimeOfDay::Day;

        play_card(&mut day_state, 0, 0, false, None).unwrap();
        end_turn(&mut day_state, 0).unwrap();

        assert!(
            day_state.players[0].pure_mana.iter().any(|t| {
                t.color == ManaColor::Gold
                    && t.source == ManaTokenSource::Effect
                    && !t.cannot_power_spells
            }),
            "Hidden Valley should grant gold effect mana during day"
        );

        let mut night_state = setup_playing_game(vec![CARD_MARCH]);
        place_hidden_valley_overlay_over_ruins(&mut night_state, Terrain::Mountain);
        night_state.time_of_day = TimeOfDay::Night;

        play_card(&mut night_state, 0, 0, false, None).unwrap();
        end_turn(&mut night_state, 0).unwrap();

        assert!(
            night_state.players[0].pure_mana.iter().any(|t| {
                t.color == ManaColor::Black
                    && t.source == ManaTokenSource::Effect
                    && !t.cannot_power_spells
            }),
            "Hidden Valley should grant black effect mana during night"
        );
    }

    #[test]
    fn hidden_valley_burned_suppresses_glade_benefits() {
        let mut state = setup_playing_game(vec![CARD_WOUND, CARD_MARCH]);
        let coord = place_hidden_valley_overlay_over_ruins(&mut state, Terrain::Plains);
        state.map.hexes.get_mut(&coord.key()).unwrap().site.as_mut().unwrap().is_burned = true;
        state.time_of_day = TimeOfDay::Day;

        play_card_sideways(&mut state, 0, 1, SidewaysAs::Move).unwrap();
        end_turn(&mut state, 0).unwrap();

        assert!(
            state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND),
            "Burned Hidden Valley must not remove wounds"
        );
        assert!(
            !state.players[0].pure_mana.iter().any(|t| t.color == ManaColor::Gold),
            "Burned Hidden Valley must not grant mana"
        );
    }

    #[test]
    fn plunder_decision_at_unconquered_village_on_turn_start() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        place_on_site(&mut state, SiteType::Village);

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        // Solo wraps → next turn for same player → plunder decision should be set
        assert!(
            matches!(
                state.players[0].pending.active,
                Some(ActivePending::PlunderDecision)
            ),
            "Should have plunder decision at unconquered Village"
        );
    }

    #[test]
    fn no_plunder_at_conquered_village() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        let coord = place_on_site(&mut state, SiteType::Village);
        state.map.hexes.get_mut(&coord.key()).unwrap().site.as_mut().unwrap().is_conquered = true;

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        // No plunder decision at conquered village
        assert!(
            !matches!(
                state.players[0].pending.active,
                Some(ActivePending::PlunderDecision)
            ),
            "No plunder at conquered Village"
        );
    }

    #[test]
    fn no_plunder_when_deck_empty() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        place_on_site(&mut state, SiteType::Village);

        play_card(&mut state, 0, 0, false, None).unwrap();
        // Empty the deck before ending turn
        state.players[0].deck.clear();
        end_turn(&mut state, 0).unwrap();

        // No plunder decision when deck is empty (nothing to draw, pure downside)
        assert!(
            !matches!(
                state.players[0].pending.active,
                Some(ActivePending::PlunderDecision)
            ),
            "No plunder when deck is empty"
        );
    }

    // =========================================================================
    // Modifier expiration
    // =========================================================================

    fn make_modifier(
        duration: mk_types::modifier::ModifierDuration,
        player_id: &str,
    ) -> mk_types::modifier::ActiveModifier {
        use mk_types::modifier::*;
        ActiveModifier {
            id: ModifierId::from(format!("mod_{:?}_{}", duration, player_id)),
            effect: ModifierEffect::TerrainCost {
                terrain: TerrainOrAll::All,
                amount: -1,
                minimum: 0,
                replace_cost: None,
                coordinate: None,
            },
            duration,
            scope: ModifierScope::SelfScope,
            source: ModifierSource::Unit {
                unit_index: 0,
                player_id: PlayerId::from(player_id),
            },
            created_at_round: 0,
            created_by_player_id: PlayerId::from(player_id),
        }
    }

    #[test]
    fn turn_end_expires_turn_modifiers_for_player() {
        use mk_types::modifier::ModifierDuration;

        let mut state = setup_playing_game(vec![CARD_MARCH]);
        let player_id = state.players[0].id.clone();

        // Add modifiers of various durations
        state.active_modifiers.push(make_modifier(ModifierDuration::Turn, player_id.as_str()));
        state.active_modifiers.push(make_modifier(ModifierDuration::Combat, player_id.as_str()));
        state.active_modifiers.push(make_modifier(ModifierDuration::Round, player_id.as_str()));
        state.active_modifiers.push(make_modifier(ModifierDuration::Permanent, player_id.as_str()));

        assert_eq!(state.active_modifiers.len(), 4);

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        // Turn modifier should be expired, others remain
        assert_eq!(state.active_modifiers.len(), 3, "Turn modifier should be expired");
        assert!(state.active_modifiers.iter().all(|m| m.duration != ModifierDuration::Turn));
    }

    #[test]
    fn round_end_expires_round_modifiers() {
        use mk_types::modifier::ModifierDuration;

        let mut state = setup_playing_game(vec![CARD_MARCH]);
        let player_id = state.players[0].id.clone();

        state.active_modifiers.push(make_modifier(ModifierDuration::Round, player_id.as_str()));
        state.active_modifiers.push(make_modifier(ModifierDuration::Permanent, player_id.as_str()));

        assert_eq!(state.active_modifiers.len(), 2);

        // Make hand+deck empty, then forfeit at start of next turn to announce EoR and end round
        play_card(&mut state, 0, 0, false, None).unwrap();
        state.players[0].hand.clear();
        state.players[0].deck.clear();
        end_turn(&mut state, 0).unwrap();
        let result = forfeit_turn(&mut state, 0).unwrap();
        assert!(matches!(result, EndTurnResult::RoundEnded { .. }));

        // Round modifier should be expired, permanent remains
        assert_eq!(state.active_modifiers.len(), 1, "Round modifier should be expired");
        assert_eq!(state.active_modifiers[0].duration, ModifierDuration::Permanent);
    }

    #[test]
    fn combat_end_expires_combat_modifiers() {
        use mk_types::modifier::ModifierDuration;

        let mut state = setup_playing_game(vec![CARD_MARCH]);
        let player_id = state.players[0].id.clone();

        // Add combat and turn modifiers
        state.active_modifiers.push(make_modifier(ModifierDuration::Combat, player_id.as_str()));
        state.active_modifiers.push(make_modifier(ModifierDuration::Turn, player_id.as_str()));

        // Enter and immediately end combat
        let tokens = vec![mk_types::ids::EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))];
        crate::combat::execute_enter_combat(
            &mut state, 0, &tokens, false, None, Default::default(),
        ).unwrap();

        // Mark enemy defeated and end attack phase to trigger end_combat
        state.combat.as_mut().unwrap().enemies[0].is_defeated = true;
        state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

        // Execute EndCombatPhase to trigger end_combat
        let mut undo = crate::undo::UndoStack::new();
        let legal = crate::legal_actions::enumerate_legal_actions_with_undo(&state, 0, &undo);
        let end_phase = legal.actions.iter().find(|a| matches!(a, mk_types::legal_action::LegalAction::EndCombatPhase)).unwrap();
        let _ = crate::action_pipeline::apply_legal_action(&mut state, &mut undo, 0, end_phase, legal.epoch);

        // Combat modifier should be expired, turn modifier should remain
        assert_eq!(state.active_modifiers.len(), 1, "Combat modifier should be expired");
        assert_eq!(state.active_modifiers[0].duration, ModifierDuration::Turn);
    }

    #[test]
    fn combat_end_resets_unit_resistance() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].units.clear();
        state.players[0].units.push(mk_types::state::PlayerUnit {
            instance_id: mk_types::ids::UnitInstanceId::from("unit_test"),
            unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
            level: 1,
            state: UnitState::Ready,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: true,  // Used during combat
            used_ability_indices: Vec::new(),
            mana_token: None,
        });

        // Enter and immediately end combat
        let tokens = vec![mk_types::ids::EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))];
        crate::combat::execute_enter_combat(
            &mut state, 0, &tokens, false, None, Default::default(),
        ).unwrap();

        state.combat.as_mut().unwrap().enemies[0].is_defeated = true;
        state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

        let mut undo = crate::undo::UndoStack::new();
        let legal = crate::legal_actions::enumerate_legal_actions_with_undo(&state, 0, &undo);
        let end_phase = legal.actions.iter().find(|a| matches!(a, mk_types::legal_action::LegalAction::EndCombatPhase)).unwrap();
        let _ = crate::action_pipeline::apply_legal_action(&mut state, &mut undo, 0, end_phase, legal.epoch);

        assert!(!state.players[0].units[0].used_resistance_this_combat,
            "used_resistance_this_combat should reset after combat");
    }

    // =========================================================================
    // Scenario ending — game end finalization
    // =========================================================================

    #[test]
    fn round_end_during_final_turns_ends_game() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck.clear(); // Force round end on end_turn

        // Simulate scenario end triggered with 2 final turns remaining
        state.scenario_end_triggered = true;
        state.final_turns_remaining = Some(2);

        // Play a card and end turn, then forfeit at start of next turn to announce EoR;
        // round end during final turns should end game immediately
        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();
        let result = forfeit_turn(&mut state, 0).unwrap();

        assert!(
            matches!(result, EndTurnResult::GameEnded),
            "Should end game when round ends during final turns, got {:?}",
            result
        );
        assert!(state.game_ended);
        assert_eq!(state.phase, GamePhase::End);
    }

    #[test]
    fn finalize_sets_winning_player_id() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("card_{}", i))).collect();
        state.players[0].fame = 15;
        state.players[0].level = 4; // Match level to fame to avoid pending level-up rewards

        // Trigger game end via final turns countdown
        state.scenario_end_triggered = true;
        state.final_turns_remaining = Some(1);

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        assert!(state.game_ended);
        assert_eq!(
            state.winning_player_id.as_ref().map(|id| id.as_str()),
            Some(state.players[0].id.as_str()),
            "Solo player should be winning player"
        );
        let score = state
            .final_score_result
            .as_ref()
            .expect("final_score_result should be populated");
        assert_eq!(score.objective_completed, Some(true));
    }

    #[test]
    fn finalize_populates_final_score_result() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("card_{}", i))).collect();
        state.players[0].fame = 20;
        state.players[0].level = 4; // Match level to fame to avoid pending level-up rewards

        // Trigger game end via final turns countdown
        state.scenario_end_triggered = true;
        state.final_turns_remaining = Some(1);

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        assert!(state.game_ended);
        let score_result = state.final_score_result.as_ref()
            .expect("final_score_result should be populated");
        assert_eq!(
            score_result.player_results[0].base_score,
            20,
            "Base score should equal player fame"
        );
    }

    #[test]
    fn round_limit_game_end_sets_scores() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck.clear();
        state.players[0].fame = 12;
        state.players[0].level = 3; // Match level to fame to avoid pending level-up rewards

        // Set round to total_rounds so end_round triggers game end
        state.round = state.scenario_config.total_rounds;

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();
        let result = forfeit_turn(&mut state, 0).unwrap();

        assert!(matches!(result, EndTurnResult::GameEnded));
        assert!(state.game_ended);
        assert!(
            state.winning_player_id.is_none(),
            "Solo First Reconnaissance round-limit defeat must not set winning_player_id"
        );
        let score = state
            .final_score_result
            .as_ref()
            .expect("Should set final scores");
        assert_eq!(score.objective_completed, Some(false));
        assert_eq!(score.player_results[0].base_score, 12);
    }

    #[test]
    fn competitive_first_reconnaissance_round_limit_keeps_winner() {
        let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();

        state.round = state.scenario_config.total_rounds;
        state.round_phase = RoundPhase::PlayerTurns;
        state.turn_order = vec![p1_id.clone(), p0_id.clone()];
        state.end_of_round_announced_by = Some(p1_id);
        state.players_with_final_turn = vec![p0_id.clone()];
        state.current_player_index = 1;
        state.players[0].fame = 15;
        state.players[0].level = mk_data::levels::get_level_from_fame(15);
        state.players[1].fame = 5;
        state.players[1].level = mk_data::levels::get_level_from_fame(5);
        state.players[0].hand = vec![CardId::from(CARD_MARCH)];
        state.players[0].deck.clear();
        state.players[1].hand.clear();
        state.players[1].deck.clear();

        play_card(&mut state, 0, 0, false, None).unwrap();
        let result = end_turn(&mut state, 0).unwrap();

        assert!(matches!(result, EndTurnResult::GameEnded));
        assert!(state.game_ended);
        let score = state
            .final_score_result
            .as_ref()
            .expect("Should set final scores");
        assert_eq!(score.objective_completed, Some(false));
        assert_eq!(state.winning_player_id.as_ref(), Some(&p0_id));
    }

    #[test]
    fn solo_round_limit_trigger_keeps_winner() {
        let mut cfg = mk_data::scenarios::first_reconnaissance();
        cfg.end_trigger = ScenarioEndTrigger::RoundLimit;
        let mut state = crate::setup::create_solo_game_with_scenario(
            42,
            Hero::Arythea,
            cfg,
            mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE,
        );
        let p0_id = state.players[0].id.clone();

        state.round = state.scenario_config.total_rounds;
        state.round_phase = RoundPhase::PlayerTurns;
        state.players[0].hand = vec![CardId::from(CARD_MARCH)];
        state.players[0].deck.clear();
        state.players[0].fame = 12;
        state.players[0].level = mk_data::levels::get_level_from_fame(12);

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();
        let result = forfeit_turn(&mut state, 0).unwrap();

        assert!(matches!(result, EndTurnResult::GameEnded));
        assert!(state.game_ended);
        let score = state
            .final_score_result
            .as_ref()
            .expect("Should set final scores");
        assert_eq!(score.objective_completed, None);
        assert_eq!(state.winning_player_id.as_ref(), Some(&p0_id));
    }

    #[test]
    fn portal_return_game_end_resolves_by_portal_occupancy() {
        let mut state = crate::setup::create_multiplayer_game(
            42,
            &[Hero::Arythea, Hero::Tovak],
            mk_data::scenarios::one_to_return_2p(),
            mk_data::scenarios::SCENARIO_ONE_TO_RETURN_2P,
        );
        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();
        let portal_coord = find_portal_coord(&state.map).expect("portal coord exists");

        state.portal_closed = true;
        state.round = state.scenario_config.total_rounds;
        state.round_phase = RoundPhase::PlayerTurns;
        state.turn_order = vec![p1_id.clone(), p0_id.clone()];
        state.end_of_round_announced_by = Some(p1_id);
        state.players_with_final_turn = vec![p0_id.clone()];
        state.current_player_index = 1;
        state.players[0].position = Some(portal_coord);
        state.players[1].position = Some(mk_types::hex::HexCoord::new(portal_coord.q + 1, portal_coord.r));
        state.players[0].hand = vec![CardId::from(CARD_MARCH)];
        state.players[0].deck.clear();
        state.players[1].hand.clear();
        state.players[1].deck.clear();

        play_card(&mut state, 0, 0, false, None).unwrap();
        let result = end_turn(&mut state, 0).unwrap();

        assert!(matches!(result, EndTurnResult::GameEnded));
        assert!(state.game_ended);
        assert!(state.final_score_result.is_none());
        assert_eq!(state.winning_player_id.as_ref(), Some(&p0_id));
    }

    #[test]
    fn team_game_incomplete_objective_keeps_winner() {
        use mk_types::enums::Team;

        let mut state = crate::setup::try_create_multiplayer_game_with_teams(
            42,
            &[Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas],
            Some(&[Team::TeamA, Team::TeamA, Team::TeamB, Team::TeamB]),
            mk_data::scenarios::full_conquest_4p_teams(),
            mk_data::scenarios::SCENARIO_FULL_CONQUEST_4P_TEAMS,
        )
        .expect("valid 2v2 game");
        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();
        let p2_id = state.players[2].id.clone();
        let p3_id = state.players[3].id.clone();

        state.round = state.scenario_config.total_rounds;
        state.round_phase = RoundPhase::PlayerTurns;
        state.turn_order = vec![p1_id.clone(), p2_id, p3_id, p0_id.clone()];
        state.end_of_round_announced_by = Some(p1_id);
        state.players_with_final_turn = vec![p0_id.clone()];
        state.current_player_index = 3;
        state.players[0].fame = 18;
        state.players[0].level = mk_data::levels::get_level_from_fame(18);
        state.players[1].fame = 14;
        state.players[1].level = mk_data::levels::get_level_from_fame(14);
        state.players[2].fame = 4;
        state.players[2].level = mk_data::levels::get_level_from_fame(4);
        state.players[3].fame = 2;
        state.players[3].level = mk_data::levels::get_level_from_fame(2);
        state.players[0].hand = vec![CardId::from(CARD_MARCH)];
        state.players[0].deck.clear();
        for idx in 1..4 {
            state.players[idx].hand.clear();
            state.players[idx].deck.clear();
        }

        play_card(&mut state, 0, 0, false, None).unwrap();
        let result = end_turn(&mut state, 0).unwrap();

        assert!(matches!(result, EndTurnResult::GameEnded));
        assert!(state.game_ended);
        let score = state
            .final_score_result
            .as_ref()
            .expect("Should set final scores");
        assert_eq!(score.objective_completed, Some(false));
        assert_eq!(score.winning_team, Some(Team::TeamA));
        assert_eq!(state.winning_player_id.as_ref(), Some(&p0_id));
    }

    #[test]
    fn finalize_sets_final_turns_remaining_to_zero() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck.clear();

        state.scenario_end_triggered = true;
        state.final_turns_remaining = Some(2);

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();
        forfeit_turn(&mut state, 0).unwrap();

        assert!(state.game_ended);
        assert_eq!(
            state.final_turns_remaining,
            Some(0),
            "final_turns_remaining should be set to 0 on game end"
        );
    }

    // =========================================================================
    // Solo Conquest — final turn after all cities are conquered
    // =========================================================================

    fn setup_solo_conquest_playing_game() -> GameState {
        let mut state = crate::setup::create_solo_game_with_scenario(
            42,
            Hero::Arythea,
            mk_data::scenarios::solo_conquest(),
            mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
        );
        state.round_phase = RoundPhase::PlayerTurns;
        state.turn_order = vec![
            state.players[0].id.clone(),
            PlayerId::from(crate::dummy_player::DUMMY_PLAYER_ID),
        ];
        state.current_player_index = 0;
        state.players[0].hand = vec![CardId::from(CARD_MARCH)];
        state.players[0].deck = (0..10).map(|_| CardId::from(CARD_MARCH)).collect();
        state
    }

    #[test]
    fn solo_conquest_player_gets_final_turn_and_dummy_does_not() {
        let mut state = setup_solo_conquest_playing_game();
        // All cities conquered during this turn (see combat_end).
        state.scenario_end_triggered = true;
        state.final_turns_remaining = Some(2);
        let dummy_turn_index = state.dummy_player.as_ref().unwrap().current_turn_index;
        let dummy_deck_len = state.dummy_player.as_ref().unwrap().deck.len();

        play_card(&mut state, 0, 0, false, None).unwrap();
        let result = end_turn(&mut state, 0).unwrap();

        assert!(
            matches!(result, EndTurnResult::NextPlayer { next_player_idx: 0 }),
            "player should get one last turn, got {result:?}"
        );
        assert!(!state.game_ended);
        assert_eq!(state.final_turns_remaining, Some(1));
        let dummy = state.dummy_player.as_ref().unwrap();
        assert_eq!(dummy.current_turn_index, dummy_turn_index, "dummy must not take a turn");
        assert_eq!(dummy.deck.len(), dummy_deck_len, "dummy must not flip cards");

        // The final turn ends the game.
        play_card(&mut state, 0, 0, false, None).unwrap();
        let result = end_turn(&mut state, 0).unwrap();
        assert!(matches!(result, EndTurnResult::GameEnded), "got {result:?}");
        assert!(state.game_ended);
        assert_eq!(state.phase, GamePhase::End);
    }

    #[test]
    fn solo_conquest_dummy_still_plays_before_scenario_end() {
        let mut state = setup_solo_conquest_playing_game();
        let dummy_turn_index = state.dummy_player.as_ref().unwrap().current_turn_index;

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        assert_eq!(
            state.dummy_player.as_ref().unwrap().current_turn_index,
            dummy_turn_index + 1,
            "dummy takes its normal turn when no scenario end is pending"
        );
    }

    #[test]
    fn solo_conquest_round_end_on_conquest_turn_ends_game() {
        let mut state = setup_solo_conquest_playing_game();
        state.players[0].deck.clear(); // hand + deck empty → round ends
        state.scenario_end_triggered = true;
        state.final_turns_remaining = Some(2);

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();
        let result = forfeit_turn(&mut state, 0).unwrap();

        assert!(matches!(result, EndTurnResult::GameEnded), "got {result:?}");
        assert!(state.game_ended);
    }

    #[test]
    fn solo_conquest_end_round_removes_both_used_tactics() {
        let mut state = setup_solo_conquest_playing_game();
        state.players[0].selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
        state.dummy_player_tactic = Some(TacticId::from(TACTIC_PLANNING));
        state.available_tactics.retain(|t| t.as_str() != TACTIC_EARLY_BIRD && t.as_str() != TACTIC_PLANNING);

        // Day 1 → Night 1 → Day 2
        end_round(&mut state);
        assert_eq!(state.time_of_day, TimeOfDay::Night);
        assert_eq!(state.available_tactics.len(), 6, "night tactics untouched");
        state.players[0].selected_tactic = None;
        state.dummy_player_tactic = None;
        end_round(&mut state);
        assert_eq!(state.time_of_day, TimeOfDay::Day);

        let available: Vec<&str> = state.available_tactics.iter().map(|t| t.as_str()).collect();
        assert_eq!(available.len(), 4, "both used day tactics removed: {available:?}");
        assert!(!available.contains(&TACTIC_EARLY_BIRD));
        assert!(!available.contains(&TACTIC_PLANNING));
    }

    #[test]
    fn solo_conquest_final_turn_empty_deck_preserves_not_announced_bonus() {
        let mut state = setup_solo_conquest_playing_game();
        state.round = 4;
        // Mark 2 cities conquered so objective_completed == Some(true).
        for q in [50, 60] {
            let coord = mk_types::hex::HexCoord::new(q, 50);
            state.map.hexes.insert(
                coord.key(),
                HexState {
                    coord,
                    terrain: Terrain::Plains,
                    tile_id: TileId::Core5GreenCity,
                    site: Some(Site {
                        site_type: SiteType::City,
                        owner: Some(state.players[0].id.clone()),
                        is_conquered: true,
                        is_burned: false,
                        is_secret: false,
                        city_color: Some(BasicManaColor::Green),
                        mine_color: None,
                        deep_mine_colors: None,
                    }),
                    rampaging_enemies: arrayvec::ArrayVec::new(),
                    enemies: arrayvec::ArrayVec::new(),
                    ruins_token: None,
                    shield_tokens: vec![state.players[0].id.clone()],
                },
            );
        }
        // Final turn: player empties their last card in hand with an empty deck.
        state.players[0].hand = vec![CardId::from(CARD_MARCH)];
        state.players[0].deck.clear();
        state.scenario_end_triggered = true;
        state.final_turns_remaining = Some(1);
        state.end_of_round_announced_by = None;

        play_card(&mut state, 0, 0, false, None).unwrap();
        let result = end_turn(&mut state, 0).unwrap();

        assert!(matches!(result, EndTurnResult::GameEnded), "got {result:?}");
        assert!(state.game_ended);
        assert!(
            state.end_of_round_announced_by.is_none(),
            "final turn ending the game must not spuriously announce end of round"
        );
        let score = state.final_score_result.as_ref().unwrap();
        assert_eq!(score.objective_completed, Some(true));
        let time_mod = score.player_results[0]
            .module_results
            .iter()
            .find(|m| m.module_type == mk_types::scoring::ScoringModuleType::TimeEfficiency)
            .unwrap();
        assert!(
            time_mod
                .breakdown
                .iter()
                .any(|b| b.description == "End of Round not announced" && b.points == 5),
            "expected +5 not-announced bonus, got {:?}",
            time_mod.breakdown
        );
    }

    #[test]
    fn solo_conquest_failure_clears_winning_player_id() {
        let mut state = setup_solo_conquest_playing_game();
        state.round = state.scenario_config.total_rounds;
        state.players[0].deck.clear();
        state.players[0].fame = 10;
        state.players[0].level = mk_data::levels::get_level_from_fame(10);

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();
        let result = forfeit_turn(&mut state, 0).unwrap();

        assert!(matches!(result, EndTurnResult::GameEnded));
        assert!(state.game_ended);
        assert!(
            state.winning_player_id.is_none(),
            "Solo Conquest defeat must not set winning_player_id"
        );
        let score = state.final_score_result.as_ref().unwrap();
        assert_eq!(score.objective_completed, Some(false));
    }

    #[test]
    fn solo_conquest_six_rounds_uses_each_tactic_exactly_once() {
        use crate::action_pipeline::apply_legal_action;
        use crate::undo::UndoStack;
        use mk_types::legal_action::LegalAction;
        use std::collections::BTreeSet;

        let mut state = crate::setup::create_solo_game_with_scenario(
            42,
            Hero::Arythea,
            mk_data::scenarios::solo_conquest(),
            mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
        );
        let mut undo = UndoStack::new();
        let mut used_day: BTreeSet<String> = BTreeSet::new();
        let mut used_night: BTreeSet<String> = BTreeSet::new();

        for round in 1..=6u32 {
            assert_eq!(state.round, round);
            assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
            let expected_available = match round {
                1 | 2 => 6,
                3 | 4 => 4,
                5 | 6 => 2,
                _ => unreachable!(),
            };
            assert_eq!(
                state.available_tactics.len(),
                expected_available,
                "round {round} available tactics"
            );

            // Player always selects first.
            assert_eq!(
                state.current_tactic_selector.as_ref().map(|id| id.as_str()),
                Some(state.players[0].id.as_str())
            );
            let chosen = state.available_tactics[0].clone();
            let epoch = state.action_epoch;
            apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &LegalAction::SelectTactic {
                    tactic_id: chosen.clone(),
                },
                epoch,
            )
            .unwrap();

            let dummy_tactic = state
                .dummy_player_tactic
                .clone()
                .expect("Dummy should pick a random tactic from remaining");
            assert_ne!(chosen, dummy_tactic, "Dummy must pick a different tactic");

            let target_set = match state.time_of_day {
                TimeOfDay::Day => &mut used_day,
                TimeOfDay::Night => &mut used_night,
            };
            assert!(
                target_set.insert(chosen.as_str().to_string()),
                "player tactic {} reused in round {round}",
                chosen.as_str()
            );
            assert!(
                target_set.insert(dummy_tactic.as_str().to_string()),
                "dummy tactic {} reused in round {round}",
                dummy_tactic.as_str()
            );

            if round < 6 {
                end_round(&mut state);
            }
        }

        assert_eq!(used_day.len(), 6, "all 6 Day tactics used exactly once");
        assert_eq!(used_night.len(), 6, "all 6 Night tactics used exactly once");
    }

    // =========================================================================
    // Crystal Mastery return
    // =========================================================================

    #[test]
    fn crystal_mastery_returns_spent_crystals() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("c{}", i))).collect();
        state.players[0]
            .flags
            .insert(PlayerFlags::CRYSTAL_MASTERY_POWERED_ACTIVE);
        state.players[0].crystals.red = 1;
        state.players[0].crystals.blue = 0;
        state.players[0].spent_crystals_this_turn = Crystals {
            red: 1,
            blue: 2,
            green: 0,
            white: 0,
        };

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        // red: 1 + 1 = 2, blue: 0 + 2 = 2
        assert_eq!(state.players[0].crystals.red, 2);
        assert_eq!(state.players[0].crystals.blue, 2);
    }

    #[test]
    fn crystal_mastery_caps_at_max() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("c{}", i))).collect();
        state.players[0]
            .flags
            .insert(PlayerFlags::CRYSTAL_MASTERY_POWERED_ACTIVE);
        state.players[0].crystals.green = 2;
        state.players[0].spent_crystals_this_turn = Crystals {
            red: 0,
            blue: 0,
            green: 3,
            white: 0,
        };

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        // green: 2 + 3 = 5, capped at 3
        assert_eq!(state.players[0].crystals.green, 3);
    }

    #[test]
    fn crystal_mastery_no_flag_no_return() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("c{}", i))).collect();
        // No CRYSTAL_MASTERY_POWERED_ACTIVE flag
        state.players[0].crystals.red = 0;
        state.players[0].spent_crystals_this_turn = Crystals {
            red: 2,
            blue: 0,
            green: 0,
            white: 0,
        };

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        // No return without flag
        assert_eq!(state.players[0].crystals.red, 0);
    }

    // =========================================================================
    // Ring fame bonus
    // =========================================================================

    #[test]
    fn ring_fame_bonus_adds_spells_cast() {
        use mk_types::modifier::*;
        use std::collections::BTreeMap;

        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("c{}", i))).collect();
        let pid = state.players[0].id.clone();

        // Ring of Red: EndlessMana with [Red, Black], Turn duration
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("ring_red"),
            source: ModifierSource::Skill {
                skill_id: SkillId::from("ring"),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::EndlessMana {
                colors: vec![ManaColor::Red, ManaColor::Black],
            },
            created_at_round: 1,
            created_by_player_id: pid.clone(),
        });

        // Player cast 3 red spells this turn
        let mut spell_map = BTreeMap::new();
        spell_map.insert(ManaColor::Red, 3);
        state.players[0].spells_cast_by_color_this_turn = spell_map;
        state.players[0].fame = 0;

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        // Should get +3 fame from ring
        assert_eq!(state.players[0].fame, 3);
    }

    #[test]
    fn ring_fame_no_spells_no_bonus() {
        use mk_types::modifier::*;

        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("c{}", i))).collect();
        let pid = state.players[0].id.clone();

        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("ring_blue"),
            source: ModifierSource::Skill {
                skill_id: SkillId::from("ring"),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::EndlessMana {
                colors: vec![ManaColor::Blue, ManaColor::Black],
            },
            created_at_round: 1,
            created_by_player_id: pid.clone(),
        });

        // No spells cast
        state.players[0].fame = 5;

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        assert_eq!(state.players[0].fame, 5, "No bonus when no spells cast");
    }

    // =========================================================================
    // Mountain Lore hand limit bonus
    // =========================================================================

    #[test]
    fn mountain_lore_mountain_adds_2_to_hand_limit() {
        use mk_types::modifier::*;

        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck = (0..10).map(|i| CardId::from(format!("c{}", i))).collect();
        let pid = state.players[0].id.clone();

        // Place player on mountain
        let coord = HexCoord { q: 50, r: 50 };
        state.map.hexes.insert(
            coord.key(),
            HexState {
                coord,
                terrain: Terrain::Mountain,
                tile_id: TileId::StartingA,
                site: None,
                rampaging_enemies: ArrayVec::new(),
                enemies: ArrayVec::new(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
        state.players[0].position = Some(coord);

        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("mt_lore"),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_MOUNTAIN_LORE),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Permanent,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::MountainLoreHandLimit {
                hills_bonus: 1,
                mountain_bonus: 2,
            },
            created_at_round: 1,
            created_by_player_id: pid.clone(),
        });

        play_card_sideways(&mut state, 0, 0, SidewaysAs::Move).unwrap();
        end_turn(&mut state, 0).unwrap();

        // Base hand limit 5 + 2 mountain bonus = 7
        assert_eq!(state.players[0].hand.len(), 7);
    }

    #[test]
    fn mountain_lore_hills_adds_1_to_hand_limit() {
        use mk_types::modifier::*;

        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck = (0..10).map(|i| CardId::from(format!("c{}", i))).collect();
        let pid = state.players[0].id.clone();

        // Place player on hills
        let coord = HexCoord { q: 50, r: 50 };
        state.map.hexes.insert(
            coord.key(),
            HexState {
                coord,
                terrain: Terrain::Hills,
                tile_id: TileId::StartingA,
                site: None,
                rampaging_enemies: ArrayVec::new(),
                enemies: ArrayVec::new(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
        state.players[0].position = Some(coord);

        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("mt_lore"),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_MOUNTAIN_LORE),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Permanent,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::MountainLoreHandLimit {
                hills_bonus: 1,
                mountain_bonus: 2,
            },
            created_at_round: 1,
            created_by_player_id: pid.clone(),
        });

        play_card_sideways(&mut state, 0, 0, SidewaysAs::Move).unwrap();
        end_turn(&mut state, 0).unwrap();

        // Base hand limit 5 + 1 hills bonus = 6
        assert_eq!(state.players[0].hand.len(), 6);
    }

    #[test]
    fn mountain_lore_plains_no_bonus() {
        use mk_types::modifier::*;

        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck = (0..10).map(|i| CardId::from(format!("c{}", i))).collect();
        let pid = state.players[0].id.clone();

        // Player starts on plains (default starting position)
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("mt_lore"),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_MOUNTAIN_LORE),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Permanent,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::MountainLoreHandLimit {
                hills_bonus: 1,
                mountain_bonus: 2,
            },
            created_at_round: 1,
            created_by_player_id: pid.clone(),
        });

        play_card_sideways(&mut state, 0, 0, SidewaysAs::Move).unwrap();
        end_turn(&mut state, 0).unwrap();

        // Base hand limit 5, no bonus on plains
        assert_eq!(state.players[0].hand.len(), 5);
    }

    // =========================================================================
    // Mysterious Box cleanup
    // =========================================================================

    #[test]
    fn mysterious_box_unused_returns_to_hand() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("c{}", i))).collect();
        state.players[0]
            .play_area
            .push(CardId::from(CARD_MYSTERIOUS_BOX));
        state.players[0].mysterious_box_state = Some(MysteriousBoxState {
            revealed_artifact_id: CardId::from("some_artifact"),
            used_as: MysteriousBoxUsage::Unused,
            played_card_from_hand_before_play: false,
        });
        state.decks.artifact_deck.clear();

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        // mysterious_box should be in hand (removed from play_area before card flow)
        assert!(
            state.players[0]
                .hand
                .iter()
                .any(|c| c.as_str() == CARD_MYSTERIOUS_BOX),
            "Unused: mysterious_box should be in hand"
        );
        // Artifact returned to deck
        assert!(state.decks.artifact_deck.contains(&CardId::from("some_artifact")));
    }

    #[test]
    fn mysterious_box_powered_goes_to_removed() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("c{}", i))).collect();
        state.players[0]
            .play_area
            .push(CardId::from(CARD_MYSTERIOUS_BOX));
        state.players[0].mysterious_box_state = Some(MysteriousBoxState {
            revealed_artifact_id: CardId::from("some_artifact"),
            used_as: MysteriousBoxUsage::Powered,
            played_card_from_hand_before_play: false,
        });

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        // mysterious_box should be in removed_cards
        assert!(
            state.players[0]
                .removed_cards
                .iter()
                .any(|c| c.as_str() == CARD_MYSTERIOUS_BOX),
            "Powered: mysterious_box should be in removed_cards"
        );
        assert!(
            !state.players[0]
                .hand
                .iter()
                .any(|c| c.as_str() == CARD_MYSTERIOUS_BOX),
            "Powered: mysterious_box should NOT be in hand"
        );
    }

    #[test]
    fn mysterious_box_banner_goes_to_discard() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("c{}", i))).collect();
        state.players[0]
            .play_area
            .push(CardId::from(CARD_MYSTERIOUS_BOX));
        state.players[0].mysterious_box_state = Some(MysteriousBoxState {
            revealed_artifact_id: CardId::from("some_artifact"),
            used_as: MysteriousBoxUsage::Banner,
            played_card_from_hand_before_play: false,
        });
        // Add banner attachment
        state.players[0].attached_banners.push(BannerAttachment {
            banner_id: CardId::from(CARD_MYSTERIOUS_BOX),
            unit_instance_id: UnitInstanceId::from("unit_0"),
            is_used_this_round: false,
        });

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        // mysterious_box in discard (moved there before card flow, then card flow moves it again)
        // Actually: moved to discard by cleanup, then play_area→discard in card flow
        // The card should end up in discard
        assert!(
            state.players[0]
                .discard
                .iter()
                .any(|c| c.as_str() == CARD_MYSTERIOUS_BOX),
            "Banner: mysterious_box should be in discard"
        );
        // Banner attachment should be removed
        assert!(
            !state.players[0]
                .attached_banners
                .iter()
                .any(|b| b.banner_id.as_str() == CARD_MYSTERIOUS_BOX),
            "Banner attachment should be removed"
        );
    }

    #[test]
    fn mysterious_box_basic_stays_in_play_area_for_normal_flow() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("c{}", i))).collect();
        state.players[0]
            .play_area
            .push(CardId::from(CARD_MYSTERIOUS_BOX));
        state.players[0].mysterious_box_state = Some(MysteriousBoxState {
            revealed_artifact_id: CardId::from("some_artifact"),
            used_as: MysteriousBoxUsage::Basic,
            played_card_from_hand_before_play: false,
        });

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        // Basic: stays in play_area → card flow moves it to discard
        assert!(
            state.players[0]
                .discard
                .iter()
                .any(|c| c.as_str() == CARD_MYSTERIOUS_BOX),
            "Basic: mysterious_box should end up in discard via normal card flow"
        );
    }

    // =========================================================================
    // Crystal Joy reclaim (via end-turn pending)
    // =========================================================================

    #[test]
    fn crystal_joy_reclaim_full_turn_privacy_and_hand_swap() {
        use crate::action_pipeline::apply_legal_action;
        use crate::client_state::to_client_state;
        use crate::legal_actions::enumerate_legal_actions;
        use crate::undo::UndoStack;
        use mk_types::legal_action::{CardEndTurnDecision, LegalAction};
        use mk_types::state::{ManaToken, ManaTokenSource};

        let mut state = crate::setup::create_multiplayer_game(
            1,
            &[Hero::Goldyx, Hero::Tovak],
            mk_data::scenarios::full_conquest_2p(),
            mk_data::scenarios::SCENARIO_FULL_CONQUEST_2P,
        );
        crate::setup::place_initial_tiles(&mut state);
        state.phase = GamePhase::Round;
        state.round_phase = RoundPhase::PlayerTurns;
        state.time_of_day = TimeOfDay::Day;
        state.current_player_index = 0;
        state.players[0].hand = vec![
            CardId::from(CARD_GOLDYX_CRYSTAL_JOY),
            CardId::from(CARD_RAGE),
            CardId::from(CARD_WOUND),
        ];
        state.players[0].discard = vec![CardId::from(CARD_STAMINA)];
        state.players[0].deck = (0..6).map(|i| CardId::from(format!("deck_{i}"))).collect();
        state.players[0].hand_limit = 5;
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Blue,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });

        state.source.dice.clear();
        // Play Crystal Joy Basic (converts Blue mana token to Blue crystal).
        play_card(&mut state, 0, 0, false, None).unwrap();
        assert_eq!(state.players[0].crystals.blue, 1);
        assert!(state.players[0]
            .play_area
            .contains(&CardId::from(CARD_GOLDYX_CRYSTAL_JOY)));

        let result = end_turn(&mut state, 0).unwrap();
        assert!(matches!(result, EndTurnResult::AwaitingEndTurnChoice));

        // Privacy: owner sees hand card IDs, opponent sees empty cardIds.
        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();
        let self_view = to_client_state(&state, &p0_id);
        let opp_view = to_client_state(&state, &p1_id);
        let self_pending = self_view.players[0].pending.as_ref().unwrap();
        let opp_pending = opp_view.players[0].pending.as_ref().unwrap();
        assert_eq!(
            self_pending.card_ids,
            vec![CardId::from(CARD_RAGE), CardId::from(CARD_WOUND)]
        );
        assert!(
            opp_pending.card_ids.is_empty(),
            "opponent must not see hidden hand cards during Crystal Joy reclaim"
        );

        // Basic mode: only non-Wound hand card (CARD_RAGE at hand index 0) + Skip are offered.
        let legal = enumerate_legal_actions(&state, 0);
        let reclaim_actions: Vec<_> = legal
            .actions
            .iter()
            .filter(|a| matches!(a, LegalAction::ResolveCardEndTurnEffect { .. }))
            .cloned()
            .collect();
        assert_eq!(
            reclaim_actions,
            vec![
                LegalAction::ResolveCardEndTurnEffect {
                    decision: CardEndTurnDecision::SelectDiscard {
                        discard_index: Some(0)
                    },
                },
                LegalAction::ResolveCardEndTurnEffect {
                    decision: CardEndTurnDecision::Skip,
                },
            ]
        );

        // Passing discard_index: None must return InternalError and restore pending.active.
        let mut undo = UndoStack::new();
        let err = apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveCardEndTurnEffect {
                decision: CardEndTurnDecision::SelectDiscard {
                    discard_index: None,
                },
            },
            legal.epoch,
        );
        assert!(err.is_err(), "discard_index: None must fail");
        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::CardEndTurnEffect(_))
        ));

        // Passing Wound index in Basic mode must fail and restore pending.active.
        let wound_err = apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveCardEndTurnEffect {
                decision: CardEndTurnDecision::SelectDiscard {
                    discard_index: Some(1),
                },
            },
            legal.epoch,
        );
        assert!(wound_err.is_err(), "Basic reclaim must reject Wound");
        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::CardEndTurnEffect(_))
        ));

        // Resolve: discard CARD_RAGE (hand index 0) to reclaim Crystal Joy from play_area to hand.
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveCardEndTurnEffect {
                decision: CardEndTurnDecision::SelectDiscard {
                    discard_index: Some(0),
                },
            },
            legal.epoch,
        )
        .unwrap();

        let p0 = &state.players[0];
        assert!(
            p0.hand.contains(&CardId::from(CARD_GOLDYX_CRYSTAL_JOY)),
            "Crystal Joy must return to hand"
        );
        assert!(
            p0.hand.contains(&CardId::from(CARD_WOUND)),
            "unselected hand card stays in hand"
        );
        assert!(
            !p0.hand.contains(&CardId::from(CARD_RAGE)),
            "discarded hand card must leave hand"
        );
        assert!(
            p0.discard.contains(&CardId::from(CARD_RAGE)),
            "discarded hand card must move to discard"
        );
        assert!(
            !p0.discard.contains(&CardId::from(CARD_GOLDYX_CRYSTAL_JOY)),
            "Crystal Joy must not be duplicated in discard"
        );
        assert_eq!(
            p0.hand.len(),
            5,
            "reclaimed Crystal Joy counts toward hand_limit (drew 3 cards to reach 5)"
        );
        assert_eq!(p0.deck.len(), 3);
    }

    #[test]
    fn crystal_joy_creates_pending_on_end_turn() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("c{}", i))).collect();
        state.players[0].play_area.push(CardId::from(CARD_GOLDYX_CRYSTAL_JOY));
        schedule_crystal_joy_reclaim(&mut state, false);

        play_card(&mut state, 0, 0, false, None).unwrap();
        let result = end_turn(&mut state, 0).unwrap();

        assert!(
            matches!(result, EndTurnResult::AwaitingEndTurnChoice),
            "Should return AwaitingEndTurnChoice, got {:?}",
            result,
        );
        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::CardEndTurnEffect(_))
        ));
    }

    #[test]
    fn crystal_joy_reclaim_basic_non_wound_only() {
        use crate::legal_actions::enumerate_legal_actions;

        let mut state = setup_playing_game(vec![
            CARD_MARCH,
            CARD_RAGE,
            CARD_WOUND,
            CARD_STAMINA,
        ]);
        state.players[0].play_area.push(CardId::from(CARD_GOLDYX_CRYSTAL_JOY));
        schedule_crystal_joy_reclaim(&mut state, false);

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        // Enumerate legal actions
        let legal = enumerate_legal_actions(&state, 0);
        // Should have: rage(0), stamina(2) as eligible from hand, plus skip, plus Undo
        let reclaim_actions: Vec<_> = legal
            .actions
            .iter()
            .filter(|action| matches!(
                action,
                mk_types::legal_action::LegalAction::ResolveCardEndTurnEffect { .. }
            ))
            .collect();
        // 2 non-wound cards + 1 skip = 3
        assert_eq!(reclaim_actions.len(), 3, "2 non-wound + 1 skip");
    }

    #[test]
    fn crystal_joy_reclaim_powered_all_eligible() {
        use crate::legal_actions::enumerate_legal_actions;

        let mut state = setup_playing_game(vec![CARD_MARCH, CARD_RAGE, CARD_WOUND]);
        state.players[0].play_area.push(CardId::from(CARD_GOLDYX_CRYSTAL_JOY));
        schedule_crystal_joy_reclaim(&mut state, true);

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        let legal = enumerate_legal_actions(&state, 0);
        let reclaim_actions: Vec<_> = legal
            .actions
            .iter()
            .filter(|action| matches!(
                action,
                mk_types::legal_action::LegalAction::ResolveCardEndTurnEffect { .. }
            ))
            .collect();
        // Powered: all hand cards eligible (rage + wound) + skip = 3
        assert_eq!(reclaim_actions.len(), 3, "Powered: 2 cards + 1 skip");
    }

    #[test]
    fn crystal_joy_resolve_moves_card_to_hand() {
        use crate::action_pipeline::apply_legal_action;
        use crate::legal_actions::enumerate_legal_actions;
        use crate::undo::UndoStack;
        use mk_types::legal_action::LegalAction;

        let mut state = setup_playing_game(vec![CARD_MARCH, CARD_RAGE, CARD_STAMINA]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("c{}", i))).collect();
        state.players[0].play_area.push(CardId::from(CARD_GOLDYX_CRYSTAL_JOY));
        schedule_crystal_joy_reclaim(&mut state, false);

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();
        // Now pending CrystalJoyReclaim

        let legal = enumerate_legal_actions(&state, 0);
        let mut undo = UndoStack::new();

        // Resolve: discard rage (hand index 0) to reclaim Crystal Joy to hand
        let action = LegalAction::ResolveCardEndTurnEffect {
            decision: mk_types::legal_action::CardEndTurnDecision::SelectDiscard { discard_index: Some(0) },
        };
        apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();

        assert!(
            state.players[0]
                .hand
                .iter()
                .any(|c| c.as_str() == CARD_GOLDYX_CRYSTAL_JOY),
            "Crystal Joy should be reclaimed to hand"
        );
        assert!(
            state.players[0]
                .discard
                .iter()
                .any(|c| c.as_str() == CARD_RAGE),
            "Discarded hand card should be in discard"
        );
        assert!(
            !state.players[0]
                .discard
                .iter()
                .any(|c| c.as_str() == CARD_GOLDYX_CRYSTAL_JOY),
            "Crystal Joy must not also be in discard"
        );
        assert!(
            state.players[0]
                .hand
                .iter()
                .any(|c| c.as_str() == CARD_STAMINA),
            "Unselected hand card should remain in hand"
        );
        assert!(!state.players[0].pending.has_active());
    }

    #[test]
    fn crystal_joy_skip_no_card_moved() {
        use crate::action_pipeline::apply_legal_action;
        use crate::legal_actions::enumerate_legal_actions;
        use crate::undo::UndoStack;
        use mk_types::legal_action::LegalAction;

        let mut state = setup_playing_game(vec![CARD_MARCH, CARD_RAGE]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("c{}", i))).collect();
        state.players[0].play_area.push(CardId::from(CARD_GOLDYX_CRYSTAL_JOY));
        schedule_crystal_joy_reclaim(&mut state, false);

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        let legal = enumerate_legal_actions(&state, 0);
        let mut undo = UndoStack::new();

        // Resolve: skip
        let action = LegalAction::ResolveCardEndTurnEffect {
            decision: mk_types::legal_action::CardEndTurnDecision::Skip,
        };
        apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();

        // No card reclaimed: rage stays in hand and Crystal Joy goes to discard via card flow.
        assert!(
            state.players[0]
                .hand
                .iter()
                .any(|c| c.as_str() == CARD_RAGE),
            "rage should stay in hand after skip"
        );
        assert!(
            state.players[0]
                .discard
                .iter()
                .any(|c| c.as_str() == CARD_GOLDYX_CRYSTAL_JOY),
            "Crystal Joy should go to discard after skip"
        );
        assert!(!state.players[0].pending.has_active());
    }

    // =========================================================================
    // Steady Tempo deck placement (via end-turn pending)
    // =========================================================================

    #[test]
    fn steady_tempo_creates_pending_on_end_turn() {
        let mut state = setup_playing_game(vec![CARD_STEADY_TEMPO]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("c{}", i))).collect();

        play_card(&mut state, 0, 0, false, None).unwrap();
        assert_eq!(state.players[0].scheduled_card_effects.len(), 1);

        let result = end_turn(&mut state, 0).unwrap();
        assert!(
            matches!(result, EndTurnResult::AwaitingEndTurnChoice),
            "Should return AwaitingEndTurnChoice, got {:?}",
            result,
        );
        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::CardEndTurnEffect(_))
        ));
    }

    #[test]
    fn steady_tempo_basic_places_at_bottom() {
        use crate::action_pipeline::apply_legal_action;
        use crate::legal_actions::enumerate_legal_actions;
        use crate::undo::UndoStack;
        use mk_types::legal_action::LegalAction;

        let mut state = setup_playing_game(vec![CARD_STEADY_TEMPO]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("c{}", i))).collect();

        play_card(&mut state, 0, 0, false, None).unwrap();
        assert!(matches!(end_turn(&mut state, 0), Ok(EndTurnResult::AwaitingEndTurnChoice)));

        let legal = enumerate_legal_actions(&state, 0);
        assert!(legal.actions.contains(&LegalAction::ResolveCardEndTurnEffect { decision: mk_types::legal_action::CardEndTurnDecision::Accept }));
        assert!(legal.actions.contains(&LegalAction::ResolveCardEndTurnEffect { decision: mk_types::legal_action::CardEndTurnDecision::Skip }));
        let mut undo = UndoStack::new();

        let action = LegalAction::ResolveCardEndTurnEffect { decision: mk_types::legal_action::CardEndTurnDecision::Accept };
        apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();

        // steady_tempo should be at the bottom of deck
        assert_eq!(
            state.players[0].deck.last().map(|c| c.as_str()),
            Some(CARD_STEADY_TEMPO),
            "Basic: steady_tempo should be at bottom of deck"
        );
    }

    #[test]
    fn steady_tempo_powered_places_at_top() {
        use crate::action_pipeline::apply_legal_action;
        use crate::legal_actions::enumerate_legal_actions;
        use crate::undo::UndoStack;
        use mk_types::legal_action::LegalAction;

        let mut state = setup_playing_game(vec![CARD_STEADY_TEMPO]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("c{}", i))).collect();
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Blue,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });

        play_card(&mut state, 0, 0, true, None).unwrap();
        assert!(matches!(end_turn(&mut state, 0), Ok(EndTurnResult::AwaitingEndTurnChoice)));

        let legal = enumerate_legal_actions(&state, 0);
        assert!(legal.actions.contains(&LegalAction::ResolveCardEndTurnEffect { decision: mk_types::legal_action::CardEndTurnDecision::Accept }));
        assert!(legal.actions.contains(&LegalAction::ResolveCardEndTurnEffect { decision: mk_types::legal_action::CardEndTurnDecision::Skip }));
        let mut undo = UndoStack::new();

        let action = LegalAction::ResolveCardEndTurnEffect { decision: mk_types::legal_action::CardEndTurnDecision::Accept };
        apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();

        // After resolve, end_turn resumes → card flow → draw up
        // steady_tempo was placed at top of deck, so it would be drawn first
        // Check that it was drawn into hand
        assert!(
            state.players[0]
                .hand
                .iter()
                .any(|c| c.as_str() == CARD_STEADY_TEMPO),
            "Powered: steady_tempo placed at top should be drawn into hand"
        );
    }

    #[test]
    fn steady_tempo_skip_stays_in_discard() {
        use crate::action_pipeline::apply_legal_action;
        use crate::legal_actions::enumerate_legal_actions;
        use crate::undo::UndoStack;
        use mk_types::legal_action::LegalAction;

        let mut state = setup_playing_game(vec![CARD_STEADY_TEMPO]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("c{}", i))).collect();

        play_card(&mut state, 0, 0, false, None).unwrap();
        assert!(matches!(end_turn(&mut state, 0), Ok(EndTurnResult::AwaitingEndTurnChoice)));

        let legal = enumerate_legal_actions(&state, 0);
        let mut undo = UndoStack::new();

        let action = LegalAction::ResolveCardEndTurnEffect { decision: mk_types::legal_action::CardEndTurnDecision::Skip };
        apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();

        // Skip: steady_tempo stays in play_area → card flow moves to discard
        assert!(
            state.players[0]
                .discard
                .iter()
                .any(|c| c.as_str() == CARD_STEADY_TEMPO),
            "Skip: steady_tempo should end up in discard"
        );
    }

    #[test]
    fn steady_tempo_basic_empty_deck_only_offers_skip() {
        use crate::legal_actions::enumerate_legal_actions;
        use mk_types::legal_action::LegalAction;

        let mut state = setup_playing_game(vec![CARD_STEADY_TEMPO]);
        state.players[0].deck.clear();
        play_card(&mut state, 0, 0, false, None).unwrap();
        assert!(matches!(end_turn(&mut state, 0), Ok(EndTurnResult::AwaitingEndTurnChoice)));

        let legal = enumerate_legal_actions(&state, 0);
        assert!(!legal.actions.contains(&LegalAction::ResolveCardEndTurnEffect { decision: mk_types::legal_action::CardEndTurnDecision::Accept }));
        assert!(legal.actions.contains(&LegalAction::ResolveCardEndTurnEffect { decision: mk_types::legal_action::CardEndTurnDecision::Skip }));
    }

    #[test]
    fn steady_tempo_powered_empty_deck_can_return_to_hand() {
        use crate::action_pipeline::apply_legal_action;
        use crate::legal_actions::enumerate_legal_actions;
        use crate::undo::UndoStack;
        use mk_types::legal_action::LegalAction;

        let mut state = setup_playing_game(vec![CARD_STEADY_TEMPO]);
        state.players[0].deck.clear();
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Blue,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        play_card(&mut state, 0, 0, true, None).unwrap();
        assert!(matches!(end_turn(&mut state, 0), Ok(EndTurnResult::AwaitingEndTurnChoice)));

        let legal = enumerate_legal_actions(&state, 0);
        let place = LegalAction::ResolveCardEndTurnEffect { decision: mk_types::legal_action::CardEndTurnDecision::Accept };
        assert!(legal.actions.contains(&place));
        let mut undo = UndoStack::new();
        apply_legal_action(&mut state, &mut undo, 0, &place, legal.epoch).unwrap();
        assert!(state.players[0].hand.iter().any(|card| card.as_str() == CARD_STEADY_TEMPO));
    }

    #[test]
    fn scheduled_card_end_turn_effects_resolve_in_order() {
        use crate::action_pipeline::apply_legal_action;
        use crate::legal_actions::enumerate_legal_actions;
        use crate::undo::UndoStack;
        use mk_types::legal_action::LegalAction;

        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("c{}", i))).collect();
        schedule_test_deck_placement(
            &mut state,
            CARD_STEADY_TEMPO,
            mk_types::effect::CardDeckPosition::Bottom,
            true,
        );
        schedule_test_deck_placement(
            &mut state,
            "fixture_card",
            mk_types::effect::CardDeckPosition::Top,
            false,
        );
        play_card(&mut state, 0, 0, false, None).unwrap();

        assert!(matches!(end_turn(&mut state, 0), Ok(EndTurnResult::AwaitingEndTurnChoice)));
        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::CardEndTurnEffect(ref pending))
                if pending.source_card_id.as_str() == CARD_STEADY_TEMPO
        ));

        let mut undo = UndoStack::new();
        let legal = enumerate_legal_actions(&state, 0);
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveCardEndTurnEffect { decision: mk_types::legal_action::CardEndTurnDecision::Accept },
            legal.epoch,
        )
        .unwrap();
        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::CardEndTurnEffect(ref pending))
                if pending.source_card_id.as_str() == "fixture_card"
        ));

        let legal = enumerate_legal_actions(&state, 0);
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveCardEndTurnEffect { decision: mk_types::legal_action::CardEndTurnDecision::Accept },
            legal.epoch,
        )
        .unwrap();
        assert!(state.players[0].hand.iter().any(|card| card.as_str() == "fixture_card"));
        assert_eq!(state.players[0].deck.last().map(|card| card.as_str()), Some(CARD_STEADY_TEMPO));
    }

    // =========================================================================
    // Banner of Protection (via end-turn pending)
    // =========================================================================

    #[test]
    fn banner_protection_creates_pending_when_wounds_received() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("c{}", i))).collect();
        state.players[0]
            .flags
            .insert(PlayerFlags::BANNER_OF_PROTECTION_ACTIVE);
        state.players[0].wounds_received_this_turn = WoundsReceived {
            hand: 1,
            discard: 0,
        };

        play_card(&mut state, 0, 0, false, None).unwrap();
        let result = end_turn(&mut state, 0).unwrap();

        assert!(
            matches!(result, EndTurnResult::AwaitingEndTurnChoice),
            "Should create pending, got {:?}",
            result,
        );
        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::BannerProtectionChoice)
        ));
    }

    #[test]
    fn banner_protection_no_wounds_no_pending() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("c{}", i))).collect();
        state.players[0]
            .flags
            .insert(PlayerFlags::BANNER_OF_PROTECTION_ACTIVE);
        state.players[0].wounds_received_this_turn = WoundsReceived {
            hand: 0,
            discard: 0,
        };

        play_card(&mut state, 0, 0, false, None).unwrap();
        let result = end_turn(&mut state, 0).unwrap();

        // No wounds → no pending → normal end turn
        assert!(
            !matches!(result, EndTurnResult::AwaitingEndTurnChoice),
            "No pending when no wounds received"
        );
    }

    #[test]
    fn banner_protection_remove_all_removes_wounds() {
        use crate::action_pipeline::apply_legal_action;
        use crate::legal_actions::enumerate_legal_actions;
        use crate::undo::UndoStack;
        use mk_types::legal_action::LegalAction;

        let mut state =
            setup_playing_game(vec![CARD_MARCH, CARD_WOUND, CARD_BANNER_OF_PROTECTION]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("c{}", i))).collect();
        state.players[0].wounds_received_this_turn = WoundsReceived {
            hand: 1,
            discard: 1,
        };
        state.players[0].discard.push(CardId::from(CARD_WOUND));

        let mut undo = UndoStack::new();
        let legal = enumerate_legal_actions(&state, 0);
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PlayCardPowered {
                hand_index: 2,
                card_id: CardId::from(CARD_BANNER_OF_PROTECTION),
                mana_color: None,
            },
            legal.epoch,
        )
        .unwrap();
        assert!(
            state.players[0]
                .removed_cards
                .iter()
                .any(|c| c.as_str() == CARD_BANNER_OF_PROTECTION),
            "Banner of Protection is destroyed immediately at cast time"
        );
        assert!(state.players[0].play_area.is_empty());

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();
        // Pending BannerProtectionChoice

        let legal = enumerate_legal_actions(&state, 0);
        let action = LegalAction::ResolveBannerProtection { remove_all: true };
        apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();

        // Wounds should be removed from hand and discard
        assert!(
            !state.players[0]
                .hand
                .iter()
                .chain(state.players[0].discard.iter())
                .any(|c| c.as_str() == CARD_WOUND),
            "Wounds should be removed from hand and discard"
        );
        // banner_of_protection stays in removed_cards
        assert!(
            state.players[0]
                .removed_cards
                .iter()
                .any(|c| c.as_str() == CARD_BANNER_OF_PROTECTION),
            "Banner should remain destroyed (removed_cards)"
        );
    }

    #[test]
    fn banner_protection_decline_keeps_wounds() {
        use crate::action_pipeline::apply_legal_action;
        use crate::legal_actions::enumerate_legal_actions;
        use crate::undo::UndoStack;
        use mk_types::legal_action::LegalAction;

        let mut state =
            setup_playing_game(vec![CARD_MARCH, CARD_WOUND, CARD_BANNER_OF_PROTECTION]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("c{}", i))).collect();
        state.players[0].wounds_received_this_turn = WoundsReceived {
            hand: 1,
            discard: 0,
        };

        let mut undo = UndoStack::new();
        let legal = enumerate_legal_actions(&state, 0);
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PlayCardPowered {
                hand_index: 2,
                card_id: CardId::from(CARD_BANNER_OF_PROTECTION),
                mana_color: None,
            },
            legal.epoch,
        )
        .unwrap();

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        let legal = enumerate_legal_actions(&state, 0);
        let action = LegalAction::ResolveBannerProtection { remove_all: false };
        apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();

        // Wound stays in hand/discard and Banner of Protection remains destroyed from cast time.
        assert!(
            state.players[0]
                .hand
                .iter()
                .chain(state.players[0].discard.iter())
                .any(|c| c.as_str() == CARD_WOUND),
            "Wound should be kept on decline"
        );
        assert!(
            state.players[0]
                .removed_cards
                .iter()
                .any(|c| c.as_str() == CARD_BANNER_OF_PROTECTION),
            "Banner was already destroyed at cast time and must remain in removed_cards on decline"
        );
    }

    // =========================================================================
    // End-turn step re-entrancy
    // =========================================================================

    #[test]
    fn end_turn_step_reentrancy_skips_completed_steps() {
        use crate::action_pipeline::apply_legal_action;
        use crate::legal_actions::enumerate_legal_actions;
        use crate::undo::UndoStack;
        use mk_types::legal_action::LegalAction;

        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("c{}", i))).collect();

        // Set both crystal joy and steady tempo
        state.players[0].play_area.push(CardId::from(CARD_GOLDYX_CRYSTAL_JOY));
        schedule_crystal_joy_reclaim(&mut state, false);
        schedule_test_deck_placement(
            &mut state,
            CARD_STEADY_TEMPO,
            mk_types::effect::CardDeckPosition::Bottom,
            true,
        );
        state.players[0].discard = vec![CardId::from(CARD_RAGE)];

        play_card(&mut state, 0, 0, false, None).unwrap();

        // First end_turn: should stop at Crystal Joy's scheduled reclaim.
        let result = end_turn(&mut state, 0).unwrap();
        assert!(matches!(result, EndTurnResult::AwaitingEndTurnChoice));
        assert_eq!(state.players[0].end_turn_step, EndTurnStage::ScheduledEffects);
        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::CardEndTurnEffect(_))
        ));

        // Resolve Crystal Joy (skip)
        let legal = enumerate_legal_actions(&state, 0);
        let mut undo = UndoStack::new();
        let action = LegalAction::ResolveCardEndTurnEffect {
            decision: mk_types::legal_action::CardEndTurnDecision::Skip,
        };
        apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();

        // After resolve, end_turn resumes at the scheduled lifecycle effect.
        assert_eq!(state.players[0].end_turn_step, EndTurnStage::ScheduledEffects);
        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::CardEndTurnEffect(_))
        ));

        // Resolve Steady Tempo (skip)
        let legal2 = enumerate_legal_actions(&state, 0);
        let action2 = LegalAction::ResolveCardEndTurnEffect { decision: mk_types::legal_action::CardEndTurnDecision::Skip };
        apply_legal_action(&mut state, &mut undo, 0, &action2, legal2.epoch).unwrap();

        // Turn should complete normally now
        assert!(!state.players[0].pending.has_active());
        assert_eq!(state.players[0].end_turn_step, EndTurnStage::Start, "Step should reset after turn ends");
    }

    // =========================================================================
    // Card play flag tracking
    // =========================================================================

    #[test]
    fn steady_tempo_basic_play_schedules_bottom_placement() {
        let mut state = setup_playing_game(vec![CARD_STEADY_TEMPO]);

        play_card(&mut state, 0, 0, false, None).unwrap();
        assert_eq!(state.players[0].scheduled_card_effects.len(), 1);
        assert_eq!(
            state.players[0].scheduled_card_effects[0].source_card_id.as_str(),
            CARD_STEADY_TEMPO
        );
        assert_eq!(
            state.players[0].scheduled_card_effects[0].effect,
            mk_types::effect::CardEndTurnEffect::OfferDeckPlacement {
                destination: mk_types::effect::CardDeckPosition::Bottom,
                requires_non_empty_deck: true,
            }
        );
    }

    #[test]
    fn steady_tempo_powered_play_schedules_top_placement() {
        let mut state = setup_playing_game(vec![CARD_STEADY_TEMPO]);
        // steady_tempo is powered by blue
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Blue,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });

        play_card(&mut state, 0, 0, true, None).unwrap();
        assert_eq!(state.players[0].scheduled_card_effects.len(), 1);
        assert_eq!(
            state.players[0].scheduled_card_effects[0].effect,
            mk_types::effect::CardEndTurnEffect::OfferDeckPlacement {
                destination: mk_types::effect::CardDeckPosition::Top,
                requires_non_empty_deck: false,
            }
        );
    }

    // =========================================================================
    // Ring fame — additional edge cases
    // =========================================================================

    #[test]
    fn ring_fame_only_counts_matching_color() {
        use mk_types::modifier::*;
        use std::collections::BTreeMap;

        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("c{}", i))).collect();
        let pid = state.players[0].id.clone();

        // Sapphire ring: Blue + Black
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("ring_blue"),
            source: ModifierSource::Skill {
                skill_id: SkillId::from("ring"),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::EndlessMana {
                colors: vec![ManaColor::Blue, ManaColor::Black],
            },
            created_at_round: 1,
            created_by_player_id: pid.clone(),
        });

        // Cast 2 blue spells + 3 red spells → only blue counts
        let mut spell_map = BTreeMap::new();
        spell_map.insert(ManaColor::Blue, 2);
        spell_map.insert(ManaColor::Red, 3);
        state.players[0].spells_cast_by_color_this_turn = spell_map;
        state.players[0].fame = 0;

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        // Only +2 from blue spells, red doesn't count for sapphire ring
        assert_eq!(state.players[0].fame, 2);
    }

    #[test]
    fn ring_fame_multiple_rings_stack() {
        use mk_types::modifier::*;
        use std::collections::BTreeMap;

        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("c{}", i))).collect();
        let pid = state.players[0].id.clone();

        // Ruby ring: Red + Black
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("ring_red"),
            source: ModifierSource::Skill {
                skill_id: SkillId::from("ring"),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::EndlessMana {
                colors: vec![ManaColor::Red, ManaColor::Black],
            },
            created_at_round: 1,
            created_by_player_id: pid.clone(),
        });

        // Sapphire ring: Blue + Black
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("ring_blue"),
            source: ModifierSource::Skill {
                skill_id: SkillId::from("ring"),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::EndlessMana {
                colors: vec![ManaColor::Blue, ManaColor::Black],
            },
            created_at_round: 1,
            created_by_player_id: pid.clone(),
        });

        // Cast 2 red + 1 blue
        let mut spell_map = BTreeMap::new();
        spell_map.insert(ManaColor::Red, 2);
        spell_map.insert(ManaColor::Blue, 1);
        state.players[0].spells_cast_by_color_this_turn = spell_map;
        state.players[0].fame = 0;

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        // +2 from ruby (red spells) + 1 from sapphire (blue spells) = 3
        assert_eq!(state.players[0].fame, 3);
    }

    // =========================================================================
    // Crystal Joy reclaim — edge cases
    // =========================================================================

    #[test]
    fn crystal_joy_empty_hand_offers_skip_only() {
        use crate::legal_actions::enumerate_legal_actions;
        use mk_types::legal_action::{CardEndTurnDecision, LegalAction};

        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("c{}", i))).collect();

        // Set Crystal Joy version to basic; after playing MARCH, hand is empty.
        schedule_crystal_joy_reclaim(&mut state, false);
        state.players[0].play_area.push(CardId::from(CARD_GOLDYX_CRYSTAL_JOY));

        play_card(&mut state, 0, 0, false, None).unwrap();
        assert!(state.players[0].hand.is_empty());
        let result = end_turn(&mut state, 0).unwrap();
        assert!(matches!(result, EndTurnResult::AwaitingEndTurnChoice));
        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::CardEndTurnEffect(ref reclaim))
                if matches!(reclaim.effect, mk_types::effect::CardEndTurnEffect::OfferDiscardReclaim { allow_wounds: false })
        ));
        let reclaim_actions: Vec<_> = enumerate_legal_actions(&state, 0)
            .actions
            .into_iter()
            .filter(|a| matches!(a, LegalAction::ResolveCardEndTurnEffect { .. }))
            .collect();
        assert_eq!(
            reclaim_actions,
            vec![LegalAction::ResolveCardEndTurnEffect {
                decision: CardEndTurnDecision::Skip,
            }]
        );
    }

    #[test]
    fn crystal_joy_basic_wound_only_hand_offers_skip_only() {
        use crate::action_pipeline::apply_legal_action;
        use crate::legal_actions::enumerate_legal_actions;
        use crate::undo::UndoStack;
        use mk_types::legal_action::{CardEndTurnDecision, LegalAction};

        let mut state = setup_playing_game(vec![CARD_MARCH, CARD_WOUND]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("c{}", i))).collect();
        state.players[0].play_area.push(CardId::from(CARD_GOLDYX_CRYSTAL_JOY));
        schedule_crystal_joy_reclaim(&mut state, false);

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        let legal = enumerate_legal_actions(&state, 0);
        let reclaim_actions: Vec<_> = legal
            .actions
            .iter()
            .filter(|a| matches!(a, LegalAction::ResolveCardEndTurnEffect { .. }))
            .cloned()
            .collect();
        assert_eq!(
            reclaim_actions,
            vec![LegalAction::ResolveCardEndTurnEffect {
                decision: CardEndTurnDecision::Skip,
            }]
        );

        let mut undo = UndoStack::new();
        let err = apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveCardEndTurnEffect {
                decision: CardEndTurnDecision::SelectDiscard {
                    discard_index: Some(0),
                },
            },
            legal.epoch,
        );
        assert!(err.is_err());
        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::CardEndTurnEffect(_))
        ));
    }

    #[test]
    fn crystal_joy_powered_discards_wound_and_reclaims_from_play_area() {
        use crate::action_pipeline::apply_legal_action;
        use crate::legal_actions::enumerate_legal_actions;
        use crate::undo::UndoStack;
        use mk_types::legal_action::{CardEndTurnDecision, LegalAction};

        let mut state = setup_playing_game(vec![CARD_MARCH, CARD_WOUND]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("c{}", i))).collect();
        state.players[0].play_area.push(CardId::from(CARD_GOLDYX_CRYSTAL_JOY));
        schedule_crystal_joy_reclaim(&mut state, true);

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        let legal = enumerate_legal_actions(&state, 0);
        let mut undo = UndoStack::new();
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveCardEndTurnEffect {
                decision: CardEndTurnDecision::SelectDiscard {
                    discard_index: Some(0),
                },
            },
            legal.epoch,
        )
        .unwrap();

        let p0 = &state.players[0];
        assert!(p0.hand.contains(&CardId::from(CARD_GOLDYX_CRYSTAL_JOY)));
        assert!(!p0.hand.contains(&CardId::from(CARD_WOUND)));
        assert!(p0.discard.contains(&CardId::from(CARD_WOUND)));
        assert!(!p0.discard.contains(&CardId::from(CARD_GOLDYX_CRYSTAL_JOY)));
        assert_eq!(p0.hand.len(), 5);
    }

    #[test]
    fn crystal_joy_missing_from_play_area_skips_scheduling() {
        let mut state = setup_playing_game(vec![CARD_MARCH, CARD_RAGE]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("c{}", i))).collect();
        // Scheduled without Crystal Joy in play_area — must skip scheduling cleanly.
        schedule_crystal_joy_reclaim(&mut state, false);

        play_card(&mut state, 0, 0, false, None).unwrap();
        let result = end_turn(&mut state, 0).unwrap();
        assert!(!matches!(result, EndTurnResult::AwaitingEndTurnChoice));
        assert!(!state.players[0].pending.has_active());
        assert!(state.players[0].scheduled_card_effects.is_empty());
    }

    #[test]
    fn crystal_joy_reclaim_with_time_bending_does_not_double_return() {
        use crate::action_pipeline::apply_legal_action;
        use crate::legal_actions::enumerate_legal_actions;
        use crate::undo::UndoStack;
        use mk_types::legal_action::{CardEndTurnDecision, LegalAction};
        use mk_types::modifier::{
            ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
            RuleOverride,
        };

        let mut state = setup_playing_game(vec![CARD_MARCH, CARD_RAGE]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("tb_deck_{i}"))).collect();
        state.players[0].hand_limit = 5;
        state.players[0].play_area.push(CardId::from(CARD_GOLDYX_CRYSTAL_JOY));
        schedule_crystal_joy_reclaim(&mut state, false);
        state.active_modifiers.push(ActiveModifier {
            id: mk_types::ids::ModifierId::from("time_bending_test"),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_GOLDYX_CRYSTAL_JOY),
                player_id: state.players[0].id.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::RuleOverride {
                rule: RuleOverride::TimeBendingActive,
            },
            created_at_round: state.round,
            created_by_player_id: state.players[0].id.clone(),
        });

        play_card(&mut state, 0, 0, false, None).unwrap();
        end_turn(&mut state, 0).unwrap();

        let legal = enumerate_legal_actions(&state, 0);
        let mut undo = UndoStack::new();
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveCardEndTurnEffect {
                decision: CardEndTurnDecision::SelectDiscard {
                    discard_index: Some(0),
                },
            },
            legal.epoch,
        )
        .unwrap();

        let joy_count_in_hand = state.players[0]
            .hand
            .iter()
            .filter(|c| c.as_str() == CARD_GOLDYX_CRYSTAL_JOY)
            .count();
        assert_eq!(joy_count_in_hand, 1, "Crystal Joy must appear exactly once in hand");
        assert!(
            state.players[0].hand.contains(&CardId::from(CARD_MARCH)),
            "Time Bending must return played March to hand"
        );
        assert_eq!(
            state.players[0].hand.len(),
            2,
            "Time Bending must keep only reclaimed Crystal Joy and returned March (no draw)"
        );
        assert_eq!(
            state.players[0].deck.len(),
            5,
            "Time Bending must skip end-of-turn draw"
        );
        assert!(state.players[0].discard.contains(&CardId::from(CARD_RAGE)));
        assert!(!state.players[0].discard.contains(&CardId::from(CARD_GOLDYX_CRYSTAL_JOY)));
    }

    // =========================================================================
    // Steady Tempo — edge cases
    // =========================================================================

    #[test]
    fn steady_tempo_basic_empty_deck_still_creates_pending() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck.clear(); // Empty deck!

        schedule_test_deck_placement(
            &mut state,
            CARD_STEADY_TEMPO,
            mk_types::effect::CardDeckPosition::Bottom,
            true,
        );

        play_card(&mut state, 0, 0, false, None).unwrap();
        let result = end_turn(&mut state, 0);

        match result {
            Ok(EndTurnResult::AwaitingEndTurnChoice) => {
                // Pending created even with empty deck (basic can't place, but still offers skip)
                let pending = &state.players[0].pending.active;
                assert!(matches!(pending, Some(ActivePending::CardEndTurnEffect(_))));
            }
            Ok(EndTurnResult::NextPlayer { .. } | EndTurnResult::RoundEnded { .. }) => {
                // Auto-skipped — also fine
            }
            other => panic!("Unexpected result: {:?}", other),
        }
    }

    // =========================================================================
    // Mysterious Box — end-of-turn cleanup
    // =========================================================================

    #[test]
    fn mysterious_box_unused_returns_march_to_hand() {
        // When Mysterious Box is left unused (no basic/powered play), it returns to hand.
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("c{}", i))).collect();

        // Mark mysterious box as in play with "unused" state
        state.players[0].play_area.push(CardId::from(CARD_MYSTERIOUS_BOX));
        state.players[0].mysterious_box_state = Some(mk_types::state::MysteriousBoxState {
            revealed_artifact_id: CardId::from(CARD_RUBY_RING),
            used_as: mk_types::state::MysteriousBoxUsage::Unused,
            played_card_from_hand_before_play: false,
        });

        play_card(&mut state, 0, 0, false, None).unwrap();
        let _result = end_turn(&mut state, 0);

        // Card should return to hand
        assert!(
            state.players[0].hand.iter().any(|c| c.as_str() == CARD_MYSTERIOUS_BOX),
            "Unused Mysterious Box should return to hand"
        );
        // State should be cleared
        assert!(state.players[0].mysterious_box_state.is_none());
    }

    #[test]
    fn mysterious_box_powered_cleanup_removes_card() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("c{}", i))).collect();

        state.players[0].play_area.push(CardId::from(CARD_MYSTERIOUS_BOX));
        state.players[0].mysterious_box_state = Some(mk_types::state::MysteriousBoxState {
            revealed_artifact_id: CardId::from(CARD_RUBY_RING),
            used_as: mk_types::state::MysteriousBoxUsage::Powered,
            played_card_from_hand_before_play: false,
        });
        // The revealed artifact should go back to the bottom of artifact_deck
        state.decks.artifact_deck.clear();
        state.decks.artifact_deck_initialized = true;

        play_card(&mut state, 0, 0, false, None).unwrap();
        let _result = end_turn(&mut state, 0);

        // Card should go to removed_cards
        assert!(
            state.players[0].removed_cards.iter().any(|c| c.as_str() == CARD_MYSTERIOUS_BOX),
            "Powered Mysterious Box should go to removed_cards"
        );
        assert_eq!(state.decks.artifact_deck, vec![CardId::from(CARD_RUBY_RING)]);
        assert!(state.players[0].mysterious_box_state.is_none());
    }

    // =========================================================================
    // Banner Protection — edge cases
    // =========================================================================

    #[test]
    fn banner_protection_wounds_in_both_hand_and_discard() {
        // When wounds are tracked in both hand and discard,
        // both counts should trigger banner protection pending.
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("c{}", i))).collect();

        state.players[0].flags.insert(PlayerFlags::BANNER_OF_PROTECTION_ACTIVE);
        state.players[0].wounds_received_this_turn.hand = 1;
        state.players[0].wounds_received_this_turn.discard = 2;

        play_card(&mut state, 0, 0, false, None).unwrap();
        let result = end_turn(&mut state, 0);

        match result {
            Ok(EndTurnResult::AwaitingEndTurnChoice) => {
                let pending = &state.players[0].pending.active;
                assert!(matches!(pending, Some(ActivePending::BannerProtectionChoice { .. })));
            }
            _ => panic!("Expected AwaitingEndTurnChoice for banner protection"),
        }
    }

    #[test]
    fn banner_protection_zero_wounds_no_pending() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("c{}", i))).collect();

        state.players[0].flags.insert(PlayerFlags::BANNER_OF_PROTECTION_ACTIVE);
        state.players[0].wounds_received_this_turn.hand = 0;
        state.players[0].wounds_received_this_turn.discard = 0;

        play_card(&mut state, 0, 0, false, None).unwrap();
        let result = end_turn(&mut state, 0);

        // Should complete normally (no pending), not AwaitingEndTurnChoice
        match result {
            Ok(EndTurnResult::NextPlayer { .. } | EndTurnResult::RoundEnded { .. }) => {
                // No pending — turn ended normally
            }
            Ok(EndTurnResult::AwaitingEndTurnChoice) => {
                // If there's a pending, it shouldn't be BannerProtectionChoice
                let pending = &state.players[0].pending.active;
                assert!(!matches!(pending, Some(ActivePending::BannerProtectionChoice { .. })),
                    "No wounds → no banner protection pending");
            }
            other => panic!("Unexpected result: {:?}", other),
        }
    }

    // =========================================================================
    // Cross-system: Multi-artifact end-turn step ordering
    // =========================================================================

    /// Crystal Joy is followed by scheduled card lifecycle effects.
    #[test]
    fn end_turn_crystal_joy_then_steady_tempo_sequential() {
        use crate::action_pipeline::apply_legal_action;
        use crate::legal_actions::enumerate_legal_actions;
        use crate::undo::UndoStack;
        use mk_types::legal_action::LegalAction;

        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("c{}", i))).collect();

        // Both active
        state.players[0].play_area.push(CardId::from(CARD_GOLDYX_CRYSTAL_JOY));
        schedule_crystal_joy_reclaim(&mut state, false);
        schedule_test_deck_placement(
            &mut state,
            CARD_STEADY_TEMPO,
            mk_types::effect::CardDeckPosition::Bottom,
            true,
        );
        state.players[0].discard = vec![CardId::from(CARD_RAGE)];

        play_card(&mut state, 0, 0, false, None).unwrap();

        // Step 1: end_turn stops at Crystal Joy's scheduled reclaim.
        let result1 = end_turn(&mut state, 0).unwrap();
        assert!(matches!(result1, EndTurnResult::AwaitingEndTurnChoice));
        assert_eq!(state.players[0].end_turn_step, EndTurnStage::ScheduledEffects);
        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::CardEndTurnEffect(_))
        ));

        // Resolve Crystal Joy (skip)
        let legal = enumerate_legal_actions(&state, 0);
        let mut undo = UndoStack::new();
        apply_legal_action(
            &mut state, &mut undo, 0,
            &LegalAction::ResolveCardEndTurnEffect { decision: mk_types::legal_action::CardEndTurnDecision::Skip },
            legal.epoch,
        ).unwrap();

        // The following scheduled card effect is pending at the same lifecycle step.
        assert_eq!(state.players[0].end_turn_step, EndTurnStage::ScheduledEffects);
        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::CardEndTurnEffect(_))
        ));

        // Resolve Steady Tempo (skip)
        let legal2 = enumerate_legal_actions(&state, 0);
        apply_legal_action(
            &mut state, &mut undo, 0,
            &LegalAction::ResolveCardEndTurnEffect { decision: mk_types::legal_action::CardEndTurnDecision::Skip },
            legal2.epoch,
        ).unwrap();

        // Turn should complete — step resets to 0
        assert_eq!(state.players[0].end_turn_step, EndTurnStage::Start);
        assert!(!state.players[0].pending.has_active());
    }

    /// Step counter prevents double-trigger on re-entry.
    #[test]
    fn end_turn_step_counter_prevents_double_trigger() {
        use crate::action_pipeline::apply_legal_action;
        use crate::legal_actions::enumerate_legal_actions;
        use crate::undo::UndoStack;
        use mk_types::legal_action::LegalAction;

        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("c{}", i))).collect();

        state.players[0].play_area.push(CardId::from(CARD_GOLDYX_CRYSTAL_JOY));
        schedule_crystal_joy_reclaim(&mut state, false);
        state.players[0].discard = vec![CardId::from(CARD_RAGE)];

        play_card(&mut state, 0, 0, false, None).unwrap();

        // First call: stops at Crystal Joy
        let result = end_turn(&mut state, 0).unwrap();
        assert!(matches!(result, EndTurnResult::AwaitingEndTurnChoice));
        assert_eq!(state.players[0].end_turn_step, EndTurnStage::ScheduledEffects);

        // Resolve Crystal Joy
        let legal = enumerate_legal_actions(&state, 0);
        let mut undo = UndoStack::new();
        apply_legal_action(
            &mut state, &mut undo, 0,
            &LegalAction::ResolveCardEndTurnEffect { decision: mk_types::legal_action::CardEndTurnDecision::Skip },
            legal.epoch,
        ).unwrap();

        // Turn completes — Crystal Joy NOT re-triggered (step >= 2 skips it)
        assert_eq!(state.players[0].end_turn_step, EndTurnStage::Start, "Step should reset after turn ends");
    }

    /// Banner protection step skipped when flag set but zero wounds.
    /// Other artifacts (like steady tempo) should still fire.
    #[test]
    fn end_turn_banner_protection_skips_with_zero_wounds_and_proceeds() {
        use crate::action_pipeline::apply_legal_action;
        use crate::legal_actions::enumerate_legal_actions;
        use crate::undo::UndoStack;
        use mk_types::legal_action::LegalAction;

        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("c{}", i))).collect();

        // Banner protection flag set but NO wounds
        state.players[0].flags.insert(PlayerFlags::BANNER_OF_PROTECTION_ACTIVE);
        state.players[0].wounds_received_this_turn.hand = 0;
        state.players[0].wounds_received_this_turn.discard = 0;

        // Also set steady tempo so we can verify it fires after banner prot is skipped
        schedule_test_deck_placement(
            &mut state,
            CARD_STEADY_TEMPO,
            mk_types::effect::CardDeckPosition::Bottom,
            true,
        );

        play_card(&mut state, 0, 0, false, None).unwrap();

        // End turn: banner protection (step 4) should be skipped, steady tempo (step 3) fires first
        let result = end_turn(&mut state, 0).unwrap();
        assert!(matches!(result, EndTurnResult::AwaitingEndTurnChoice));

        // Should be Steady Tempo, NOT BannerProtectionChoice
        assert!(
            matches!(
                state.players[0].pending.active,
                Some(ActivePending::CardEndTurnEffect(_))
            ),
            "Step 3 (Steady Tempo) should fire; step 4 (Banner Protection) is after this"
        );

        // Resolve Steady Tempo
        let legal = enumerate_legal_actions(&state, 0);
        let mut undo = UndoStack::new();
        apply_legal_action(
            &mut state, &mut undo, 0,
            &LegalAction::ResolveCardEndTurnEffect { decision: mk_types::legal_action::CardEndTurnDecision::Skip },
            legal.epoch,
        ).unwrap();

        // Turn should complete — banner protection step was skipped (no wounds)
        assert_eq!(state.players[0].end_turn_step, EndTurnStage::Start);
        assert!(!state.players[0].pending.has_active());
    }

    // =========================================================================
    // Gap 1: Unit offer — dual deck alternation
    // =========================================================================

    #[test]
    fn blitz_refresh_keeps_extra_unit_offer_slot() {
        let mut state = crate::setup::create_multiplayer_game(
            42,
            &[Hero::Arythea, Hero::Tovak],
            mk_data::scenarios::blitz_conquest_2p(),
            mk_data::scenarios::SCENARIO_BLITZ_CONQUEST_2P,
        );
        assert_eq!(state.offers.units.len(), 5);
        end_round(&mut state);
        assert_eq!(state.time_of_day, TimeOfDay::Night);
        assert_eq!(state.offers.units.len(), 5);
    }

    #[test]
    fn end_round_unit_offer_regular_only_without_core_tile() {
        let mut state = create_solo_game(42, Hero::Arythea);
        state.round_phase = RoundPhase::PlayerTurns;
        // No core tiles revealed (default starting game)
        assert!(!has_core_tile_revealed(&state));

        // Put some elite units in elite deck to verify they don't appear
        state.decks.elite_unit_deck = vec![
            UnitId::from(UNIT_FIRE_MAGES),
            UnitId::from(UNIT_ICE_MAGES),
        ];

        end_round(&mut state);

        // With no core tile, offer should be regular only
        for unit in &state.offers.units {
            assert!(
                !mk_data::units::is_elite_unit(unit.as_str()),
                "Offer should be regular-only without core tile, found: {}",
                unit.as_str()
            );
        }
    }

    #[test]
    fn end_round_unit_offer_alternates_with_core_tile() {
        let mut state = create_solo_game(42, Hero::Arythea);
        state.round_phase = RoundPhase::PlayerTurns;
        state.scenario_config.elite_units_enabled = true;

        // Simulate a core tile being revealed
        state.map.tiles.push(TilePlacement {
            tile_id: TileId::Core1,
            center_coord: mk_types::hex::HexCoord::new(5, 0),
            revealed: true,
            rotation: 0,
            revealed_by: None,
        });

        // Set up deterministic decks
        state.decks.unit_deck = vec![
            UnitId::from(UNIT_PEASANTS),
            UnitId::from(UNIT_FORESTERS),
        ];
        state.decks.elite_unit_deck = vec![
            UnitId::from(UNIT_FIRE_MAGES),
            UnitId::from(UNIT_ICE_MAGES),
        ];
        state.offers.units.clear();

        end_round(&mut state);

        // Should alternate: E, R, E, R... (offer size = player_count+2 = 3)
        // fire_mages, peasants, ice_mages
        assert!(state.offers.units.len() >= 3);
        assert_eq!(state.offers.units[0].as_str(), UNIT_FIRE_MAGES);
        assert_eq!(state.offers.units[1].as_str(), UNIT_PEASANTS);
        assert_eq!(state.offers.units[2].as_str(), UNIT_ICE_MAGES);
    }

    #[test]
    fn end_round_returns_elite_to_elite_deck() {
        let mut state = create_solo_game(42, Hero::Arythea);
        state.round_phase = RoundPhase::PlayerTurns;

        // Put an elite unit in the offer
        state.offers.units = vec![
            UnitId::from(UNIT_PEASANTS),
            UnitId::from(UNIT_FIRE_MAGES),
        ];
        state.decks.unit_deck = vec![
            UnitId::from(UNIT_THUGS),
            UnitId::from(UNIT_SCOUTS),
            UnitId::from(UNIT_HERBALIST),
        ];
        state.decks.elite_unit_deck = Vec::new();

        end_round(&mut state);

        // fire_mages should have been returned to elite deck
        assert!(
            state.decks.elite_unit_deck.iter().any(|u| u.as_str() == UNIT_FIRE_MAGES),
            "Elite unit should be returned to elite deck"
        );
        // peasants should be in regular deck
        assert!(
            state.decks.unit_deck.iter().any(|u| u.as_str() == UNIT_PEASANTS),
            "Regular unit should be returned to regular deck"
        );
    }

    #[test]
    fn end_round_alternation_fallback_when_elite_empty() {
        let mut state = create_solo_game(42, Hero::Arythea);
        state.round_phase = RoundPhase::PlayerTurns;
        state.scenario_config.elite_units_enabled = true;

        // Reveal a core tile
        state.map.tiles.push(TilePlacement {
            tile_id: TileId::Core2,
            center_coord: mk_types::hex::HexCoord::new(5, 0),
            revealed: true,
            rotation: 0,
            revealed_by: None,
        });

        state.decks.unit_deck = vec![
            UnitId::from(UNIT_PEASANTS),
            UnitId::from(UNIT_FORESTERS),
            UnitId::from(UNIT_THUGS),
        ];
        state.decks.elite_unit_deck = Vec::new(); // Empty elite deck
        state.offers.units.clear();

        end_round(&mut state);

        // Should fall back to regular when elite empty
        assert_eq!(state.offers.units.len(), 3);
        for unit in &state.offers.units {
            assert!(
                !mk_data::units::is_elite_unit(unit.as_str()),
                "Should fall back to regular when elite empty"
            );
        }
    }

    // =========================================================================
    // Gap 2: Monastery AA offer refresh
    // =========================================================================

    #[test]
    fn end_round_refreshes_monastery_aa_offer() {
        let mut state = create_solo_game(42, Hero::Arythea);
        state.round_phase = RoundPhase::PlayerTurns;

        // Set up a monastery on the map
        let monastery_hex_key = "3,0";
        state.map.hexes.insert(
            monastery_hex_key.to_string(),
            HexState {
                coord: mk_types::hex::HexCoord::new(3, 0),
                terrain: Terrain::Plains,
                tile_id: TileId::Countryside5,
                site: Some(Site {
                    site_type: SiteType::Monastery,
                    owner: None,
                    is_conquered: false,
                    is_burned: false,
                    is_secret: false,
                    city_color: None,
                    mine_color: None,
                    deep_mine_colors: None,
                }),
                rampaging_enemies: ArrayVec::new(),
                enemies: ArrayVec::new(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );

        // Set old monastery AA offer
        state.offers.monastery_advanced_actions = vec![CardId::from(CARD_MANA_STORM)];
        let aa_deck_size_before = state.decks.advanced_action_deck.len();

        end_round(&mut state);

        // Old monastery AA should have been returned + 1 new drawn (1 unburned monastery).
        // In solo with a dummy player, the dummy takes the bottom AA (net -1 from the deck
        // to replenish the offer back to AA_OFFER_SIZE), while monastery refresh is net 0.
        assert_eq!(state.offers.monastery_advanced_actions.len(), 1);
        assert_eq!(state.offers.advanced_actions.len(), mk_data::offers::AA_OFFER_SIZE);
        assert_eq!(state.decks.advanced_action_deck.len(), aa_deck_size_before - 1);
    }

    #[test]
    fn end_round_burned_monastery_excluded_from_refresh() {
        let mut state = create_solo_game(42, Hero::Arythea);
        state.round_phase = RoundPhase::PlayerTurns;

        // Add a burned monastery
        let monastery_hex_key = "3,0";
        state.map.hexes.insert(
            monastery_hex_key.to_string(),
            HexState {
                coord: mk_types::hex::HexCoord::new(3, 0),
                terrain: Terrain::Plains,
                tile_id: TileId::Countryside5,
                site: Some(Site {
                    site_type: SiteType::Monastery,
                    owner: None,
                    is_conquered: false,
                    is_burned: true,
                    is_secret: false,  // Burned!
                    city_color: None,
                    mine_color: None,
                    deep_mine_colors: None,
                }),
                rampaging_enemies: ArrayVec::new(),
                enemies: ArrayVec::new(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );

        state.offers.monastery_advanced_actions = vec![CardId::from("old_card")];

        end_round(&mut state);

        // Burned monastery → 0 unburned → no new draws
        assert!(state.offers.monastery_advanced_actions.is_empty());
    }

    #[test]
    fn end_round_empty_deck_monastery_refresh_safe() {
        let mut state = create_solo_game(42, Hero::Arythea);
        state.round_phase = RoundPhase::PlayerTurns;

        // Add an unburned monastery
        let monastery_hex_key = "3,0";
        state.map.hexes.insert(
            monastery_hex_key.to_string(),
            HexState {
                coord: mk_types::hex::HexCoord::new(3, 0),
                terrain: Terrain::Plains,
                tile_id: TileId::Countryside5,
                site: Some(Site {
                    site_type: SiteType::Monastery,
                    owner: None,
                    is_conquered: false,
                    is_burned: false,
                    is_secret: false,
                    city_color: None,
                    mine_color: None,
                    deep_mine_colors: None,
                }),
                rampaging_enemies: ArrayVec::new(),
                enemies: ArrayVec::new(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );

        state.offers.monastery_advanced_actions.clear();
        state.decks.advanced_action_deck.clear(); // Empty AA deck

        // Should not panic with empty deck
        end_round(&mut state);

        assert!(state.offers.monastery_advanced_actions.is_empty());
    }

    // =========================================================================
    // Gap 3: Round-start draw includes site hand limit bonus
    // =========================================================================

    #[test]
    fn round_start_draw_includes_keep_bonus() {
        let mut state = create_solo_game(42, Hero::Arythea);
        state.round_phase = RoundPhase::PlayerTurns;

        // Place player on a conquered keep
        let keep_hex_key = "0,0";
        if let Some(hex) = state.map.hexes.get_mut(keep_hex_key) {
            hex.site = Some(Site {
                site_type: SiteType::Keep,
                owner: Some(PlayerId::from("player_0")),
                is_conquered: true,
                is_burned: false,
                is_secret: false,
                city_color: None,
                mine_color: None,
                deep_mine_colors: None,
            });
            hex.shield_tokens = vec![PlayerId::from("player_0")];
        }
        state.players[0].position = Some(mk_types::hex::HexCoord::new(0, 0));
        state.players[0].hand_limit = 5;

        // Collect all available cards
        let total_cards = state.players[0].hand.len()
            + state.players[0].deck.len()
            + state.players[0].discard.len()
            + state.players[0].play_area.len();

        end_round(&mut state);

        // Should draw hand_limit + 1 (keep bonus) = 6, or fewer if not enough cards
        let expected_hand = 6usize.min(total_cards);
        assert_eq!(
            state.players[0].hand.len(),
            expected_hand,
            "Should draw up to hand_limit + keep bonus"
        );
    }

    #[test]
    fn round_start_draw_no_bonus_without_site() {
        let mut state = create_solo_game(42, Hero::Arythea);
        state.round_phase = RoundPhase::PlayerTurns;
        state.players[0].hand_limit = 5;

        // Player on plains (no site bonus)
        let total_cards = state.players[0].hand.len()
            + state.players[0].deck.len()
            + state.players[0].discard.len()
            + state.players[0].play_area.len();

        end_round(&mut state);

        // Should draw exactly hand_limit = 5 (or fewer)
        let expected_hand = 5usize.min(total_cards);
        assert_eq!(
            state.players[0].hand.len(),
            expected_hand,
            "Should draw exactly hand_limit without site bonus"
        );
    }

    // =========================================================================
    // Gap 4: Tactic selection order (lowest Fame, ties broken by lower Round Order)
    // =========================================================================

    #[test]
    fn tactic_selection_sorted_by_previous_tactic() {
        let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        state.round_phase = RoundPhase::PlayerTurns;
        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();

        // Tied Fame (0): Player 0 had tactic #6 (the_right_moment), Player 1 had tactic #1 (early_bird).
        // Rulebook p. 4: on tied Fame, the player lower/later in previous Round Order picks first.
        state.players[0].selected_tactic = Some(TacticId::from(TACTIC_THE_RIGHT_MOMENT));
        state.players[1].selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));

        end_round(&mut state);

        // Player 0 (tactic #6, later in Round Order) selects first, Player 1 (tactic #1) second.
        assert_eq!(state.tactics_selection_order, vec![p0_id, p1_id]);
    }

    #[test]
    fn tactic_selection_no_previous_tactic_treated_as_latest_round_order() {
        let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        state.round_phase = RoundPhase::PlayerTurns;
        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();

        // Player 0 had tactic #3 (mana_steal), Player 1 had no tactic (treated as bottom of Round Order).
        // With tied Fame, Player 1 (later/lower in Round Order) picks first.
        state.players[0].selected_tactic = Some(TacticId::from(TACTIC_MANA_STEAL));
        state.players[1].selected_tactic = None;

        end_round(&mut state);

        assert_eq!(state.tactics_selection_order, vec![p1_id, p0_id]);
    }

    #[test]
    fn tactic_selection_tie_break_by_turn_order() {
        let config = mk_data::scenarios::first_reconnaissance_3p();
        let mut state = crate::setup::create_multiplayer_game(
            42,
            &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
            config,
            SCENARIO_FIRST_RECONNAISSANCE_3P,
        );
        state.round_phase = RoundPhase::PlayerTurns;
        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();
        let p2_id = state.players[2].id.clone();

        // All three tied on Fame (0) and previous tactic (#3 = mana_steal).
        state.players[0].selected_tactic = Some(TacticId::from(TACTIC_MANA_STEAL));
        state.players[1].selected_tactic = Some(TacticId::from(TACTIC_MANA_STEAL));
        state.players[2].selected_tactic = Some(TacticId::from(TACTIC_MANA_STEAL));

        end_round(&mut state);

        // Tie-break by reverse turn_order index (later in previous Round Order picks first): 2, 1, 0.
        assert_eq!(state.tactics_selection_order, vec![p2_id, p1_id, p0_id]);
    }

    // =========================================================================
    // Helper tests
    // =========================================================================

    #[test]
    fn has_core_tile_revealed_false_for_starting_game() {
        let state = create_solo_game(42, Hero::Arythea);
        assert!(!has_core_tile_revealed(&state));
    }

    #[test]
    fn has_core_tile_revealed_true_when_core_placed() {
        let mut state = create_solo_game(42, Hero::Arythea);
        state.map.tiles.push(TilePlacement {
            tile_id: TileId::Core3,
            center_coord: mk_types::hex::HexCoord::new(5, 0),
            revealed: true,
            rotation: 0,
            revealed_by: None,
        });
        assert!(has_core_tile_revealed(&state));
    }

    #[test]
    fn has_core_tile_revealed_false_for_unrevealed_core() {
        let mut state = create_solo_game(42, Hero::Arythea);
        state.map.tiles.push(TilePlacement {
            tile_id: TileId::Core3,
            center_coord: mk_types::hex::HexCoord::new(5, 0),
            revealed: false,
            rotation: 0,
            revealed_by: None,
        });
        assert!(!has_core_tile_revealed(&state));
    }

    #[test]
    fn count_unburned_monasteries_counts_correctly() {
        let mut state = create_solo_game(42, Hero::Arythea);

        // Add two monasteries — one burned, one not
        state.map.hexes.insert(
            "3,0".to_string(),
            HexState {
                coord: mk_types::hex::HexCoord::new(3, 0),
                terrain: Terrain::Plains,
                tile_id: TileId::Countryside5,
                site: Some(Site {
                    site_type: SiteType::Monastery,
                    owner: None,
                    is_conquered: false,
                    is_burned: false,
                    is_secret: false,
                    city_color: None,
                    mine_color: None,
                    deep_mine_colors: None,
                }),
                rampaging_enemies: ArrayVec::new(),
                enemies: ArrayVec::new(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
        state.map.hexes.insert(
            "4,0".to_string(),
            HexState {
                coord: mk_types::hex::HexCoord::new(4, 0),
                terrain: Terrain::Plains,
                tile_id: TileId::Countryside7,
                site: Some(Site {
                    site_type: SiteType::Monastery,
                    owner: None,
                    is_conquered: false,
                    is_burned: true,
                    is_secret: false,
                    city_color: None,
                    mine_color: None,
                    deep_mine_colors: None,
                }),
                rampaging_enemies: ArrayVec::new(),
                enemies: ArrayVec::new(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );

        assert_eq!(count_unburned_monasteries(&state.map.hexes), 1);
    }

    #[test]
    fn issue_1210_deep_mine_pauses_end_turn_before_scheduled_effects() {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        place_on_site(&mut state, SiteType::DeepMine);
        play_card(&mut state, 0, 0, false, None).unwrap();
        state.players[0].scheduled_card_effects.push(
            mk_types::effect::ScheduledCardEffect {
                source_card_id: CardId::from(CARD_MARCH),
                effect: mk_types::effect::CardEndTurnEffect::OfferDeckPlacement {
                    destination: mk_types::effect::CardDeckPosition::Top,
                    requires_non_empty_deck: false,
                },
            },
        );

        let res = end_turn(&mut state, 0).unwrap();
        assert!(
            matches!(res, EndTurnResult::AwaitingEndTurnChoice),
            "end_turn must pause on DeepMineChoice, got {:?}",
            res
        );
        assert!(
            matches!(
                state.players[0].pending.active,
                Some(ActivePending::DeepMineChoice { .. })
            ),
            "DeepMineChoice must not be overwritten by Step 2 scheduled_card_effects"
        );
    }

    #[test]
    fn issue_1210_glade_wound_pauses_end_turn_before_scheduled_effects() {
        let mut state = setup_playing_game(vec![CARD_WOUND, CARD_MARCH]);
        place_on_site(&mut state, SiteType::MagicalGlade);
        state.players[0].discard.push(CardId::from(CARD_WOUND));
        play_card_sideways(&mut state, 0, 1, SidewaysAs::Move).unwrap();
        state.players[0].scheduled_card_effects.push(
            mk_types::effect::ScheduledCardEffect {
                source_card_id: CardId::from(CARD_MARCH),
                effect: mk_types::effect::CardEndTurnEffect::OfferDeckPlacement {
                    destination: mk_types::effect::CardDeckPosition::Top,
                    requires_non_empty_deck: false,
                },
            },
        );

        let res = end_turn(&mut state, 0).unwrap();
        assert!(
            matches!(res, EndTurnResult::AwaitingEndTurnChoice),
            "end_turn must pause on GladeWoundChoice, got {:?}",
            res
        );
        assert!(
            matches!(
                state.players[0].pending.active,
                Some(ActivePending::GladeWoundChoice)
            ),
            "GladeWoundChoice must not be overwritten by Step 2 scheduled_card_effects"
        );
    }

    #[test]
    fn skipping_all_remaining_final_turn_players_ends_round_immediately() {
        let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        state.phase = GamePhase::Round;
        state.round_phase = RoundPhase::PlayerTurns;
        state.turn_order = state.players.iter().map(|p| p.id.clone()).collect();
        state.current_player_index = 0;

        // P0 announced EoR at turn start while P1's token is flipped.
        state.end_of_round_announced_by = Some(state.players[0].id.clone());
        state.players_with_final_turn = vec![state.players[1].id.clone()];
        state.players[0].hand.clear();
        state.players[0].deck.clear();
        state.players[0]
            .flags
            .insert(PlayerFlags::HAS_COMBATTED_THIS_TURN);
        state.players[1]
            .flags
            .insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);

        let result = end_turn(&mut state, 0).unwrap();
        assert!(
            matches!(result, EndTurnResult::RoundEnded { new_round: 2, .. }),
            "Skipping the only remaining final-turn player must trigger end_round, got {:?}",
            result
        );
        assert_eq!(state.round, 2);
        assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
        assert!(state.end_of_round_announced_by.is_none());
        assert!(state.players_with_final_turn.is_empty());
    }

    #[test]
    fn faq_s17_skipping_flipped_player_decrements_final_turns_remaining_and_ends_game() {
        // 2P: all cities conquered (final_turns_remaining = Some(2)), P1 flipped ->
        // P0 ends turn (2 -> 1), P1 skipped (1 -> 0) -> immediate GameEnded.
        let mut state_2p = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        state_2p.phase = GamePhase::Round;
        state_2p.round_phase = RoundPhase::PlayerTurns;
        state_2p.turn_order = state_2p.players.iter().map(|p| p.id.clone()).collect();
        state_2p.current_player_index = 0;
        state_2p.scenario_end_triggered = true;
        state_2p.final_turns_remaining = Some(2);
        state_2p.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        state_2p.players[1]
            .flags
            .insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);

        let result_2p = end_turn(&mut state_2p, 0).unwrap();
        assert!(
            matches!(result_2p, EndTurnResult::GameEnded),
            "FAQ S17: skipping last final-turn player must end the game, got {:?}",
            result_2p
        );
        assert!(state_2p.game_ended);
        assert_eq!(state_2p.final_turns_remaining, Some(0));

        // 3P: final_turns_remaining = Some(3), P1 flipped, P2 unflipped ->
        // P0 ends turn (3 -> 2), P1 skipped (2 -> 1), P2 gets their 1 final turn.
        let mut state_3p = crate::setup::create_multiplayer_game(
            42,
            &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
            mk_data::scenarios::first_reconnaissance_2p(),
            mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE_3P,
        );
        state_3p.phase = GamePhase::Round;
        state_3p.round_phase = RoundPhase::PlayerTurns;
        state_3p.turn_order = state_3p.players.iter().map(|p| p.id.clone()).collect();
        state_3p.current_player_index = 0;
        state_3p.scenario_end_triggered = true;
        state_3p.final_turns_remaining = Some(3);
        state_3p.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        state_3p.players[1]
            .flags
            .insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);

        let result_3p = end_turn(&mut state_3p, 0).unwrap();
        assert!(
            matches!(result_3p, EndTurnResult::NextPlayer { next_player_idx: 2 }),
            "FAQ S17: 3P should skip P1 and advance to P2, got {:?}",
            result_3p
        );
        assert!(!state_3p.game_ended);
        assert_eq!(state_3p.final_turns_remaining, Some(1));
    }

    #[test]
    fn dummy_deck_exhaustion_does_not_overwrite_existing_eor_announcement() {
        let dummy_id = PlayerId::from(crate::dummy_player::DUMMY_PLAYER_ID);

        // Case A: Dummy exhausts deck right after P0 ends turn while EoR is already announced.
        let mut state_a = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        state_a.phase = GamePhase::Round;
        state_a.round_phase = RoundPhase::PlayerTurns;
        let p0_id = state_a.players[0].id.clone();
        let p1_id = state_a.players[1].id.clone();
        state_a.turn_order = vec![p0_id.clone(), dummy_id.clone(), p1_id.clone()];
        state_a.current_player_index = 0;
        let mut dummy = crate::dummy_player::create_dummy_player(Hero::Goldyx, &mut state_a.rng);
        while crate::dummy_player::execute_dummy_turn(&mut dummy).is_some() {}
        state_a.dummy_player = Some(dummy);
        state_a.end_of_round_announced_by = Some(p0_id.clone());
        state_a.players_with_final_turn = vec![p1_id.clone()];
        state_a.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);

        let res_a = end_turn(&mut state_a, 0).unwrap();
        assert!(matches!(res_a, EndTurnResult::NextPlayer { next_player_idx: 1 }));
        assert_eq!(
            state_a.end_of_round_announced_by.as_ref(),
            Some(&p0_id),
            "Dummy deck exhaustion must not overwrite existing end_of_round_announced_by"
        );
        assert_eq!(
            state_a.players_with_final_turn,
            vec![p1_id],
            "Dummy deck exhaustion must not overwrite existing players_with_final_turn"
        );

        // Case B: Dummy exhausts deck inside the flipped-player skip loop while EoR is announced.
        let mut state_b = crate::setup::create_multiplayer_game(
            42,
            &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
            mk_data::scenarios::first_reconnaissance_2p(),
            mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE_3P,
        );
        state_b.phase = GamePhase::Round;
        state_b.round_phase = RoundPhase::PlayerTurns;
        let bp0 = state_b.players[0].id.clone();
        let bp1 = state_b.players[1].id.clone();
        let bp2 = state_b.players[2].id.clone();
        state_b.turn_order = vec![bp0.clone(), bp1.clone(), dummy_id, bp2.clone()];
        state_b.current_player_index = 0;
        let mut dummy_b = crate::dummy_player::create_dummy_player(Hero::Norowas, &mut state_b.rng);
        while crate::dummy_player::execute_dummy_turn(&mut dummy_b).is_some() {}
        state_b.dummy_player = Some(dummy_b);
        state_b.end_of_round_announced_by = Some(bp0.clone());
        state_b.players_with_final_turn = vec![bp1, bp2.clone()];
        state_b.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        state_b.players[1]
            .flags
            .insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);

        let res_b = end_turn(&mut state_b, 0).unwrap();
        assert!(matches!(res_b, EndTurnResult::NextPlayer { next_player_idx: 2 }));
        assert_eq!(state_b.end_of_round_announced_by.as_ref(), Some(&bp0));
        assert_eq!(state_b.players_with_final_turn, vec![bp2]);
    }

    #[test]
    fn skipping_flipped_player_expires_until_next_turn_modifiers() {
        use mk_data::cards::CARD_MARCH;
        use mk_types::ids::ModifierId;
        use mk_types::modifier::*;

        const MOD_P0: &str = "until_next_turn_p0";
        const MOD_P1: &str = "until_next_turn_p1";
        const MOD_P2: &str = "until_next_turn_p2";

        let mut state = crate::setup::create_multiplayer_game(
            42,
            &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
            mk_data::scenarios::first_reconnaissance_2p(),
            mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE_3P,
        );
        state.phase = GamePhase::Round;
        state.round_phase = RoundPhase::PlayerTurns;
        state.turn_order = state.players.iter().map(|p| p.id.clone()).collect();
        state.current_player_index = 0;

        for (idx, mod_id) in [(0usize, MOD_P0), (1usize, MOD_P1), (2usize, MOD_P2)] {
            let pid = state.players[idx].id.clone();
            state.active_modifiers.push(ActiveModifier {
                id: ModifierId::from(mod_id),
                source: ModifierSource::Card {
                    card_id: CardId::from(CARD_MARCH),
                    player_id: pid.clone(),
                },
                duration: ModifierDuration::UntilNextTurn,
                scope: ModifierScope::SelfScope,
                effect: ModifierEffect::RuleOverride {
                    rule: RuleOverride::MoveCardsInCombat,
                },
                created_at_round: state.round,
                created_by_player_id: pid,
            });
        }

        state.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        state.players[1]
            .flags
            .insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);

        let res = end_turn(&mut state, 0).unwrap();
        assert!(matches!(res, EndTurnResult::NextPlayer { next_player_idx: 2 }));

        assert!(
            !state.active_modifiers.iter().any(|m| m.id.as_str() == MOD_P1),
            "Skipped player's UntilNextTurn modifier must expire"
        );
        assert!(
            !state.active_modifiers.iter().any(|m| m.id.as_str() == MOD_P2),
            "Next active player's UntilNextTurn modifier must expire at turn start"
        );
        assert!(
            state.active_modifiers.iter().any(|m| m.id.as_str() == MOD_P0),
            "Ending player's UntilNextTurn modifier must persist until their next turn"
        );
    }

    #[test]
    fn end_round_clears_stale_turn_start_tactic_pendings() {
        use mk_types::pending::{SubsetSelectionKind, SubsetSelectionState};

        let mut state = crate::setup::create_multiplayer_game(
            42,
            &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
            mk_data::scenarios::first_reconnaissance_2p(),
            mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE_3P,
        );
        state.phase = GamePhase::Round;
        state.round_phase = RoundPhase::PlayerTurns;
        state.turn_order = state.players.iter().map(|p| p.id.clone()).collect();

        state.players[0].pending.active = Some(ActivePending::SubsetSelection(
            SubsetSelectionState {
                kind: SubsetSelectionKind::Rethink,
                pool_size: 5,
                max_selections: 3,
                min_selections: 0,
                selected: Vec::new(),
            },
        ));
        state.players[1].pending.active = Some(ActivePending::TacticDecision(
            PendingTacticDecision::Preparation {
                deck_snapshot: vec![CardId::from(CARD_MARCH)],
            },
        ));
        state.players[2].pending.active = Some(ActivePending::TacticDecision(
            PendingTacticDecision::ManaSteal,
        ));

        end_round(&mut state);

        for idx in 0..3 {
            assert!(
                state.players[idx].pending.active.is_none(),
                "end_round must clear stale turn-start tactic pending on player {idx}, got {:?}",
                state.players[idx].pending.active
            );
        }
    }

    #[test]
    fn turn_start_refresh_updates_preparation_and_preserves_available_mana_steal() {
        const DIE_RED: &str = "die_red";

        // 1) Preparation with non-empty deck refreshes stale deck_snapshot to live deck.
        let mut state = crate::setup::create_multiplayer_game(
            42,
            &[Hero::Arythea, Hero::Tovak],
            mk_data::scenarios::first_reconnaissance_2p(),
            mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE_2P,
        );
        state.phase = GamePhase::Round;
        state.round_phase = RoundPhase::PlayerTurns;
        state.turn_order = state.players.iter().map(|p| p.id.clone()).collect();
        state.current_player_index = 0;
        state.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        state.players[1].deck = vec![CardId::from(CARD_MARCH), CardId::from(CARD_SWIFTNESS)];
        state.players[1].pending.active = Some(ActivePending::TacticDecision(
            PendingTacticDecision::Preparation {
                deck_snapshot: vec![CardId::from(CARD_RAGE)],
            },
        ));

        let res = end_turn(&mut state, 0).unwrap();
        assert!(matches!(res, EndTurnResult::NextPlayer { next_player_idx: 1 }));
        match &state.players[1].pending.active {
            Some(ActivePending::TacticDecision(PendingTacticDecision::Preparation {
                deck_snapshot,
            })) => {
                assert_eq!(
                    deck_snapshot,
                    &vec![CardId::from(CARD_MARCH), CardId::from(CARD_SWIFTNESS)],
                    "Turn-start refresh must update Preparation deck_snapshot to current deck"
                );
            }
            other => panic!("Expected refreshed Preparation pending, got {other:?}"),
        }

        // 2) Preparation with empty deck clears cleanly instead of presenting an empty choice.
        state.current_player_index = 0;
        state.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        state.players[1].deck.clear();
        state.players[1].pending.active = Some(ActivePending::TacticDecision(
            PendingTacticDecision::Preparation {
                deck_snapshot: vec![CardId::from(CARD_RAGE)],
            },
        ));

        let res_empty = end_turn(&mut state, 0).unwrap();
        assert!(matches!(
            res_empty,
            EndTurnResult::NextPlayer { next_player_idx: 1 }
        ));
        assert!(
            state.players[1].pending.active.is_none(),
            "Preparation must clear when player's deck is empty at turn start"
        );

        // 3) ManaSteal stays active when an eligible basic Source die is available at turn start.
        state.current_player_index = 0;
        state.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        state.source.dice = vec![mk_types::state::SourceDie {
            id: mk_types::ids::SourceDieId::from(DIE_RED),
            color: ManaColor::Red,
            is_depleted: false,
            taken_by_player_id: None,
        }];
        state.players[1].pending.active = Some(ActivePending::TacticDecision(
            PendingTacticDecision::ManaSteal,
        ));

        let res_steal = end_turn(&mut state, 0).unwrap();
        assert!(matches!(
            res_steal,
            EndTurnResult::NextPlayer { next_player_idx: 1 }
        ));
        assert!(
            matches!(
                state.players[1].pending.active,
                Some(ActivePending::TacticDecision(PendingTacticDecision::ManaSteal))
            ),
            "ManaSteal must remain active when an eligible basic die exists in the Source, got {:?}",
            state.players[1].pending.active
        );
    }

    #[test]
    fn faq_s17_extra_turn_does_not_double_decrement_final_turns_remaining() {
        use mk_types::modifier::{ActiveModifier, ModifierDuration, ModifierScope, ModifierSource};
        // 3P (P0, P1 flipped, P2 unflipped) with scenario_end_triggered and final_turns_remaining = Some(3).
        // P0 activates The Right Moment: P0's regular turn + extra turn must consume only 1 step total
        // (3 -> 2), P1's skip consumes 1 step (2 -> 1), and P2 still receives their final turn.
        // Then P2 plays Time Bending on final_turns_remaining == Some(1): P2 still gets their
        // Time Bending extra turn, and the game ends only when P2 finishes that extra turn.
        let mut state = crate::setup::create_multiplayer_game(
            42,
            &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
            mk_data::scenarios::first_reconnaissance_2p(),
            mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE_3P,
        );
        state.phase = GamePhase::Round;
        state.round_phase = RoundPhase::PlayerTurns;
        state.turn_order = state.players.iter().map(|p| p.id.clone()).collect();
        state.current_player_index = 0;
        state.scenario_end_triggered = true;
        state.final_turns_remaining = Some(3);
        state.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        state.players[0].tactic_state.extra_turn_pending = true;
        state.players[1]
            .flags
            .insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);

        // P0 finishes first turn -> takes extra turn, final_turns_remaining stays 3.
        let r1 = end_turn(&mut state, 0).unwrap();
        assert!(matches!(r1, EndTurnResult::NextPlayer { next_player_idx: 0 }));
        assert!(!state.game_ended);
        assert_eq!(state.final_turns_remaining, Some(3));

        // P0 finishes extra turn -> decrements 3 -> 2, P1 skipped (2 -> 1), P2 gets final turn.
        state.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        let r2 = end_turn(&mut state, 0).unwrap();
        assert!(
            matches!(r2, EndTurnResult::NextPlayer { next_player_idx: 2 }),
            "P2 must still receive their final turn after P0's extra turn and P1's skip, got {r2:?}"
        );
        assert!(!state.game_ended);
        assert_eq!(state.final_turns_remaining, Some(1));

        // P2 uses Time Bending on final_turns_remaining == Some(1) -> gets extra turn first.
        const MOD_P2_TIME_BENDING: &str = "mod_p2_time_bending";
        let p2_id = state.players[2].id.clone();
        state.players[2]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(MOD_P2_TIME_BENDING),
            source: ModifierSource::Card {
                card_id: CardId::from(mk_data::cards::CARD_SPACE_BENDING),
                player_id: p2_id.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::RuleOverride {
                rule: RuleOverride::TimeBendingActive,
            },
            created_at_round: state.round,
            created_by_player_id: p2_id,
        });
        let r3 = end_turn(&mut state, 2).unwrap();
        assert!(
            matches!(r3, EndTurnResult::NextPlayer { next_player_idx: 2 }),
            "Time Bending on the final turn must grant the extra turn before ending the game, got {r3:?}"
        );
        assert!(!state.game_ended);
        assert_eq!(state.final_turns_remaining, Some(1));

        // P2 finishes the Time Bending extra turn -> game ends cleanly.
        state.players[2]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        let r4 = end_turn(&mut state, 2).unwrap();
        assert!(matches!(r4, EndTurnResult::GameEnded));
        assert!(state.game_ended);
        assert_eq!(state.final_turns_remaining, Some(0));
    }

    #[test]
    fn round_end_from_skip_emits_turn_started_for_current_tactic_selector() {
        use crate::action_pipeline::apply_legal_action;
        use crate::legal_actions::enumerate_legal_actions;
        use crate::undo::UndoStack;
        use mk_types::events::GameEvent;
        use mk_types::legal_action::LegalAction;

        let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        state.phase = GamePhase::Round;
        state.round_phase = RoundPhase::PlayerTurns;
        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();
        state.turn_order = vec![p0_id.clone(), p1_id.clone()];
        state.current_player_index = 0;

        // Give P1 a later Round 1 tactic than P0 (tied Fame) so in Round 2 TacticsSelection P1 selects first.
        state.players[0].selected_tactic =
            Some(mk_types::ids::TacticId::from(mk_data::tactics::TACTIC_EARLY_BIRD));
        state.players[1].selected_tactic =
            Some(mk_types::ids::TacticId::from(mk_data::tactics::TACTIC_THE_RIGHT_MOMENT));
        state.end_of_round_announced_by = Some(p0_id.clone());
        state.players_with_final_turn = vec![p1_id.clone()];
        state.players[0].hand.clear();
        state.players[0].deck.clear();
        state.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        state.players[1]
            .flags
            .insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);

        let mut undo = UndoStack::new();
        let legal = enumerate_legal_actions(&state, 0);
        let apply = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, legal.epoch)
            .unwrap();

        assert_eq!(state.round, 2);
        assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
        assert_eq!(state.current_tactic_selector, Some(p1_id.clone()));
        let has_selector_turn_started = apply.events.iter().any(|ev| {
            matches!(
                ev,
                GameEvent::TurnStarted { player_id, round: 2, .. } if *player_id == p1_id
            )
        });
        assert!(
            has_selector_turn_started,
            "RoundEnded TurnStarted event must name current_tactic_selector"
        );
    }

    #[test]
    fn flipped_player_time_bending_suppressed_after_level_up_rewards() {
        use mk_types::modifier::{ActiveModifier, ModifierDuration, ModifierScope, ModifierSource};

        const MOD_TIME_BENDING_LEVELUP: &str = "mod_tb_after_level_up";

        // 2P game: P0 has ROUND_ORDER_TOKEN_FLIPPED, RuleOverride::TimeBendingActive, and enough
        // fame for an even level-up (level 2 requires fame 3). Ending turn pauses at
        // AwaitingLevelUpRewards; resuming through finish_end_turn_after_level_ups must suppress
        // the Time Bending extra turn (advancing to P1, without setting IS_TIME_BENT_TURN).
        let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        state.phase = GamePhase::Round;
        state.round_phase = RoundPhase::PlayerTurns;
        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();
        state.turn_order = vec![p0_id.clone(), p1_id];
        state.current_player_index = 0;

        state.players[0].fame = mk_data::levels::LEVEL_THRESHOLDS[1] as i32;
        state.players[0].flags.insert(
            PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN | PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED,
        );
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(MOD_TIME_BENDING_LEVELUP),
            source: ModifierSource::Card {
                card_id: CardId::from(mk_data::cards::CARD_SPACE_BENDING),
                player_id: p0_id.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::RuleOverride {
                rule: RuleOverride::TimeBendingActive,
            },
            created_at_round: state.round,
            created_by_player_id: p0_id,
        });

        let pause = end_turn(&mut state, 0).unwrap();
        assert!(
            matches!(pause, EndTurnResult::AwaitingLevelUpRewards),
            "Expected pause for LevelUpRewards, got {pause:?}"
        );
        assert_eq!(state.players[0].end_turn_step, EndTurnStage::LevelUpRewards);

        // Clear the level-up pending choices and resume via finish_end_turn_after_level_ups.
        state.players[0].pending.active = None;
        state.players[0].pending.deferred.clear();
        let resumed = finish_end_turn_after_level_ups(&mut state, 0);
        assert!(
            matches!(resumed, EndTurnResult::NextPlayer { next_player_idx: 1 }),
            "Flipped player with TimeBendingActive must not take an extra turn after LevelUpRewards, got {resumed:?}"
        );
        assert!(
            !state.players[0]
                .flags
                .contains(PlayerFlags::IS_TIME_BENT_TURN),
            "Suppressed Time Bending must not set IS_TIME_BENT_TURN"
        );
    }

    #[test]
    fn end_turn_and_forfeit_clear_pending_cooperative_proposal() {
        use crate::legal_actions::enumerate_legal_actions;
        use mk_types::legal_action::LegalAction;

        let make_proposal = || CooperativeAssaultProposal {
            target: Default::default(),
            proposer_idx: 0,
            hex_coord: mk_types::hex::HexCoord::new(2, 0),
            invited_player_idxs: vec![1],
            distribution: vec![(0, 1), (1, 1)],
            accepted_player_idxs: Vec::new(),
        };

        // 1) Ending turn clears any unanswered cooperative assault proposal so invitees cannot
        // accept on a later player's turn and misattribute Step 8 / combat-end flags.
        let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        state.phase = GamePhase::Round;
        state.round_phase = RoundPhase::PlayerTurns;
        state.turn_order = state.players.iter().map(|p| p.id.clone()).collect();
        state.current_player_index = 0;
        state.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        state.pending_cooperative_assault = Some(make_proposal());

        let res = end_turn(&mut state, 0).unwrap();
        assert!(matches!(res, EndTurnResult::NextPlayer { next_player_idx: 1 }));
        assert!(
            state.pending_cooperative_assault.is_none(),
            "end_turn must clear pending_cooperative_assault"
        );
        let p1_legal = enumerate_legal_actions(&state, 1);
        assert!(
            !p1_legal
                .actions
                .iter()
                .any(|a| matches!(a, LegalAction::RespondToCooperativeProposal { .. })),
            "Invitee must not see stale RespondToCooperativeProposal after proposer ended turn"
        );

        // 2) Forfeiting turn also clears any unanswered cooperative assault proposal.
        state.current_player_index = 0;
        state.pending_cooperative_assault = Some(make_proposal());
        let res_forfeit = forfeit_turn(&mut state, 0).unwrap();
        assert!(matches!(
            res_forfeit,
            EndTurnResult::NextPlayer { next_player_idx: 1 }
        ));
        assert!(
            state.pending_cooperative_assault.is_none(),
            "forfeit_turn must clear pending_cooperative_assault"
        );

        // 3) end_round also clears any leftover pending_cooperative_assault.
        state.pending_cooperative_assault = Some(make_proposal());
        end_round(&mut state);
        assert!(
            state.pending_cooperative_assault.is_none(),
            "end_round must clear pending_cooperative_assault"
        );
    }

    #[test]
    fn all_day_solo_recycles_exhausted_tactics_under_all_used_without_softlock() {
        use crate::legal_actions::enumerate_legal_actions;
        use mk_data::tactics::DAY_TACTIC_IDS;
        use mk_types::legal_action::LegalAction;

        let mut cfg = mk_data::scenarios::solo_conquest();
        cfg.day_night_sequence = DayNightSequence::AllDay;
        let mut state = crate::setup::create_solo_game_with_scenario(
            42,
            Hero::Arythea,
            cfg,
            mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
        );
        let mut undo = crate::undo::UndoStack::new();

        let expected_available_counts = [6usize, 4, 2, 6, 4];
        for (idx, &expected_count) in expected_available_counts.iter().enumerate() {
            let round = (idx + 1) as u32;
            assert_eq!(state.round, round);
            assert_eq!(state.time_of_day, TimeOfDay::Day);
            assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
            assert_eq!(
                state.available_tactics.len(),
                expected_count,
                "round {round} Day tactics count mismatch"
            );
            for t in &state.available_tactics {
                assert!(
                    DAY_TACTIC_IDS.contains(&t.as_str()),
                    "unexpected non-Day tactic {} in round {round}",
                    t.as_str()
                );
            }

            // Confirm legal actions include SelectTactic (no softlock on Round 4+).
            let legal = enumerate_legal_actions(&state, 0);
            let select_tactic = legal
                .actions
                .iter()
                .find(|a| matches!(a, LegalAction::SelectTactic { .. }))
                .cloned()
                .unwrap_or_else(|| panic!("Round {round} must offer at least one SelectTactic"));
            crate::action_pipeline::apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &select_tactic,
                legal.epoch,
            )
            .unwrap();
            assert!(state.players[0].selected_tactic.is_some());
            assert!(state.dummy_player_tactic.is_some());

            if round < 5 {
                end_round(&mut state);
            }
        }
    }

    #[test]
    fn recycling_day_tactics_preserves_removed_night_tactics() {
        use mk_data::tactics::{DAY_TACTIC_IDS, TACTIC_FROM_THE_DUSK, TACTIC_LONG_NIGHT};

        let mut cfg = mk_data::scenarios::solo_conquest();
        cfg.day_night_sequence = DayNightSequence::Custom {
            pattern: vec![
                TimeOfDay::Day,
                TimeOfDay::Day,
                TimeOfDay::Night,
                TimeOfDay::Day,
                TimeOfDay::Day,
                TimeOfDay::Night,
            ],
        };
        let mut state = crate::setup::create_solo_game_with_scenario(
            42,
            Hero::Arythea,
            cfg,
            mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
        );

        // Pre-seed all 6 Day tactics + 2 Night tactics as removed, simulating round 4 ending -> round 5 Day.
        state.round = 4;
        state.time_of_day = TimeOfDay::Day;
        state.removed_tactics = DAY_TACTIC_IDS[..4]
            .iter()
            .map(|&s| TacticId::from(s))
            .chain([
                TacticId::from(TACTIC_FROM_THE_DUSK),
                TacticId::from(TACTIC_LONG_NIGHT),
            ])
            .collect();
        state.players[0].selected_tactic = Some(TacticId::from(DAY_TACTIC_IDS[4]));
        state.dummy_player_tactic = Some(TacticId::from(DAY_TACTIC_IDS[5]));

        // Round 4 -> Round 5 (Day): all 6 Day tactics exhausted, so Day tactics recycle while Night removals stay.
        end_round(&mut state);
        assert_eq!(state.round, 5);
        assert_eq!(state.time_of_day, TimeOfDay::Day);
        assert_eq!(state.available_tactics.len(), 6);
        assert_eq!(
            state.removed_tactics,
            vec![
                TacticId::from(TACTIC_FROM_THE_DUSK),
                TacticId::from(TACTIC_LONG_NIGHT),
            ]
        );

        // Round 5 -> Round 6 (Night): the 2 previously removed Night tactics remain removed (4 available).
        state.players[0].selected_tactic = Some(TacticId::from(DAY_TACTIC_IDS[0]));
        state.dummy_player_tactic = Some(TacticId::from(DAY_TACTIC_IDS[1]));
        end_round(&mut state);
        assert_eq!(state.round, 6);
        assert_eq!(state.time_of_day, TimeOfDay::Night);
        assert_eq!(state.available_tactics.len(), 4);
        assert!(!state
            .available_tactics
            .contains(&TacticId::from(TACTIC_FROM_THE_DUSK)));
        assert!(!state
            .available_tactics
            .contains(&TacticId::from(TACTIC_LONG_NIGHT)));
    }

    #[test]
    fn custom_pattern_cycles_across_rounds_and_reveals_ruins_only_on_day() {
        let mut cfg = mk_data::scenarios::solo_conquest();
        cfg.day_night_sequence = DayNightSequence::Custom {
            pattern: vec![TimeOfDay::Day, TimeOfDay::Day, TimeOfDay::Night],
        };
        let mut state = crate::setup::create_solo_game_with_scenario(
            42,
            Hero::Arythea,
            cfg,
            mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
        );

        let ruins_token_id = mk_data::ruins_tokens::all_ruins_token_ids()[0].clone();
        let ruins_coord = HexCoord::new(10, 10);
        let insert_face_down_ruins = |s: &mut GameState| {
            s.map.hexes.insert(
                ruins_coord.key(),
                HexState {
                    coord: ruins_coord,
                    terrain: Terrain::Plains,
                    tile_id: TileId::StartingA,
                    site: Some(Site {
                        site_type: SiteType::AncientRuins,
                        owner: None,
                        is_conquered: false,
                        is_burned: false,
                        is_secret: false,
                        city_color: None,
                        mine_color: None,
                        deep_mine_colors: None,
                    }),
                    rampaging_enemies: ArrayVec::new(),
                    enemies: ArrayVec::new(),
                    ruins_token: Some(RuinsToken {
                        token_id: ruins_token_id.clone(),
                        is_revealed: false,
                    }),
                    shield_tokens: Vec::new(),
                },
            );
        };

        let mut observed = vec![state.time_of_day];
        for next_round in 2..=6u32 {
            // Re-plant a face-down ruins token before each transition to verify Dawn vs Dusk/Night reveal.
            insert_face_down_ruins(&mut state);
            end_round(&mut state);
            assert_eq!(state.round, next_round);
            observed.push(state.time_of_day);

            let is_revealed = state.map.hexes[&ruins_coord.key()]
                .ruins_token
                .as_ref()
                .unwrap()
                .is_revealed;
            assert_eq!(
                is_revealed,
                state.time_of_day == TimeOfDay::Day,
                "round {next_round} ({:?}) ruins reveal mismatch",
                state.time_of_day
            );
        }

        assert_eq!(
            observed,
            vec![
                TimeOfDay::Day,
                TimeOfDay::Day,
                TimeOfDay::Night,
                TimeOfDay::Day,
                TimeOfDay::Day,
                TimeOfDay::Night,
            ]
        );
    }

    #[test]
    fn night_arrival_round_2_and_3_restore_standard_source_rules_across_200_seeds() {
        let mut saw_round2_gold = false;
        let mut saw_round2_black = false;
        let mut saw_round3_gold = false;
        let mut saw_round3_black = false;

        for seed in 1..=200u32 {
            let mut cfg = mk_data::scenarios::solo_conquest();
            cfg.day_night_sequence = DayNightSequence::NightArrival {
                reroll_initial_mana: true,
            };
            let mut state = crate::setup::create_solo_game_with_scenario(
                seed,
                Hero::Arythea,
                cfg,
                mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
            );

            // Round 1 (Night): all-basic Source rule applies strictly at game start.
            assert_eq!(state.round, 1);
            assert_eq!(state.time_of_day, TimeOfDay::Night);
            assert!(state
                .source
                .dice
                .iter()
                .all(|d| d.color.is_basic() && !d.is_depleted));

            // Round 2 (Day): standard ceil(dice/2) rules — Gold active, Black depleted.
            end_round(&mut state);
            assert_eq!(state.round, 2);
            assert_eq!(state.time_of_day, TimeOfDay::Day);
            assert!(
                state.source.dice.iter().filter(|d| d.color.is_basic()).count()
                    >= state.source.dice.len().div_ceil(2)
            );
            for die in &state.source.dice {
                match die.color {
                    ManaColor::Gold => {
                        assert!(!die.is_depleted, "Gold must be active on Round 2 Day");
                        saw_round2_gold = true;
                    }
                    ManaColor::Black => {
                        assert!(die.is_depleted, "Black must be depleted on Round 2 Day");
                        saw_round2_black = true;
                    }
                    _ => assert!(!die.is_depleted),
                }
            }

            // Round 3 (Night): standard ceil(dice/2) rules — Gold depleted, Black active.
            end_round(&mut state);
            assert_eq!(state.round, 3);
            assert_eq!(state.time_of_day, TimeOfDay::Night);
            assert!(
                state.source.dice.iter().filter(|d| d.color.is_basic()).count()
                    >= state.source.dice.len().div_ceil(2)
            );
            for die in &state.source.dice {
                match die.color {
                    ManaColor::Gold => {
                        assert!(die.is_depleted, "Gold must be depleted on Round 3 Night");
                        saw_round3_gold = true;
                    }
                    ManaColor::Black => {
                        assert!(!die.is_depleted, "Black must be active on Round 3 Night");
                        saw_round3_black = true;
                    }
                    _ => assert!(!die.is_depleted),
                }
            }
        }

        assert!(
            saw_round2_gold && saw_round2_black,
            "Round 2 Day must allow both Gold and Black under standard ceil(dice/2) rules"
        );
        assert!(
            saw_round3_gold && saw_round3_black,
            "Round 3 Night must allow both Gold and Black under standard ceil(dice/2) rules"
        );
    }

    #[test]
    fn night_arrival_solo_dummy_tactics_night_rules_and_round_2_dawn_transition() {
        use crate::client_state::to_client_state;
        use crate::legal_actions::enumerate_legal_actions;
        use mk_data::cards::{CARD_MARCH, CARD_SPACE_BENDING};
        use mk_data::enemies::{ENEMY_GUARDSMEN, ENEMY_MONKS};
        use mk_data::tactics::{
            tactic_turn_order, DAY_TACTIC_IDS, NIGHT_TACTIC_IDS, TACTIC_PREPARATION,
        };
        use mk_types::ids::EnemyTokenId;
        use mk_types::legal_action::LegalAction;

        let mut cfg = mk_data::scenarios::solo_conquest();
        cfg.day_night_sequence = DayNightSequence::NightArrival {
            reroll_initial_mana: true,
        };
        let mut state = crate::setup::create_solo_game_with_scenario(
            42,
            Hero::Arythea,
            cfg,
            mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
        );
        let mut undo = crate::undo::UndoStack::new();

        // 1. Round 1 starts at Night with all 6 Night tactics and zero Day tactics.
        assert_eq!(state.round, 1);
        assert_eq!(state.time_of_day, TimeOfDay::Night);
        let expected_night_tactics: Vec<TacticId> =
            NIGHT_TACTIC_IDS.iter().map(|&s| TacticId::from(s)).collect();
        let expected_day_tactics: Vec<TacticId> =
            DAY_TACTIC_IDS.iter().map(|&s| TacticId::from(s)).collect();
        assert_eq!(state.available_tactics, expected_night_tactics);

        // Place initial tiles with Countryside8 so an AncientRuins hex starts face-down.
        state
            .map
            .tile_deck
            .countryside
            .retain(|&t| t != TileId::Countryside8);
        state
            .map
            .tile_deck
            .countryside
            .insert(0, TileId::Countryside8);
        crate::setup::place_initial_tiles(&mut state);

        let ruins_keys: Vec<String> = state
            .map
            .hexes
            .iter()
            .filter(|(_, h)| {
                h.site
                    .as_ref()
                    .is_some_and(|s| s.site_type == SiteType::AncientRuins)
            })
            .map(|(k, _)| k.clone())
            .collect();
        assert!(!ruins_keys.is_empty(), "Countryside8 must place AncientRuins");
        for key in &ruins_keys {
            let token = state.map.hexes[key]
                .ruins_token
                .as_ref()
                .expect("AncientRuins hex must receive a ruins token at setup");
            assert!(
                !token.is_revealed,
                "AncientRuins token must start face-down on Round 1 Night"
            );
        }

        // 2. Player picks a middle Night tactic; Dummy picks one of the remaining 5 Night tactics
        //    and sorts into turn_order according to Night tactic order.
        let legal = enumerate_legal_actions(&state, 0);
        let player_tactic_id = TacticId::from(TACTIC_PREPARATION);
        let select_tactic = LegalAction::SelectTactic {
            tactic_id: player_tactic_id.clone(),
        };
        assert!(legal.actions.contains(&select_tactic));
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &select_tactic,
            legal.epoch,
        )
        .unwrap();

        let dummy_tactic = state
            .dummy_player_tactic
            .clone()
            .expect("Dummy player must select a Night tactic in solo mode");
        assert_ne!(dummy_tactic, player_tactic_id);
        assert!(NIGHT_TACTIC_IDS.contains(&dummy_tactic.as_str()));

        let player_order = tactic_turn_order(player_tactic_id.as_str()).unwrap();
        let dummy_order = tactic_turn_order(dummy_tactic.as_str()).unwrap();
        let player_id = state.players[0].id.clone();
        let dummy_id = PlayerId::from(crate::dummy_player::DUMMY_PLAYER_ID);
        let expected_turn_order = if player_order < dummy_order {
            vec![player_id.clone(), dummy_id.clone()]
        } else {
            vec![dummy_id.clone(), player_id.clone()]
        };
        assert_eq!(state.turn_order, expected_turn_order);

        // Ensure it is the human player's active turn with no pending tactic prompt.
        state.round_phase = RoundPhase::PlayerTurns;
        state.players[0].pending.active = None;
        state.current_player_index = state
            .turn_order
            .iter()
            .position(|id| id == &player_id)
            .unwrap() as u32;

        // 3. Night rules in Round 1: terrain costs, Gold unusable / Black usable, and hidden garrisons.
        assert_eq!(
            crate::movement::get_effective_terrain_cost(
                Terrain::Forest,
                state.time_of_day,
                None,
                &state.active_modifiers,
                &player_id,
            ),
            Some(5)
        );
        assert_eq!(
            crate::movement::get_effective_terrain_cost(
                Terrain::Desert,
                state.time_of_day,
                None,
                &state.active_modifiers,
                &player_id,
            ),
            Some(3)
        );

        // Gold mana is unusable for powering a basic action at Night, while Black mana powers a Spell.
        state.source.dice.clear();
        state.players[0].hand = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_SPACE_BENDING),
        ];
        state.players[0].pure_mana = vec![
            ManaToken {
                color: ManaColor::Gold,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
            ManaToken {
                color: ManaColor::Blue,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
            ManaToken {
                color: ManaColor::Black,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
        ];
        let mana_legal = enumerate_legal_actions(&state, 0);
        assert!(
            !mana_legal.actions.iter().any(|a| matches!(
                a,
                LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH
            )),
            "Gold mana must be unusable to power March during Night Round 1"
        );
        assert!(
            mana_legal.actions.iter().any(|a| matches!(
                a,
                LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_SPACE_BENDING
            )),
            "Blue + Black mana must power Space Bending during Night Round 1"
        );

        // Moving adjacent to Keep and Mage Tower keeps garrisons unrevealed and masked in ClientGameState.
        let start = HexCoord::new(0, 0);
        let step = HexCoord::new(1, 0);
        let keep_coord = HexCoord::new(2, 0);
        let tower_coord = HexCoord::new(1, 1);
        state.players[0].position = Some(start);
        state.players[0].move_points = 10;
        state.map.hexes.insert(
            step.key(),
            HexState {
                coord: step,
                terrain: Terrain::Plains,
                tile_id: TileId::StartingA,
                site: None,
                rampaging_enemies: ArrayVec::new(),
                enemies: ArrayVec::new(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
        let mut keep_enemies = ArrayVec::new();
        keep_enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(mk_data::enemy_piles::format_enemy_token_id(
                ENEMY_GUARDSMEN,
                1,
            )),
            color: EnemyColor::Gray,
            is_revealed: false,
        });
        state.map.hexes.insert(
            keep_coord.key(),
            HexState {
                coord: keep_coord,
                terrain: Terrain::Hills,
                tile_id: TileId::Countryside1,
                site: Some(Site {
                    site_type: SiteType::Keep,
                    owner: None,
                    is_conquered: false,
                    is_burned: false,
                    is_secret: false,
                    city_color: None,
                    mine_color: None,
                    deep_mine_colors: None,
                }),
                rampaging_enemies: ArrayVec::new(),
                enemies: keep_enemies,
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
        let mut tower_enemies = ArrayVec::new();
        tower_enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(mk_data::enemy_piles::format_enemy_token_id(
                ENEMY_MONKS,
                1,
            )),
            color: EnemyColor::Violet,
            is_revealed: false,
        });
        state.map.hexes.insert(
            tower_coord.key(),
            HexState {
                coord: tower_coord,
                terrain: Terrain::Hills,
                tile_id: TileId::Countryside2,
                site: Some(Site {
                    site_type: SiteType::MageTower,
                    owner: None,
                    is_conquered: false,
                    is_burned: false,
                    is_secret: false,
                    city_color: None,
                    mine_color: None,
                    deep_mine_colors: None,
                }),
                rampaging_enemies: ArrayVec::new(),
                enemies: tower_enemies,
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );

        crate::movement::execute_move(&mut state, 0, step).unwrap();
        assert!(!state.map.hexes[&keep_coord.key()].enemies[0].is_revealed);
        assert!(!state.map.hexes[&tower_coord.key()].enemies[0].is_revealed);

        let client_state = to_client_state(&state, &player_id);
        let client_keep = &client_state.map.hexes[&keep_coord.key()].enemies[0];
        let client_tower = &client_state.map.hexes[&tower_coord.key()].enemies[0];
        assert!(!client_keep.is_revealed && client_keep.token_id.is_none());
        assert!(!client_tower.is_revealed && client_tower.token_id.is_none());

        // 4. end_round() transitions to Round 2 Day: reveals face-down ruins and offers all 6 Day tactics.
        end_round(&mut state);
        assert_eq!(state.round, 2);
        assert_eq!(state.time_of_day, TimeOfDay::Day);
        assert_eq!(state.available_tactics, expected_day_tactics);
        for key in &ruins_keys {
            assert!(
                state.map.hexes[key].ruins_token.as_ref().unwrap().is_revealed,
                "Round 2 Day dawn transition must reveal face-down AncientRuins tokens"
            );
        }
        assert!(state.removed_tactics.contains(&player_tactic_id));
        assert!(state.removed_tactics.contains(&dummy_tactic));

        // Round 3 returns to Night with the 2 Round 1 Night tactics removed (4 remaining).
        end_round(&mut state);
        assert_eq!(state.round, 3);
        assert_eq!(state.time_of_day, TimeOfDay::Night);
        assert_eq!(state.available_tactics.len(), 4);
        assert!(!state.available_tactics.contains(&player_tactic_id));
        assert!(!state.available_tactics.contains(&dummy_tactic));
    }

    fn apply_solo_action(
        state: &mut GameState,
        undo: &mut crate::undo::UndoStack,
        action: &mk_types::legal_action::LegalAction,
    ) -> crate::action_pipeline::ApplyResult {
        let epoch = state.action_epoch;
        crate::action_pipeline::apply_legal_action(state, undo, 0, action, epoch).unwrap()
    }

    #[test]
    fn darkness_is_coming_final_round_and_scenario_end_skip_darkness_check_and_preserve_rng() {
        use mk_types::events::GameEvent;
        use mk_types::legal_action::LegalAction;

        // 1. Reaching total_rounds (round == total_rounds) ends the game with zero DarknessCheck
        //    events and exact unchanged state.rng.
        let mut cfg = mk_data::scenarios::solo_conquest();
        cfg.day_night_sequence = DayNightSequence::DarknessIsComing;
        let mut state = crate::setup::create_solo_game_with_scenario(
            42,
            Hero::Arythea,
            cfg.clone(),
            mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
        );
        state.round = state.scenario_config.total_rounds;
        state.round_phase = RoundPhase::PlayerTurns;
        state.players[0].hand.clear();
        state.players[0].deck.clear();
        state.end_of_round_announced_by = Some(state.players[0].id.clone());
        state.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        let rng_before = state.rng;
        let mut undo = crate::undo::UndoStack::new();
        let res = apply_solo_action(&mut state, &mut undo, &LegalAction::EndTurn);
        assert!(res.game_ended);
        assert!(state.game_ended);
        assert!(!state.darkness_fallen);
        assert_eq!(
            state.rng, rng_before,
            "Final round transition must not roll Darkness Check dice or mutate RNG"
        );
        assert_eq!(
            res.events
                .iter()
                .filter(|e| matches!(e, GameEvent::DarknessCheck { .. }))
                .count(),
            0,
            "Final round transition must emit zero DarknessCheck events"
        );

        // 2. Round end during scenario_end_triggered final turns also skips Darkness Check and preserves RNG.
        let mut final_turns_state = crate::setup::create_solo_game_with_scenario(
            42,
            Hero::Arythea,
            cfg,
            mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
        );
        final_turns_state.round = 1;
        final_turns_state.scenario_end_triggered = true;
        final_turns_state.final_turns_remaining = Some(2);
        final_turns_state.round_phase = RoundPhase::PlayerTurns;
        final_turns_state.players[0].hand.clear();
        final_turns_state.players[0].deck.clear();
        final_turns_state.end_of_round_announced_by = Some(final_turns_state.players[0].id.clone());
        final_turns_state.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        let final_turns_rng_before = final_turns_state.rng;
        let mut final_turns_undo = crate::undo::UndoStack::new();
        let final_turns_res = apply_solo_action(
            &mut final_turns_state,
            &mut final_turns_undo,
            &LegalAction::EndTurn,
        );
        assert!(final_turns_res.game_ended);
        assert!(final_turns_state.game_ended);
        assert!(!final_turns_state.darkness_fallen);
        assert_eq!(
            final_turns_state.rng, final_turns_rng_before,
            "scenario_end_triggered round end must not roll Darkness Check dice or mutate RNG"
        );
        assert_eq!(
            final_turns_res
                .events
                .iter()
                .filter(|e| matches!(e, GameEvent::DarknessCheck { .. }))
                .count(),
            0,
            "scenario_end_triggered round end must emit zero DarknessCheck events"
        );
    }

    #[test]
    fn darkness_is_coming_case_a_four_day_rounds_rng_order_and_tactic_recycling() {
        use mk_data::tactics::DAY_TACTIC_IDS;
        use mk_types::events::GameEvent;
        use mk_types::legal_action::LegalAction;

        let mut cfg = mk_data::scenarios::solo_conquest();
        cfg.day_night_sequence = DayNightSequence::DarknessIsComing;
        assert_eq!(cfg.total_rounds, 6);

        // Find a deterministic seed where 3 consecutive round transitions (Rounds 1->2->3->4)
        // roll no Black dice after tactic selection so Round 4 stays Day and recycles Day tactics.
        let seed = (1..=500u32)
            .find(|&candidate| {
                let mut probe = crate::setup::create_solo_game_with_scenario(
                    candidate,
                    Hero::Arythea,
                    cfg.clone(),
                    mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
                );
                let mut probe_undo = crate::undo::UndoStack::new();
                for _ in 0..3 {
                    let tactic = probe.available_tactics[0].clone();
                    apply_solo_action(
                        &mut probe,
                        &mut probe_undo,
                        &LegalAction::SelectTactic { tactic_id: tactic },
                    );
                    probe.round_phase = RoundPhase::PlayerTurns;
                    probe.players[0].pending.active = None;
                    probe.players[0].hand.clear();
                    probe.players[0].deck.clear();
                    probe.end_of_round_announced_by = Some(probe.players[0].id.clone());
                    probe.players[0]
                        .flags
                        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
                    let res = apply_solo_action(&mut probe, &mut probe_undo, &LegalAction::EndTurn);
                    if !res.events.iter().any(|e| {
                        matches!(
                            e,
                            GameEvent::DarknessCheck {
                                darkness_fallen: false,
                                ..
                            }
                        )
                    }) {
                        return false;
                    }
                }
                true
            })
            .expect("must find a seed with 3 consecutive non-black Darkness Checks");

        let mut state = crate::setup::create_solo_game_with_scenario(
            seed,
            Hero::Arythea,
            cfg,
            mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
        );
        let mut undo = crate::undo::UndoStack::new();
        let expected_day_tactics: Vec<TacticId> =
            DAY_TACTIC_IDS.iter().map(|&s| TacticId::from(s)).collect();

        assert_eq!(state.round, 1);
        assert_eq!(state.time_of_day, TimeOfDay::Day);
        assert!(!state.darkness_fallen);
        assert_eq!(state.available_tactics, expected_day_tactics);

        for expected_ended_round in 1..=3u32 {
            // Pick a Day tactic (dummy also consumes a second Day tactic).
            let tactic = state.available_tactics[0].clone();
            apply_solo_action(
                &mut state,
                &mut undo,
                &LegalAction::SelectTactic { tactic_id: tactic },
            );
            state.round_phase = RoundPhase::PlayerTurns;
            state.players[0].pending.active = None;

            // Make a reversible save before EndTurn to verify EndTurn clears undo history.
            undo.save(&state);
            assert!(undo.can_undo());

            state.players[0].hand.clear();
            state.players[0].deck.clear();
            state.end_of_round_announced_by = Some(state.players[0].id.clone());
            state.players[0]
                .flags
                .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);

            // Capture RNG right before EndTurn to assert exact 2-die -> create_mana_source ordering.
            let mut expected_rng = state.rng;
            let expected_die_1 = ManaColor::roll(&mut expected_rng);
            let expected_die_2 = ManaColor::roll(&mut expected_rng);
            assert_ne!(expected_die_1, ManaColor::Black);
            assert_ne!(expected_die_2, ManaColor::Black);
            let expected_source = create_mana_source(
                1,
                state.scenario_config.extra_source_dice,
                TimeOfDay::Day,
                false,
                &mut expected_rng,
            );

            let res = apply_solo_action(&mut state, &mut undo, &LegalAction::EndTurn);

            assert!(!undo.can_undo(), "EndTurn round transition must set undo checkpoint");
            assert!(!state.darkness_fallen);
            assert_eq!(state.round, expected_ended_round + 1);
            assert_eq!(state.time_of_day, TimeOfDay::Day);
            assert_eq!(
                state.source.dice, expected_source.dice,
                "Round {expected_ended_round} -> {} must roll 2 Darkness Check dice before create_mana_source",
                expected_ended_round + 1
            );

            // Verify exact event count and ordering: RoundEnded -> DarknessCheck(false) -> TurnStarted(Day).
            assert_eq!(
                res.events
                    .iter()
                    .filter(|e| matches!(e, GameEvent::DarknessCheck { .. }))
                    .count(),
                1,
                "Round {expected_ended_round} Day transition must emit exactly one DarknessCheck event"
            );
            let round_ended_pos = res
                .events
                .iter()
                .position(|e| matches!(e, GameEvent::RoundEnded { round } if *round == expected_ended_round))
                .expect("must emit RoundEnded");
            let darkness_pos = res
                .events
                .iter()
                .position(|e| {
                    matches!(
                        e,
                        GameEvent::DarknessCheck {
                            round,
                            die_1,
                            die_2,
                            darkness_fallen: false,
                        } if *round == expected_ended_round
                            && *die_1 == expected_die_1
                            && *die_2 == expected_die_2
                    )
                })
                .expect("must emit DarknessCheck with matching dice and darkness_fallen=false");
            let turn_started_pos = res
                .events
                .iter()
                .position(|e| {
                    matches!(
                        e,
                        GameEvent::TurnStarted {
                            round,
                            time_of_day: TimeOfDay::Day,
                            ..
                        } if *round == expected_ended_round + 1
                    )
                })
                .expect("must emit TurnStarted for next Day round");
            assert!(round_ended_pos < darkness_pos && darkness_pos < turn_started_pos);
        }

        // After 3 Day rounds (6 Day tactics consumed by player + dummy), Round 4 recycles all 6 Day tactics.
        assert_eq!(state.round, 4);
        assert_eq!(state.time_of_day, TimeOfDay::Day);
        assert_eq!(
            state.available_tactics, expected_day_tactics,
            "Round 4 Day must recycle exhausted Day tactics under TacticRemovalMode::AllUsed"
        );
    }

    #[test]
    fn darkness_is_coming_case_b_nightfall_eternal_night_and_night_tactic_recycling() {
        use mk_data::tactics::NIGHT_TACTIC_IDS;
        use mk_types::events::GameEvent;
        use mk_types::legal_action::LegalAction;

        let mut cfg = mk_data::scenarios::solo_conquest();
        cfg.day_night_sequence = DayNightSequence::DarknessIsComing;

        // Find a seed where Round 1's end-of-round Darkness Check (after tactic selection)
        // rolls at least one Black die AND Round 2's Mana Source contains at least one Gold die
        // (so we directly prove Gold is depleted under Night rules instead of Black).
        let seed = (1..=500u32)
            .find(|&candidate| {
                let mut probe = crate::setup::create_solo_game_with_scenario(
                    candidate,
                    Hero::Arythea,
                    cfg.clone(),
                    mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
                );
                let mut probe_undo = crate::undo::UndoStack::new();
                let tactic = probe.available_tactics[0].clone();
                apply_solo_action(
                    &mut probe,
                    &mut probe_undo,
                    &LegalAction::SelectTactic { tactic_id: tactic },
                );
                probe.round_phase = RoundPhase::PlayerTurns;
                probe.players[0].pending.active = None;
                probe.players[0].hand.clear();
                probe.players[0].deck.clear();
                probe.end_of_round_announced_by = Some(probe.players[0].id.clone());
                probe.players[0]
                    .flags
                    .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
                let res = apply_solo_action(&mut probe, &mut probe_undo, &LegalAction::EndTurn);
                res.events.iter().any(|e| {
                    matches!(
                        e,
                        GameEvent::DarknessCheck {
                            darkness_fallen: true,
                            ..
                        }
                    )
                }) && probe.source.dice.iter().any(|d| d.color == ManaColor::Gold)
            })
            .expect("must find a seed where Darkness falls at end of Round 1 with a Gold Source die");

        let mut state = crate::setup::create_solo_game_with_scenario(
            seed,
            Hero::Arythea,
            cfg,
            mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
        );
        let mut undo = crate::undo::UndoStack::new();
        let expected_night_tactics: Vec<TacticId> =
            NIGHT_TACTIC_IDS.iter().map(|&s| TacticId::from(s)).collect();

        // Round 1 starts at Day.
        assert_eq!(state.round, 1);
        assert_eq!(state.time_of_day, TimeOfDay::Day);
        assert!(!state.darkness_fallen);

        let r1_tactic = state.available_tactics[0].clone();
        apply_solo_action(
            &mut state,
            &mut undo,
            &LegalAction::SelectTactic {
                tactic_id: r1_tactic,
            },
        );
        state.round_phase = RoundPhase::PlayerTurns;
        state.players[0].pending.active = None;
        state.players[0].hand.clear();
        state.players[0].deck.clear();
        state.end_of_round_announced_by = Some(state.players[0].id.clone());
        state.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);

        undo.save(&state);
        assert!(undo.can_undo());

        // Predict exact RNG sequence: 2 Darkness Check dice -> create_mana_source(Night).
        let mut expected_r1_rng = state.rng;
        let expected_die_1 = ManaColor::roll(&mut expected_r1_rng);
        let expected_die_2 = ManaColor::roll(&mut expected_r1_rng);
        assert!(
            expected_die_1 == ManaColor::Black || expected_die_2 == ManaColor::Black,
            "at least one die must be Black"
        );
        let expected_r2_source = create_mana_source(
            1,
            state.scenario_config.extra_source_dice,
            TimeOfDay::Night,
            false,
            &mut expected_r1_rng,
        );

        let r1_end = apply_solo_action(&mut state, &mut undo, &LegalAction::EndTurn);

        assert!(!undo.can_undo(), "EndTurn nightfall transition must set undo checkpoint");
        assert!(state.darkness_fallen);
        assert_eq!(state.round, 2);
        assert_eq!(state.time_of_day, TimeOfDay::Night);
        assert_eq!(state.available_tactics, expected_night_tactics);
        assert_eq!(state.source.dice, expected_r2_source.dice);

        // Verify Round 2 Mana Source uses Night depletion rules (Gold depleted, Black active).
        assert!(state.source.dice.iter().any(|d| d.color == ManaColor::Gold));
        for die in &state.source.dice {
            match die.color {
                ManaColor::Gold => assert!(die.is_depleted, "Gold must be depleted at Night"),
                ManaColor::Black => assert!(!die.is_depleted, "Black must be active at Night"),
                _ => assert!(!die.is_depleted),
            }
        }

        // Verify exact event count and ordering: RoundEnded(1) -> DarknessCheck(1, true) -> TurnStarted(2, Night).
        assert_eq!(
            r1_end
                .events
                .iter()
                .filter(|e| matches!(e, GameEvent::DarknessCheck { .. }))
                .count(),
            1,
            "Round 1 nightfall transition must emit exactly one DarknessCheck event"
        );
        let round_ended_pos = r1_end
            .events
            .iter()
            .position(|e| matches!(e, GameEvent::RoundEnded { round: 1 }))
            .expect("must emit RoundEnded(1)");
        let darkness_pos = r1_end
            .events
            .iter()
            .position(|e| {
                matches!(
                    e,
                    GameEvent::DarknessCheck {
                        round: 1,
                        die_1,
                        die_2,
                        darkness_fallen: true,
                    } if *die_1 == expected_die_1 && *die_2 == expected_die_2
                )
            })
            .expect("must emit DarknessCheck(1, darkness_fallen=true)");
        let turn_started_pos = r1_end
            .events
            .iter()
            .position(|e| {
                matches!(
                    e,
                    GameEvent::TurnStarted {
                        round: 2,
                        time_of_day: TimeOfDay::Night,
                        ..
                    }
                )
            })
            .expect("must emit TurnStarted(2, Night)");
        assert!(round_ended_pos < darkness_pos && darkness_pos < turn_started_pos);

        // Rounds 2 -> 3 -> 4 -> 5 -> 6: zero DarknessCheck events, RNG skips darkness-check rolls,
        // permanent Night persists, and Round 5 recycles Night tactics after 3 Night rounds (6 used).
        for ended_round in 2..=5u32 {
            let tactic = state.available_tactics[0].clone();
            apply_solo_action(
                &mut state,
                &mut undo,
                &LegalAction::SelectTactic { tactic_id: tactic },
            );
            state.round_phase = RoundPhase::PlayerTurns;
            state.players[0].pending.active = None;
            state.players[0].hand.clear();
            state.players[0].deck.clear();
            state.end_of_round_announced_by = Some(state.players[0].id.clone());
            state.players[0]
                .flags
                .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);

            // Because darkness_fallen is already true, RNG goes straight to create_mana_source(Night)
            // and must match an identical AllNight control state across the full EndTurn transition.
            let mut expected_night_rng = state.rng;
            let expected_night_source = create_mana_source(
                1,
                state.scenario_config.extra_source_dice,
                TimeOfDay::Night,
                false,
                &mut expected_night_rng,
            );
            let mut control_state = state.clone();
            control_state.scenario_config.day_night_sequence = DayNightSequence::AllNight;
            let mut control_undo = crate::undo::UndoStack::new();
            apply_solo_action(&mut control_state, &mut control_undo, &LegalAction::EndTurn);

            let res = apply_solo_action(&mut state, &mut undo, &LegalAction::EndTurn);

            assert_eq!(
                res.events
                    .iter()
                    .filter(|e| matches!(e, GameEvent::DarknessCheck { .. }))
                    .count(),
                0,
                "Round {ended_round} after nightfall must emit zero DarknessCheck events"
            );
            assert!(state.darkness_fallen);
            assert_eq!(state.round, ended_round + 1);
            assert_eq!(state.time_of_day, TimeOfDay::Night);
            assert_eq!(
                state.source.dice, expected_night_source.dice,
                "Round {ended_round} after nightfall must skip Darkness Check dice rolls"
            );
            assert_eq!(
                state.rng, control_state.rng,
                "Round {ended_round} after nightfall must match AllNight RNG state exactly"
            );

            if ended_round == 4 {
                // Rounds 2, 3, 4 exhausted all 6 Night tactics (player + dummy each round) -> Round 5 recycles all 6.
                assert_eq!(
                    state.available_tactics, expected_night_tactics,
                    "Round 5 Eternal Night must recycle exhausted Night tactics under TacticRemovalMode::AllUsed"
                );
            }
        }
    }

    #[test]
    fn concede_game_2p_overrides_zero_zero_tie_and_higher_score_conceder() {
        let mut state = crate::setup::create_multiplayer_game(
            42,
            &[Hero::Arythea, Hero::Tovak],
            mk_data::scenarios::conquer_and_hold_2p(),
            mk_data::scenarios::SCENARIO_CONQUER_AND_HOLD_2P,
        );
        let mut undo = crate::undo::UndoStack::new();
        undo.save(&state);
        state.players[0].pending.active = Some(ActivePending::PlunderDecision);
        state.pending_cooperative_assault = Some(CooperativeAssaultProposal {
            target: Default::default(),
            proposer_idx: 0,
            hex_coord: mk_types::hex::HexCoord::new(0, 0),
            invited_player_idxs: vec![1],
            distribution: vec![(0, 1), (1, 1)],
            accepted_player_idxs: vec![],
        });
        let epoch_before = state.action_epoch;

        assert!(can_concede(&state, 0).is_ok());
        assert!(can_concede(&state, 1).is_ok());
        let client_p0 = crate::client_state::to_client_state(&state, &PlayerId::from("player_0"));
        assert!(client_p0.concede_allowed);

        // Give conceding player higher fame so even a leading conceder loses.
        const CONCEDE_WINNER_ID: &str = "player_1";
        state.players[0].fame = 10;
        let events = concede_game(&mut state, &mut undo, 0).expect("concede should succeed");
        assert_eq!(events.len(), 1);
        assert!(matches!(
            &events[0],
            GameEvent::GameEnded { reason, winning_player_id }
                if reason == GAME_ENDED_REASON_CONCEDED
                    && winning_player_id.as_ref() == Some(&PlayerId::from(CONCEDE_WINNER_ID))
        ));
        assert!(state.game_ended);
        assert_eq!(state.phase, GamePhase::End);
        assert_eq!(state.final_turns_remaining, Some(0));
        assert_eq!(state.winning_player_id, Some(PlayerId::from("player_1")));
        assert_eq!(state.action_epoch, epoch_before + 1);
        assert!(!undo.can_undo());
        assert!(state.pending_cooperative_assault.is_none());
        assert!(state.pending_cooperative_assault_end_turn.is_none());
        assert!(state.players[0].pending.active.is_none());

        let score = state.final_score_result.as_ref().expect("final score set");
        assert!(!score.is_tied);
        assert_eq!(score.conceded_by_player_id.as_deref(), Some("player_0"));

        let client_after = crate::client_state::to_client_state(&state, &PlayerId::from("player_0"));
        assert!(!client_after.concede_allowed);
        assert_eq!(
            concede_game(&mut state, &mut undo, 1),
            Err(ConcedeError::GameAlreadyEnded)
        );
    }

    #[test]
    fn concede_game_0_0_tie_sets_winner_and_clears_is_tied() {
        let mut state = crate::setup::create_multiplayer_game(
            7,
            &[Hero::Arythea, Hero::Tovak],
            mk_data::scenarios::full_conquest_2p(),
            mk_data::scenarios::SCENARIO_FULL_CONQUEST_2P,
        );
        let mut undo = crate::undo::UndoStack::new();
        assert_eq!(state.players[0].fame, 0);
        assert_eq!(state.players[1].fame, 0);

        const CONCEDE_WINNER_ID: &str = "player_1";
        let events = concede_game(&mut state, &mut undo, 0).expect("0-0 concede succeeds");
        assert!(matches!(
            events.as_slice(),
            [GameEvent::GameEnded { reason, winning_player_id }]
                if reason == GAME_ENDED_REASON_CONCEDED
                    && winning_player_id.as_ref() == Some(&PlayerId::from(CONCEDE_WINNER_ID))
        ));
        assert_eq!(state.winning_player_id, Some(PlayerId::from("player_1")));
        let score = state.final_score_result.as_ref().unwrap();
        assert!(!score.is_tied);
        assert_eq!(score.conceded_by_player_id.as_deref(), Some("player_0"));
    }

    #[test]
    fn concede_game_rejects_combat_solo_non_concedable_and_invalid_states() {
        // Non-concedable 2p scenario (first_reconnaissance_2p)
        let mut non_concedable = crate::setup::create_multiplayer_game(
            1,
            &[Hero::Arythea, Hero::Tovak],
            mk_data::scenarios::first_reconnaissance_2p(),
            mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE_2P,
        );
        let mut undo = crate::undo::UndoStack::new();
        assert_eq!(
            concede_game(&mut non_concedable, &mut undo, 0),
            Err(ConcedeError::NotAllowedInScenario)
        );
        assert!(!non_concedable.game_ended);
        assert!(
            !crate::client_state::to_client_state(&non_concedable, &PlayerId::from("player_0"))
                .concede_allowed
        );

        // Solo game
        let mut solo = crate::setup::create_solo_game_with_scenario(
            1,
            Hero::Arythea,
            mk_data::scenarios::solo_conquest(),
            mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
        );
        assert_eq!(
            can_concede(&solo, 0),
            Err(ConcedeError::NotAllowedInScenario)
        );
        solo.scenario_config.allows_concede = true;
        assert_eq!(can_concede(&solo, 0), Err(ConcedeError::RequiresTwoSides));

        // 3p game with allows_concede forced true hits RequiresTwoSides seam
        let mut three_p = crate::setup::create_multiplayer_game(
            1,
            &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
            mk_data::scenarios::conquer_and_hold_3p(),
            mk_data::scenarios::SCENARIO_CONQUER_AND_HOLD_3P,
        );
        assert_eq!(
            can_concede(&three_p, 0),
            Err(ConcedeError::NotAllowedInScenario)
        );
        three_p.scenario_config.allows_concede = true;
        assert_eq!(can_concede(&three_p, 0), Err(ConcedeError::RequiresTwoSides));

        // Active combat, wrong phase, invalid player index
        let mut two_p = crate::setup::create_multiplayer_game(
            1,
            &[Hero::Arythea, Hero::Tovak],
            mk_data::scenarios::blitz_conquest_2p(),
            mk_data::scenarios::SCENARIO_BLITZ_CONQUEST_2P,
        );
        let epoch_before = two_p.action_epoch;
        assert_eq!(can_concede(&two_p, 2), Err(ConcedeError::InvalidPlayer));

        let token = EnemyTokenId::from(format!("{}_1", mk_data::enemies::ENEMY_PROWLERS));
        crate::combat::execute_enter_combat(
            &mut two_p,
            0,
            &[token],
            false,
            None,
            Default::default(),
        )
        .expect("enter combat");
        assert_eq!(
            concede_game(&mut two_p, &mut undo, 0),
            Err(ConcedeError::InCombat)
        );
        assert!(!two_p.game_ended);
        assert_eq!(two_p.action_epoch, epoch_before);
        assert!(
            !crate::client_state::to_client_state(&two_p, &PlayerId::from("player_0"))
                .concede_allowed
        );

        two_p.combat = None;
        two_p.phase = GamePhase::End;
        assert_eq!(can_concede(&two_p, 0), Err(ConcedeError::GameAlreadyEnded));
    }

    fn seed_for_mana_die(target: ManaColor) -> u32 {
        (0..10_000)
            .find(|&seed| ManaColor::roll(&mut mk_types::rng::RngState::new(seed)) == target)
            .expect("seed must produce target mana die color")
    }

    fn queue_defeated_hex(
        state: &mut GameState,
        coord: HexCoord,
        slot: RampagingEnemyType,
    ) {
        let mut slots = ArrayVec::new();
        slots.push(slot);
        state.map.hexes.entry(coord.key()).or_insert_with(|| HexState {
            coord,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: None,
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        });
        let hex = state.map.hexes.get_mut(&coord.key()).unwrap();
        hex.enemies.clear();
        hex.rampaging_enemies.clear();
        state.map.defeated_rampaging_hexes.insert(coord.key(), slots);
    }

    #[test]
    fn rampage_respawn_day_and_night_die_color_matrix() {
        let target = HexCoord::new(1, -1);

        // Base Rampage at end of Day: Red/Green spawn 1 primary, Gold spawns primary+Brown, cold spawns 0.
        for (color, expect_primary, expect_brown) in [
            (ManaColor::Red, true, false),
            (ManaColor::Green, true, false),
            (ManaColor::Gold, true, true),
            (ManaColor::White, false, false),
            (ManaColor::Blue, false, false),
            (ManaColor::Black, false, false),
        ] {
            let mut state = setup_playing_game(vec![mk_data::cards::CARD_MARCH]);
            state.scenario_config.rampage_variant = RampageVariant::Rampage;
            state.time_of_day = TimeOfDay::Day;
            state.round = 1;
            queue_defeated_hex(&mut state, target, RampagingEnemyType::OrcMarauder);
            state.rng = mk_types::rng::RngState::new(seed_for_mana_die(color));

            end_round(&mut state);
            assert_eq!(state.time_of_day, TimeOfDay::Night);

            let hex = state.map.hexes.get(&target.key()).unwrap();
            let expected_len = usize::from(expect_primary) + usize::from(expect_brown);
            assert_eq!(hex.enemies.len(), expected_len, "Day roll {color:?}");
            if expect_primary {
                assert_eq!(hex.enemies[0].color, EnemyColor::Green);
                assert!(hex.enemies[0].is_revealed);
                assert_eq!(hex.rampaging_enemies.as_slice(), &[RampagingEnemyType::OrcMarauder]);
                assert!(!state.map.defeated_rampaging_hexes.contains_key(&target.key()));
            } else {
                assert!(hex.rampaging_enemies.is_empty());
                assert!(state.map.defeated_rampaging_hexes.contains_key(&target.key()));
            }
            if expect_brown {
                assert_eq!(hex.enemies[1].color, EnemyColor::Brown);
                assert!(hex.enemies[1].is_revealed);
            }
        }

        // Base Rampage at end of Night: White/Blue spawn 1 primary, Black spawns primary+Brown, warm spawns 0.
        for (color, expect_primary, expect_brown) in [
            (ManaColor::White, true, false),
            (ManaColor::Blue, true, false),
            (ManaColor::Black, true, true),
            (ManaColor::Red, false, false),
            (ManaColor::Green, false, false),
            (ManaColor::Gold, false, false),
        ] {
            let mut state = setup_playing_game(vec![mk_data::cards::CARD_MARCH]);
            state.scenario_config.rampage_variant = RampageVariant::Rampage;
            state.time_of_day = TimeOfDay::Night;
            state.round = 2;
            state.scenario_config.total_rounds = 4;
            queue_defeated_hex(&mut state, target, RampagingEnemyType::Draconum);
            state.rng = mk_types::rng::RngState::new(seed_for_mana_die(color));

            end_round(&mut state);
            assert_eq!(state.time_of_day, TimeOfDay::Day);

            let hex = state.map.hexes.get(&target.key()).unwrap();
            let expected_len = usize::from(expect_primary) + usize::from(expect_brown);
            assert_eq!(hex.enemies.len(), expected_len, "Night roll {color:?}");
            if expect_primary {
                assert_eq!(hex.enemies[0].color, EnemyColor::Red);
                assert!(!state.map.defeated_rampaging_hexes.contains_key(&target.key()));
            } else {
                assert!(state.map.defeated_rampaging_hexes.contains_key(&target.key()));
            }
            if expect_brown {
                assert_eq!(hex.enemies[1].color, EnemyColor::Brown);
            }
        }
    }

    #[test]
    fn more_rampage_always_spawns_primary_and_adds_brown_on_matching_time_colors() {
        let target = HexCoord::new(1, -1);

        for (ended_time, color, expect_brown) in [
            (TimeOfDay::Day, ManaColor::Red, true),
            (TimeOfDay::Day, ManaColor::Green, true),
            (TimeOfDay::Day, ManaColor::Gold, true),
            (TimeOfDay::Day, ManaColor::Blue, false),
            (TimeOfDay::Night, ManaColor::White, true),
            (TimeOfDay::Night, ManaColor::Blue, true),
            (TimeOfDay::Night, ManaColor::Black, true),
            (TimeOfDay::Night, ManaColor::Red, false),
        ] {
            let mut state = setup_playing_game(vec![mk_data::cards::CARD_MARCH]);
            state.scenario_config.rampage_variant = RampageVariant::MoreRampage;
            state.scenario_config.total_rounds = 4;
            state.time_of_day = ended_time;
            state.round = if ended_time == TimeOfDay::Day { 1 } else { 2 };
            queue_defeated_hex(&mut state, target, RampagingEnemyType::OrcMarauder);
            state.rng = mk_types::rng::RngState::new(seed_for_mana_die(color));

            end_round(&mut state);

            let hex = state.map.hexes.get(&target.key()).unwrap();
            assert_eq!(
                hex.enemies.len(),
                1 + usize::from(expect_brown),
                "{ended_time:?} roll {color:?}"
            );
            assert_eq!(hex.enemies[0].color, EnemyColor::Green);
            if expect_brown {
                assert_eq!(hex.enemies[1].color, EnemyColor::Brown);
            }
            assert!(!state.map.defeated_rampaging_hexes.contains_key(&target.key()));
        }
    }

    #[test]
    fn rampage_respawn_persists_across_rounds_skips_final_round_and_handles_occupied_and_player_hexes() {
        let target = HexCoord::new(1, -1);

        // Cold roll at end of Day 1 keeps hex queued; cold roll at end of Night 1 respawns and removes.
        let mut state = setup_playing_game(vec![mk_data::cards::CARD_MARCH]);
        state.scenario_config.rampage_variant = RampageVariant::Rampage;
        state.scenario_config.total_rounds = 4;
        state.round = 1;
        state.time_of_day = TimeOfDay::Day;
        queue_defeated_hex(&mut state, target, RampagingEnemyType::OrcMarauder);
        state.rng = mk_types::rng::RngState::new(seed_for_mana_die(ManaColor::Blue));
        end_round(&mut state);
        assert!(state.map.defeated_rampaging_hexes.contains_key(&target.key()));
        assert!(state.map.hexes.get(&target.key()).unwrap().enemies.is_empty());

        // Player standing on cleared hex when enemy respawns can still move away normally.
        state.players[0].position = Some(target);
        state.rng = mk_types::rng::RngState::new(seed_for_mana_die(ManaColor::Blue));
        end_round(&mut state);
        assert!(!state.map.defeated_rampaging_hexes.contains_key(&target.key()));
        assert_eq!(state.map.hexes.get(&target.key()).unwrap().enemies.len(), 1);
        let exit_result = crate::movement::evaluate_move_entry(&state, 0, HexCoord::new(0, 0));
        assert!(exit_result.cost.is_some());
        assert_eq!(exit_result.block_reason, None);
        assert!(
            crate::movement::find_provoked_rampaging_enemies(
                &state,
                0,
                target,
                HexCoord::new(0, 0),
            )
            .is_empty()
        );

        // Final-round limit and final_turns_remaining skip respawn and consume 0 RNG.
        for trigger_final_turns in [false, true] {
            let mut ending = setup_playing_game(vec![mk_data::cards::CARD_MARCH]);
            ending.scenario_config.rampage_variant = RampageVariant::MoreRampage;
            ending.scenario_config.total_rounds = 4;
            ending.time_of_day = TimeOfDay::Day;
            if trigger_final_turns {
                ending.round = 1;
                ending.scenario_end_triggered = true;
                ending.final_turns_remaining = Some(1);
            } else {
                ending.round = 4;
            }
            queue_defeated_hex(&mut ending, target, RampagingEnemyType::Draconum);
            let rng_before = ending.rng.clone();

            end_round(&mut ending);
            assert!(ending.game_ended);
            assert_eq!(ending.rng, rng_before);
            assert!(ending.map.hexes.get(&target.key()).unwrap().enemies.is_empty());
        }

        // Already-occupied hex is dropped from queue with 0 RNG consumed.
        let mut occupied = setup_playing_game(vec![mk_data::cards::CARD_MARCH]);
        occupied.scenario_config.rampage_variant = RampageVariant::MoreRampage;
        occupied.scenario_config.total_rounds = 4;
        occupied.round = 1;
        occupied.time_of_day = TimeOfDay::Day;
        queue_defeated_hex(&mut occupied, target, RampagingEnemyType::OrcMarauder);
        occupied.map.hexes.get_mut(&target.key()).unwrap().enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format!(
                "{}_99",
                mk_data::enemies::ENEMY_DIGGERS
            )),
            color: EnemyColor::Green,
            is_revealed: true,
        });
        let rng_before_occupied = occupied.rng.clone();
        respawn_rampaging_enemies(&mut occupied, TimeOfDay::Day);
        assert_eq!(occupied.rng, rng_before_occupied);
        assert!(!occupied.map.defeated_rampaging_hexes.contains_key(&target.key()));
    }

    #[test]
    fn rampage_respawn_reshuffles_discard_keeps_empty_pile_queued_and_sorts_by_numeric_qr() {
        let hex_two = HexCoord::new(2, 0);
        let hex_ten = HexCoord::new(10, 0);

        // Reshuffle discard when draw is empty.
        let mut reshuffle = setup_playing_game(vec![mk_data::cards::CARD_MARCH]);
        reshuffle.scenario_config.rampage_variant = RampageVariant::MoreRampage;
        reshuffle.enemy_tokens.green_draw.clear();
        let discarded_tok = EnemyTokenId::from(format!("{}_77", mk_data::enemies::ENEMY_DIGGERS));
        reshuffle.enemy_tokens.green_discard = vec![discarded_tok.clone()];
        queue_defeated_hex(&mut reshuffle, hex_two, RampagingEnemyType::OrcMarauder);
        reshuffle.rng = mk_types::rng::RngState::new(seed_for_mana_die(ManaColor::Blue));
        respawn_rampaging_enemies(&mut reshuffle, TimeOfDay::Day);
        assert_eq!(reshuffle.map.hexes.get(&hex_two.key()).unwrap().enemies[0].token_id, discarded_tok);
        assert!(reshuffle.enemy_tokens.green_discard.is_empty());

        // Completely empty piles keep hex queued without restoring rampaging slot.
        let mut empty = setup_playing_game(vec![mk_data::cards::CARD_MARCH]);
        empty.scenario_config.rampage_variant = RampageVariant::MoreRampage;
        empty.enemy_tokens.green_draw.clear();
        empty.enemy_tokens.green_discard.clear();
        empty.enemy_tokens.brown_draw.clear();
        empty.enemy_tokens.brown_discard.clear();
        queue_defeated_hex(&mut empty, hex_two, RampagingEnemyType::OrcMarauder);
        respawn_rampaging_enemies(&mut empty, TimeOfDay::Day);
        assert!(empty.map.defeated_rampaging_hexes.contains_key(&hex_two.key()));
        assert!(empty.map.hexes.get(&hex_two.key()).unwrap().enemies.is_empty());
        assert!(empty.map.hexes.get(&hex_two.key()).unwrap().rampaging_enemies.is_empty());

        // Numeric (q, r) ordering rolls (2, 0) before (10, 0), NOT lexicographical "10,0" before "2,0".
        // Both hexes share green_draw so swapping order swaps which token each hex receives.
        let mut ordered = setup_playing_game(vec![mk_data::cards::CARD_MARCH]);
        ordered.scenario_config.rampage_variant = RampageVariant::MoreRampage;
        queue_defeated_hex(&mut ordered, hex_ten, RampagingEnemyType::OrcMarauder);
        queue_defeated_hex(&mut ordered, hex_two, RampagingEnemyType::OrcMarauder);
        let first_tok = ordered.enemy_tokens.green_draw[0].clone();
        let second_tok = ordered.enemy_tokens.green_draw[1].clone();
        // Blue at Day end adds no Brown token, so RNG advances identically by two die rolls.
        let seed = seed_for_mana_die(ManaColor::Blue);
        ordered.rng = mk_types::rng::RngState::new(seed);
        let mut mirror_rng = mk_types::rng::RngState::new(seed);
        let _ = ManaColor::roll(&mut mirror_rng);
        let _ = ManaColor::roll(&mut mirror_rng);
        respawn_rampaging_enemies(&mut ordered, TimeOfDay::Day);
        assert_eq!(ordered.map.hexes.get(&hex_two.key()).unwrap().enemies[0].token_id, first_tok);
        assert_eq!(ordered.map.hexes.get(&hex_ten.key()).unwrap().enemies[0].token_id, second_tok);
        assert_eq!(ordered.rng, mirror_rng);

        // Under base Rampage at Day end, a warm-then-cold seed must respawn (2, 0) and leave (10, 0) queued.
        let warm_then_cold_seed = (0..10_000)
            .find(|&s| {
                let mut r = mk_types::rng::RngState::new(s);
                let first = ManaColor::roll(&mut r);
                let second = ManaColor::roll(&mut r);
                matches!(first, ManaColor::Red | ManaColor::Green)
                    && matches!(second, ManaColor::White | ManaColor::Blue | ManaColor::Black)
            })
            .expect("seed must roll warm then cold");
        let mut ordered_rampage = setup_playing_game(vec![mk_data::cards::CARD_MARCH]);
        ordered_rampage.scenario_config.rampage_variant = RampageVariant::Rampage;
        queue_defeated_hex(&mut ordered_rampage, hex_ten, RampagingEnemyType::OrcMarauder);
        queue_defeated_hex(&mut ordered_rampage, hex_two, RampagingEnemyType::OrcMarauder);
        ordered_rampage.rng = mk_types::rng::RngState::new(warm_then_cold_seed);
        respawn_rampaging_enemies(&mut ordered_rampage, TimeOfDay::Day);
        assert_eq!(ordered_rampage.map.hexes.get(&hex_two.key()).unwrap().enemies.len(), 1);
        assert!(!ordered_rampage.map.defeated_rampaging_hexes.contains_key(&hex_two.key()));
        assert!(ordered_rampage.map.hexes.get(&hex_ten.key()).unwrap().enemies.is_empty());
        assert!(ordered_rampage.map.defeated_rampaging_hexes.contains_key(&hex_ten.key()));
    }

    // =========================================================================
    // Regression tests: CAND-T4 (round-transition tactics selection order)
    // =========================================================================

    #[test]
    fn tactic_selection_lowest_fame_picks_first_regardless_of_previous_tactic() {
        let config = mk_data::scenarios::first_reconnaissance_3p();
        let mut state = crate::setup::create_multiplayer_game(
            42,
            &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
            config,
            SCENARIO_FIRST_RECONNAISSANCE_3P,
        );
        state.round_phase = RoundPhase::PlayerTurns;

        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();
        let p2_id = state.players[2].id.clone();

        // p0 has highest fame (20) & earliest tactic (#1); p1 has lowest fame (5) & latest tactic (#6).
        state.players[0].fame = 20;
        state.players[0].selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
        state.players[1].fame = 5;
        state.players[1].selected_tactic = Some(TacticId::from(TACTIC_THE_RIGHT_MOMENT));
        state.players[2].fame = 12;
        state.players[2].selected_tactic = Some(TacticId::from(TACTIC_MANA_STEAL));
        state.turn_order = vec![p0_id.clone(), p2_id.clone(), p1_id.clone()];

        end_round(&mut state);

        assert_eq!(
            state.tactics_selection_order,
            vec![p1_id.clone(), p2_id, p0_id],
            "Lowest Fame must pick first (rulebook p. 4)"
        );
        assert_eq!(state.current_tactic_selector, Some(p1_id));
    }

    #[test]
    fn tactic_selection_tied_fame_breaks_by_lower_previous_round_order() {
        let config = mk_data::scenarios::full_conquest_4p();
        let mut state = crate::setup::create_multiplayer_game(
            42,
            &[Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas],
            config,
            mk_data::scenarios::SCENARIO_FULL_CONQUEST_4P,
        );
        state.round_phase = RoundPhase::PlayerTurns;

        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();
        let p2_id = state.players[2].id.clone();
        let p3_id = state.players[3].id.clone();

        // All 4 players tied at Fame 10; Round 1 order was #1 (p0), #2 (p3), #4 (p2), #6 (p1).
        for p in &mut state.players {
            p.fame = 10;
        }
        state.players[0].selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
        state.players[3].selected_tactic = Some(TacticId::from(mk_data::tactics::TACTIC_RETHINK));
        state.players[2].selected_tactic = Some(TacticId::from(TACTIC_PLANNING));
        state.players[1].selected_tactic = Some(TacticId::from(TACTIC_THE_RIGHT_MOMENT));
        state.turn_order = vec![p0_id.clone(), p3_id.clone(), p2_id.clone(), p1_id.clone()];

        end_round(&mut state);

        // Tied Fame breaks by lower/later position in previous Round Order: #6, #4, #2, #1.
        assert_eq!(
            state.tactics_selection_order,
            vec![p1_id.clone(), p2_id, p3_id, p0_id],
            "Tied Fame must pick in reverse previous Round Order (rulebook p. 4)"
        );
        assert_eq!(state.current_tactic_selector, Some(p1_id));
    }

    // =========================================================================
    // Regression tests: CAND-T5 (Solo & Competitive Keep/City/Camp hand bonus)
    // =========================================================================

    fn place_test_conquered_site(
        state: &mut GameState,
        coord: mk_types::hex::HexCoord,
        site_type: SiteType,
        owner: Option<PlayerId>,
        shields: Vec<PlayerId>,
    ) {
        state.map.hexes.insert(
            coord.key(),
            HexState {
                coord,
                terrain: Terrain::Plains,
                tile_id: TileId::StartingA,
                site: Some(Site {
                    site_type,
                    owner,
                    is_conquered: true,
                    is_burned: false,
                    is_secret: false,
                    city_color: (site_type == SiteType::City).then_some(BasicManaColor::Blue),
                    mine_color: None,
                    deep_mine_colors: None,
                }),
                rampaging_enemies: ArrayVec::new(),
                enemies: ArrayVec::new(),
                ruins_token: None,
                shield_tokens: shields,
            },
        );
    }

    #[test]
    fn solo_keep_hand_bonus_equals_total_owned_keeps_on_map() {
        let mut state = create_solo_game(42, Hero::Arythea);
        state.round_phase = RoundPhase::PlayerTurns;
        let p0_id = state.players[0].id.clone();

        let keep_near = mk_types::hex::HexCoord::new(0, 0);
        let keep_far = mk_types::hex::HexCoord::new(6, 0);
        place_test_conquered_site(
            &mut state,
            keep_near,
            SiteType::Keep,
            Some(p0_id.clone()),
            vec![p0_id.clone()],
        );
        place_test_conquered_site(
            &mut state,
            keep_far,
            SiteType::Keep,
            Some(p0_id.clone()),
            vec![p0_id.clone()],
        );

        state.players[0].position = Some(keep_near);
        state.players[0].hand_limit = 5;
        state.players[0].hand.clear();
        state.players[0].play_area.clear();
        state.players[0].discard.clear();
        state.players[0].deck = (0..12)
            .map(|_| CardId::from(mk_data::cards::CARD_MARCH))
            .collect();
        state.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);

        assert_eq!(
            count_adjacent_site_hand_bonus(&state, 0),
            2,
            "On/next to an owned Keep grants +total owned Keeps anywhere on map"
        );
        end_turn(&mut state, 0).expect("end_turn should succeed");
        assert_eq!(
            state.players[0].hand.len(),
            7,
            "Solo player with 2 owned Keeps should draw 5 + 2 = 7 cards"
        );
    }

    #[test]
    fn solo_keep_and_city_hand_bonus_uses_higher_only() {
        let mut state = create_solo_game(42, Hero::Arythea);
        state.round_phase = RoundPhase::PlayerTurns;
        let p0_id = state.players[0].id.clone();

        let keep_coord = mk_types::hex::HexCoord::new(0, 0);
        let city_coord = mk_types::hex::HexCoord::new(1, 0);
        place_test_conquered_site(
            &mut state,
            keep_coord,
            SiteType::Keep,
            Some(p0_id.clone()),
            vec![p0_id.clone()],
        );
        place_test_conquered_site(
            &mut state,
            city_coord,
            SiteType::City,
            Some(p0_id.clone()),
            vec![p0_id.clone(), p0_id.clone()],
        );

        state.players[0].position = Some(keep_coord);
        state.players[0].hand_limit = 5;
        state.players[0].hand.clear();
        state.players[0].play_area.clear();
        state.players[0].discard.clear();
        state.players[0].deck = (0..12)
            .map(|_| CardId::from(mk_data::cards::CARD_MARCH))
            .collect();
        state.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);

        // 1 owned Keep (+1) adjacent to led City (+2) -> max(1, 2) = 2 (NOT 1 + 2 = 3).
        assert_eq!(
            count_adjacent_site_hand_bonus(&state, 0),
            2,
            "Keep (+1) + led City (+2) must use higher bonus only (rulebook p. 10)"
        );
        end_turn(&mut state, 0).expect("end_turn should succeed");
        assert_eq!(
            state.players[0].hand.len(),
            7,
            "Solo player on 1 Keep next to led City must draw 5 + max(1, 2) = 7"
        );
    }

    #[test]
    fn competitive_two_adjacent_cities_uses_max_not_sum() {
        let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        state.round_phase = RoundPhase::PlayerTurns;
        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();

        let center = mk_types::hex::HexCoord::new(0, 0);
        let city_a = mk_types::hex::HexCoord::new(1, 0);
        let city_b = mk_types::hex::HexCoord::new(-1, 0);
        // city_a: p0 is leader (+2); city_b: p0 has shield but p1 leads (+1)
        place_test_conquered_site(
            &mut state,
            city_a,
            SiteType::City,
            Some(p0_id.clone()),
            vec![p0_id.clone(), p0_id.clone()],
        );
        place_test_conquered_site(
            &mut state,
            city_b,
            SiteType::City,
            Some(p1_id.clone()),
            vec![p1_id.clone(), p1_id, p0_id],
        );

        state.players[0].position = Some(center);
        assert_eq!(
            count_adjacent_site_hand_bonus(&state, 0),
            2,
            "Adjacent to two conquered Cities must take max(2, 1) = 2, not sum"
        );
    }

    #[test]
    fn competitive_volkare_camp_and_city_hand_bonus_uses_higher_only() {
        let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        state.round_phase = RoundPhase::PlayerTurns;
        let p0_id = state.players[0].id.clone();

        let camp_coord = mk_types::hex::HexCoord::new(3, 0);
        let city_coord = mk_types::hex::HexCoord::new(4, 0);
        let keep_far_1 = mk_types::hex::HexCoord::new(10, 0);
        let keep_far_2 = mk_types::hex::HexCoord::new(11, 0);

        place_test_conquered_site(
            &mut state,
            camp_coord,
            SiteType::VolkaresCamp,
            Some(p0_id.clone()),
            vec![p0_id.clone(), p0_id.clone()],
        );
        state.volkare_camp = Some(VolkareCampState {
            coord: camp_coord,
            level: 5,
            is_conquered: true,
            pursued_hexes: std::collections::BTreeMap::new(),
        });
        place_test_conquered_site(
            &mut state,
            city_coord,
            SiteType::City,
            Some(p0_id.clone()),
            vec![p0_id.clone(), p0_id.clone()],
        );
        place_test_conquered_site(
            &mut state,
            keep_far_1,
            SiteType::Keep,
            Some(p0_id.clone()),
            vec![p0_id.clone()],
        );
        place_test_conquered_site(
            &mut state,
            keep_far_2,
            SiteType::Keep,
            Some(p0_id.clone()),
            vec![p0_id],
        );

        // Camp Leader with 2 owned Keeps (+3) adjacent to led City (+2) -> max(3, 2) = 3, NOT 5.
        state.players[0].position = Some(camp_coord);
        assert_eq!(
            count_adjacent_site_hand_bonus(&state, 0),
            3,
            "Conquered Volkare's Camp (+3) + led City (+2) must use max(3, 2) = 3, not sum"
        );
    }

    #[test]
    fn tactic_selection_excludes_dummy_and_volkare_while_sorting_by_fame() {
        let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        state.round_phase = RoundPhase::PlayerTurns;
        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();

        state.players[0].fame = 15;
        state.players[0].selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
        state.players[1].fame = 4;
        state.players[1].selected_tactic = Some(TacticId::from(TACTIC_THE_RIGHT_MOMENT));
        state.turn_order = vec![
            PlayerId::from(crate::dummy_player::DUMMY_PLAYER_ID),
            p0_id.clone(),
            PlayerId::from(crate::volkare::VOLKARE_ACTOR_ID),
            p1_id.clone(),
        ];

        end_round(&mut state);

        assert_eq!(state.tactics_selection_order, vec![p1_id.clone(), p0_id]);
        assert_eq!(state.current_tactic_selector, Some(p1_id));
    }

    #[test]
    fn solo_three_owned_keeps_beats_adjacent_led_city_and_applies_at_round_start() {
        let mut state = create_solo_game(42, Hero::Arythea);
        state.round_phase = RoundPhase::PlayerTurns;
        let p0_id = state.players[0].id.clone();

        let keep_near = mk_types::hex::HexCoord::new(0, 0);
        let city_adj = mk_types::hex::HexCoord::new(1, 0);
        let keep_far_1 = mk_types::hex::HexCoord::new(6, 0);
        let keep_far_2 = mk_types::hex::HexCoord::new(7, 0);

        for coord in [keep_near, keep_far_1, keep_far_2] {
            place_test_conquered_site(
                &mut state,
                coord,
                SiteType::Keep,
                Some(p0_id.clone()),
                vec![p0_id.clone()],
            );
        }
        place_test_conquered_site(
            &mut state,
            city_adj,
            SiteType::City,
            Some(p0_id.clone()),
            vec![p0_id.clone(), p0_id],
        );

        state.players[0].position = Some(keep_near);
        state.players[0].hand_limit = 5;

        // 3 owned Keeps (+3) vs led City (+2) -> max(3, 2) = 3.
        assert_eq!(count_adjacent_site_hand_bonus(&state, 0), 3);

        // Round-start draw also uses the same bonus (5 + 3 = 8 cards).
        let total_cards = state.players[0].hand.len()
            + state.players[0].deck.len()
            + state.players[0].discard.len()
            + state.players[0].play_area.len();
        end_round(&mut state);
        assert_eq!(state.players[0].hand.len(), 8usize.min(total_cards));
    }

    #[test]
    fn competitive_rival_keep_does_not_grant_keep_bonus_for_distant_owned_keeps() {
        let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        state.round_phase = RoundPhase::PlayerTurns;
        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();

        let player_pos = mk_types::hex::HexCoord::new(0, 0);
        let rival_keep = mk_types::hex::HexCoord::new(1, 0);
        let p0_far_keep_1 = mk_types::hex::HexCoord::new(6, 0);
        let p0_far_keep_2 = mk_types::hex::HexCoord::new(7, 0);

        place_test_conquered_site(
            &mut state,
            rival_keep,
            SiteType::Keep,
            Some(p1_id.clone()),
            vec![p1_id],
        );
        for coord in [p0_far_keep_1, p0_far_keep_2] {
            place_test_conquered_site(
                &mut state,
                coord,
                SiteType::Keep,
                Some(p0_id.clone()),
                vec![p0_id.clone()],
            );
        }

        state.players[0].position = Some(player_pos);
        assert_eq!(
            count_adjacent_site_hand_bonus(&state, 0),
            0,
            "In competitive mode, standing next to a rival's Keep must not trigger own Keep bonus"
        );
    }

    #[test]
    fn competitive_camp_non_leader_zero_keeps_yields_to_adjacent_led_city() {
        let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        state.round_phase = RoundPhase::PlayerTurns;
        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();

        let camp_coord = mk_types::hex::HexCoord::new(3, 0);
        let city_coord = mk_types::hex::HexCoord::new(4, 0);

        // p1 leads Camp (2 shields), p0 has 1 shield (non-leader, 0 owned Keeps -> camp_bonus = 0).
        place_test_conquered_site(
            &mut state,
            camp_coord,
            SiteType::VolkaresCamp,
            Some(p1_id.clone()),
            vec![p1_id.clone(), p1_id, p0_id.clone()],
        );
        state.volkare_camp = Some(VolkareCampState {
            coord: camp_coord,
            level: 5,
            is_conquered: true,
            pursued_hexes: std::collections::BTreeMap::new(),
        });
        // p0 leads adjacent conquered City (+2).
        place_test_conquered_site(
            &mut state,
            city_coord,
            SiteType::City,
            Some(p0_id.clone()),
            vec![p0_id.clone(), p0_id],
        );

        state.players[0].position = Some(camp_coord);
        assert_eq!(
            count_adjacent_site_hand_bonus(&state, 0),
            2,
            "Camp non-leader with 0 keeps (+0) next to led City (+2) must take max(0, 2) = 2"
        );
    }

    fn sustain_mana_claim_color(state: &mut GameState, player_idx: usize, color: BasicManaColor) {
        use crate::effect_queue::{resolve_pending_choice, DrainResult, EffectQueue};
        use mk_data::cards::CARD_MANA_CLAIM;
        use mk_types::effect::CardEffect;
        use mk_types::pending::{ChoiceResolution, PendingChoice};

        let target_color = ManaColor::from(color);
        if !state.source.dice.iter().any(|d| {
            d.color == target_color && !d.is_depleted && d.taken_by_player_id.is_none()
        }) {
            state.source.dice[0].color = target_color;
            state.source.dice[0].is_depleted = false;
            state.source.dice[0].taken_by_player_id = None;
        }

        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::ManaClaim { with_curse: false },
            Some(CardId::from(CARD_MANA_CLAIM)),
        );
        match queue.drain(state, player_idx) {
            DrainResult::NeedsChoice {
                options,
                resolution,
                ..
            } => {
                let die_idx = match &resolution {
                    ChoiceResolution::ManaClaimDieSelect { die_colors, .. } => die_colors
                        .iter()
                        .position(|c| *c == color)
                        .expect("eligible die of requested color"),
                    other => panic!("unexpected Mana Claim resolution: {other:?}"),
                };
                state.players[player_idx].pending.active =
                    Some(ActivePending::Choice(PendingChoice {
                        card_id: Some(CardId::from(CARD_MANA_CLAIM)),
                        skill_id: None,
                        unit_instance_id: None,
                        options,
                        continuation: Vec::new(),
                        movement_bonus_applied: false,
                        resolution,
                    }));
                resolve_pending_choice(state, player_idx, die_idx).unwrap();
            }
            DrainResult::PendingSet => {}
            DrainResult::Complete => panic!("expected Mana Claim choice"),
        }
        // Index 1 = Sustained (1 token/turn starting next turn).
        resolve_pending_choice(state, player_idx, 1).unwrap();
    }

    #[test]
    fn mana_claim_sustained_grants_token_on_the_right_moment_extra_turn_full_conquest_2p() {
        use crate::action_pipeline::apply_legal_action;
        use crate::undo::UndoStack;
        use mk_data::scenarios::{get_scenario, SCENARIO_FULL_CONQUEST_2P};
        use mk_types::legal_action::LegalAction;

        let mut config = get_scenario(SCENARIO_FULL_CONQUEST_2P).unwrap();
        config.starting_level = 2;
        let mut state = crate::setup::create_multiplayer_game(
            145,
            &[Hero::Arythea, Hero::Tovak],
            config,
            SCENARIO_FULL_CONQUEST_2P,
        );
        state.phase = GamePhase::Round;
        state.round_phase = RoundPhase::PlayerTurns;
        state.turn_order = state.players.iter().map(|p| p.id.clone()).collect();
        state.current_player_index = 0;
        // Simulate starting level-2 rewards already chosen before Turn 1 begins.
        state.players[0].pending.active = None;
        state.players[0].pending.deferred.clear();
        assert_eq!(state.players[0].level, 2);
        state.players[0].selected_tactic = Some(TacticId::from(TACTIC_THE_RIGHT_MOMENT));
        state.players[0].hand = vec![CardId::from(CARD_MARCH)];

        sustain_mana_claim_color(&mut state, 0, BasicManaColor::Blue);
        assert!(
            state.players[0].pure_mana.is_empty(),
            "Casting turn must grant 0 recurring Mana Claim tokens"
        );

        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ActivateTactic,
            epoch,
        )
        .unwrap();
        assert!(state.players[0].tactic_state.extra_turn_pending);

        play_card(&mut state, 0, 0, false, None).unwrap();
        let result = end_turn(&mut state, 0).unwrap();
        assert!(matches!(
            result,
            EndTurnResult::NextPlayer { next_player_idx: 0 }
        ));
        assert_eq!(
            mana_token_summary(&state.players[0]),
            vec![(ManaColor::Blue, ManaTokenSource::Die, false)],
            "The Right Moment immediate extra turn must start with 1 Blue Mana Claim token"
        );

        // Ending the extra turn advances to P1, who receives no token.
        state.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        let next = end_turn(&mut state, 0).unwrap();
        assert!(matches!(
            next,
            EndTurnResult::NextPlayer { next_player_idx: 1 }
        ));
        assert!(state.players[1].pure_mana.is_empty());
    }

    fn mana_token_summary(player: &PlayerState) -> Vec<(ManaColor, ManaTokenSource, bool)> {
        player
            .pure_mana
            .iter()
            .map(|t| (t.color, t.source, t.cannot_power_spells))
            .collect()
    }

    fn setup_two_player_playing() -> GameState {
        let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        state.phase = GamePhase::Round;
        state.round_phase = RoundPhase::PlayerTurns;
        state.turn_order = state.players.iter().map(|p| p.id.clone()).collect();
        state.current_player_index = 0;
        state
    }

    fn push_time_bending_modifier(state: &mut GameState, player_idx: usize) {
        use mk_types::modifier::{ModifierDuration, ModifierScope, ModifierSource};

        let player_id = state.players[player_idx].id.clone();
        crate::modifiers::push_modifier(
            state,
            player_idx,
            mk_data::cards::CARD_SPACE_BENDING,
            ModifierSource::Card {
                card_id: CardId::from(mk_data::cards::CARD_SPACE_BENDING),
                player_id,
            },
            ModifierDuration::Turn,
            ModifierScope::SelfScope,
            ModifierEffect::RuleOverride {
                rule: RuleOverride::TimeBendingActive,
            },
        );
    }

    #[test]
    fn mana_claim_sustained_grants_token_on_ordinary_next_turn_and_expires_next_round() {
        let mut state = setup_two_player_playing();
        sustain_mana_claim_color(&mut state, 0, BasicManaColor::Green);
        assert!(state.players[0].pure_mana.is_empty());

        state.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        assert!(matches!(
            end_turn(&mut state, 0).unwrap(),
            EndTurnResult::NextPlayer { next_player_idx: 1 }
        ));
        assert!(state.players[1].pure_mana.is_empty());

        state.players[1]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        assert!(matches!(
            end_turn(&mut state, 1).unwrap(),
            EndTurnResult::NextPlayer { next_player_idx: 0 }
        ));
        assert_eq!(
            mana_token_summary(&state.players[0]),
            vec![(ManaColor::Green, ManaTokenSource::Die, false)],
            "Ordinary next turn must grant 1 Green Mana Claim token"
        );

        let _ = end_round(&mut state);
        assert!(
            !state
                .active_modifiers
                .iter()
                .any(|m| matches!(m.effect, ModifierEffect::ManaClaimSustained { .. })),
            "ManaClaimSustained must expire at end of Round"
        );
        state.players[0].pure_mana.clear();
        start_player_turn(&mut state, 0);
        assert!(
            state.players[0].pure_mana.is_empty(),
            "Expired Mana Claim must grant 0 tokens in the next Round"
        );
    }

    #[test]
    fn mana_claim_sustained_grants_token_on_time_bending_extra_turn() {
        let mut state = setup_two_player_playing();
        sustain_mana_claim_color(&mut state, 0, BasicManaColor::Red);
        assert!(state.players[0].pure_mana.is_empty());

        push_time_bending_modifier(&mut state, 0);
        state.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        assert!(matches!(
            end_turn(&mut state, 0).unwrap(),
            EndTurnResult::NextPlayer { next_player_idx: 0 }
        ));
        assert!(state.players[0]
            .flags
            .contains(PlayerFlags::IS_TIME_BENT_TURN));
        assert_eq!(
            mana_token_summary(&state.players[0]),
            vec![(ManaColor::Red, ManaTokenSource::Die, false)],
            "Time Bending immediate extra turn must start with 1 Red Mana Claim token"
        );

        state.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        assert!(matches!(
            end_turn(&mut state, 0).unwrap(),
            EndTurnResult::NextPlayer { next_player_idx: 1 }
        ));
        assert!(state.players[1].pure_mana.is_empty());

        state.players[1]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        assert!(matches!(
            end_turn(&mut state, 1).unwrap(),
            EndTurnResult::NextPlayer { next_player_idx: 0 }
        ));
        assert_eq!(
            mana_token_summary(&state.players[0]),
            vec![(ManaColor::Red, ManaTokenSource::Die, false)],
            "Next ordinary turn in the same Round must still grant 1 Red token"
        );
    }

    #[test]
    fn mana_claim_sustained_no_double_grant_on_level_up_pending_resume() {
        let mut state = setup_two_player_playing();
        sustain_mana_claim_color(&mut state, 0, BasicManaColor::Blue);
        state.players[0].tactic_state.extra_turn_pending = true;
        state.players[0].fame = mk_data::levels::LEVEL_THRESHOLDS[1] as i32;
        state.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);

        assert!(matches!(
            end_turn(&mut state, 0).unwrap(),
            EndTurnResult::AwaitingLevelUpRewards
        ));
        assert!(
            state.players[0].pure_mana.is_empty(),
            "Paused end-of-turn pending must not grant the extra turn token early"
        );

        state.players[0].pending.active = None;
        state.players[0].pending.deferred.clear();
        assert!(matches!(
            finish_end_turn_after_level_ups(&mut state, 0),
            EndTurnResult::NextPlayer { next_player_idx: 0 }
        ));
        assert_eq!(
            mana_token_summary(&state.players[0]),
            vec![(ManaColor::Blue, ManaTokenSource::Die, false)],
            "Resuming level-up pending must grant exactly 1 Blue token for the extra turn"
        );
    }

    #[test]
    fn mana_claim_sustained_no_token_for_out_of_turn_defenders() {
        // 1. PvP Partial defender receives 0 recurring tokens.
        let mut pvp_state = setup_two_player_playing();
        sustain_mana_claim_color(&mut pvp_state, 1, BasicManaColor::Blue);
        let hex = pvp_state.players[0].position.unwrap();
        pvp_state.players[1].position = Some(hex);
        crate::pvp::enter_pvp_combat(&mut pvp_state, 0, 1, hex, None, false);
        crate::pvp::apply_choose_pvp_attendance(
            &mut pvp_state,
            1,
            mk_types::enums::PvpDefenderAttendance::Partial,
        )
        .unwrap();
        assert!(
            pvp_state.players[1].pure_mana.is_empty(),
            "PvP Partial out-of-turn defender must receive 0 Mana Claim tokens"
        );

        // 2. Cooperative Assault Step 8 invitee receives 0 recurring tokens.
        let mut step8_state = setup_two_player_playing();
        sustain_mana_claim_color(&mut step8_state, 1, BasicManaColor::Blue);
        let p0_id = step8_state.players[0].id.clone();
        let p1_id = step8_state.players[1].id.clone();
        step8_state.pending_cooperative_assault_end_turn = Some(CooperativeAssaultEndTurn {
            proposer_idx: 0,
            participant_order: vec![p0_id, p1_id],
            completed_participants: Vec::new(),
            proposer_time_bending: false,
            volkare_defense_outcome: None,
        });
        step8_state.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        assert!(matches!(
            end_turn(&mut step8_state, 0).unwrap(),
            EndTurnResult::NextPlayer { next_player_idx: 1 }
        ));
        assert!(
            step8_state.players[1].pure_mana.is_empty(),
            "Step 8 out-of-turn invitee must receive 0 Mana Claim tokens"
        );
    }

    #[test]
    fn mana_claim_sustained_extra_turn_ghostly_attack_grants_once() {
        use crate::action_pipeline::apply_legal_action;
        use crate::undo::UndoStack;
        use mk_types::ids::EnemyTokenId;
        use mk_types::legal_action::{GhostlyAttackDecision, LegalAction};

        for use_time_bending in [false, true] {
            let mut state = setup_two_player_playing();
            sustain_mana_claim_color(&mut state, 0, BasicManaColor::Blue);
            if use_time_bending {
                push_time_bending_modifier(&mut state, 0);
            } else {
                state.players[0].tactic_state.extra_turn_pending = true;
            }
            let token_id = EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1));
            state.ghostly_attacks = Some(GhostlyAttacksState {
                queued_attacks: std::collections::BTreeMap::from([(0, vec![token_id])]),
                ..GhostlyAttacksState::default()
            });
            state.players[0]
                .flags
                .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);

            assert!(matches!(
                end_turn(&mut state, 0).unwrap(),
                EndTurnResult::NextPlayer { next_player_idx: 0 }
            ));
            assert!(matches!(
                state.players[0].pending.active,
                Some(ActivePending::GhostlyAttack(_))
            ));
            assert!(
                state.players[0].pure_mana.is_empty(),
                "use_time_bending={use_time_bending}: 0 tokens while Ghostly Attack choice is pending"
            );

            // Path A: FullTurn grants exactly 1 token when the turn begins and does not double-grant on turn end.
            let mut full_turn = state.clone();
            let mut undo = UndoStack::new();
            let epoch = full_turn.action_epoch;
            apply_legal_action(
                &mut full_turn,
                &mut undo,
                0,
                &LegalAction::ResolveGhostlyAttack {
                    decision: GhostlyAttackDecision::FullTurn,
                },
                epoch,
            )
            .unwrap();
            assert_eq!(
                mana_token_summary(&full_turn.players[0]),
                vec![(ManaColor::Blue, ManaTokenSource::Die, false)],
                "use_time_bending={use_time_bending}: FullTurn must grant exactly 1 Blue token"
            );
            full_turn.combat = None;
            full_turn.players[0]
                .flags
                .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
            assert!(matches!(
                end_turn(&mut full_turn, 0).unwrap(),
                EndTurnResult::NextPlayer { next_player_idx: 1 }
            ));
            assert!(full_turn.players[0].pure_mana.is_empty());
            assert!(full_turn.players[1].pure_mana.is_empty());

            // Path B: LimitedCombat grants 0 tokens during combat, then exactly 1 token when the extra turn resumes.
            let mut limited = state;
            let mut undo = UndoStack::new();
            let epoch = limited.action_epoch;
            apply_legal_action(
                &mut limited,
                &mut undo,
                0,
                &LegalAction::ResolveGhostlyAttack {
                    decision: GhostlyAttackDecision::LimitedCombat,
                },
                epoch,
            )
            .unwrap();
            assert!(
                limited.players[0].pure_mana.is_empty(),
                "use_time_bending={use_time_bending}: LimitedCombat must grant 0 tokens during out-of-turn defense"
            );
            limited.combat = None;
            cleanup_limited_combat_turn(&mut limited, 0);
            let attack = limited
                .pending_ghostly_attack
                .take()
                .expect("pending ghostly attack");
            assert!(matches!(
                finish_ghostly_limited_combat(&mut limited, 0, attack.turn_slot_initialized),
                EndTurnResult::NextPlayer { next_player_idx: 0 }
            ));
            assert_eq!(
                mana_token_summary(&limited.players[0]),
                vec![(ManaColor::Blue, ManaTokenSource::Die, false)],
                "use_time_bending={use_time_bending}: resuming extra turn after LimitedCombat must grant exactly 1 Blue token"
            );
        }
    }
}
