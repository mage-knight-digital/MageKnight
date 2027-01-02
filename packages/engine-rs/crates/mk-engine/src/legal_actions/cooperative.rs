//! Legal action enumeration for cooperative assaults.
//!
//! Two entry points:
//! - `enumerate_pending_cooperative_assault()` — modal guard called during `PlayerTurns`
//!   immediately after immediate blocking pendings while a proposal is awaiting answers
//! - `enumerate_cooperative_actions()` — called during normal turn enumeration
//!   to allow the initiator to propose

use mk_types::enums::*;
use mk_types::legal_action::LegalAction;
use mk_types::state::*;

use crate::cooperative_assault;
use crate::undo::UndoStack;

/// Modal legal action gate while a cooperative assault proposal is awaiting responses.
///
/// Positions, participants, and the garrison split are validated only when the proposal is made,
/// so moving, fighting, ending the turn, or out-of-turn interactive skill returns must wait until
/// the proposal is answered or withdrawn.
///
/// Returns `None` when no proposal is pending or outside `PlayerTurns`.
pub(super) fn enumerate_pending_cooperative_assault(
    state: &GameState,
    player_idx: usize,
    undo: &UndoStack,
) -> Option<Vec<LegalAction>> {
    if state.round_phase != RoundPhase::PlayerTurns {
        return None;
    }
    let proposal = state.pending_cooperative_assault.as_ref()?;

    if cooperative_assault::is_pending_cooperative_responder(proposal, player_idx) {
        return Some(vec![
            LegalAction::RespondToCooperativeProposal { accept: true },
            LegalAction::RespondToCooperativeProposal { accept: false },
        ]);
    }

    if proposal.proposer_idx == player_idx {
        let mut actions = vec![LegalAction::CancelCooperativeProposal];
        if super::is_active_player(state, player_idx) && undo.can_undo() {
            actions.push(LegalAction::Undo);
        }
        return Some(actions);
    }

    Some(Vec::new())
}

/// Enumerate legal actions during the active participant's cooperative assault
/// Pre-Move window (`state.cooperative_assault.is_some()` and `state.combat.is_none()`).
///
/// Allows cards (including Move/Healing), non-combat unit abilities, healing pool,
/// skills, interactive skill returns, skill flip backs, faction tokens, banners,
/// voluntary `ChallengeRampaging` for hexes adjacent to the target city (FAQ S14),
/// fixed-cost `Move { target: city_coord, cost: 2 }` when `move_points >= 2` (FAQ S10),
/// and `Undo`. Deadlock safeguard: emits `EndTurn` (invoking `skip_unaffordable_entry`)
/// ONLY when `move_points < 2` and zero other non-Undo actions exist.
pub(super) fn enumerate_cooperative_pre_move(
    state: &GameState,
    player_idx: usize,
    undo: &UndoStack,
    actions: &mut Vec<LegalAction>,
) {
    let Some(coop) = state.cooperative_assault.as_ref() else {
        return;
    };
    let Some(participant) = coop.participants.get(coop.active_participant_idx) else {
        return;
    };

    enumerate_pre_move_common(state, player_idx, actions);

    // Deadlock safeguard: emit EndTurn before optional voluntary challenges when unable
    // to afford entry and zero other non-Undo actions exist.
    let move_points = state.players[player_idx].move_points;
    let entry_cost = cooperative_assault::entry_move_cost(state, player_idx, coop);
    let can_skip_unaffordable = move_points < entry_cost && actions.is_empty();

    // Voluntary rampaging challenges around the target hex the participant enters (FAQ S14).
    let entry_coord = cooperative_assault::entry_coord_for_participant(
        state,
        coop.city_coord,
        participant.assault_origin,
    );
    for hex in crate::movement::find_adjacent_rampaging_hexes(state, entry_coord) {
        if !participant.challenged_rampaging_hexes.contains(&hex) {
            actions.push(LegalAction::ChallengeRampaging { hex });
        }
    }

    // City entry is a fixed 2 Move (FAQ S10); a Faction Leader's space costs its
    // effective terrain cost.
    if move_points >= entry_cost && !participant.entered {
        actions.push(LegalAction::Move {
            target: coop.city_coord,
            cost: entry_cost,
        });
    }

    if can_skip_unaffordable {
        actions.push(LegalAction::EndTurn);
    }

    if undo.can_undo() {
        actions.push(LegalAction::Undo);
    }
}

fn enumerate_pre_move_common(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    super::cards::enumerate_normal_cards(state, player_idx, actions);
    super::units::enumerate_unit_activations(state, player_idx, actions);
    super::units::enumerate_healing_pool_actions(state, player_idx, actions);
    super::skills::enumerate_skill_activations(state, player_idx, actions);
    super::returnable_skills::enumerate_returnable_skills(state, player_idx, actions);
    super::skills::enumerate_skill_flip_backs(state, player_idx, actions);
    super::faction_tokens::enumerate_faction_token_actions(state, player_idx, actions);
    super::turn_options::enumerate_banner_assignments(state, player_idx, actions);
    super::turn_options::enumerate_banner_courage(state, player_idx, actions);
    if state.players[player_idx]
        .flags
        .contains(PlayerFlags::IS_PEACEFUL_MOMENT_HEALING)
        && !state.players[player_idx].pending.has_active()
    {
        actions.push(LegalAction::BeginPeacefulMomentHealing);
    }
    if super::turn_options::can_activate_tactic(state, player_idx) {
        actions.push(LegalAction::ActivateTactic);
    }
    if super::turn_options::can_initiate_mana_search(state, player_idx) {
        actions.push(LegalAction::InitiateManaSearch);
    }
}

/// Modal gate for Volkare cooperative Defense `Proposing` and Assault/Defense `AwaitingResponses`.
pub(super) fn enumerate_pending_volkare_coop(
    state: &GameState,
    player_idx: usize,
    undo: &UndoStack,
) -> Option<Vec<LegalAction>> {
    if state.round_phase != RoundPhase::PlayerTurns {
        return None;
    }
    let coop = state.pending_volkare_coop.as_ref()?;
    match coop.phase {
        VolkareCoopPhase::Proposing => {
            if player_idx != coop.proposer_idx {
                return Some(Vec::new());
            }
            let mut actions = Vec::new();
            if let Ok((elite_total, common_total)) =
                crate::volkare_coop::volkare_army_group_totals(state)
            {
                let distributions = crate::volkare_coop::generate_volkare_distributions(
                    &coop.eligible_defender_idxs,
                    elite_total,
                    common_total,
                    true,
                );
                for distribution in distributions {
                    let invited_player_idxs: Vec<usize> = distribution
                        .iter()
                        .filter(|e| {
                            e.player_idx != player_idx && e.elite_count + e.common_count >= 1
                        })
                        .map(|e| e.player_idx)
                        .collect();
                    actions.push(LegalAction::ProposeVolkareCoop {
                        invited_player_idxs,
                        distribution,
                    });
                }
            }
            actions.push(LegalAction::DeclineVolkareCoopDefense);
            Some(actions)
        }
        VolkareCoopPhase::AwaitingResponses => {
            if crate::volkare_coop::is_pending_responder(coop, player_idx) {
                return Some(vec![
                    LegalAction::RespondToVolkareCoop { accept: true },
                    LegalAction::RespondToVolkareCoop { accept: false },
                ]);
            }
            if coop.mode == VolkareCoopMode::Assault && coop.proposer_idx == player_idx {
                let mut actions = vec![LegalAction::CancelVolkareCoop];
                if super::is_active_player(state, player_idx) && undo.can_undo() {
                    actions.push(LegalAction::Undo);
                }
                return Some(actions);
            }
            Some(Vec::new())
        }
        VolkareCoopPhase::AwaitingAttention
        | VolkareCoopPhase::PreMove
        | VolkareCoopPhase::InCombat => None,
    }
}

/// Enumerate legal actions during the active participant's Volkare cooperative
/// Pre-Move window (`state.pending_volkare_coop` in `PreMove`).
pub(super) fn enumerate_volkare_coop_pre_move(
    state: &GameState,
    player_idx: usize,
    undo: &UndoStack,
    actions: &mut Vec<LegalAction>,
) {
    let Some(coop) = state.pending_volkare_coop.as_ref() else {
        return;
    };
    let Some(participant) = coop.participants.get(coop.active_participant_idx) else {
        return;
    };

    enumerate_pre_move_common(state, player_idx, actions);

    let move_points = state.players[player_idx].move_points;
    let entry_cost = crate::volkare_coop::entry_move_cost(state, player_idx, coop);
    let can_skip_unaffordable = move_points < entry_cost && actions.is_empty();

    if move_points >= entry_cost && !participant.entered {
        actions.push(LegalAction::Move {
            target: coop.volkare_coord,
            cost: entry_cost,
        });
    }

    if can_skip_unaffordable {
        actions.push(LegalAction::EndTurn);
    }

    if undo.can_undo() {
        actions.push(LegalAction::Undo);
    }
}

/// Enumerate cooperative assault proposals during a normal turn.
///
/// Emits a Propose variant per valid split of each adjacent unconquered city or
/// active Faction Leader space.
pub(super) fn enumerate_cooperative_actions(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    let player = &state.players[player_idx];

    // Can't propose if end of round announced or scenario end triggered (rulebook §2a)
    if state.end_of_round_announced_by.is_some() || state.scenario_end_triggered {
        return;
    }

    // Can't propose if already taken action this turn
    if player
        .flags
        .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN)
    {
        return;
    }

    // Can't propose if token is flipped
    if player
        .flags
        .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED)
    {
        return;
    }

    // Find adjacent unconquered cities with garrison
    let player_pos = match player.position {
        Some(p) => p,
        None => return,
    };

    // Can't propose from a space occupied by another player (FAQ S9)
    if !crate::pvp::other_players_on_hex(state, player_idx, player_pos).is_empty() {
        return;
    }

    let mut visited_anchors = std::collections::BTreeSet::new();
    for neighbor in player_pos.neighbors() {
        let anchor = crate::movement::city_anchor_coord(state, neighbor);
        if !visited_anchors.insert((anchor.q, anchor.r)) {
            continue;
        }
        // An unconquered city, or an active Faction Leader's space.
        let Ok((target, garrison_size)) =
            cooperative_assault::resolve_cooperative_target(state, anchor)
        else {
            continue;
        };

        // Find eligible invitees for this target
        let invitees = cooperative_assault::find_eligible_invitees(state, player_idx, anchor);
        if invitees.is_empty() {
            continue;
        }

        // Rulebook §3a: the proposer invites one or more suitable Heroes and may exclude
        // any suitable Hero. Enumerate all non-empty subsets in deterministic order.
        for subset in non_empty_subsets(&invitees) {
            let distributions = cooperative_assault::generate_distributions(
                target,
                player_idx,
                &subset,
                garrison_size,
            );
            for dist in distributions {
                actions.push(LegalAction::ProposeCooperativeAssault {
                    hex_coord: anchor,
                    invited_player_idxs: subset.clone(),
                    distribution: dist,
                });
            }
        }
    }

    // Volkare Cooperative Assault proposals (when adjacent to active Volkare).
    if state.pending_volkare_coop.is_none()
        && state.pending_cooperative_assault.is_none()
        && state.cooperative_assault.is_none()
        && state.pending_volkare_attack.is_none()
    {
        if let Some(volkare_coord) = state
            .volkare
            .as_ref()
            .and_then(|v| v.position)
            .filter(|&coord| crate::volkare::is_volkare_at(state, coord))
        {
            if cooperative_assault::is_adjacent(player_pos, volkare_coord) {
                let invitees = crate::volkare_coop::find_eligible_assault_invitees(
                    state,
                    player_idx,
                    volkare_coord,
                );
                if !invitees.is_empty() {
                    if let Ok((elite_total, common_total)) =
                        crate::volkare_coop::volkare_army_group_totals(state)
                    {
                        for subset in non_empty_subsets(&invitees) {
                            let mut participants = Vec::with_capacity(1 + subset.len());
                            participants.push(player_idx);
                            participants.extend_from_slice(&subset);
                            for distribution in crate::volkare_coop::generate_volkare_distributions(
                                &participants,
                                elite_total,
                                common_total,
                                false,
                            ) {
                                actions.push(LegalAction::ProposeVolkareCoop {
                                    invited_player_idxs: subset.clone(),
                                    distribution,
                                });
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Generate all non-empty subsets of `items` in deterministic order (by ascending size,
/// preserving the relative order of `items`).
fn non_empty_subsets(items: &[usize]) -> Vec<Vec<usize>> {
    fn combinations(
        items: &[usize],
        start: usize,
        remaining: usize,
        current: &mut Vec<usize>,
        out: &mut Vec<Vec<usize>>,
    ) {
        if remaining == 0 {
            out.push(current.clone());
            return;
        }
        let max_start = items.len().saturating_sub(remaining);
        let Some(candidates) = items.get(start..=max_start) else {
            return;
        };
        for (offset, &item) in candidates.iter().enumerate() {
            current.push(item);
            combinations(items, start + offset + 1, remaining - 1, current, out);
            current.pop();
        }
    }

    let mut subsets = Vec::new();
    let mut current = Vec::with_capacity(items.len());
    for size in 1..=items.len() {
        combinations(items, 0, size, &mut current, &mut subsets);
    }
    subsets
}
