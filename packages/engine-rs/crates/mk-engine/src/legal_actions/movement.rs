use mk_types::hex::HexDirection;
use mk_types::legal_action::LegalAction;
use mk_types::modifier::RuleOverride;
use mk_types::state::{GameState, PlayerFlags};

use crate::card_play::is_rule_active;
use crate::movement::{
    evaluate_move_step, find_adjacent_rampaging_hexes, is_space_bending_move_distance,
};

use super::utils::all_wounds_blocks_turn;

/// Enumerate ChallengeRampaging actions — adjacent hexes with rampaging enemies.
///
/// Available when player hasn't taken an action or combatted this turn,
/// is not resting, and is not in combat.
pub(super) fn enumerate_challenges(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    let player = &state.players[player_idx];

    // Cannot challenge while resting, after an action, or while in combat.
    // Note: MOVEMENT_ENDED_THIS_TURN (e.g. Druid Nights glade marking) still allows
    // challenging an adjacent rampaging enemy because it is an Action taken after movement.
    if player.position.is_none()
        || player.flags.contains(PlayerFlags::IS_RESTING)
        || player
            .flags
            .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN)
        || crate::pvp::is_sharing_non_exempt_hex(state, player_idx)
    {
        return;
    }

    let pos = player.position.unwrap();
    for hex in find_adjacent_rampaging_hexes(state, pos) {
        actions.push(LegalAction::ChallengeRampaging { hex });
    }
}

pub(super) fn enumerate_moves(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    let player = &state.players[player_idx];

    // Early exit conditions.
    if player.position.is_none()
        || player.flags.contains(PlayerFlags::IS_RESTING)
        || player
            .flags
            .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN)
        || player
            .flags
            .contains(PlayerFlags::PURSUIT_RESOLVED_THIS_TURN)
        || player
            .flags
            .contains(PlayerFlags::MOVEMENT_ENDED_THIS_TURN)
        || player.move_points == 0
        || all_wounds_blocks_turn(state, player)
    {
        return;
    }

    let pos = player.position.unwrap();
    let mut targets = Vec::new();

    let space_bending = is_rule_active(state, player_idx, RuleOverride::SpaceBendingAdjacency);

    if space_bending {
        // SpaceBendingAdjacency: can move to any passable hex within distance 2.
        for hex_state in state.map.hexes.values() {
            let coord = hex_state.coord;
            if !is_space_bending_move_distance(pos, coord) {
                continue;
            }
            let entry = evaluate_move_step(state, player_idx, pos, coord);
            if entry.block_reason.is_some() {
                continue;
            }
            if let Some(cost) = entry.cost {
                if player.move_points >= cost {
                    targets.push((coord, cost));
                }
            }
        }
    } else {
        for dir in &HexDirection::ALL {
            let neighbor = pos.neighbor(*dir);
            let entry = evaluate_move_step(state, player_idx, pos, neighbor);

            if entry.block_reason.is_some() {
                continue;
            }

            if let Some(cost) = entry.cost {
                if player.move_points >= cost {
                    targets.push((neighbor, cost));
                }
            }
        }
    }

    // Sort by (q, r) for determinism.
    targets.sort_by(|a, b| a.0.q.cmp(&b.0.q).then(a.0.r.cmp(&b.0.r)));

    for (target, cost) in targets {
        actions.push(LegalAction::Move { target, cost });
    }

    for (target, cost) in crate::dungeon_lords::compute_underground_travel_targets(
        state,
        player_idx,
        pos,
        player.move_points,
    ) {
        actions.push(LegalAction::UndergroundTravel { target, cost });
    }
}
