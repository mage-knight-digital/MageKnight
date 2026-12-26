//! What a scenario's map looks like once every tile is on the table.
//!
//! The setup screens show this before a game starts. Real games grow their maps
//! by exploring, so this is one possible result rather than the one players get.

use std::collections::{BTreeMap, BTreeSet};

use mk_types::enums::{MapShape, PredefinedTileTier, TileId};
use mk_types::hex::HexCoord;
use mk_types::state::{MapState, TilePlacement, TileSlot};

use crate::legal_actions::explore::{is_coastline_slot, row_column_bounds};

/// Centres of touching tiles are always this many hexes apart.
const TOUCHING_TILE_DISTANCE: u32 = 3;

fn is_touching(a: HexCoord, b: HexCoord) -> bool {
    a.distance(b) == TOUCHING_TILE_DISTANCE
}

fn is_legal_explore_slot(
    tile_id: TileId,
    is_core: bool,
    slot: &TileSlot,
    shape: MapShape,
    all_slots: &BTreeMap<String, TileSlot>,
    placed: &[TilePlacement],
    state: Option<&mk_types::state::GameState>,
) -> bool {
    let coord = slot.coord;
    if is_core && is_coastline_slot(slot, shape, all_slots) {
        return false;
    }
    if mk_data::tiles::is_city_tile(tile_id)
        && state.is_some_and(|st| crate::faction_scenarios::is_forbidden_city_slot(st, slot))
    {
        return false;
    }
    let adj_count = placed
        .iter()
        .filter(|other| is_touching(other.center_coord, coord))
        .count();
    if adj_count == 0 {
        return false;
    }
    if adj_count >= 2 {
        return true;
    }
    if is_core {
        return false;
    }
    if placed.len() == 1 {
        return true;
    }
    placed
        .iter()
        .filter(|other| is_touching(other.center_coord, coord))
        .any(|adj| {
            placed
                .iter()
                .filter(|other| {
                    other.center_coord != adj.center_coord
                        && is_touching(other.center_coord, adj.center_coord)
                })
                .count()
                >= 2
        })
}

fn try_greedy(
    free_slots: &[&TileSlot],
    deck: &[(TileId, bool)],
    map: &MapState,
    shape: MapShape,
    state: Option<&mk_types::state::GameState>,
) -> Option<Vec<TilePlacement>> {
    let mut remaining = free_slots.to_vec();
    let mut placed = map.tiles.clone();
    for &(tile_id, is_core) in deck {
        let index = remaining
            .iter()
            .position(|slot| {
                is_legal_explore_slot(
                    tile_id,
                    is_core,
                    slot,
                    shape,
                    &map.tile_slots,
                    &placed,
                    state,
                )
            })?;
        placed.push(TilePlacement {
            tile_id,
            center_coord: remaining.remove(index).coord,
            revealed: true,
            rotation: 0,
            revealed_by: None,
        });
    }
    Some(placed)
}

struct BacktrackSolver<'a> {
    free_slots: &'a [&'a TileSlot],
    deck: &'a [(TileId, bool)],
    map: &'a MapState,
    shape: MapShape,
    state: Option<&'a mk_types::state::GameState>,
    used: Vec<bool>,
    placed: Vec<TilePlacement>,
    failed: BTreeSet<(usize, Vec<bool>)>,
}

impl BacktrackSolver<'_> {
    fn solve(&mut self, deck_idx: usize) -> bool {
        let Some(&(tile_id, is_core)) = self.deck.get(deck_idx) else {
            return true;
        };
        let key = (deck_idx, self.used.clone());
        if self.failed.contains(&key) {
            return false;
        }
        for (slot_idx, slot) in self.free_slots.iter().enumerate() {
            if self.used[slot_idx]
                || !is_legal_explore_slot(
                    tile_id,
                    is_core,
                    slot,
                    self.shape,
                    &self.map.tile_slots,
                    &self.placed,
                    self.state,
                )
            {
                continue;
            }
            self.used[slot_idx] = true;
            self.placed.push(TilePlacement {
                tile_id,
                center_coord: slot.coord,
                revealed: true,
                rotation: 0,
                revealed_by: None,
            });
            if self.solve(deck_idx + 1) {
                return true;
            }
            self.placed.pop();
            self.used[slot_idx] = false;
        }
        self.failed.insert(key);
        false
    }
}

/// Deal the rest of a freshly set up map's tile deck into its free slots.
///
/// Tiles come off the deck in the order players would draw them, and each one
/// goes to the free slot nearest the start, middle of the row first. Core tiles
/// skip the coastline and obey explore-order adjacency rules, falling back to
/// memoized backtracking if the greedy order stalls. Predefined maps match each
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

    let deck: Vec<(TileId, bool)> = map
        .tile_deck
        .countryside
        .iter()
        .map(|&tile| (tile, false))
        .chain(map.tile_deck.core.iter().map(|&tile| (tile, true)))
        .collect();

    if shape == MapShape::Predefined {
        let mut placed = map.tiles.clone();
        for (tile_id, is_core) in deck {
            let needed = if is_core {
                PredefinedTileTier::Core
            } else {
                PredefinedTileTier::Countryside
            };
            let index = free_slots
                .iter()
                .position(|slot| slot.slot_tier == Some(needed))
                .expect("predefined map shapes generate slots for every scenario tile");
            placed.push(TilePlacement {
                tile_id,
                center_coord: free_slots.remove(index).coord,
                revealed: true,
                rotation: 0,
                revealed_by: None,
            });
        }
        return placed;
    }

    if let Some(placed) = try_greedy(&free_slots, &deck, map, shape, state) {
        return placed;
    }

    let mut solver = BacktrackSolver {
        free_slots: &free_slots,
        deck: &deck,
        map,
        shape,
        state,
        used: vec![false; free_slots.len()],
        placed: map.tiles.clone(),
        failed: BTreeSet::new(),
    };
    let solved = solver.solve(0);
    assert!(
        solved,
        "no valid explore-ordered example layout found for {shape:?} with {} remaining tiles",
        deck.len()
    );
    solver.placed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup::{
        create_solo_game_with_scenario, max_wedge_core_tiles, place_initial_tiles,
        validate_and_apply_custom_map,
    };
    use mk_data::scenarios::{
        get_scenario, lost_relic_coop_4p, solo_conquest, ALL_SCENARIO_IDS,
        SCENARIO_LOST_RELIC_COOP_4P, SCENARIO_SOLO_CONQUEST,
    };
    use mk_data::tiles::{get_tile_hexes, MAX_CITY_TILES, MAX_COUNTRYSIDE_TILES, MAX_NON_CITY_CORE_TILES};
    use mk_types::enums::Hero;
    use mk_types::state::{CustomMapConfig, ScenarioConfig};

    fn example_for(scenario_id: &str) -> (ScenarioConfig, MapState, Vec<TilePlacement>) {
        let config = get_scenario(scenario_id).unwrap();
        let mut state =
            create_solo_game_with_scenario(1, Hero::Arythea, config.clone(), scenario_id);
        place_initial_tiles(&mut state);
        let placed = example_map_for_state(&state.map, &state);
        (config, state.map, placed)
    }

    fn assert_valid_layout(label: &str, config: &ScenarioConfig, map: &MapState, placed: &[TilePlacement]) {
        let total = 1
            + config.countryside_tile_count
            + config.core_tile_count
            + config.city_tile_count
            + u32::from(config.volkare_return.is_some() || config.volkare_quest.is_some());
        assert_eq!(placed.len() as u32, total, "{label}");

        let tiles: BTreeSet<TileId> = placed.iter().map(|t| t.tile_id).collect();
        assert_eq!(tiles.len(), placed.len(), "{label} repeats a tile");

        let mut covered = BTreeSet::new();
        for tile in placed {
            for hex in get_tile_hexes(tile.tile_id).unwrap() {
                let coord =
                    crate::movement::rotated_world_coord(tile.center_coord, hex.local, 0);
                assert!(covered.insert(coord.key()), "{label} overlaps at {coord:?}");
            }
        }

        if config.map_shape == MapShape::Predefined {
            return;
        }

        for (index, tile) in placed.iter().enumerate().skip(map.tiles.len()) {
            let earlier = &placed[..index];
            let is_core = map.tile_deck.core.contains(&tile.tile_id);
            let slot = &map.tile_slots[&tile.center_coord.key()];
            assert!(
                !is_core || !is_coastline_slot(slot, config.map_shape, &map.tile_slots),
                "{label} puts {:?} on the coast",
                tile.tile_id
            );
            assert!(
                is_legal_explore_slot(
                    tile.tile_id,
                    is_core,
                    slot,
                    config.map_shape,
                    &map.tile_slots,
                    earlier,
                    None,
                ),
                "{label} could not place {:?} at {:?}",
                tile.tile_id,
                tile.center_coord
            );
        }
    }

    #[test]
    fn deals_every_tile_once_without_overlap() {
        for id in ALL_SCENARIO_IDS {
            let (config, map, placed) = example_for(id);
            assert_valid_layout(id, &config, &map, &placed);
        }
    }

    #[test]
    fn every_tile_could_have_been_explored_in_that_order() {
        for id in ALL_SCENARIO_IDS {
            let (config, map, placed) = example_for(id);
            assert_valid_layout(id, &config, &map, &placed);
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

    #[test]
    fn custom_map_layouts_are_valid_across_tight_wedge_and_all_base_combinations() {
        for shape in [
            MapShape::Wedge,
            MapShape::Open3,
            MapShape::Open4,
            MapShape::Open5,
        ] {
            let min_c = if shape == MapShape::Wedge { 2 } else { 3 };
            for c in min_c..=MAX_COUNTRYSIDE_TILES {
                for core in 0..=MAX_NON_CITY_CORE_TILES {
                    for city in 1..=MAX_CITY_TILES {
                        if shape == MapShape::Wedge
                            && core + city
                                > max_wedge_core_tiles(
                                    c,
                                    MAX_NON_CITY_CORE_TILES + MAX_CITY_TILES,
                                )
                        {
                            continue;
                        }
                        let mut cfg = solo_conquest();
                        validate_and_apply_custom_map(
                            &mut cfg,
                            &CustomMapConfig {
                                map_shape: Some(shape),
                                countryside_tile_count: Some(c),
                                core_tile_count: Some(core),
                                city_tile_count: Some(city),
                            },
                        )
                        .expect("combination must pass validation");
                        let mut state = create_solo_game_with_scenario(
                            1,
                            Hero::Arythea,
                            cfg.clone(),
                            SCENARIO_SOLO_CONQUEST,
                        );
                        place_initial_tiles(&mut state);
                        let placed = example_map(&state.map, cfg.map_shape);
                        let label = format!("{shape:?} c={c} core={core} city={city}");
                        assert_valid_layout(&label, &cfg, &state.map, &placed);
                    }
                }
            }
        }

        // Also cover Lost Legion + CityReplacementGuaranteed on all four custom shapes.
        for shape in [
            MapShape::Wedge,
            MapShape::Open3,
            MapShape::Open4,
            MapShape::Open5,
        ] {
            let mut cfg = lost_relic_coop_4p();
            validate_and_apply_custom_map(
                &mut cfg,
                &CustomMapConfig {
                    map_shape: Some(shape),
                    ..Default::default()
                },
            )
            .unwrap();
            let mut state = create_solo_game_with_scenario(
                1,
                Hero::Arythea,
                cfg.clone(),
                SCENARIO_LOST_RELIC_COOP_4P,
            );
            place_initial_tiles(&mut state);
            let placed = example_map(&state.map, cfg.map_shape);
            assert_valid_layout(&format!("lost_relic_coop_4p {shape:?}"), &cfg, &state.map, &placed);
        }
    }

    #[test]
    fn backtracking_recovers_when_greedy_misses_tight_wedge_layout() {
        let mut cfg = solo_conquest();
        validate_and_apply_custom_map(
            &mut cfg,
            &CustomMapConfig {
                map_shape: Some(MapShape::Wedge),
                countryside_tile_count: Some(3),
                core_tile_count: Some(1),
                city_tile_count: Some(1),
            },
        )
        .unwrap();
        let mut state = create_solo_game_with_scenario(
            1,
            Hero::Arythea,
            cfg.clone(),
            SCENARIO_SOLO_CONQUEST,
        );
        place_initial_tiles(&mut state);
        let deck: Vec<(TileId, bool)> = state
            .map
            .tile_deck
            .countryside
            .iter()
            .map(|&t| (t, false))
            .chain(state.map.tile_deck.core.iter().map(|&t| (t, true)))
            .collect();

        // Restrict free slots to [(2,1), (2,0), (3,1)]: greedy puts the lone extra CS at (2,1),
        // leaving (3,1) touching only 1 tile and (2,0) forbidden on the coast. Backtracking puts
        // CS on (2,0) first, unlocking both interior slots (2,1) and (3,1) for the core+city pair.
        let mut free_slots: Vec<&TileSlot> = state
            .map
            .tile_slots
            .values()
            .filter(|s| {
                !s.filled
                    && matches!((s.row, s.column), (2, 1) | (2, 0) | (3, 1))
            })
            .collect();
        free_slots.sort_by_key(|s| match (s.row, s.column) {
            (2, 1) => 0,
            (2, 0) => 1,
            _ => 2,
        });
        assert_eq!(free_slots.len(), 3);
        assert!(
            try_greedy(&free_slots, &deck, &state.map, cfg.map_shape, None).is_none(),
            "greedy must stall after placing the extra countryside tile at (2,1)"
        );

        let mut solver = BacktrackSolver {
            free_slots: &free_slots,
            deck: &deck,
            map: &state.map,
            shape: cfg.map_shape,
            state: None,
            used: vec![false; free_slots.len()],
            placed: state.map.tiles.clone(),
            failed: BTreeSet::new(),
        };
        assert!(solver.solve(0));
        assert_valid_layout("wedge backtrack direct", &cfg, &state.map, &solver.placed);
    }
}
