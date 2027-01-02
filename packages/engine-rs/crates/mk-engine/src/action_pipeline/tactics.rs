//! Tactic selection, decision resolution, subset selection, and activation.

use mk_data::tactics::{
    tactic_turn_order, TACTIC_GREAT_START, TACTIC_LONG_NIGHT, TACTIC_MANA_STEAL,
    TACTIC_MIDNIGHT_MEDITATION, TACTIC_PREPARATION, TACTIC_RETHINK, TACTIC_THE_RIGHT_MOMENT,
};
use mk_types::enums::*;
use mk_types::ids::{CardId, CombatInstanceId};
use mk_types::legal_action::TacticDecisionData;
use mk_types::pending::{
    ActivePending, PendingTacticDecision,
    SubsetSelectionKind, SubsetSelectionState,
};
use mk_types::state::*;

use crate::undo::UndoStack;
use crate::{end_turn, mana};

use super::{ApplyError, ApplyResult};
use super::turn_flow;


// =============================================================================
// Action implementations
// =============================================================================

fn draw_auto_tactic(state: &mut GameState) -> Option<mk_types::ids::TacticId> {
    if state.available_tactics.is_empty() {
        return None;
    }
    let idx = state.rng.random_index(state.available_tactics.len())?;
    Some(state.available_tactics.remove(idx))
}

/// Assign a random tactic from `available_tactics` to the Dummy player.
pub(crate) fn assign_dummy_tactic(state: &mut GameState) {
    if let Some(dummy_tactic) = draw_auto_tactic(state) {
        state.dummy_player_tactic = Some(dummy_tactic);
    }
}

/// Distinct human-used tactics eligible for removal during `RoundPhase::TacticRemoval`.
///
/// Dummy's tactic is never eligible because Dummy is not in `state.players`.
pub(crate) fn eligible_removable_tactics(state: &GameState) -> Vec<mk_types::ids::TacticId> {
    let mut tactics: Vec<mk_types::ids::TacticId> = Vec::new();
    for player in &state.players {
        if let Some(ref tid) = player.selected_tactic {
            if !tactics.contains(tid) {
                tactics.push(tid.clone());
            }
        }
    }
    tactics.sort_by(|a, b| {
        let oa = tactic_turn_order(a.as_str()).unwrap_or(99);
        let ob = tactic_turn_order(b.as_str()).unwrap_or(99);
        oa.cmp(&ob).then_with(|| a.as_str().cmp(b.as_str()))
    });
    tactics
}

pub(super) fn apply_remove_tactic(
    state: &mut GameState,
    player_idx: usize,
    tactic_id: &mk_types::ids::TacticId,
) -> Result<ApplyResult, ApplyError> {
    if state.round_phase != RoundPhase::TacticRemoval {
        return Err(ApplyError::InternalError(
            "RemoveTactic: not in TacticRemoval phase".into(),
        ));
    }
    if player_idx != 0 {
        return Err(ApplyError::InternalError(
            "RemoveTactic: only the host player (player 0) may remove a tactic".into(),
        ));
    }
    let eligible = eligible_removable_tactics(state);
    if !eligible.contains(tactic_id) {
        return Err(ApplyError::InternalError(
            "RemoveTactic: tactic is not an eligible human-used tactic".into(),
        ));
    }
    if !state.removed_tactics.contains(tactic_id) {
        state.removed_tactics.push(tactic_id.clone());
    }
    let result = end_turn::finish_round_after_tactic_removal(state);
    turn_flow::end_turn_result_to_apply(Ok(result), state)
}

pub(super) fn apply_select_tactic(
    state: &mut GameState,
    player_idx: usize,
    tactic_id: &mk_types::ids::TacticId,
) -> Result<ApplyResult, ApplyError> {
    // Set player's tactic
    state.players[player_idx].selected_tactic = Some(tactic_id.clone());

    // Remove tactic from available list
    state.available_tactics.retain(|t| t != tactic_id);

    // Remove current player from selection order
    let current_player_id = state.players[player_idx].id.clone();
    state
        .tactics_selection_order
        .retain(|pid| *pid != current_player_id);

    // Check if more players need to select (multiplayer sequential selection)
    if !state.tactics_selection_order.is_empty() {
        // More players to pick — stay in TacticsSelection phase
        state.current_tactic_selector = state.tactics_selection_order.first().cloned();

        // On-pick tactic effects (applied immediately even if others haven't picked)
        apply_tactic_on_pick_effects(state, player_idx, tactic_id);

        return Ok(ApplyResult {
            needs_reenumeration: true,
            game_ended: false,
            events: Vec::new(),
        });
    }

    // All players have selected — transition to PlayerTurns

    // Auto-select dummy tactic if Dummy picks after humans
    if state.dummy_player.is_some()
        && state.scenario_config.dummy_tactic_order == DummyTacticOrder::AfterHumans
    {
        assign_dummy_tactic(state);
    }

    // Auto-select moving Volkare tactic
    let should_pick_volkare_tactic = state.volkare.as_ref().is_some_and(|v| {
        v.movement_mode == VolkareMovementMode::Moving && !v.is_defeated
    });
    if should_pick_volkare_tactic {
        if let Some(volkare_tactic) = draw_auto_tactic(state) {
            if let Some(ref mut volkare) = state.volkare {
                volkare.selected_tactic = Some(volkare_tactic);
            }
        }
    }

    // Post-selection tactic removal (multiplayer)
    match state.scenario_config.tactic_removal_mode {
        TacticRemovalMode::RemoveTwo => {
            for _ in 0..2.min(state.available_tactics.len()) {
                if let Some(idx) = state.rng.random_index(state.available_tactics.len()) {
                    let removed = state.available_tactics.remove(idx);
                    state.removed_tactics.push(removed);
                }
            }
        }
        TacticRemovalMode::RemoveOne => {
            if let Some(idx) = state.rng.random_index(state.available_tactics.len()) {
                let removed = state.available_tactics.remove(idx);
                state.removed_tactics.push(removed);
            }
        }
        TacticRemovalMode::None | TacticRemovalMode::AllUsed | TacticRemovalMode::VoteOne => {}
    }

    // Advance to PlayerTurns phase
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_tactic_selector = None;

    // Sort turn order by tactic number (lower goes first)
    // Dummy player and moving Volkare use their auto-selected tactics for sorting.
    state.turn_order.sort_by_key(|pid| {
        if let Some(p) = state.players.iter().find(|p| p.id == *pid) {
            p.selected_tactic
                .as_ref()
                .and_then(|t| tactic_turn_order(t.as_str()))
                .unwrap_or(99)
        } else if crate::dummy_player::is_dummy_player(pid.as_str()) {
            state
                .dummy_player_tactic
                .as_ref()
                .and_then(|t| tactic_turn_order(t.as_str()))
                .unwrap_or(99)
        } else if crate::volkare::is_volkare_actor(pid.as_str()) {
            state
                .volkare
                .as_ref()
                .filter(|v| v.movement_mode == VolkareMovementMode::Moving && !v.is_defeated)
                .and_then(|v| v.selected_tactic.as_ref())
                .and_then(|t| tactic_turn_order(t.as_str()))
                .unwrap_or(99)
        } else {
            99
        }
    });
    state.current_player_index = 0;

    // On-pick tactic effects for the final selector before any initial non-player turns.
    apply_tactic_on_pick_effects(state, player_idx, tactic_id);

    // Advance past any leading non-player turns (dummy / moving Volkare).
    let mut next_turn_idx = state.current_player_index as usize;
    end_turn::advance_past_non_player_turns(state, &mut next_turn_idx, None);
    state.current_player_index = next_turn_idx as u32;

    if let Some(first_player_id) = state.turn_order.get(next_turn_idx) {
        if let Some(first_player_idx) = state
            .players
            .iter()
            .position(|p| &p.id == first_player_id)
        {
            if !crate::ghostly_attacks::maybe_trigger_for_turn_slot(state, first_player_idx, true) {
                end_turn::apply_turn_start_site_mana(state, first_player_idx);
                end_turn::maybe_offer_sparing_power(state, first_player_idx);
            }
        }
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}


/// Build a deferred turn-start tactic pending (`Rethink`, `ManaSteal`, or `Preparation`)
/// against `player_idx`'s live hand, deck, and Mana Source. Returns `None` when no legal
/// target exists (empty hand/deck or no eligible basic Source die).
pub(crate) fn build_turn_start_tactic_pending(
    state: &GameState,
    player_idx: usize,
    tactic_id: &str,
) -> Option<ActivePending> {
    match tactic_id {
        TACTIC_RETHINK => {
            let hand_len = state.players[player_idx].hand.len();
            (hand_len > 0).then(|| {
                ActivePending::SubsetSelection(SubsetSelectionState {
                    kind: SubsetSelectionKind::Rethink,
                    pool_size: hand_len,
                    max_selections: 3.min(hand_len),
                    min_selections: 0,
                    selected: Vec::new(),
                })
            })
        }
        TACTIC_MANA_STEAL => {
            let has_available = state
                .source
                .dice
                .iter()
                .any(|die| mana::can_select_mana_steal_die(state, player_idx, die));
            has_available.then_some(ActivePending::TacticDecision(
                PendingTacticDecision::ManaSteal,
            ))
        }
        TACTIC_PREPARATION => {
            let deck_snapshot: Vec<CardId> = state.players[player_idx].deck.clone();
            (!deck_snapshot.is_empty()).then_some(ActivePending::TacticDecision(
                PendingTacticDecision::Preparation { deck_snapshot },
            ))
        }
        _ => None,
    }
}

/// Apply immediate effects when a tactic is selected (e.g., Great Start draws cards).
pub(super) fn apply_tactic_on_pick_effects(
    state: &mut GameState,
    player_idx: usize,
    tactic_id: &mk_types::ids::TacticId,
) {
    let tid = tactic_id.as_str();
    match tid {
        TACTIC_GREAT_START => {
            // Draw 2 cards immediately
            let player = &mut state.players[player_idx];
            let draw_count = 2.min(player.deck.len());
            for _ in 0..draw_count {
                let card = player.deck.remove(0);
                player.hand.push(card);
            }
        }
        TACTIC_RETHINK | TACTIC_MANA_STEAL | TACTIC_PREPARATION => {
            if let Some(pending) = build_turn_start_tactic_pending(state, player_idx, tid) {
                let queue = &mut state.players[player_idx].pending;
                if queue.active.is_some() {
                    queue.stashed_turn_start_pending = Some(Box::new(pending));
                } else {
                    queue.active = Some(pending);
                }
            }
        }
        _ => {} // Other tactics: no on-pick effect
    }
}


// =============================================================================
// Tactic decision resolution
// =============================================================================

pub(super) fn apply_resolve_tactic_decision(
    state: &mut GameState,
    player_idx: usize,
    data: &TacticDecisionData,
) -> Result<ApplyResult, ApplyError> {
    match data {
        TacticDecisionData::ManaSteal { die_index } => {
            if !state.source.dice.get(*die_index)
                .is_some_and(|die| mana::can_select_mana_steal_die(state, player_idx, die))
            {
                return Err(ApplyError::InternalError("ManaSteal: die is unavailable".into()));
            }

            let die = &mut state.source.dice[*die_index];
            let die_id = die.id.clone();
            let color = die.color;

            // If stealing from another player, clear their stored_mana_die
            if let Some(ref prev_owner_id) = die.taken_by_player_id {
                if let Some(prev_owner) = state.players.iter_mut().find(|p| &p.id == prev_owner_id) {
                    prev_owner.tactic_state.stored_mana_die = None;
                }
            }

            die.taken_by_player_id = Some(state.players[player_idx].id.clone());

            // Store the stolen die reference
            state.players[player_idx].tactic_state.stored_mana_die = Some(StoredManaDie {
                die_id,
                color,
            });

            // Clear pending
            state.players[player_idx].pending.active = None;
        }

        TacticDecisionData::Preparation { deck_card_index } => {
            // Validate against actual deck (not snapshot — snapshot was for enumeration)
            let player = &mut state.players[player_idx];

            // Use the pending to get the snapshot card
            let card_id = if let Some(ActivePending::TacticDecision(PendingTacticDecision::Preparation { deck_snapshot })) = &player.pending.active {
                deck_snapshot.get(*deck_card_index).cloned()
            } else {
                None
            };

            let card_id = card_id.ok_or_else(|| {
                ApplyError::InternalError("Preparation: invalid deck card index".into())
            })?;

            // Remove first occurrence from actual deck
            if let Some(pos) = player.deck.iter().position(|c| *c == card_id) {
                player.deck.remove(pos);
                player.hand.push(card_id);
            }

            // Shuffle remaining deck
            let deck = &mut state.players[player_idx].deck;
            state.rng.shuffle(deck);

            // Clear pending
            state.players[player_idx].pending.active = None;
        }

        TacticDecisionData::SparingPowerStash => {
            let player = &mut state.players[player_idx];
            if !player.deck.is_empty() {
                let card = player.deck.remove(0);
                player.tactic_state.sparing_power_stored.push(card);
            }
            player.flags.insert(PlayerFlags::SPARING_POWER_USED_THIS_TURN);
            player.pending.active = None;
            player.flags.remove(PlayerFlags::BEFORE_TURN_TACTIC_PENDING);
        }

        TacticDecisionData::SparingPowerTake => {
            let player = &mut state.players[player_idx];
            let stored: Vec<CardId> = std::mem::take(&mut player.tactic_state.sparing_power_stored);
            player.hand.extend(stored);
            player
                .flags
                .insert(PlayerFlags::TACTIC_FLIPPED | PlayerFlags::SPARING_POWER_USED_THIS_TURN);
            player.pending.active = None;
            player.flags.remove(PlayerFlags::BEFORE_TURN_TACTIC_PENDING);
        }

        TacticDecisionData::LongNightActivate | TacticDecisionData::LongNightSkip => {
            let draw_limit = match state.players[player_idx].pending.active.take() {
                Some(ActivePending::TacticDecision(PendingTacticDecision::LongNight {
                    draw_limit,
                })) => draw_limit,
                other => {
                    state.players[player_idx].pending.active = other;
                    return Err(ApplyError::InternalError(
                        "No Long Night mid-draw decision pending".into(),
                    ));
                }
            };
            if matches!(data, TacticDecisionData::LongNightActivate) {
                end_turn::execute_long_night(state, player_idx);
                let drawn =
                    end_turn::draw_up_to_limit(&mut state.players[player_idx], draw_limit);
                if drawn > 0 {
                    state.players[player_idx].meditation_hand_limit_bonus = 0;
                }
            }
            // The pending tactic guarantees draw and cleanup have already run.
            // This also resumes game states saved before Long Night had a stage.
            state.players[player_idx].end_turn_step = EndTurnStage::AfterLongNight;
            return turn_flow::apply_end_turn(state, player_idx);
        }
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}


// =============================================================================
// Subset selection (auto-regressive)
// =============================================================================

pub(super) fn apply_subset_select(
    state: &mut GameState,
    player_idx: usize,
    index: usize,
    undo_stack: &mut UndoStack,
) -> Result<ApplyResult, ApplyError> {
    // Lazy creation: if no active pending, create SubsetSelectionState from combat context
    if state.players[player_idx].pending.active.is_none() {
        let combat = state
            .combat
            .as_ref()
            .ok_or_else(|| ApplyError::InternalError(
                "SubsetSelect: no pending and no combat".into(),
            ))?;

        let attack_type = match combat.phase {
            CombatPhase::RangedSiege => CombatType::Siege,
            CombatPhase::Attack => CombatType::Melee,
            _ => {
                return Err(ApplyError::InternalError(
                    "SubsetSelect: invalid combat phase for lazy creation".into(),
                ))
            }
        };

        let player_id_str = state.players[player_idx].id.as_str().to_string();
        let eligible = crate::legal_actions::combat::eligible_attack_targets(
            combat,
            attack_type,
            &state.active_modifiers,
            Some(&player_id_str),
        );

        if eligible.is_empty() {
            return Err(ApplyError::InternalError(
                "SubsetSelect: no eligible enemies".into(),
            ));
        }

        let pool_size = eligible.len();
        if index >= pool_size {
            return Err(ApplyError::InternalError(format!(
                "SubsetSelect: invalid or duplicate index {index}"
            )));
        }
        state.players[player_idx].pending.active =
            Some(ActivePending::SubsetSelection(SubsetSelectionState {
                kind: SubsetSelectionKind::AttackTargets {
                    attack_type,
                    eligible_instance_ids: eligible,
                },
                pool_size,
                max_selections: pool_size,
                min_selections: 1,
                selected: Vec::new(),
            }));
    }

    // Validate Mana Search priority rule before mutating state.
    if let Some(ActivePending::SubsetSelection(ss)) = &state.players[player_idx].pending.active {
        if index < ss.pool_size && !ss.selected.contains(&index) {
            if let SubsetSelectionKind::ManaSearch {
                rerollable_die_indices,
            } = &ss.kind
            {
                if !mana::is_mana_search_pool_index_selectable(
                    state,
                    rerollable_die_indices,
                    &ss.selected,
                    index,
                ) {
                    return Err(ApplyError::InternalError(
                        "SubsetSelect: Mana Search must pick gold (depleted) dice first".into(),
                    ));
                }
            }
        }
    }

    let combat = state.combat.as_deref();
    let ss = match &mut state.players[player_idx].pending.active {
        Some(ActivePending::SubsetSelection(ss)) => ss,
        _ => {
            return Err(ApplyError::InternalError(
                "SubsetSelect: no active SubsetSelection".into(),
            ))
        }
    };

    if index >= ss.pool_size || ss.selected.contains(&index) {
        return Err(ApplyError::InternalError(format!(
            "SubsetSelect: invalid or duplicate index {index}"
        )));
    }
    if let (SubsetSelectionKind::AttackTargets { eligible_instance_ids, .. }, Some(combat)) =
        (&ss.kind, combat)
    {
        if crate::combat_resolution::is_second_leader_selection(
            combat,
            eligible_instance_ids.as_slice(),
            &ss.selected,
            index,
        ) {
            return Err(ApplyError::InternalError(
                "SubsetSelect: an attack may target only one Faction Leader".into(),
            ));
        }
    }

    ss.selected.push(index);
    ss.selected.sort_unstable();

    // Auto-confirm if we've hit the max
    let should_auto_confirm = ss.selected.len() >= ss.max_selections;
    if should_auto_confirm {
        return finalize_subset_selection(state, player_idx, undo_stack);
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}


pub(super) fn apply_subset_confirm(
    state: &mut GameState,
    player_idx: usize,
    undo_stack: &mut UndoStack,
) -> Result<ApplyResult, ApplyError> {
    let min_ok = match &state.players[player_idx].pending.active {
        Some(ActivePending::SubsetSelection(ss)) => ss.selected.len() >= ss.min_selections,
        _ => false,
    };

    if !min_ok {
        return Err(ApplyError::InternalError(
            "SubsetConfirm: no active SubsetSelection or min not met".into(),
        ));
    }

    finalize_subset_selection(state, player_idx, undo_stack)
}


pub(super) fn finalize_subset_selection(
    state: &mut GameState,
    player_idx: usize,
    undo_stack: &mut UndoStack,
) -> Result<ApplyResult, ApplyError> {
    let ss = match state.players[player_idx].pending.active.take() {
        Some(ActivePending::SubsetSelection(ss)) => ss,
        other => {
            // Put it back and error
            state.players[player_idx].pending.active = other;
            return Err(ApplyError::InternalError(
                "finalize_subset_selection: no active SubsetSelection".into(),
            ));
        }
    };

    match ss.kind {
        SubsetSelectionKind::Rethink => {
            let player = &mut state.players[player_idx];

            // Discard selected cards from hand (descending index order preserves indices).
            let mut sorted_indices: Vec<usize> = ss.selected.to_vec();
            sorted_indices.sort_unstable_by(|a, b| b.cmp(a));

            let mut draw_count = 0usize;
            for &idx in &sorted_indices {
                if idx < player.hand.len() {
                    let card = player.hand.remove(idx);
                    player.discard.push(card);
                    draw_count += 1;
                }
            }

            // Draw that many cards from the Deed deck BEFORE shuffling discard back in.
            let actual_draw = draw_count.min(player.deck.len());
            for _ in 0..actual_draw {
                let card = player.deck.remove(0);
                player.hand.push(card);
            }

            // Shuffle discard pile back into Deed deck.
            if !player.discard.is_empty() {
                player.deck.append(&mut player.discard);
                let deck = &mut state.players[player_idx].deck;
                state.rng.shuffle(deck);
            }
            undo_stack.set_checkpoint();
        }
        SubsetSelectionKind::MidnightMeditation => {
            let player = &mut state.players[player_idx];

            // Remove selected cards from hand (descending index order preserves indices).
            let mut sorted_indices: Vec<usize> = ss.selected.to_vec();
            sorted_indices.sort_unstable_by(|a, b| b.cmp(a));

            let mut removed: Vec<CardId> = Vec::new();
            for &idx in &sorted_indices {
                if idx < player.hand.len() {
                    removed.push(player.hand.remove(idx));
                }
            }
            let draw_count = removed.len();

            // Shuffle ONLY the selected hand cards back into the Deed deck (leave discard untouched).
            if draw_count > 0 {
                player.deck.extend(removed);
                let deck = &mut state.players[player_idx].deck;
                state.rng.shuffle(deck);

                let player = &mut state.players[player_idx];
                let actual_draw = draw_count.min(player.deck.len());
                for _ in 0..actual_draw {
                    let card = player.deck.remove(0);
                    player.hand.push(card);
                }
            }
            undo_stack.set_checkpoint();
        }
        SubsetSelectionKind::ManaSearch { ref rerollable_die_indices } => {
            if !mana::validate_mana_search_selection(state, rerollable_die_indices, &ss.selected) {
                state.players[player_idx].pending.active = Some(ActivePending::SubsetSelection(ss));
                return Err(ApplyError::InternalError(
                    "Mana Search must pick gold (depleted) dice first".into(),
                ));
            }
            let selected: Option<Vec<_>> = ss.selected.iter().map(|&pool_index| {
                let index = *rerollable_die_indices.get(pool_index)?;
                let die = state.source.dice.get(index)?;
                (mana::is_in_source(state, die)
                    && !mana::is_gold_die_reroll_or_reset_blocked(state, die))
                    .then(|| die.id.clone())
            }).collect();
            let Some(die_ids) = selected else {
                state.players[player_idx].pending.active = Some(ActivePending::SubsetSelection(ss));
                return Err(ApplyError::InternalError("Mana Search die is no longer in the Source".into()));
            };
            for die_id in die_ids {
                mana::reroll_die(&mut state.source, &die_id, state.time_of_day, &mut state.rng);
            }
            state.players[player_idx].tactic_state.mana_search_used_this_turn = true;
            undo_stack.set_checkpoint();
        }
        SubsetSelectionKind::AttackTargets {
            attack_type,
            eligible_instance_ids,
        } => {
            // Map selected pool indices → actual instance IDs and store on CombatState.
            // Resolution happens later via ResolveAttack (rules: declare first, then play cards).
            let target_ids: Vec<CombatInstanceId> = ss
                .selected
                .iter()
                .map(|&pool_idx| eligible_instance_ids[pool_idx].clone())
                .collect();

            let combat = state
                .combat
                .as_mut()
                .ok_or_else(|| super::ApplyError::InternalError(
                    "AttackTargets: no combat".into(),
                ))?;
            combat.declared_attack_targets = Some(target_ids);
            combat.declared_attack_type = Some(attack_type);
        }
        SubsetSelectionKind::RestWoundDiscard { wound_hand_indices } => {
            // Discard selected wounds (reverse order to preserve indices).
            let mut sorted: Vec<usize> = ss
                .selected
                .iter()
                .map(|&pool_idx| wound_hand_indices[pool_idx])
                .collect();
            sorted.sort_unstable_by(|a, b| b.cmp(a));

            let player = &mut state.players[player_idx];
            for &hand_idx in &sorted {
                let wound = player.hand.remove(hand_idx);
                player.discard.push(wound);
            }

            // Finish rest.
            turn_flow::finish_rest(state, player_idx);
        }
        SubsetSelectionKind::DiscardCardsForAttack {
            eligible_hand_indices,
            attack_per_card,
            combat_type,
            element,
            source_card_id,
        } => {
            let mut sorted: Vec<usize> = ss
                .selected
                .iter()
                .filter_map(|&pool_idx| eligible_hand_indices.get(pool_idx).copied())
                .collect();
            sorted.sort_unstable_by(|a, b| b.cmp(a));

            let mut discarded_count = 0u32;
            {
                let player = &mut state.players[player_idx];
                for &hand_idx in &sorted {
                    if hand_idx < player.hand.len() {
                        let card = player.hand.remove(hand_idx);
                        player.discard.push(card);
                        discarded_count += 1;
                    }
                }
                if discarded_count > 0 {
                    player.flags.insert(PlayerFlags::DISCARDED_CARD_THIS_TURN);
                }
            }

            let continuation = std::mem::take(&mut state.players[player_idx].pending.continuation);
            let movement_bonus_applied =
                std::mem::take(&mut state.players[player_idx].pending.movement_bonus_applied);
            let mut entries = Vec::with_capacity(continuation.len() + usize::from(discarded_count > 0));
            if discarded_count > 0 {
                entries.push(mk_types::pending::ContinuationEntry {
                    effect: mk_types::effect::CardEffect::GainAttack {
                        amount: discarded_count * attack_per_card,
                        combat_type,
                        element,
                    },
                    source_card_id: source_card_id.clone(),
                });
            }
            entries.extend(continuation);

            if !entries.is_empty() {
                crate::effect_queue::continuation::run_continuation(
                    state,
                    player_idx,
                    entries,
                    crate::effect_queue::continuation::PendingChoiceAttribution::optional_card(
                        source_card_id,
                    )
                    .with_movement_bonus_applied(movement_bonus_applied),
                    Some(undo_stack),
                );
            }
        }
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}


// =============================================================================
// Activate tactic
// =============================================================================

pub(super) fn apply_activate_tactic(
    state: &mut GameState,
    player_idx: usize,
) -> Result<ApplyResult, ApplyError> {
    let player = &state.players[player_idx];
    let tactic_id = player
        .selected_tactic
        .as_ref()
        .cloned()
        .ok_or_else(|| ApplyError::InternalError("ActivateTactic: no selected tactic".into()))?;

    if player.flags.contains(PlayerFlags::TACTIC_FLIPPED) {
        return Err(ApplyError::InternalError(
            "ActivateTactic: tactic is already flipped".into(),
        ));
    }

    if player.pending.has_active() {
        return Err(ApplyError::InternalError(
            "ActivateTactic: cannot activate tactic while a pending choice is active".into(),
        ));
    }

    if let Some(ref pvp) = state.pvp_combat {
        match pvp.phase {
            PvpCombatPhase::DefenderAttendance => {
                if player_idx != pvp.defender_idx {
                    return Err(ApplyError::InternalError(
                        "ActivateTactic: only the PvP defender may activate a tactic during DefenderAttendance"
                            .into(),
                    ));
                }
                if pvp.defender_attendance.is_some() {
                    return Err(ApplyError::InternalError(
                        "ActivateTactic: cannot activate tactic after choosing PvP attendance"
                            .into(),
                    ));
                }
                if tactic_id.as_str() != TACTIC_MIDNIGHT_MEDITATION {
                    return Err(ApplyError::InternalError(
                        "ActivateTactic: only Midnight Meditation may be activated during DefenderAttendance"
                            .into(),
                    ));
                }
            }
            PvpCombatPhase::RangedSiege | PvpCombatPhase::Melee => {
                if pvp.sub_phase == PvpSubPhase::AssignDamage
                    || !crate::pvp::is_pvp_active_player(state, player_idx)
                    || tactic_id.as_str() != TACTIC_THE_RIGHT_MOMENT
                {
                    return Err(ApplyError::InternalError(
                        "ActivateTactic: only the active PvP actor may activate The Right Moment outside AssignDamage"
                            .into(),
                    ));
                }
            }
        }
    } else if let Some(ref combat) = state.combat {
        if combat.phase == CombatPhase::AssignDamage
            || tactic_id.as_str() != TACTIC_THE_RIGHT_MOMENT
        {
            return Err(ApplyError::InternalError(
                "ActivateTactic: only The Right Moment may be activated during combat outside AssignDamage"
                    .into(),
            ));
        }
    }

    match tactic_id.as_str() {
        TACTIC_THE_RIGHT_MOMENT => {
            if state.end_of_round_announced_by.is_some()
                || crate::cooperative_assault::is_extra_turn_forbidden(state, player_idx)
            {
                return Err(ApplyError::InternalError(
                    "ActivateTactic: The Right Moment is forbidden after end-of-round announcement, with flipped token, or during Step 8"
                        .into(),
                ));
            }
            state.players[player_idx]
                .flags
                .insert(PlayerFlags::TACTIC_FLIPPED);
            state.players[player_idx].tactic_state.extra_turn_pending = true;
        }
        TACTIC_LONG_NIGHT => {
            if !end_turn::can_activate_long_night(&state.players[player_idx]) {
                return Err(ApplyError::InternalError(
                    "ActivateTactic: Long Night requires an empty Deed deck and non-empty discard pile"
                        .into(),
                ));
            }
            end_turn::execute_long_night(state, player_idx);
        }
        TACTIC_MIDNIGHT_MEDITATION => {
            if !crate::legal_actions::can_activate_midnight_meditation(&state.players[player_idx]) {
                return Err(ApplyError::InternalError(
                    "ActivateTactic: Midnight Meditation requires a non-empty hand before moving or acting"
                        .into(),
                ));
            }
            let hand_len = state.players[player_idx].hand.len();
            state.players[player_idx]
                .flags
                .insert(PlayerFlags::TACTIC_FLIPPED);
            state.players[player_idx].pending.active =
                Some(ActivePending::SubsetSelection(SubsetSelectionState {
                    kind: SubsetSelectionKind::MidnightMeditation,
                    pool_size: hand_len,
                    max_selections: 5.min(hand_len),
                    min_selections: 0,
                    selected: Vec::new(),
                }));
        }
        other => {
            return Err(ApplyError::InternalError(format!(
                "ActivateTactic: unhandled tactic '{}'",
                other
            )));
        }
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}


// =============================================================================
// Reroll source dice (Mana Search)
// =============================================================================

pub(super) fn apply_initiate_mana_search(
    state: &mut GameState,
    player_idx: usize,
) -> Result<ApplyResult, ApplyError> {
    use mk_types::pending::{SubsetSelectionKind, SubsetSelectionState};

    let player = &state.players[player_idx];
    if player.tactic_state.mana_search_used_this_turn
        || player.flags.contains(PlayerFlags::TACTIC_FLIPPED)
    {
        return Err(ApplyError::InternalError(
            "InitiateManaSearch: tactic already used or flipped".into(),
        ));
    }
    if player.flags.contains(PlayerFlags::USED_MANA_FROM_SOURCE)
        || !player.used_die_ids.is_empty()
    {
        return Err(ApplyError::InternalError(
            "InitiateManaSearch: cannot use Mana Search after spending mana from the Source".into(),
        ));
    }

    // Compute rerollable die indices
    let rerollable: Vec<usize> = state
        .source
        .dice
        .iter()
        .enumerate()
        .filter(|(_, die)| {
            mana::is_in_source(state, die)
                && !mana::is_gold_die_reroll_or_reset_blocked(state, die)
        })
        .map(|(i, _)| i)
        .collect();

    if rerollable.is_empty() {
        return Err(ApplyError::InternalError(
            "InitiateManaSearch: no rerollable dice".into(),
        ));
    }

    let pool_size = rerollable.len();
    let max_selections = 2.min(pool_size); // Mana Search allows 1 or 2

    state.players[player_idx].pending.active =
        Some(ActivePending::SubsetSelection(SubsetSelectionState {
            kind: SubsetSelectionKind::ManaSearch {
                rerollable_die_indices: rerollable,
            },
            pool_size,
            max_selections,
            min_selections: 1,
            selected: Vec::new(),
        }));

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}



