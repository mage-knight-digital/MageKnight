//! Legal action enumeration for cooperative assaults.
//!
//! Three entry points:
//! - `enumerate_cooperative_response()` — called before the active-player guard
//!   to allow invited (non-active) players to respond to proposals
//! - `enumerate_pending_proposal()` — called before normal turn enumeration to
//!   hold the initiator's turn until the proposal is answered or withdrawn
//! - `enumerate_cooperative_actions()` — called during normal turn enumeration
//!   to allow the initiator to propose

use mk_types::enums::*;
use mk_types::legal_action::LegalAction;
use mk_types::state::*;

use crate::cooperative_assault;
use crate::undo::UndoStack;

fn is_pending_responder(proposal: &CooperativeAssaultProposal, player_idx: usize) -> bool {
    proposal.invited_player_idxs.contains(&player_idx)
        && !proposal.accepted_player_idxs.contains(&player_idx)
}

/// Return the first invited player index who has not yet accepted a pending cooperative proposal.
pub(super) fn next_pending_responder_idx(state: &GameState) -> Option<usize> {
    let proposal = state.pending_cooperative_assault.as_ref()?;
    proposal
        .invited_player_idxs
        .iter()
        .copied()
        .find(|&idx| is_pending_responder(proposal, idx))
}

/// Check if a non-active player should receive cooperative assault response actions.
///
/// Returns `Some(actions)` if the player is an invited non-respondent,
/// `None` if normal enumeration should continue.
pub(super) fn enumerate_cooperative_response(
    state: &GameState,
    player_idx: usize,
) -> Option<Vec<LegalAction>> {
    let proposal = state.pending_cooperative_assault.as_ref()?;

    // Only invited players who haven't responded yet
    if !is_pending_responder(proposal, player_idx) {
        return None;
    }

    Some(vec![
        LegalAction::RespondToCooperativeProposal { accept: true },
        LegalAction::RespondToCooperativeProposal { accept: false },
    ])
}

/// Restrict the initiator to withdrawing their proposal while invitees decide.
///
/// Positions, participants, and the garrison split are validated only when the proposal is made,
/// so moving, fighting, or ending the turn would let an invitee accept a stale assault.
///
/// Returns `None` if the player has no proposal pending.
pub(super) fn enumerate_pending_proposal(
    state: &GameState,
    player_idx: usize,
    undo: &UndoStack,
) -> Option<Vec<LegalAction>> {
    let proposal = state.pending_cooperative_assault.as_ref()?;
    if proposal.proposer_idx != player_idx {
        return None;
    }

    let mut actions = vec![LegalAction::CancelCooperativeProposal];
    if undo.can_undo() {
        actions.push(LegalAction::Undo);
    }
    Some(actions)
}

/// Enumerate cooperative assault proposals during a normal turn.
///
/// Emits a Propose variant per valid split of each adjacent unconquered city.
pub(super) fn enumerate_cooperative_actions(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    let player = &state.players[player_idx];

    // Can't propose if end of round announced
    if state.end_of_round_announced_by.is_some() {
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
    let space_occupied = state.players.iter().enumerate().any(|(idx, other)| {
        idx != player_idx && other.position == Some(player_pos)
    });
    if space_occupied {
        return;
    }

    for neighbor in player_pos.neighbors() {
        let hex_key = neighbor.key();
        let hex_state = match state.map.hexes.get(&hex_key) {
            Some(h) => h,
            None => continue,
        };

        let site = match hex_state.site.as_ref() {
            Some(s) => s,
            None => continue,
        };

        if site.site_type != SiteType::City || site.is_conquered {
            continue;
        }

        let garrison_size = hex_state.enemies.len() as u32;
        if garrison_size == 0 {
            continue;
        }

        // Find eligible invitees for this city
        let invitees = cooperative_assault::find_eligible_invitees(state, player_idx, neighbor);
        if invitees.is_empty() {
            continue;
        }

        // Generate all valid distributions and emit a Propose action for each
        let distributions =
            cooperative_assault::generate_distributions(player_idx, &invitees, garrison_size);
        for dist in distributions {
            actions.push(LegalAction::ProposeCooperativeAssault {
                hex_coord: neighbor,
                invited_player_idxs: invitees.clone(),
                distribution: dist,
            });
        }
    }
}
