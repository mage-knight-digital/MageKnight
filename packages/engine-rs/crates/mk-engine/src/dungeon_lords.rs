//! Dungeon Lords scenario mechanics: Secret Dungeons/Tombs, Underground Travel,
//! and the `AllDungeonsConqueredAndMapRevealed` end condition.

use std::collections::{BTreeSet, VecDeque};

use mk_data::pile_helpers::TokenPileStore;
use mk_data::tiles::TileHex;
use mk_types::enums::{EnemyColor, ScenarioEndTrigger, SiteType, Terrain, TimeOfDay};
use mk_types::hex::{HexCoord, HexDirection};
use mk_types::pending::{ActivePending, PendingSecretSiteChoice, PendingSecretSiteTrigger};
use mk_types::state::{GameState, HexEnemy, PlayerFlags, Site};

use crate::action_pipeline::{ApplyError, ApplyResult};
use crate::movement::{
    get_terrain_cost, reveal_garrison_at_adjacent_sites, rotated_world_coord,
};
use crate::undo::UndoStack;

/// Secret site type and enemy color triggered by a Village or Monastery.
pub(crate) fn secret_site_for_trigger(source_site: SiteType) -> Option<SiteType> {
    match source_site {
        SiteType::Village => Some(SiteType::Dungeon),
        SiteType::Monastery => Some(SiteType::Tomb),
        _ => None,
    }
}

/// Enemy token color drawn for a Dungeon (Brown) or Tomb (Red).
pub(crate) fn enemy_color_for_dungeon_or_tomb(site_type: SiteType) -> Option<EnemyColor> {
    match site_type {
        SiteType::Dungeon => Some(EnemyColor::Brown),
        SiteType::Tomb => Some(EnemyColor::Red),
        _ => None,
    }
}

/// Collect all Village/Monastery secret-site triggers on a revealed tile in
/// deterministic tile-hex order.
pub(crate) fn collect_secret_site_triggers_for_tile(
    center: HexCoord,
    tile_hexes: &[TileHex],
    rotation: u8,
) -> Vec<PendingSecretSiteTrigger> {
    let mut triggers = Vec::new();
    for tile_hex in tile_hexes {
        let Some(source_site) = tile_hex.site_type else {
            continue;
        };
        let Some(placed_site_type) = secret_site_for_trigger(source_site) else {
            continue;
        };
        triggers.push(PendingSecretSiteTrigger {
            source_coord: rotated_world_coord(center, tile_hex.local, rotation),
            source_site,
            placed_site_type,
        });
    }
    triggers
}

/// Eligible adjacent revealed hexes for placing a Secret Dungeon or Secret Tomb.
///
/// Includes cross-tile neighbors already present in `state.map.hexes` that have
/// no site, are not `Swamp`, and have a finite normal day movement cost
/// (excludes `Lake`, `Mountain`, `Ocean`). Sorted deterministically by `(q, r)`.
pub(crate) fn eligible_secret_site_neighbors(
    state: &GameState,
    source_coord: HexCoord,
) -> Vec<HexCoord> {
    let mut candidates = Vec::new();
    for dir in &HexDirection::ALL {
        let neighbor = source_coord.neighbor(*dir);
        let Some(hex) = state.map.hexes.get(&neighbor.key()) else {
            continue;
        };
        if hex.site.is_some()
            || !hex.rampaging_enemies.is_empty()
            || !hex.enemies.is_empty()
            || hex.terrain == Terrain::Swamp
            || get_terrain_cost(hex.terrain, TimeOfDay::Day).is_none()
        {
            continue;
        }
        candidates.push(neighbor);
    }
    candidates.sort_by(|a, b| a.q.cmp(&b.q).then(a.r.cmp(&b.r)));
    candidates
}

/// Draw 1 face-down enemy token for a Secret Dungeon (Brown) or Secret Tomb (Red)
/// onto `coord` if its hex has room and the draw pile is non-empty.
pub(crate) fn draw_secret_site_enemy(
    state: &mut GameState,
    coord: HexCoord,
    placed_site_type: SiteType,
) {
    let Some(color) = enemy_color_for_dungeon_or_tomb(placed_site_type) else {
        return;
    };
    let has_space = state
        .map
        .hexes
        .get(&coord.key())
        .is_some_and(|hex| !hex.enemies.is_full());
    if !has_space {
        return;
    }
    if let Some(token_id) = state.enemy_tokens.draw_token(color, &mut state.rng) {
        if let Some(hex) = state.map.hexes.get_mut(&coord.key()) {
            hex.enemies.push(HexEnemy {
                token_id,
                color,
                is_revealed: false,
            });
        }
    }
}

/// Install the first trigger with eligible candidate hexes onto `player_idx`.
/// Returns `true` if a `SelectSecretSiteHex` pending was created.
pub(crate) fn enqueue_secret_site_triggers(
    state: &mut GameState,
    triggers: Vec<PendingSecretSiteTrigger>,
    player_idx: usize,
    setup_round_robin: bool,
) -> bool {
    if !state.scenario_config.secret_dungeons_enabled
        || triggers.is_empty()
        || state.players.is_empty()
    {
        return false;
    }
    let mut iter = triggers.into_iter();
    while let Some(trigger) = iter.next() {
        let candidates = eligible_secret_site_neighbors(state, trigger.source_coord);
        if candidates.is_empty() {
            continue;
        }
        let target_idx = player_idx % state.players.len();
        state.players[target_idx].pending.active =
            Some(ActivePending::SelectSecretSiteHex(PendingSecretSiteChoice {
                source_coord: trigger.source_coord,
                source_site: trigger.source_site,
                placed_site_type: trigger.placed_site_type,
                candidates,
                queued_triggers: iter.collect(),
                setup_round_robin,
            }));
        return true;
    }
    false
}

/// Return the index of the first player holding a `SelectSecretSiteHex` pending choice.
pub(crate) fn secret_site_pending_player_idx(state: &GameState) -> Option<usize> {
    state
        .players
        .iter()
        .position(|p| matches!(p.pending.active, Some(ActivePending::SelectSecretSiteHex(_))))
}

/// Apply `LegalAction::SelectSecretSiteHex { coord }`.
pub(crate) fn apply_select_secret_site_hex(
    state: &mut GameState,
    player_idx: usize,
    coord: HexCoord,
) -> Result<ApplyResult, ApplyError> {
    let choice = match state.players[player_idx].pending.active.take() {
        Some(ActivePending::SelectSecretSiteHex(c)) => c,
        other => {
            state.players[player_idx].pending.active = other;
            return Err(ApplyError::InternalError(
                "SelectSecretSiteHex: no active SelectSecretSiteHex pending".into(),
            ));
        }
    };

    if !choice.candidates.contains(&coord) {
        state.players[player_idx].pending.active = Some(ActivePending::SelectSecretSiteHex(choice));
        return Err(ApplyError::InternalError(format!(
            "SelectSecretSiteHex: coord ({}, {}) is not a valid candidate",
            coord.q, coord.r
        )));
    }

    let Some(hex) = state.map.hexes.get_mut(&coord.key()) else {
        state.players[player_idx].pending.active = Some(ActivePending::SelectSecretSiteHex(choice));
        return Err(ApplyError::InternalError(
            "SelectSecretSiteHex: target hex missing from map".into(),
        ));
    };
    if hex.site.is_some() {
        state.players[player_idx].pending.active = Some(ActivePending::SelectSecretSiteHex(choice));
        return Err(ApplyError::InternalError(
            "SelectSecretSiteHex: target hex already has a site".into(),
        ));
    }

    hex.site = Some(Site {
        site_type: choice.placed_site_type,
        owner: None,
        is_conquered: false,
        is_burned: false,
        is_secret: true,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
    });
    draw_secret_site_enemy(state, coord, choice.placed_site_type);

    let next_player_idx = if choice.setup_round_robin && !state.players.is_empty() {
        (player_idx + 1) % state.players.len()
    } else {
        player_idx
    };

    if !enqueue_secret_site_triggers(
        state,
        choice.queued_triggers,
        next_player_idx,
        choice.setup_round_robin,
    ) {
        if choice.setup_round_robin
            && state.round_phase == mk_types::enums::RoundPhase::TacticsSelection
            && state.round == 1
            && state.scenario_config.starting_level > 1
            && !state.players.iter().any(|p| {
                matches!(
                    p.pending.active,
                    Some(ActivePending::LevelUpReward(_) | ActivePending::HigherLevelDraft(_))
                )
            })
        {
            for player in &mut state.players {
                if crate::end_turn::promote_level_up_reward(player) {
                    break;
                }
            }
        }
        check_dungeon_lords_scenario_end(state);
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

/// True when `hex` holds a conquered `Dungeon` or `Tomb` (regular or secret).
fn is_conquered_dungeon_or_tomb(state: &GameState, coord: HexCoord) -> bool {
    state
        .map
        .hexes
        .get(&coord.key())
        .and_then(|h| h.site.as_ref())
        .is_some_and(|s| {
            s.is_conquered && matches!(s.site_type, SiteType::Dungeon | SiteType::Tomb)
        })
}

/// Compute all reachable Underground Travel targets from `origin` within `max_move`.
///
/// BFS traverses revealed hexes with `terrain != Lake && terrain != Swamp`.
/// Cost is `2 + (edges - 1)` between conquered `Dungeon | Tomb` sites; destinations
/// must be safe spaces for `player_idx` (excluding Volkare, rival heroes, rampagers).
pub(crate) fn compute_underground_travel_targets(
    state: &GameState,
    player_idx: usize,
    origin: HexCoord,
    max_move: u32,
) -> Vec<(HexCoord, u32)> {
    if !state.scenario_config.underground_travel_enabled
        || max_move < 2
        || !is_conquered_dungeon_or_tomb(state, origin)
    {
        return Vec::new();
    }

    let mut visited: BTreeSet<HexCoord> = BTreeSet::new();
    let mut queue: VecDeque<(HexCoord, u32)> = VecDeque::new();
    let mut targets: Vec<(HexCoord, u32)> = Vec::new();

    visited.insert(origin);
    queue.push_back((origin, 0));

    while let Some((current, edges)) = queue.pop_front() {
        let next_edges = edges + 1;
        let next_cost = 2 + (next_edges - 1);
        if next_cost > max_move {
            continue;
        }
        for dir in &HexDirection::ALL {
            let neighbor = current.neighbor(*dir);
            if visited.contains(&neighbor) {
                continue;
            }
            let Some(hex) = state.map.hexes.get(&neighbor.key()) else {
                continue;
            };
            if matches!(hex.terrain, Terrain::Lake | Terrain::Swamp | Terrain::Ocean) {
                continue;
            }
            visited.insert(neighbor);
            if is_conquered_dungeon_or_tomb(state, neighbor)
                && crate::movement::is_safe_space(state, player_idx, neighbor)
                && !crate::movement::is_hex_prohibited_by_modifiers(state, player_idx, neighbor)
            {
                targets.push((neighbor, next_cost));
            }
            queue.push_back((neighbor, next_edges));
        }
    }

    targets.sort_by(|a, b| a.0.q.cmp(&b.0.q).then(a.0.r.cmp(&b.0.r)));
    targets
}

/// Execute `LegalAction::UndergroundTravel { target, cost }`.
///
/// Re-validates preconditions and shortest-path cost before mutating state.
/// Underground passages do not trigger surface rampaging provocation or assaults.
pub(crate) fn apply_underground_travel(
    state: &mut GameState,
    player_idx: usize,
    target: HexCoord,
    undo_stack: &mut UndoStack,
) -> Result<ApplyResult, ApplyError> {
    let player = &state.players[player_idx];
    let origin = player
        .position
        .ok_or_else(|| ApplyError::InternalError("UndergroundTravel: player has no position".into()))?;
    if player.flags.contains(PlayerFlags::IS_RESTING)
        || player.flags.contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN)
        || player.flags.contains(PlayerFlags::PURSUIT_RESOLVED_THIS_TURN)
        || player.flags.contains(PlayerFlags::MOVEMENT_ENDED_THIS_TURN)
        || crate::legal_actions::utils::all_wounds_blocks_turn(state, player)
    {
        return Err(ApplyError::InternalError(
            "UndergroundTravel: player cannot move right now".into(),
        ));
    }

    let cost = compute_underground_travel_targets(state, player_idx, origin, player.move_points)
        .into_iter()
        .find(|(coord, _)| *coord == target)
        .map(|(_, cost)| cost)
        .ok_or_else(|| {
            ApplyError::InternalError(format!(
                "UndergroundTravel: target ({}, {}) is not reachable",
                target.q, target.r
            ))
        })?;

    let player = &mut state.players[player_idx];
    crate::movement::record_move_step(player, origin, target);
    player.position = Some(target);
    player.move_points -= cost;
    player.flags.insert(PlayerFlags::HAS_MOVED_THIS_TURN);
    player.units_recruited_this_interaction.clear();

    if reveal_garrison_at_adjacent_sites(state, player_idx, origin, target) {
        undo_stack.set_checkpoint();
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

/// True when both tile decks are empty, no secret-site placement is pending, and
/// every `Dungeon` and `Tomb` on the map (regular or secret) is conquered.
pub(crate) fn are_all_dungeons_conquered_and_map_revealed(state: &GameState) -> bool {
    let all_tiles_revealed =
        state.map.tile_deck.countryside.is_empty() && state.map.tile_deck.core.is_empty();
    let no_pending_secret_sites = secret_site_pending_player_idx(state).is_none();
    let all_dungeons_conquered = state
        .map
        .hexes
        .values()
        .filter_map(|h| h.site.as_ref())
        .filter(|s| matches!(s.site_type, SiteType::Dungeon | SiteType::Tomb))
        .all(|s| s.is_conquered);
    all_tiles_revealed && no_pending_secret_sites && all_dungeons_conquered
}

/// Trigger end-of-game countdown (`players.len() + 1` final turns) when Dungeon Lords
/// completion conditions are met.
pub(crate) fn check_dungeon_lords_scenario_end(state: &mut GameState) {
    if state.scenario_end_triggered
        || state.scenario_config.end_trigger
            != ScenarioEndTrigger::AllDungeonsConqueredAndMapRevealed
    {
        return;
    }
    if are_all_dungeons_conquered_and_map_revealed(state) {
        state.scenario_end_triggered = true;
        state.final_turns_remaining =
            Some(crate::action_pipeline::combat_end::final_turns_after_scenario_objective(state));
    }
}
