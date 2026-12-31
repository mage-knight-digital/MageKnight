//! Shared Shades of Tezla faction scenario helpers (Life and Death, Realm of the Dead, Hidden Valley).

use mk_data::enemy_piles::draw_faction_enemy_or_substitute;
use mk_data::faction_leaders::{get_faction_leader_level_stats, leader_id_for_faction};
use mk_data::tiles::TileHex;
use mk_types::enums::{
    EnemyColor, Faction, FactionTileRules, ManaColor, MapShape, OverlayTileType,
    ScenarioEndTrigger, SiteType, TileId,
};
use mk_types::hex::HexCoord;
use mk_types::state::{GameState, HexEnemy, TileSlot};

use crate::liberation::{self, LiberationConfig};
use crate::movement;

/// Geographic zone of a placed tile slot for Life and Death faction assignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TileZone {
    North,
    Intermediate,
    South,
}

/// Classify a tile slot as North (Dark Crusaders), South (Elementalists), or Intermediate.
pub fn tile_zone(slot: &TileSlot, map_shape: MapShape) -> TileZone {
    if slot.row == 0 {
        return TileZone::Intermediate;
    }
    match map_shape {
        MapShape::Wedge => {
            if slot.column == 0 {
                TileZone::North
            } else if slot.column == slot.row as i32 {
                TileZone::South
            } else {
                TileZone::Intermediate
            }
        }
        MapShape::Open4 => {
            if slot.column == -1 {
                TileZone::North
            } else if slot.column == 2 {
                TileZone::South
            } else {
                TileZone::Intermediate
            }
        }
        MapShape::Open5 | MapShape::Open | MapShape::Open3 | MapShape::Predefined => {
            if slot.column < 0 {
                TileZone::North
            } else if slot.column == 0 {
                TileZone::Intermediate
            } else {
                TileZone::South
            }
        }
    }
}

/// Resolve the faction controlling `zone`, rolling a mana die for Intermediate tiles.
pub(crate) fn resolve_zone_faction(zone: TileZone, rng: &mut mk_types::rng::RngState) -> Faction {
    match zone {
        TileZone::North => Faction::DarkCrusaders,
        TileZone::South => Faction::Elementalist,
        TileZone::Intermediate => Faction::from_mana_die(ManaColor::roll(rng)),
    }
}

/// Whether `tile_id` becomes a Faction Leader stronghold instead of a standard City.
pub fn is_faction_leader_city_tile(rules: FactionTileRules, tile_id: TileId) -> bool {
    match rules {
        FactionTileRules::None => false,
        FactionTileRules::LifeAndDeath => {
            matches!(tile_id, TileId::Core5GreenCity | TileId::Core8RedCity)
        }
        FactionTileRules::RealmOfTheDead => tile_id == TileId::Core6BlueCity,
        FactionTileRules::HiddenValley => tile_id == TileId::Core7WhiteCity,
    }
}

/// Whether placing a City tile at `slot` is forbidden by scenario rules.
pub fn is_forbidden_city_slot(state: &GameState, slot: &TileSlot) -> bool {
    state.scenario_config.faction_tile_rules == FactionTileRules::LifeAndDeath
        && state.scenario_config.map_shape == MapShape::Open4
        && tile_zone(slot, state.scenario_config.map_shape) == TileZone::South
}

/// Mark a revealed city hex as Friendly (conquered, no owner/leader, 1 shield per human player).
pub fn place_friendly_city(state: &mut GameState, coord: HexCoord) {
    let key = coord.key();
    if let Some(hex) = state.map.hexes.get_mut(&key) {
        if let Some(ref mut site) = hex.site {
            site.is_conquered = true;
            site.owner = None;
        }
        for player in &state.players {
            hex.shield_tokens.push(player.id.clone());
        }
    }
}

/// Place a faction leader stronghold overlay, leader token, face-up accompanying enemies
/// (falling back to regular same-color tokens if the faction pile runs dry), and liberation lock.
pub(crate) fn place_faction_leader_stronghold(
    state: &mut GameState,
    coord: HexCoord,
    overlay: OverlayTileType,
    faction: Faction,
    liberation_config: LiberationConfig,
) {
    let key = coord.key();
    state.cities.remove(&key);
    movement::place_overlay_tile(state, overlay, coord)
        .expect("valid faction leader stronghold overlay placement");

    let initial_level = {
        let leader = state
            .faction_leaders
            .get_mut(&faction)
            .expect("faction leader initialized for scenario");
        leader.position = Some(coord);
        leader.initial_level
    };

    let stats = get_faction_leader_level_stats(leader_id_for_faction(faction), initial_level)
        .expect("valid faction leader initial level");
    let counts = [
        (EnemyColor::Green, stats.accompanying.green),
        (EnemyColor::Brown, stats.accompanying.brown),
        (EnemyColor::Red, stats.accompanying.red),
    ];
    for (color, count) in counts {
        draw_faction_enemies_onto_hex(state, coord, color, faction, count, true);
    }

    liberation::mark_location_for_liberation(state, coord, liberation_config)
        .expect("valid faction leader liberation setup");
}

/// Return the faction zone for a tile placed at `center` (defaults to `Intermediate`).
pub(crate) fn slot_zone(state: &GameState, center: HexCoord) -> TileZone {
    state
        .map
        .tile_slots
        .get(&center.key())
        .map(|slot| tile_zone(slot, state.scenario_config.map_shape))
        .unwrap_or(TileZone::Intermediate)
}

/// Draw `count` tokens for `faction` of `color` onto `coord`, falling back to regular
/// same-color tokens when the faction pile (draw + discard) is exhausted.
/// Returns the number of tokens actually placed.
pub(crate) fn draw_faction_enemies_onto_hex(
    state: &mut GameState,
    coord: HexCoord,
    color: EnemyColor,
    faction: Faction,
    count: u8,
    is_revealed: bool,
) -> u8 {
    let key = coord.key();
    let mut placed = 0u8;
    for _ in 0..count {
        let has_room = state
            .map
            .hexes
            .get(&key)
            .is_some_and(|hex| !hex.enemies.is_full());
        if !has_room {
            break;
        }
        let Some(draw) =
            draw_faction_enemy_or_substitute(&mut state.enemy_tokens, color, faction, &mut state.rng)
        else {
            break;
        };
        if let Some(hex) = state.map.hexes.get_mut(&key) {
            hex.enemies.push(HexEnemy {
                token_id: draw.token_id,
                color,
                is_revealed,
            });
            placed += 1;
        }
    }
    placed
}

/// Apply scenario-specific faction reveal rules (glades, overlays, leaders, friendly cities)
/// after a tile's hexes and rampaging tokens have been placed.
pub(crate) fn apply_faction_tile_reveal_rules(
    state: &mut GameState,
    tile_id: TileId,
    center: HexCoord,
    tile_hexes: &[TileHex],
    rotation: u8,
) {
    match state.scenario_config.faction_tile_rules {
        FactionTileRules::None => {}
        FactionTileRules::LifeAndDeath => {
            apply_life_and_death_tile_reveal(state, tile_id, center, tile_hexes, rotation);
        }
        FactionTileRules::RealmOfTheDead => {
            apply_realm_of_the_dead_tile_reveal(state, tile_id, center, tile_hexes, rotation);
        }
        FactionTileRules::HiddenValley => {
            apply_hidden_valley_tile_reveal(state, tile_id, center, tile_hexes, rotation);
        }
    }
}

fn apply_hidden_valley_tile_reveal(
    state: &mut GameState,
    tile_id: TileId,
    center: HexCoord,
    tile_hexes: &[TileHex],
    rotation: u8,
) {
    for tile_hex in tile_hexes {
        if tile_hex.site_type != Some(SiteType::City) {
            continue;
        }
        let coord = movement::rotated_world_coord(center, tile_hex.local, rotation);
        if tile_id == TileId::Core7WhiteCity {
            let mut config = LiberationConfig::for_site(SiteType::HiddenValley, Vec::new());
            config.spawn_immediately = false;
            config.reward = None;
            config.reputation_bonus = 0;
            config.shield_on_liberate = false;
            config.requires_sealing = false;
            place_faction_leader_stronghold(
                state,
                coord,
                OverlayTileType::HiddenValley,
                Faction::Elementalist,
                config,
            );
        } else {
            place_friendly_city(state, coord);
        }
    }
}

/// Whether the player may spend Influence points (and therefore play Influence-only
/// cards, choices, and skills outside interaction) to pay Explore costs in Hidden Valley.
pub(crate) fn can_use_influence_for_explore(state: &GameState, player_idx: usize) -> bool {
    use mk_types::modifier::RuleOverride;
    use mk_types::state::PlayerFlags;

    if !state.scenario_config.allow_influence_for_explore
        || state.combat.is_some()
        || state.pvp_combat.is_some()
        || state.cooperative_assault.is_some()
        || crate::card_play::is_rule_active(state, player_idx, RuleOverride::NoExploration)
    {
        return false;
    }
    let Some(player) = state.players.get(player_idx) else {
        return false;
    };
    if player.position.is_none()
        || player.flags.intersects(
            PlayerFlags::IS_RESTING
                | PlayerFlags::HAS_RESTED_THIS_TURN
                | PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN
                | PlayerFlags::PURSUIT_RESOLVED_THIS_TURN
                | PlayerFlags::MOVEMENT_ENDED_THIS_TURN
                | PlayerFlags::HAS_COMBATTED_THIS_TURN,
        )
        || crate::legal_actions::utils::all_wounds_blocks_turn(state, player)
    {
        return false;
    }
    !crate::legal_actions::explore::enumerate_free_explore_targets(state).is_empty()
}

fn apply_realm_of_the_dead_tile_reveal(
    state: &mut GameState,
    tile_id: TileId,
    center: HexCoord,
    tile_hexes: &[TileHex],
    rotation: u8,
) {
    use mk_types::pending::SiteReward;

    for tile_hex in tile_hexes {
        let coord = movement::rotated_world_coord(center, tile_hex.local, rotation);
        match tile_hex.site_type {
            Some(SiteType::MagicalGlade) if !mk_data::tiles::is_core_tile(tile_id) => {
                let graveyard_idx = state
                    .map
                    .liberation_sites
                    .values()
                    .filter(|s| s.site_type == SiteType::Graveyard)
                    .count();
                movement::place_overlay_tile(state, OverlayTileType::Graveyard, coord)
                    .expect("valid graveyard overlay over countryside magical glade");

                let (guard_spec, seq_reward): (&[(EnemyColor, u8)], SiteReward) =
                    match graveyard_idx {
                        0 => (&[(EnemyColor::Green, 2)], SiteReward::AdvancedAction { count: 1 }),
                        1 => (
                            &[(EnemyColor::Green, 1), (EnemyColor::Brown, 1)],
                            SiteReward::Spell { count: 1 },
                        ),
                        2 => (&[(EnemyColor::Red, 1)], SiteReward::Unit),
                        3 => (
                            &[(EnemyColor::Green, 1), (EnemyColor::Red, 1)],
                            SiteReward::Artifact { count: 1 },
                        ),
                        _ => (
                            &[(EnemyColor::Brown, 1), (EnemyColor::Red, 1)],
                            SiteReward::Compound {
                                rewards: vec![
                                    SiteReward::Artifact { count: 1 },
                                    SiteReward::AdvancedAction { count: 1 },
                                ],
                            },
                        ),
                    };

                let mut pending_spawns = Vec::new();
                for &(color, count) in guard_spec {
                    let drawn = draw_faction_enemies_onto_hex(
                        state,
                        coord,
                        color,
                        Faction::DarkCrusaders,
                        count,
                        false,
                    );
                    if drawn < count {
                        pending_spawns.push(mk_types::state::LiberationEnemySpawn {
                            color,
                            faction: None,
                            count: count - drawn,
                            is_revealed: false,
                        });
                    }
                }

                let mut config = LiberationConfig::for_site(SiteType::Graveyard, pending_spawns);
                config.spawn_immediately = false;
                config.reward = Some(seq_reward);
                config.reputation_bonus = 0;
                config.shield_on_liberate = false;
                config.requires_sealing = true;
                liberation::mark_location_for_liberation(state, coord, config)
                    .expect("valid realm of the dead graveyard liberation");
            }
            Some(SiteType::City) => match tile_id {
                TileId::Core6BlueCity => {
                    let mut config = LiberationConfig::for_site(SiteType::Necropolis, Vec::new());
                    config.spawn_immediately = false;
                    config.reward = None;
                    config.reputation_bonus = 0;
                    config.shield_on_liberate = false;
                    config.requires_sealing = false;
                    place_faction_leader_stronghold(
                        state,
                        coord,
                        OverlayTileType::Necropolis,
                        Faction::DarkCrusaders,
                        config,
                    );
                }
                _ => {
                    place_friendly_city(state, coord);
                }
            },
            _ => {}
        }
    }
}

/// Number of Graveyards currently sealed across the map.
pub(crate) fn sealed_graveyard_count(state: &GameState) -> u32 {
    state
        .map
        .liberation_sites
        .values()
        .filter(|s| s.site_type == SiteType::Graveyard && s.sealed_by.is_some())
        .count() as u32
}

/// Expected total Graveyards in Realm of the Dead (falls back to revealed Graveyards when unset).
pub(crate) fn expected_graveyard_count(state: &GameState) -> u32 {
    state
        .scenario_config
        .countryside_glade_tile_count
        .unwrap_or_else(|| {
            state
                .map
                .liberation_sites
                .values()
                .filter(|s| s.site_type == SiteType::Graveyard)
                .count() as u32
        })
}

/// Whether all expected Graveyards are sealed and the Dark Crusaders leader is defeated.
pub(crate) fn all_graveyards_sealed_and_leader_defeated(state: &GameState) -> bool {
    let expected = expected_graveyard_count(state);
    let sealed = sealed_graveyard_count(state);
    let leader_defeated = state
        .faction_leaders
        .get(&Faction::DarkCrusaders)
        .is_some_and(|l| l.defeated);
    expected > 0 && sealed >= expected && leader_defeated
}

fn apply_life_and_death_tile_reveal(
    state: &mut GameState,
    tile_id: TileId,
    center: HexCoord,
    tile_hexes: &[TileHex],
    rotation: u8,
) {
    let zone = slot_zone(state, center);

    for tile_hex in tile_hexes {
        let coord = movement::rotated_world_coord(center, tile_hex.local, rotation);
        match tile_hex.site_type {
            Some(SiteType::MagicalGlade) => {
                let faction = resolve_zone_faction(zone, &mut state.rng);
                let effective_site = if faction == Faction::DarkCrusaders {
                    movement::place_overlay_tile(state, OverlayTileType::Graveyard, coord)
                        .expect("valid graveyard overlay over magical glade");
                    SiteType::Graveyard
                } else {
                    SiteType::MagicalGlade
                };
                let green_drawn = draw_faction_enemies_onto_hex(
                    state,
                    coord,
                    EnemyColor::Green,
                    faction,
                    1,
                    true,
                );
                let brown_drawn = draw_faction_enemies_onto_hex(
                    state,
                    coord,
                    EnemyColor::Brown,
                    faction,
                    1,
                    true,
                );
                let mut pending_spawns = Vec::new();
                if green_drawn < 1 {
                    pending_spawns.push(mk_types::state::LiberationEnemySpawn {
                        color: EnemyColor::Green,
                        faction: None,
                        count: 1 - green_drawn,
                        is_revealed: true,
                    });
                }
                if brown_drawn < 1 {
                    pending_spawns.push(mk_types::state::LiberationEnemySpawn {
                        color: EnemyColor::Brown,
                        faction: None,
                        count: 1 - brown_drawn,
                        is_revealed: true,
                    });
                }
                let mut config = LiberationConfig::for_site(effective_site, pending_spawns);
                config.spawn_immediately = false;
                liberation::mark_location_for_liberation(state, coord, config)
                    .expect("valid life and death glade/graveyard liberation");
            }
            Some(SiteType::City) => match tile_id {
                TileId::Core5GreenCity => {
                    let mut config = LiberationConfig::for_site(SiteType::HiddenValley, Vec::new());
                    config.spawn_immediately = false;
                    place_faction_leader_stronghold(
                        state,
                        coord,
                        OverlayTileType::HiddenValley,
                        Faction::Elementalist,
                        config,
                    );
                }
                TileId::Core8RedCity => {
                    let mut config = LiberationConfig::for_site(SiteType::Necropolis, Vec::new());
                    config.spawn_immediately = false;
                    place_faction_leader_stronghold(
                        state,
                        coord,
                        OverlayTileType::Necropolis,
                        Faction::DarkCrusaders,
                        config,
                    );
                }
                _ => {
                    place_friendly_city(state, coord);
                }
            },
            _ => {}
        }
    }
}

/// Trigger final turns when the scenario's Faction Leader objective completes.
pub(crate) fn check_faction_leader_scenario_end(state: &mut GameState) {
    if state.scenario_end_triggered {
        return;
    }
    let completed = match state.scenario_config.end_trigger {
        ScenarioEndTrigger::FactionLeadersDefeated => {
            !state.faction_leaders.is_empty()
                && state.faction_leaders.values().all(|l| l.defeated)
        }
        ScenarioEndTrigger::GraveyardsSealedAndLeaderDefeated => {
            all_graveyards_sealed_and_leader_defeated(state)
        }
        _ => false,
    };
    if completed {
        state.scenario_end_triggered = true;
        state.final_turns_remaining =
            Some(crate::action_pipeline::final_turns_after_scenario_objective(state));
    }
}
