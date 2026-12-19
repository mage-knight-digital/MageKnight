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

        if site.site_type != SiteType::City
            || site.is_conquered
            || !state.scenario_config.cities_can_be_entered
        {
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
