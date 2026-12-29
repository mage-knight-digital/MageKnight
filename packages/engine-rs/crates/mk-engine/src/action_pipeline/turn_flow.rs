//! Thin delegators for card play, movement, explore, rest, end turn, and undo.

use mk_data::cards::CARD_WOUND;
use mk_data::skills::SKILL_KRANG_BATTLE_FRENZY;
use mk_types::enums::*;
use mk_types::events::GameEvent;
use mk_types::pending::{
    ActivePending, PendingRampagingChallenge, RampagingChallengeOrigin, SubsetSelectionKind,
    SubsetSelectionState,
};
use mk_types::state::*;

use crate::{card_play, combat, end_turn, movement};
use crate::undo::UndoStack;

use super::{ApplyError, ApplyResult};

pub(super) fn apply_play_card(
    state: &mut GameState,
    player_idx: usize,
    hand_index: usize,
    powered: bool,
    override_mana_color: Option<BasicManaColor>,
    undo_stack: &mut UndoStack,
) -> Result<ApplyResult, ApplyError> {
    card_play::play_card_with_undo(
        state,
        player_idx,
        hand_index,
        powered,
        override_mana_color,
        Some(undo_stack),
    )
        .map(|_| ApplyResult {
            needs_reenumeration: true,
            game_ended: false,
            events: Vec::new(),
        })
        .map_err(|e| ApplyError::InternalError(format!("play_card failed: {:?}", e)))
}

pub(super) fn apply_play_card_sideways(
    state: &mut GameState,
    player_idx: usize,
    hand_index: usize,
    sideways_as: SidewaysAs,
) -> Result<ApplyResult, ApplyError> {
    let player_id = state.players[player_idx].id.clone();
    let card_id = state.players[player_idx]
        .hand
        .get(hand_index)
        .cloned()
        .ok_or_else(|| ApplyError::InternalError("play_card_sideways: invalid hand index".into()))?;
    let total_value =
        card_play::play_card_sideways_with_value(state, player_idx, hand_index, sideways_as)
            .map_err(|e| ApplyError::InternalError(format!("play_card_sideways failed: {:?}", e)))?;
    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![GameEvent::CardPlayed {
            player_id,
            card_id,
            mode: mk_types::events::CardPlayMode::Sideways(sideways_as),
            // Base sideways value 1 is implied by mode: Sideways(_); record non-1 modifier values explicitly.
            effect_description: (total_value != 1).then(|| format!("{sideways_as:?} {total_value}")),
            mana_color: None,
        }],
    })
}

pub(super) fn apply_move(
    state: &mut GameState,
    player_idx: usize,
    target: mk_types::hex::HexCoord,
    undo_stack: &mut UndoStack,
) -> Result<ApplyResult, ApplyError> {
    if crate::cooperative_assault::is_in_cooperative_pre_move(state, player_idx) {
        crate::cooperative_assault::apply_city_entry(state, player_idx, target, undo_stack)?;
        return Ok(ApplyResult {
            needs_reenumeration: true,
            game_ended: false,
            events: Vec::new(),
        });
    }
    if crate::volkare_coop::is_in_pre_move(state, player_idx) {
        crate::volkare_coop::apply_pre_move_entry(state, player_idx, target, undo_stack)?;
        return Ok(ApplyResult {
            needs_reenumeration: true,
            game_ended: false,
            events: Vec::new(),
        });
    }
    movement::execute_move(state, player_idx, target)
        .map(|move_result| {
            if move_result.revealed_information || state.pvp_combat.is_some() {
                undo_stack.set_checkpoint();
            }
            ApplyResult {
                needs_reenumeration: true,
                game_ended: false,
                events: Vec::new(),
            }
        })
        .map_err(|e| ApplyError::InternalError(format!("execute_move failed: {:?}", e)))
}

pub(super) fn apply_explore(
    state: &mut GameState,
    player_idx: usize,
    target_center: mk_types::hex::HexCoord,
) -> Result<ApplyResult, ApplyError> {
    let player_id = state.players[player_idx].id.clone();
    let free_remaining = match state.players[player_idx].pending.active {
        Some(ActivePending::FreeExplore { remaining }) => Some(remaining),
        _ => None,
    };
    if let Some(remaining) = free_remaining {
        state.players[player_idx].pending.active = None;
        let tile_id = match movement::execute_free_explore(state, player_idx, target_center) {
            Ok(id) => id,
            Err(e) => {
                state.players[player_idx].pending.active =
                    Some(ActivePending::FreeExplore { remaining });
                return Err(ApplyError::InternalError(format!(
                    "execute_free_explore failed: {:?}",
                    e
                )));
            }
        };
        if remaining > 1
            && !crate::legal_actions::explore::enumerate_free_explore_targets(state).is_empty()
        {
            if state.players[player_idx].pending.active.is_none() {
                state.players[player_idx].pending.active = Some(ActivePending::FreeExplore {
                    remaining: remaining - 1,
                });
            } else {
                super::sites::queue_free_explores(state, player_idx, remaining - 1);
            }
        } else {
            super::sites::promote_site_reward(state, player_idx);
        }
        return Ok(ApplyResult {
            needs_reenumeration: true,
            game_ended: false,
            events: vec![GameEvent::TileExplored {
                player_id,
                tile_id,
                center: target_center,
            }],
        });
    }
    movement::execute_explore(state, player_idx, target_center)
        .map(|tile_id| ApplyResult {
            needs_reenumeration: true,
            game_ended: false,
            events: vec![GameEvent::TileExplored {
                player_id,
                tile_id,
                center: target_center,
            }],
        })
        .map_err(|e| ApplyError::InternalError(format!("execute_explore failed: {:?}", e)))
}

pub(super) fn apply_skip_free_explore(
    state: &mut GameState,
    player_idx: usize,
) -> Result<ApplyResult, ApplyError> {
    if !matches!(
        state.players[player_idx].pending.active,
        Some(ActivePending::FreeExplore { .. })
    ) {
        return Err(ApplyError::InternalError(
            "SkipFreeExplore: no active FreeExplore pending".into(),
        ));
    }
    state.players[player_idx].pending.active = None;
    super::sites::promote_site_reward(state, player_idx);
    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

fn enter_rampaging_challenge_combat(
    state: &mut GameState,
    player_idx: usize,
    pending: &PendingRampagingChallenge,
    undo_stack: &mut UndoStack,
) -> Result<(), ApplyError> {
    match pending.origin {
        RampagingChallengeOrigin::Voluntary | RampagingChallengeOrigin::Provocation => {
            let pos = state.players[player_idx].position;
            let mut entries: Vec<combat::CombatEnemyEntry> = pending
                .selected_hexes
                .iter()
                .flat_map(|&h| {
                    let walled =
                        pos.is_some_and(|p| movement::has_wall_between(&state.map, p, h));
                    movement::collect_rampaging_entries_at_hex(state, h)
                        .into_iter()
                        .map(move |entry| entry.with_wall_fortified(walled))
                })
                .collect();
            let pursuit_snapshot = crate::pursuit::snapshot_pursuit_turn(state, player_idx, false)
                .map_err(|e| ApplyError::InternalError(format!("Pursuit snapshot failed: {:?}", e)))?;
            if let Some(ref snap) = pursuit_snapshot {
                movement::extend_entries_dedup_pursuers(
                    &mut entries,
                    snap.attacking_entries.iter().cloned(),
                );
            }
            combat::execute_enter_combat_entries(
                state,
                player_idx,
                &entries,
                false,
                pending.selected_hexes.first().copied(),
                Default::default(),
            )
            .map_err(|e| ApplyError::InternalError(format!("enter_combat failed: {:?}", e)))?;
            if let Some(snap) = pursuit_snapshot {
                let mover_ids =
                    movement::filter_unengaged_pursuer_movers(snap.mover_ids, &entries);
                crate::pursuit::advance_pursuit_movers(
                    state,
                    player_idx,
                    mover_ids,
                    false,
                    None,
                    true,
                    snap.unflipped_count,
                );
            }
            Ok(())
        }
        RampagingChallengeOrigin::Assault {
            assault_origin,
            target,
            city_color,
            secondary_city_color,
            is_other_player_fortified_site,
        } => {
            let anchor = movement::city_anchor_coord(state, target);
            let mut site_entries = movement::collect_map_token_entries(state, &[anchor], true);
            site_entries.extend(crate::liberation::leaders_at(state, target));
            let rampaging_entries: Vec<combat::CombatEnemyEntry> = pending
                .selected_hexes
                .iter()
                .flat_map(|&h| {
                    let walled = movement::has_wall_between(&state.map, target, h);
                    movement::collect_rampaging_entries_at_hex(state, h)
                        .into_iter()
                        .map(move |entry| entry.with_wall_fortified(walled))
                })
                .collect();
            let pursuit_snapshot = crate::pursuit::snapshot_pursuit_turn(state, player_idx, true)
                .map_err(|e| ApplyError::InternalError(format!("Pursuit snapshot failed: {:?}", e)))?;
            let mut all_entries: Vec<combat::CombatEnemyEntry> = site_entries
                .into_iter()
                .chain(rampaging_entries)
                .collect();
            if let Some(ref snap) = pursuit_snapshot {
                movement::extend_entries_dedup_pursuers(
                    &mut all_entries,
                    snap.attacking_entries.iter().cloned(),
                );
            }
            movement::enter_assault_combat(
                state,
                player_idx,
                &all_entries,
                movement::AssaultCombatParams {
                    assault_origin,
                    entry_hex: target,
                    combat_hex: anchor,
                    city_color,
                    secondary_city_color,
                    is_other_player_fortified_site,
                },
            )
            .map_err(|e| {
                ApplyError::InternalError(format!("enter_assault_combat failed: {:?}", e))
            })?;
            if let Some(snap) = pursuit_snapshot {
                let mover_ids =
                    movement::filter_unengaged_pursuer_movers(snap.mover_ids, &all_entries);
                crate::pursuit::advance_pursuit_movers(
                    state,
                    player_idx,
                    mover_ids,
                    false,
                    None,
                    true,
                    snap.unflipped_count,
                );
            }
            Ok(())
        }
        RampagingChallengeOrigin::VolkareAssault {
            assault_origin,
            target,
        } => {
            movement::enter_volkare_assault_combat(
                state,
                player_idx,
                &pending.selected_hexes,
                assault_origin,
                target,
            )
            .map_err(|e| {
                ApplyError::InternalError(format!("enter_volkare_assault_combat failed: {:?}", e))
            })?;
            // Rolling Volkare's mana die and revealing army tokens is irreversible.
            undo_stack.set_checkpoint();
            Ok(())
        }
    }
}

pub(super) fn apply_challenge_rampaging(
    state: &mut GameState,
    player_idx: usize,
    hex: mk_types::hex::HexCoord,
) -> Result<ApplyResult, ApplyError> {
    if crate::cooperative_assault::is_in_cooperative_pre_move(state, player_idx) {
        crate::cooperative_assault::apply_pre_move_challenge_rampaging(state, player_idx, hex)?;
        return Ok(ApplyResult {
            needs_reenumeration: true,
            game_ended: false,
            events: Vec::new(),
        });
    }
    let pos = state.players[player_idx]
        .position
        .ok_or_else(|| ApplyError::InternalError("ChallengeRampaging: player has no position".into()))?;
    if crate::pvp::is_sharing_non_exempt_hex(state, player_idx) {
        return Err(ApplyError::InternalError(
            "ChallengeRampaging: cannot challenge while sharing a non-exempt hex".into(),
        ));
    }
    if pos.distance(hex) != 1 {
        return Err(ApplyError::InternalError(
            "ChallengeRampaging: target hex is not adjacent".into(),
        ));
    }

    if !state.map.hexes.contains_key(&hex.key()) {
        return Err(ApplyError::InternalError("ChallengeRampaging: hex not found".into()));
    }
    if !movement::hex_has_active_rampaging(state, hex) {
        return Err(ApplyError::InternalError(
            "ChallengeRampaging: hex has no active rampaging enemies".into(),
        ));
    }

    let remaining: Vec<mk_types::hex::HexCoord> = movement::find_adjacent_rampaging_hexes(state, pos)
        .into_iter()
        .filter(|&h| h != hex)
        .collect();

    if remaining.is_empty() {
        let walled = movement::has_wall_between(&state.map, pos, hex);
        let mut entries: Vec<combat::CombatEnemyEntry> =
            movement::collect_rampaging_entries_at_hex(state, hex)
                .into_iter()
                .map(|entry| entry.with_wall_fortified(walled))
                .collect();
        let pursuit_snapshot = crate::pursuit::snapshot_pursuit_turn(state, player_idx, false)
            .map_err(|e| ApplyError::InternalError(format!("Pursuit snapshot failed: {:?}", e)))?;
        if let Some(ref snap) = pursuit_snapshot {
            movement::extend_entries_dedup_pursuers(
                &mut entries,
                snap.attacking_entries.iter().cloned(),
            );
        }
        combat::execute_enter_combat_entries(
            state,
            player_idx,
            &entries,
            false,
            Some(hex),
            Default::default(),
        )
        .map_err(|e| ApplyError::InternalError(format!("enter_combat failed: {:?}", e)))?;
        if let Some(snap) = pursuit_snapshot {
            let mover_ids = movement::filter_unengaged_pursuer_movers(snap.mover_ids, &entries);
            crate::pursuit::advance_pursuit_movers(
                state,
                player_idx,
                mover_ids,
                false,
                None,
                true,
                snap.unflipped_count,
            );
        }
    } else {
        state.players[player_idx].pending.active = Some(
            ActivePending::ChallengeRampagingSelection(PendingRampagingChallenge {
                selected_hexes: vec![hex],
                available_hexes: remaining,
                origin: RampagingChallengeOrigin::Voluntary,
            }),
        );
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

pub(super) fn apply_add_rampaging_hex(
    state: &mut GameState,
    player_idx: usize,
    hex: mk_types::hex::HexCoord,
    undo_stack: &mut UndoStack,
) -> Result<ApplyResult, ApplyError> {
    let mut pending = match state.players[player_idx].pending.active.take() {
        Some(ActivePending::ChallengeRampagingSelection(p)) => p,
        other => {
            state.players[player_idx].pending.active = other;
            return Err(ApplyError::InternalError(
                "AddRampagingHex: active pending is not ChallengeRampagingSelection".into(),
            ));
        }
    };

    let Some(idx) = pending.available_hexes.iter().position(|&h| h == hex) else {
        state.players[player_idx].pending.active =
            Some(ActivePending::ChallengeRampagingSelection(pending));
        return Err(ApplyError::InternalError(
            "AddRampagingHex: hex not in available_hexes".into(),
        ));
    };

    pending.available_hexes.remove(idx);
    pending.selected_hexes.push(hex);

    if pending.available_hexes.is_empty() {
        enter_rampaging_challenge_combat(state, player_idx, &pending, undo_stack)?;
    } else {
        state.players[player_idx].pending.active =
            Some(ActivePending::ChallengeRampagingSelection(pending));
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

pub(super) fn apply_confirm_rampaging_challenge(
    state: &mut GameState,
    player_idx: usize,
    undo_stack: &mut UndoStack,
) -> Result<ApplyResult, ApplyError> {
    let pending = match state.players[player_idx].pending.active.take() {
        Some(ActivePending::ChallengeRampagingSelection(p)) => p,
        other => {
            state.players[player_idx].pending.active = other;
            return Err(ApplyError::InternalError(
                "ConfirmRampagingChallenge: active pending is not ChallengeRampagingSelection"
                    .into(),
            ));
        }
    };

    enter_rampaging_challenge_combat(state, player_idx, &pending, undo_stack)?;

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

pub(crate) fn end_turn_result_to_apply(
    result: Result<end_turn::EndTurnResult, end_turn::EndTurnError>,
    state: &GameState,
) -> Result<ApplyResult, ApplyError> {
    match result {
        Ok(end_turn::EndTurnResult::GameEnded) => Ok(ApplyResult {
            needs_reenumeration: true,
            game_ended: true,
            events: Vec::new(),
        }),
        Ok(end_turn::EndTurnResult::RoundEnded {
            new_round,
            darkness_check,
        }) => {
            let ended_round = new_round.saturating_sub(1);
            let mut events = Vec::new();
            events.push(GameEvent::RoundEnded { round: ended_round });
            if let Some(check) = darkness_check {
                events.push(GameEvent::DarknessCheck {
                    round: ended_round,
                    die_1: check.die_1,
                    die_2: check.die_2,
                    darkness_fallen: check.darkness_fallen,
                });
            }
            // After round end, a new round starts for the active player (current_tactic_selector
            // during TacticsSelection, falling back to the first active player).
            if let Some(player_id) = crate::legal_actions::active_player_id(state)
                .cloned()
                .or_else(|| end_turn::active_players(state).next().map(|p| p.id.clone()))
            {
                events.push(GameEvent::TurnStarted {
                    player_id,
                    round: state.round,
                    time_of_day: state.time_of_day,
                });
            }
            Ok(ApplyResult {
                needs_reenumeration: true,
                game_ended: false,
                events,
            })
        }
        Ok(end_turn::EndTurnResult::NextPlayer { next_player_idx }) => {
            let mut events = Vec::new();
            if let Some(player) = state.players.get(next_player_idx) {
                events.push(GameEvent::TurnStarted {
                    player_id: player.id.clone(),
                    round: state.round,
                    time_of_day: state.time_of_day,
                });
            }
            Ok(ApplyResult {
                needs_reenumeration: true,
                game_ended: false,
                events,
            })
        }
        Ok(end_turn::EndTurnResult::VolkareInteraction
        | end_turn::EndTurnResult::AwaitingTacticRemoval
        | end_turn::EndTurnResult::AwaitingLevelUpRewards
        | end_turn::EndTurnResult::AwaitingEndTurnChoice) => Ok(ApplyResult {
            needs_reenumeration: true,
            game_ended: false,
            events: Vec::new(),
        }),
        Err(e) => Err(ApplyError::InternalError(format!(
            "end_turn failed: {:?}",
            e
        ))),
    }
}

/// Voluntarily announce end of round (multiplayer).
/// All other players get exactly one final turn each.
pub(super) fn apply_announce_end_of_round(
    state: &mut GameState,
    player_idx: usize,
) -> Result<ApplyResult, ApplyError> {
    if state.pending_cooperative_assault_end_turn.is_some()
        || state.players[player_idx]
            .flags
            .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED)
    {
        return Err(ApplyError::InternalError(
            "AnnounceEndOfRound: forbidden with flipped Round Order token or during cooperative Step 8"
                .into(),
        ));
    }
    if state.players[player_idx]
        .flags
        .contains(PlayerFlags::HAS_MOVED_THIS_TURN)
        && !crate::pvp::eligible_pvp_targets(state, player_idx).is_empty()
    {
        return Err(ApplyError::InternalError(
            "AnnounceEndOfRound: cannot dodge mandatory PvP after moving onto an occupied hex"
                .into(),
        ));
    }
    let player_id = state.players[player_idx].id.clone();
    state.end_of_round_announced_by = Some(player_id.clone());

    // All OTHER active players get one final turn
    state.players_with_final_turn = end_turn::active_players(state)
        .filter(|p| p.id != player_id)
        .map(|p| p.id.clone())
        .collect();

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

pub(super) fn apply_end_turn(state: &mut GameState, player_idx: usize) -> Result<ApplyResult, ApplyError> {
    if crate::cooperative_assault::is_in_cooperative_pre_move(state, player_idx) {
        crate::cooperative_assault::skip_unaffordable_entry(state, player_idx)?;
        return Ok(ApplyResult {
            needs_reenumeration: true,
            game_ended: false,
            events: Vec::new(),
        });
    }
    if crate::volkare_coop::is_in_pre_move(state, player_idx) {
        crate::volkare_coop::skip_unaffordable_entry(state, player_idx)?;
        return Ok(ApplyResult {
            needs_reenumeration: true,
            game_ended: false,
            events: Vec::new(),
        });
    }
    end_turn_result_to_apply(end_turn::end_turn(state, player_idx), state)
}

/// Check core `DeclareRest` preconditions without allocating.
///
/// WHY: Shared across `legal_actions::turn_options`, pre-Pursuit dispatch validation, and
/// `apply_declare_rest` so enumeration and execution cannot drift. Bare `IS_INTERACTING`
/// (without `HAS_TAKEN_ACTION_THIS_TURN`) is intentionally checked only during enumeration
/// so `apply_declare_rest` can clear any lingering interaction flag.
pub(crate) fn declare_rest_violation(
    state: &GameState,
    player_idx: usize,
) -> Option<&'static str> {
    let Some(player) = state.players.get(player_idx) else {
        return Some("DeclareRest: invalid player index");
    };
    if player.flags.contains(PlayerFlags::IS_RESTING) {
        return Some("DeclareRest: player is already resting");
    }
    if state.combat.is_some() || state.pvp_combat.is_some() {
        return Some("DeclareRest: cannot rest during combat");
    }
    if player.pending.has_active() {
        return Some("DeclareRest: cannot rest while pending choice is active");
    }
    if player.hand.is_empty() {
        return Some("DeclareRest: cannot rest with an empty hand");
    }
    if player.flags.contains(PlayerFlags::HAS_MOVED_THIS_TURN) {
        return Some("DeclareRest: cannot rest after moving this turn");
    }
    if player
        .flags
        .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN)
    {
        return Some("DeclareRest: cannot rest after taking an action this turn");
    }
    if !crate::pvp::eligible_pvp_targets(state, player_idx).is_empty() {
        return Some(
            "DeclareRest: cannot rest while sharing a non-exempt hex with an eligible PvP target",
        );
    }
    None
}

pub(crate) fn validate_declare_rest(
    state: &GameState,
    player_idx: usize,
) -> Result<(), ApplyError> {
    match declare_rest_violation(state, player_idx) {
        None => Ok(()),
        Some(msg) => Err(ApplyError::InternalError(msg.into())),
    }
}

pub(super) fn apply_declare_rest(
    state: &mut GameState,
    player_idx: usize,
) -> Result<ApplyResult, ApplyError> {
    validate_declare_rest(state, player_idx)?;
    let player = &mut state.players[player_idx];
    player.flags.remove(PlayerFlags::IS_INTERACTING);
    player.flags.insert(PlayerFlags::IS_RESTING);
    player.flags.insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

pub(super) fn apply_complete_rest(
    state: &mut GameState,
    player_idx: usize,
    discard_hand_index: Option<usize>,
) -> Result<ApplyResult, ApplyError> {
    let player = &mut state.players[player_idx];

    if let Some(idx) = discard_hand_index {
        if idx >= player.hand.len() {
            return Err(ApplyError::InternalError(format!(
                "CompleteRest discard index {} out of range (hand len {})",
                idx,
                player.hand.len()
            )));
        }

        let chosen_card = player.hand[idx].clone();
        let is_wound = chosen_card.as_str() == CARD_WOUND;
        let has_non_wound = player
            .hand
            .iter()
            .any(|c| c.as_str() != CARD_WOUND);

        if has_non_wound {
            // Standard rest: discard chosen non-wound card, then let agent choose wounds.
            if is_wound {
                return Err(ApplyError::InternalError(
                    "Standard rest: must discard a non-wound card".into(),
                ));
            }
            // Remove chosen card first (by index).
            player.hand.remove(idx);
            player.discard.push(chosen_card);

            // Check if wounds remain in hand — if so, enter SubsetSelection.
            let wound_hand_indices: Vec<usize> = player
                .hand
                .iter()
                .enumerate()
                .filter(|(_, c)| c.as_str() == CARD_WOUND)
                .map(|(i, _)| i)
                .collect();

            if !wound_hand_indices.is_empty() {
                let pool_size = wound_hand_indices.len();
                player.pending.active = Some(ActivePending::SubsetSelection(
                    SubsetSelectionState {
                        kind: SubsetSelectionKind::RestWoundDiscard { wound_hand_indices },
                        pool_size,
                        max_selections: pool_size,
                        min_selections: 0,
                        selected: Vec::new(),
                    },
                ));
                return Ok(ApplyResult {
                    needs_reenumeration: true,
                    game_ended: false,
                    events: Vec::new(),
                });
            }
            // No wounds — fall through to finish rest immediately.
        } else {
            // Slow recovery: hand is all wounds — discard only the chosen wound.
            player.hand.remove(idx);
            player.discard.push(chosen_card);
        }
    }
    // else: empty hand — no discard needed.

    finish_rest(state, player_idx);

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

/// Finalize rest: clear IS_RESTING, set HAS_RESTED + PLAYED_CARD flags,
/// and flip Krang's Battle Frenzy back face-up.
pub(super) fn finish_rest(state: &mut GameState, player_idx: usize) {
    let player = &mut state.players[player_idx];
    player.flags.remove(PlayerFlags::IS_INTERACTING);
    player.flags.remove(PlayerFlags::IS_RESTING);
    player.flags.insert(PlayerFlags::HAS_RESTED_THIS_TURN);
    player
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    player
        .skill_flip_state
        .flipped_skills
        .retain(|s| s.as_str() != SKILL_KRANG_BATTLE_FRENZY);
}

/// Forfeit turn: minimal reset without site benefits, then advance turn.
pub(super) fn apply_forfeit_turn(
    state: &mut GameState,
    player_idx: usize,
) -> Result<ApplyResult, ApplyError> {
    end_turn_result_to_apply(end_turn::forfeit_turn(state, player_idx), state)
}

pub(super) fn apply_resolve_pity_wound(
    state: &mut GameState,
    player_idx: usize,
    remove_wound: bool,
) -> Result<ApplyResult, ApplyError> {
    if state.round_phase != RoundPhase::TacticsSelection {
        return Err(ApplyError::InternalError(
            "ResolvePityWound: not in TacticsSelection phase".into(),
        ));
    }
    if !matches!(
        state.players[player_idx].pending.active,
        Some(ActivePending::PityWoundChoice)
    ) {
        return Err(ApplyError::InternalError(
            "ResolvePityWound: no active PityWoundChoice".into(),
        ));
    }

    // Validate wound availability before mutating state.
    let wound_idx = if remove_wound {
        let idx = state.players[player_idx]
            .deck
            .iter()
            .position(|c| c.as_str() == CARD_WOUND)
            .ok_or_else(|| {
                ApplyError::InternalError(
                    "ResolvePityWound: no Wound card in deck to remove".into(),
                )
            })?;
        Some(idx)
    } else {
        None
    };

    if let Some(idx) = wound_idx {
        state.players[player_idx].deck.remove(idx);
        if let Some(ref mut count) = state.wound_pile_count {
            *count = count.saturating_add(1);
        }
    }

    state.players[player_idx].pending.active = None;
    if std::mem::take(&mut state.players[player_idx].pending_drafted_aa_insert) {
        crate::draft_at_start::begin_drafted_aa_insert_or_draw(state, player_idx);
    } else {
        end_turn::finish_player_round_draw_and_maintenance(state, player_idx);
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

pub(super) fn apply_undo(
    state: &mut GameState,
    undo_stack: &mut UndoStack,
) -> Result<ApplyResult, ApplyError> {
    if undo_stack.restore_preserving_epoch(state) {
        Ok(ApplyResult {
            needs_reenumeration: true,
            game_ended: false,
            events: Vec::new(),
        })
    } else {
        Err(ApplyError::InternalError("Undo stack empty".to_string()))
    }
}
