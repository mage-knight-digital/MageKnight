//! What a scenario's map looks like once every tile is on the table.
//!
//! The setup screens show this before a game starts. Real games grow their maps
//! by exploring, so this is one possible result rather than the one players get.

use mk_types::enums::{MapShape, PredefinedTileTier};
use mk_types::state::{MapState, TilePlacement, TileSlot};

use crate::legal_actions::explore::{is_coastline_slot, row_column_bounds};

/// Deal the rest of a freshly set up map's tile deck into its free slots.
///
/// Tiles come off the deck in the order players would draw them, and each one
/// goes to the free slot nearest the start, middle of the row first. Core tiles
/// skip the coastline, as they do when exploring. Predefined maps match each
/// tile to a free slot of the same `slot_tier`.
pub fn example_map(map: &MapState, shape: MapShape) -> Vec<TilePlacement> {
    example_map_inner(map, shape, None)
}

/// Deal remaining tiles while honoring scenario placement bans (e.g., Life and Death Open4 Southern city ban).
pub fn example_map_for_state(
    map: &MapState,
    state: &mk_types::state::GameState,
) -> Vec<TilePlacement> {
    example_map_inner(map, state.scenario_config.map_shape, Some(state))
}

fn example_map_inner(
    map: &MapState,
    shape: MapShape,
    state: Option<&mk_types::state::GameState>,
) -> Vec<TilePlacement> {
    let mut free_slots: Vec<&TileSlot> = map.tile_slots.values().filter(|s| !s.filled).collect();
    free_slots.sort_by_key(|slot| {
        let (first, last) = row_column_bounds(slot.row, &map.tile_slots);
        (slot.row, (2 * slot.column - first - last).abs(), slot.column)
    });

    let countryside = map.tile_deck.countryside.iter().map(|&tile| (tile, false));
    let core = map.tile_deck.core.iter().map(|&tile| (tile, true));

    let mut placed = map.tiles.clone();
    for (tile_id, is_core) in countryside.chain(core) {
        let is_city = mk_data::tiles::is_city_tile(tile_id);
        let index = free_slots
            .iter()
            .position(|slot| {
                if shape == MapShape::Predefined {
                    let needed = if is_core {
                        PredefinedTileTier::Core
                    } else {
                        PredefinedTileTier::Countryside
                    };
                    slot.slot_tier == Some(needed)
                } else {
                    let forbidden_city = is_city
                        && state.is_some_and(|st| {
                            crate::faction_scenarios::is_forbidden_city_slot(st, slot)
                        });
                    !(is_core && is_coastline_slot(slot, shape, &map.tile_slots))
                        && !forbidden_city
                }
            })
            .expect("map shapes generate more slots than the scenario has tiles");
        placed.push(TilePlacement {
            tile_id,
            center_coord: free_slots.remove(index).coord,
            revealed: true,
            rotation: 0,
            revealed_by: None,
        });
    }
    placed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup::{create_solo_game_with_scenario, place_initial_tiles};
    use mk_data::scenarios::{get_scenario, ALL_SCENARIO_IDS};
    use mk_data::tiles::get_tile_hexes;
    use mk_types::enums::{Hero, TileId};
    use mk_types::state::ScenarioConfig;
    use std::collections::BTreeSet;

    /// Centres of touching tiles are always this many hexes apart.
    const TOUCHING_TILE_DISTANCE: u32 = 3;

    fn example_for(scenario_id: &str) -> (ScenarioConfig, MapState, Vec<TilePlacement>) {
        let config = get_scenario(scenario_id).unwrap();
        let mut state =
            create_solo_game_with_scenario(1, Hero::Arythea, config.clone(), scenario_id);
        place_initial_tiles(&mut state);
        let placed = example_map_for_state(&state.map, &state);
        (config, state.map, placed)
    }

    fn touching<'a>(
        tile: &TilePlacement,
        others: &'a [TilePlacement],
    ) -> impl Iterator<Item = &'a TilePlacement> {
        let center = tile.center_coord;
        others
            .iter()
            .filter(move |other| other.center_coord.distance(center) == TOUCHING_TILE_DISTANCE)
    }

    #[test]
    fn deals_every_tile_once_without_overlap() {
        for id in ALL_SCENARIO_IDS {
            let (config, _, placed) = example_for(id);
            let total = 1
                + config.countryside_tile_count
                + config.core_tile_count
                + config.city_tile_count
                + u32::from(config.volkare_return.is_some() || config.volkare_quest.is_some());
            assert_eq!(placed.len() as u32, total, "{id}");

            let tiles: BTreeSet<TileId> = placed.iter().map(|t| t.tile_id).collect();
            assert_eq!(tiles.len(), placed.len(), "{id} repeats a tile");

            let mut covered = BTreeSet::new();
            for tile in &placed {
                for hex in get_tile_hexes(tile.tile_id).unwrap() {
                    let coord = crate::movement::rotated_world_coord(
                        tile.center_coord,
                        hex.local,
                        0,
                    );
                    assert!(covered.insert(coord.key()), "{id} overlaps at {coord:?}");
                }
            }
        }
    }

    /// Rulebook: a new tile borders two others, or a countryside tile borders
    /// one that does.
    #[test]
    fn every_tile_could_have_been_explored_in_that_order() {
        for id in ALL_SCENARIO_IDS {
            let (_, map, placed) = example_for(id);
            for (index, tile) in placed.iter().enumerate().skip(map.tiles.len()) {
                let earlier = &placed[..index];
                let is_core = map.tile_deck.core.contains(&tile.tile_id);
                let borders_two = touching(tile, earlier).count() >= 2;
                let borders_connected =
                    touching(tile, earlier).any(|other| touching(other, earlier).count() >= 2);
                assert!(
                    borders_two || (!is_core && borders_connected),
                    "{id} could not place {:?} at {:?}",
                    tile.tile_id,
                    tile.center_coord
                );
            }
        }
    }

    #[test]
    fn keeps_core_tiles_off_a_wedge_coastline() {
        for id in ALL_SCENARIO_IDS {
            let (config, map, placed) = example_for(id);
            for tile in placed
                .iter()
                .filter(|t| map.tile_deck.core.contains(&t.tile_id))
            {
                let slot = &map.tile_slots[&tile.center_coord.key()];
                assert!(
                    !is_coastline_slot(slot, config.map_shape, &map.tile_slots),
                    "{id} puts {:?} on the coast",
                    tile.tile_id
                );
            }
        }
    }
}
