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

    // Deadlock safeguard: emit EndTurn before optional voluntary challenges when unable
    // to afford entry and zero other non-Undo actions exist.
    let move_points = state.players[player_idx].move_points;
    let can_skip_unaffordable = move_points < 2 && actions.is_empty();

    // Voluntary rampaging challenges around the target city (FAQ S14).
    for hex in crate::movement::find_adjacent_rampaging_hexes(state, coop.city_coord) {
        if !participant.challenged_rampaging_hexes.contains(&hex) {
            actions.push(LegalAction::ChallengeRampaging { hex });
        }
    }

    // Fixed-cost city entry (2 Move, ignores Wasteland terrain cost per FAQ S10).
    if move_points >= 2 && !participant.entered_city {
        actions.push(LegalAction::Move {
            target: coop.city_coord,
            cost: 2,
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

        let garrison_size = cooperative_assault::city_garrison_size(state, neighbor, hex_state);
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
