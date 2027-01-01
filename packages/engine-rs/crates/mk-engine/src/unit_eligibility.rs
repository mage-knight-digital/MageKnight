//! Shared eligibility rules for effects and abilities that target player units.

use mk_types::enums::{CombatContext, UnitState};
use mk_types::state::{GameState, PlayerUnit};

/// Whether `unit_instance_id` may currently be targeted or used under an active
/// Maze/Labyrinth action restriction (both Move-spending sub-phase and combat).
pub(crate) fn is_unit_allowed_by_maze_restriction(
    state: &GameState,
    player_idx: usize,
    unit_instance_id: &str,
) -> bool {
    let player = &state.players[player_idx];
    if let Some(ref entry) = player.maze_entry {
        return entry
            .chosen_unit_instance_id
            .as_ref()
            .is_some_and(|id| id.as_str() == unit_instance_id);
    }
    if let Some(ref combat) = state.combat {
        if combat.allowed_unit_instance_id.is_some()
            || combat.combat_context == CombatContext::MazeOrLabyrinth
        {
            return combat.units_allowed
                && combat
                    .allowed_unit_instance_id
                    .as_ref()
                    .is_some_and(|id| id.as_str() == unit_instance_id);
        }
    }
    true
}

/// Check whether a Ready Unit effect has a legal target allowed by any active Maze/Labyrinth restriction.
pub(crate) fn has_allowed_ready_unit_target(
    state: &GameState,
    player_idx: usize,
    max_level: u8,
) -> bool {
    has_allowed_unit_target(state, player_idx, |unit| {
        unit.level <= max_level && is_ready_unit_target(unit)
    })
}

/// Check whether a Heal Unit effect has a legal target allowed by any active Maze/Labyrinth restriction.
pub(crate) fn has_allowed_heal_unit_target(
    state: &GameState,
    player_idx: usize,
    max_level: u8,
) -> bool {
    has_allowed_unit_target(state, player_idx, |unit| {
        unit.level <= max_level && is_heal_unit_target(unit)
    })
}

/// Check whether any wounded unit is allowed by any active Maze/Labyrinth restriction.
pub(crate) fn has_allowed_wounded_unit(state: &GameState, player_idx: usize) -> bool {
    has_allowed_unit_target(state, player_idx, is_heal_unit_target)
}

/// Check whether any spent unit is allowed by any active Maze/Labyrinth restriction.
pub(crate) fn has_allowed_spent_unit(state: &GameState, player_idx: usize) -> bool {
    has_allowed_unit_target(state, player_idx, is_ready_unit_target)
}

/// Minimum level among spent units allowed by any active Maze/Labyrinth restriction.
pub(crate) fn min_spent_allowed_unit_level(state: &GameState, player_idx: usize) -> Option<u8> {
    state.players[player_idx]
        .units
        .iter()
        .filter(|unit| {
            is_ready_unit_target(unit)
                && is_unit_allowed_by_maze_restriction(state, player_idx, unit.instance_id.as_str())
        })
        .map(|unit| unit.level)
        .min()
}

/// Indices of spent units at or below `max_level` that are Maze-allowed and affordable
/// at `cost_per_level * unit.level` Influence.
pub(crate) fn eligible_spent_unit_indices_for_influence(
    state: &GameState,
    player_idx: usize,
    max_level: u8,
    cost_per_level: u32,
) -> Vec<usize> {
    let influence = state.players[player_idx].influence_points;
    allowed_unit_indices(state, player_idx, |unit| {
        is_ready_unit_target(unit)
            && unit.level <= max_level
            && influence >= (unit.level as u32).saturating_mul(cost_per_level)
    })
}

/// Check whether at least one spent unit can be readied by paying
/// `cost_per_level * unit.level` Influence (respecting `max_level` and Maze restriction).
pub(crate) fn has_eligible_spent_unit_for_influence(
    state: &GameState,
    player_idx: usize,
    max_level: u8,
    cost_per_level: u32,
) -> bool {
    let influence = state.players[player_idx].influence_points;
    has_allowed_unit_target(state, player_idx, |unit| {
        is_ready_unit_target(unit)
            && unit.level <= max_level
            && influence >= (unit.level as u32).saturating_mul(cost_per_level)
    })
}

fn has_allowed_unit_target(
    state: &GameState,
    player_idx: usize,
    is_eligible: impl Fn(&PlayerUnit) -> bool,
) -> bool {
    state.players[player_idx].units.iter().any(|unit| {
        is_eligible(unit)
            && is_unit_allowed_by_maze_restriction(state, player_idx, unit.instance_id.as_str())
    })
}

/// Return indices of units matching `is_eligible` that obey any active Maze/Labyrinth restriction.
pub(crate) fn allowed_unit_indices(
    state: &GameState,
    player_idx: usize,
    is_eligible: impl Fn(&PlayerUnit) -> bool,
) -> Vec<usize> {
    state.players[player_idx]
        .units
        .iter()
        .enumerate()
        .filter(|(_, unit)| {
            is_eligible(unit)
                && is_unit_allowed_by_maze_restriction(state, player_idx, unit.instance_id.as_str())
        })
        .map(|(index, _)| index)
        .collect()
}

/// Return spent units at or below the level cap that a Ready Unit effect can target.
pub(crate) fn ready_unit_target_indices(units: &[PlayerUnit], max_level: u8) -> Vec<usize> {
    eligible_unit_indices(units, max_level, is_ready_unit_target)
}

/// Return wounded units at or below the level cap that a Heal Unit effect can target.
pub(crate) fn heal_unit_target_indices(units: &[PlayerUnit], max_level: u8) -> Vec<usize> {
    eligible_unit_indices(units, max_level, is_heal_unit_target)
}

/// Return spent units that Peaceful Moment can refresh with the available influence.
pub(crate) fn peaceful_moment_refresh_target_indices(
    units: &[PlayerUnit],
    influence: u32,
) -> Vec<usize> {
    units
        .iter()
        .enumerate()
        .filter(|(_, unit)| {
            unit.state == UnitState::Spent && (unit.level as u32 * 2) <= influence
        })
        .map(|(index, _)| index)
        .collect()
}

fn eligible_unit_indices(
    units: &[PlayerUnit],
    max_level: u8,
    is_eligible: impl Fn(&PlayerUnit) -> bool,
) -> Vec<usize> {
    units
        .iter()
        .enumerate()
        .filter(|(_, unit)| unit.level <= max_level && is_eligible(unit))
        .map(|(index, _)| index)
        .collect()
}

fn is_ready_unit_target(unit: &PlayerUnit) -> bool {
    unit.state == UnitState::Spent
}

fn is_heal_unit_target(unit: &PlayerUnit) -> bool {
    unit.wounded
}

#[cfg(test)]
mod tests {
    use super::*;
    use mk_data::units::UNIT_PEASANTS;

    #[test]
    fn ready_unit_targets_require_spent_state_and_respect_level_cap() {
        let mut spent_in_cap = crate::make_unit("spent_in_cap", UNIT_PEASANTS, 1, false);
        spent_in_cap.state = UnitState::Spent;
        let ready_in_cap = crate::make_unit("ready_in_cap", UNIT_PEASANTS, 1, false);
        let mut spent_over_cap = crate::make_unit("spent_over_cap", UNIT_PEASANTS, 3, false);
        spent_over_cap.state = UnitState::Spent;
        let units = vec![spent_in_cap, ready_in_cap, spent_over_cap];

        assert_eq!(ready_unit_target_indices(&units, 1), vec![0]);
        assert!(!ready_unit_target_indices(&units, 0).contains(&0));
    }

    #[test]
    fn heal_unit_targets_require_wounds_and_respect_level_cap() {
        let units = vec![
            crate::make_unit("wounded_in_cap", UNIT_PEASANTS, 1, true),
            crate::make_unit("healthy_in_cap", UNIT_PEASANTS, 1, false),
            crate::make_unit("wounded_over_cap", UNIT_PEASANTS, 3, true),
        ];

        assert_eq!(heal_unit_target_indices(&units, 1), vec![0]);
        assert!(!heal_unit_target_indices(&units, 0).contains(&0));
    }
}
