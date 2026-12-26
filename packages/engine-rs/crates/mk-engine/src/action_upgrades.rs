//! Action Upgrades variant (`#492`) — end-of-Night deck-building catch-up step.
//!
//! At the end of every non-final Night round (when `action_upgrades_enabled` and
//! `advanced_actions_available`), the engine reveals up to `players + 1` Advanced
//! Action cards from `decks.advanced_action_deck` after main AA offer top-up and
//! before dealing Monastery AAs or running `reset_player_round`.
//!
//! Players are scored using the first three Achievements categories
//! (`Greatest Knowledge`, `Greatest Loot`, `Greatest Leader`) plus `+3` per level
//! above the lowest-level player, and pick in `(score ASC, fame ASC, turn_order DESC)`
//! order. Each player may skip or simultaneously gain one displayed AA and
//! permanently remove one compatible Basic/Advanced Action card from any of their
//! deck zones. Unpicked displayed AAs return to the bottom of the AA deck before
//! Monastery replenishment and round reshuffle.

use mk_data::cards::action_cards_match_for_upgrade;
use mk_types::enums::TimeOfDay;
use mk_types::events::GameEvent;
use mk_types::ids::{CardId, PlayerId};
use mk_types::legal_action::{ActionUpgradesAction, LegalAction};
use mk_types::pending::{ActionUpgradesPhase, ActivePending, PendingActionUpgrades};
use mk_types::state::{
    ActionUpgradePlayerScore, ActionUpgradesState, GameState, PlayerFlags, PlayerState,
};

use crate::action_pipeline::{ApplyError, ApplyResult};
use crate::effect_queue::card_queries::is_action_card;
use crate::scoring;

const LEVEL_OFFSET_POINTS: u32 = 3;

/// Compute Action Upgrades strength scores and pick order across all active human players.
///
/// Pick order is ascending by total score, then ascending by Fame, then descending
/// by position in `state.turn_order` (players who acted later pick first).
pub fn compute_action_upgrade_scores_and_order(
    state: &GameState,
) -> (Vec<ActionUpgradePlayerScore>, Vec<PlayerId>) {
    let active_players: Vec<&PlayerState> = state
        .players
        .iter()
        .filter(|p| !p.flags.contains(PlayerFlags::ELIMINATED))
        .collect();
    let min_level = active_players.iter().map(|p| p.level).min().unwrap_or(1);

    let mut entries: Vec<(ActionUpgradePlayerScore, usize)> = active_players
        .into_iter()
        .map(|player| {
            let base_score = scoring::calculate_greatest_knowledge(player)
                + scoring::calculate_greatest_loot(player)
                + scoring::calculate_greatest_leader(player);
            let level_bonus = (player.level.saturating_sub(min_level) * LEVEL_OFFSET_POINTS) as i32;
            let turn_pos = state
                .turn_order
                .iter()
                .position(|id| *id == player.id)
                .unwrap_or(0);
            (
                ActionUpgradePlayerScore {
                    player_id: player.id.clone(),
                    score: base_score + level_bonus,
                    fame: player.fame,
                    level: player.level,
                    level_bonus,
                },
                turn_pos,
            )
        })
        .collect();

    entries.sort_by(|(a, a_pos), (b, b_pos)| {
        a.score
            .cmp(&b.score)
            .then_with(|| a.fame.cmp(&b.fame))
            .then_with(|| b_pos.cmp(a_pos))
    });

    let pick_order: Vec<PlayerId> = entries.iter().map(|(s, _)| s.player_id.clone()).collect();
    let scores: Vec<ActionUpgradePlayerScore> = entries.into_iter().map(|(s, _)| s).collect();
    (scores, pick_order)
}

/// Collect all Basic and Advanced Action cards owned across the player's card zones,
/// sorted lexicographically so private deck draw order is never leaked.
fn collect_throwable_action_cards(player: &PlayerState) -> Vec<CardId> {
    let mut cards: Vec<CardId> = player
        .hand
        .iter()
        .chain(player.play_area.iter())
        .chain(player.discard.iter())
        .chain(player.deck.iter())
        .chain(player.time_bending_set_aside_cards.iter())
        .chain(player.tactic_state.sparing_power_stored.iter())
        .filter(|card_id| is_action_card(card_id))
        .cloned()
        .collect();
    cards.sort();
    cards
}

fn activate_next_player(state: &mut GameState) {
    let Some(next_id) = state
        .pending_action_upgrades
        .as_ref()
        .and_then(|au| au.remaining_pick_order.first())
        .cloned()
    else {
        return;
    };
    if let Some(player_idx) = state.players.iter().position(|p| p.id == next_id) {
        let throwable_cards = collect_throwable_action_cards(&state.players[player_idx]);
        state.players[player_idx].pending.active = Some(ActivePending::ActionUpgrades(
            PendingActionUpgrades {
                phase: ActionUpgradesPhase::SelectNewAa,
                throwable_cards,
                selected_aa_index: None,
            },
        ));
    }
}

/// Start the Action Upgrades phase at the end of a non-final Night round.
///
/// Returns `true` if Action Upgrades paused round finalization (at least one AA
/// was revealed and at least one active player exists), or `false` if round
/// finalization should proceed immediately.
pub(crate) fn start_action_upgrades(state: &mut GameState) -> bool {
    if !state.scenario_config.action_upgrades_enabled
        || !state.scenario_config.advanced_actions_available
    {
        return false;
    }
    let (scores, remaining_pick_order) = compute_action_upgrade_scores_and_order(state);
    if remaining_pick_order.is_empty() {
        return false;
    }
    let draw_count = (remaining_pick_order.len() + 1).min(state.decks.advanced_action_deck.len());
    let displayed_aas: Vec<CardId> = state.decks.advanced_action_deck.drain(..draw_count).collect();
    if displayed_aas.is_empty() {
        return false;
    }
    state.pending_action_upgrades = Some(ActionUpgradesState {
        displayed_aas,
        remaining_pick_order,
        scores,
    });
    activate_next_player(state);
    true
}

/// Enumerate legal `ResolveActionUpgrades` actions for the current pending phase.
pub(crate) fn enumerate_action_upgrades(
    pending: &PendingActionUpgrades,
    state: &GameState,
    actions: &mut Vec<LegalAction>,
) {
    let Some(ref au_state) = state.pending_action_upgrades else {
        return;
    };
    match pending.phase {
        ActionUpgradesPhase::SelectNewAa => {
            for (aa_index, aa_id) in au_state.displayed_aas.iter().enumerate() {
                let has_match = pending
                    .throwable_cards
                    .iter()
                    .any(|c| action_cards_match_for_upgrade(aa_id.as_str(), c.as_str()));
                if has_match {
                    actions.push(LegalAction::ResolveActionUpgrades {
                        action: ActionUpgradesAction::PickAdvancedAction { aa_index },
                    });
                }
            }
            actions.push(LegalAction::ResolveActionUpgrades {
                action: ActionUpgradesAction::Skip,
            });
        }
        ActionUpgradesPhase::SelectThrowAwayCard => {
            let Some(aa_id) = pending
                .selected_aa_index
                .and_then(|idx| au_state.displayed_aas.get(idx))
            else {
                return;
            };
            for (card_index, card_id) in pending.throwable_cards.iter().enumerate() {
                if action_cards_match_for_upgrade(aa_id.as_str(), card_id.as_str()) {
                    actions.push(LegalAction::ResolveActionUpgrades {
                        action: ActionUpgradesAction::ThrowAwayCard { card_index },
                    });
                }
            }
        }
    }
}

fn remove_owned_action_card(player: &mut PlayerState, target: &CardId) -> bool {
    let zones: [&mut Vec<CardId>; 6] = [
        &mut player.hand,
        &mut player.play_area,
        &mut player.discard,
        &mut player.deck,
        &mut player.time_bending_set_aside_cards,
        &mut player.tactic_state.sparing_power_stored,
    ];
    for zone in zones {
        if let Some(pos) = zone.iter().position(|c| c == target) {
            let removed = zone.remove(pos);
            player.removed_cards.push(removed);
            return true;
        }
    }
    false
}

fn advance_action_upgrades_or_finish(state: &mut GameState) {
    let should_finish = if let Some(ref mut au_state) = state.pending_action_upgrades {
        if !au_state.remaining_pick_order.is_empty() {
            au_state.remaining_pick_order.remove(0);
        }
        au_state.remaining_pick_order.is_empty()
    } else {
        true
    };

    if should_finish {
        if let Some(au_state) = state.pending_action_upgrades.take() {
            state
                .decks
                .advanced_action_deck
                .extend(au_state.displayed_aas);
        }
        crate::end_turn::finalize_post_action_upgrades_round_transition(state, TimeOfDay::Night);
    } else {
        activate_next_player(state);
    }
}

/// Apply one `ResolveActionUpgrades` action for `player_idx`.
pub(crate) fn apply_action_upgrades(
    state: &mut GameState,
    player_idx: usize,
    action: ActionUpgradesAction,
) -> Result<ApplyResult, ApplyError> {
    let (displayed_aas, pending_snapshot) = {
        let au_state = state.pending_action_upgrades.as_ref().ok_or_else(|| {
            ApplyError::InternalError("Action Upgrades state is not active".into())
        })?;
        let Some(ActivePending::ActionUpgrades(ref pending)) =
            state.players[player_idx].pending.active
        else {
            return Err(ApplyError::InternalError(
                "Player does not have an active Action Upgrades pending".into(),
            ));
        };
        if au_state.remaining_pick_order.first() != Some(&state.players[player_idx].id) {
            return Err(ApplyError::InternalError(
                "Not this player's turn in Action Upgrades pick order".into(),
            ));
        }
        (au_state.displayed_aas.clone(), pending.clone())
    };

    match action {
        ActionUpgradesAction::PickAdvancedAction { aa_index } => {
            if pending_snapshot.phase != ActionUpgradesPhase::SelectNewAa {
                return Err(ApplyError::InternalError(
                    "PickAdvancedAction is only valid during SelectNewAa".into(),
                ));
            }
            let aa_id = displayed_aas.get(aa_index).ok_or_else(|| {
                ApplyError::InternalError(format!("Invalid Action Upgrades AA index {aa_index}"))
            })?;
            let has_match = pending_snapshot
                .throwable_cards
                .iter()
                .any(|c| action_cards_match_for_upgrade(aa_id.as_str(), c.as_str()));
            if !has_match {
                return Err(ApplyError::InternalError(
                    "No compatible owned Action card matches the selected AA".into(),
                ));
            }
            if let Some(ActivePending::ActionUpgrades(ref mut pending)) =
                state.players[player_idx].pending.active
            {
                pending.phase = ActionUpgradesPhase::SelectThrowAwayCard;
                pending.selected_aa_index = Some(aa_index);
            }
            Ok(ApplyResult {
                needs_reenumeration: true,
                game_ended: false,
                events: Vec::new(),
            })
        }
        ActionUpgradesAction::ThrowAwayCard { card_index } => {
            if pending_snapshot.phase != ActionUpgradesPhase::SelectThrowAwayCard {
                return Err(ApplyError::InternalError(
                    "ThrowAwayCard is only valid during SelectThrowAwayCard".into(),
                ));
            }
            let aa_index = pending_snapshot.selected_aa_index.ok_or_else(|| {
                ApplyError::InternalError("Missing selected AA index for ThrowAwayCard".into())
            })?;
            let aa_id = displayed_aas.get(aa_index).cloned().ok_or_else(|| {
                ApplyError::InternalError(format!("Invalid selected AA index {aa_index}"))
            })?;
            let old_card_id = pending_snapshot
                .throwable_cards
                .get(card_index)
                .cloned()
                .ok_or_else(|| {
                    ApplyError::InternalError(format!("Invalid throw-away card index {card_index}"))
                })?;
            if !action_cards_match_for_upgrade(aa_id.as_str(), old_card_id.as_str()) {
                return Err(ApplyError::InternalError(
                    "Selected throw-away card does not match the chosen AA".into(),
                ));
            }
            if !remove_owned_action_card(&mut state.players[player_idx], &old_card_id) {
                return Err(ApplyError::InternalError(format!(
                    "Owned Action card '{old_card_id}' not found in player zones"
                )));
            }
            if let Some(ref mut au_state) = state.pending_action_upgrades {
                au_state.displayed_aas.remove(aa_index);
            }
            let player_id = state.players[player_idx].id.clone();
            state.players[player_idx].discard.push(aa_id.clone());
            state.players[player_idx].pending.active = None;
            advance_action_upgrades_or_finish(state);
            Ok(ApplyResult {
                needs_reenumeration: true,
                game_ended: false,
                events: vec![GameEvent::CardGained {
                    player_id,
                    card_id: aa_id,
                }],
            })
        }
        ActionUpgradesAction::Skip => {
            if pending_snapshot.phase != ActionUpgradesPhase::SelectNewAa {
                return Err(ApplyError::InternalError(
                    "Skip is only valid during SelectNewAa".into(),
                ));
            }
            state.players[player_idx].pending.active = None;
            advance_action_upgrades_or_finish(state);
            Ok(ApplyResult {
                needs_reenumeration: true,
                game_ended: false,
                events: Vec::new(),
            })
        }
    }
}
