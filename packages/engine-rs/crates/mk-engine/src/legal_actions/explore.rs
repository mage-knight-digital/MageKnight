use mk_types::enums::{MapShape, PredefinedTileTier, TileId};
use mk_types::hex::{HexCoord, HexDirection, TILE_HEX_OFFSETS};
use mk_types::legal_action::LegalAction;
use mk_types::modifier::RuleOverride;
use mk_types::state::{GameState, PlayerFlags};

use crate::card_play::is_rule_active;

use super::utils::must_slow_recover;

pub(super) fn enumerate_explores(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    let player = &state.players[player_idx];

    let explore_cost = crate::movement::get_effective_explore_cost_for_state(state, player_idx);

    // NoExploration modifier blocks all exploration.
    if is_rule_active(state, player_idx, RuleOverride::NoExploration) {
        return;
    }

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
        || crate::movement::available_explore_points(state, player_idx) < explore_cost
        || must_slow_recover(player)
    {
        return;
    }

    // Need tiles available.
    if state.map.tile_deck.countryside.is_empty() && state.map.tile_deck.core.is_empty() {
        return;
    }

    let pos = player.position.unwrap();

    let next_tile_is_core = state.map.tile_deck.countryside.is_empty();

    let explore_distance = if is_rule_active(state, player_idx, RuleOverride::ExtendedExplore) { 2 } else { 1 };

    for target_center in eligible_explore_slots(state, pos, next_tile_is_core, explore_distance) {
        actions.push(LegalAction::Explore { target_center });
    }
}

/// Slot-based eligible free-explore targets anywhere on the map (no hero proximity check).
pub(crate) fn enumerate_free_explore_targets(state: &GameState) -> Vec<HexCoord> {
    if state.map.tile_deck.countryside.is_empty() && state.map.tile_deck.core.is_empty() {
        return Vec::new();
    }
    let next_tile_is_core = state.map.tile_deck.countryside.is_empty();
    eligible_explore_slots_inner(state, None, next_tile_is_core)
}

/// Slot-based eligible explore targets for a given distance (shared by normal explore
/// and *Mystical Map*). Enforces overlap, adjacency, and Wedge coastline rules.
pub(crate) fn eligible_explore_slots(
    state: &GameState,
    pos: HexCoord,
    next_tile_is_core: bool,
    explore_distance: u32,
) -> Vec<HexCoord> {
    eligible_explore_slots_inner(state, Some((pos, explore_distance)), next_tile_is_core)
}

fn eligible_explore_slots_inner(
    state: &GameState,
    proximity: Option<(HexCoord, u32)>,
    next_tile_is_core: bool,
) -> Vec<HexCoord> {
    let is_predefined = state.scenario_config.map_shape == MapShape::Predefined;
    let mut candidates: Vec<(HexCoord, std::collections::BTreeSet<TileId>)> = Vec::new();

    for slot in state.map.tile_slots.values() {
        if slot.filled {
            continue;
        }

        if is_predefined {
            // Predefined maps draw from the slot's designated tier pile and skip coastline/adjacency rules.
            let tier_has_tile = match slot.slot_tier {
                Some(PredefinedTileTier::Countryside) => !state.map.tile_deck.countryside.is_empty(),
                Some(PredefinedTileTier::Core) => !state.map.tile_deck.core.is_empty(),
                None => false,
            };
            if !tier_has_tile {
                continue;
            }
        } else if next_tile_is_core
            && (is_coastline_slot(slot, state.scenario_config.map_shape, &state.map.tile_slots)
                || (state
                    .map
                    .tile_deck
                    .core
                    .first()
                    .is_some_and(|&t| mk_data::tiles::is_city_tile(t))
                    && !state
                        .map
                        .tile_deck
                        .core
                        .iter()
                        .any(|&t| !mk_data::tiles::is_city_tile(t))
                    && crate::faction_scenarios::is_forbidden_city_slot(state, slot)))
        {
            // Coastline filtering & scenario Southern-city bans (aligned with execute_explore_with_params).
            continue;
        }

        let target_center = slot.coord;

        // Check: no hex overlap with existing map.
        let would_overlap = TILE_HEX_OFFSETS.iter().any(|offset| {
            let hex = HexCoord::new(target_center.q + offset.q, target_center.r + offset.r);
            state.map.hexes.contains_key(&hex.key())
        });
        if would_overlap {
            continue;
        }

        // Check: at least one hex adjacent to the existing map.
        let adj = collect_adjacent_tile_ids(state, target_center);
        if adj.is_empty() {
            continue;
        }

        // Check: player is close enough to explore (skipped for Free Explore).
        if let Some((pos, explore_distance)) = proximity {
            if !is_player_near_target_tile(pos, target_center, explore_distance) {
                continue;
            }
        }

        candidates.push((target_center, adj));
    }

    if is_predefined {
        return candidates.into_iter().map(|(coord, _)| coord).collect();
    }

    filter_adjacent_explore_slots(state, next_tile_is_core, &candidates)
}

/// Check if the player is near enough to any hex of a target tile to explore.
fn is_player_near_target_tile(
    player_pos: HexCoord,
    target_center: HexCoord,
    explore_distance: u32,
) -> bool {
    TILE_HEX_OFFSETS.iter().any(|offset| {
        let hex = HexCoord::new(target_center.q + offset.q, target_center.r + offset.r);
        player_pos.distance(hex) <= explore_distance
    })
}

/// Check if a tile slot is on a Wedge coastline where Core tiles are forbidden.
///
/// Per Mage Knight rulebook (`docs/rules/rulebook.md:1144-1163`), banning Core tiles
/// on the leftmost/rightmost coastline lane is specific to `MapShape::Wedge` ("one extra
/// rule"). `Open3`/`Open4`/`Open5` maps bound column width and exclude hexes behind
/// StartingB's coastline via `tile_slots`, without banning Core tiles on outer columns
/// (which would softlock 3- and 4-column Open maps).
pub(crate) fn is_coastline_slot(
    slot: &mk_types::state::TileSlot,
    map_shape: mk_types::enums::MapShape,
    all_slots: &std::collections::BTreeMap<String, mk_types::state::TileSlot>,
) -> bool {
    if slot.row == 0
        || map_shape == MapShape::Predefined
        || crate::setup::open_map_col_bounds(map_shape).is_some()
    {
        return false;
    }

    let (min_col, max_col) = row_column_bounds(slot.row, all_slots);
    slot.column == min_col || slot.column == max_col
}

/// The first and last columns of a row of tile slots.
pub(crate) fn row_column_bounds(
    row: u32,
    all_slots: &std::collections::BTreeMap<String, mk_types::state::TileSlot>,
) -> (i32, i32) {
    all_slots
        .values()
        .filter(|s| s.row == row)
        .fold((i32::MAX, i32::MIN), |(min, max), s| {
            (min.min(s.column), max.max(s.column))
        })
}

/// Collect the set of distinct tile IDs that are adjacent to a tile placed at `target_center`.
fn collect_adjacent_tile_ids(
    state: &GameState,
    target_center: HexCoord,
) -> std::collections::BTreeSet<TileId> {
    let mut adj = std::collections::BTreeSet::new();
    for offset in TILE_HEX_OFFSETS.iter() {
        let hex = HexCoord::new(target_center.q + offset.q, target_center.r + offset.r);
        for dir in HexDirection::ALL {
            let neighbor = hex.neighbor(dir);
            if let Some(hex_state) = state.map.hexes.get(&neighbor.key()) {
                adj.insert(hex_state.tile_id);
            }
        }
    }
    adj
}

/// Check if any tile in `adjacent_tile_ids` is itself adjacent to at least 2 other tiles.
///
/// This implements the countryside placement alternative: a countryside tile can be placed
/// adjacent to a tile that borders at least two other tiles, even if the countryside tile
/// itself is only adjacent to one tile.
fn has_well_connected_neighbor(
    state: &GameState,
    adjacent_tile_ids: &std::collections::BTreeSet<TileId>,
) -> bool {
    for adj_tile_id in adjacent_tile_ids {
        // Find the center coord of this adjacent tile.
        let Some(placement) = state.map.tiles.iter().find(|t| t.tile_id == *adj_tile_id) else {
            continue;
        };
        let center = placement.center_coord;
        let mut neighbor_tiles = std::collections::BTreeSet::new();
        for offset in TILE_HEX_OFFSETS.iter() {
            let hex = HexCoord::new(center.q + offset.q, center.r + offset.r);
            for dir in HexDirection::ALL {
                let neighbor = hex.neighbor(dir);
                if let Some(hex_state) = state.map.hexes.get(&neighbor.key()) {
                    if hex_state.tile_id != *adj_tile_id {
                        neighbor_tiles.insert(hex_state.tile_id);
                    }
                }
            }
        }
        if neighbor_tiles.len() >= 2 {
            return true;
        }
    }
    false
}

/// Apply tile-type adjacency rules to candidate explore targets.
///
/// Rules (from Mage Knight rulebook):
/// - Countryside tiles: must be adjacent to ≥2 tiles, OR adjacent to a tile
///   that itself borders ≥2 other tiles.
/// - Core tiles: must be adjacent to ≥2 tiles.
///
/// If no candidate satisfies the rule, all candidates are offered as a fallback
/// (this handles the early game when only the starting tile exists).
fn filter_adjacent_explore_slots(
    state: &GameState,
    next_tile_is_core: bool,
    candidates: &[(HexCoord, std::collections::BTreeSet<TileId>)],
) -> Vec<HexCoord> {
    let mut accepted = Vec::new();
    for (target, adj_tiles) in candidates {
        let passes = if next_tile_is_core {
            adj_tiles.len() >= 2
        } else {
            adj_tiles.len() >= 2 || has_well_connected_neighbor(state, adj_tiles)
        };

        if passes {
            accepted.push(*target);
        }
    }

    // Fallback: only when the starting tile is the sole tile on the map,
    // the first countryside placement can't satisfy the 2-tile rule.
    // Once 2+ tiles exist, enforce the adjacency rules strictly.
    if accepted.is_empty() && !next_tile_is_core && state.map.tiles.len() == 1 {
        return candidates.iter().map(|(target, _)| *target).collect();
    }
    accepted
}
