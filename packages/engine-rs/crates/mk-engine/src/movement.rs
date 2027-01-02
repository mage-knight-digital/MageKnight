//! Movement system — MOVE and EXPLORE commands.
//!
//! Matches TS `moveCommand.ts` and `exploreCommand.ts`.
//!
//! ## Key concepts
//!
//! - `evaluate_move_step` is the single source of truth for step-movement legality/cost (wrapping `evaluate_move_entry` with wall-edge costs).
//! - Rampaging enemies block direct entry but provoke combat when skirted past.
//! - Explore places a new tile adjacent to the player's current tile.

use arrayvec::ArrayVec;
use mk_data::city_garrison::get_scaled_city_garrison;
use mk_data::enemies::get_enemy;
use mk_data::enemy_piles::{
    enemy_id_from_token, is_site_enemy_revealed, rampaging_enemy_color, site_defender_config,
    SUBSTITUTE_BROWN_TOKEN_ID,
};
use mk_data::pile_helpers::TokenPileStore;
use mk_data::sites::{get_overlay_properties, get_site_properties, OverlayMoveCost};
use mk_data::tiles::{get_tile_hexes, is_core_tile};
use mk_types::enums::*;
use mk_types::hex::{
    rotate_hex_offset, HexCoord, HexDirection, HexEdge, TILE_HEX_OFFSETS, TILE_PLACEMENT_OFFSETS,
};
use mk_types::ids::{EnemyTokenId, PlayerId};
use mk_types::state::*;

use crate::combat;
use crate::combat::{CombatEnemyEntry, CombatError};
use crate::combat_resolution;
use crate::modifiers::{is_rule_active, modifiers_for, ModifierTarget};

/// Hex state at `player_idx`'s current position, if any.
pub(crate) fn player_hex(state: &GameState, player_idx: usize) -> Option<&HexState> {
    let pos = state.players[player_idx].position?;
    state.map.hexes.get(&pos.key())
}

/// Site type on the hex currently occupied by `player_idx`, if any.
pub(crate) fn player_site_type(state: &GameState, player_idx: usize) -> Option<SiteType> {
    let pos = state.players[player_idx].position?;
    get_effective_site_type(state, pos)
}

// =============================================================================
// Location Overlay Tiles (Shades of Tezla)
// =============================================================================

/// Errors returned when placing a location overlay tile on the map.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayPlacementError {
    /// The target hex has not been revealed on `state.map.hexes`.
    HexNotRevealed(HexCoord),
    /// Another location overlay tile is already placed on this hex.
    AlreadyOccupied(HexCoord),
}

/// Look up the placed location overlay tile at `coord`, if any.
pub fn get_overlay_at(state: &GameState, coord: HexCoord) -> Option<&OverlayTile> {
    state.map.overlay_tiles.get(&coord.key())
}

/// Effective site type at `coord`, giving precedence to any placed overlay tile.
pub fn get_effective_site_type(state: &GameState, coord: HexCoord) -> Option<SiteType> {
    if let Some(overlay) = get_overlay_at(state, coord) {
        return Some(get_overlay_properties(overlay.overlay_type).site_type);
    }
    state
        .map
        .hexes
        .get(&coord.key())
        .and_then(|h| h.site.as_ref())
        .map(|s| s.site_type)
}

/// Place a single-hex location overlay tile over a revealed map hex.
///
/// Replaces `hex.site` with the overlay's site type and clears covered base-hex
/// encounter artifacts (`ruins_token`, `rampaging_enemies`, `enemies`, `shield_tokens`)
/// so downstream location setup can spawn overlay-specific defenders afterwards.
pub fn place_overlay_tile(
    state: &mut GameState,
    overlay_type: OverlayTileType,
    coord: HexCoord,
) -> Result<(), OverlayPlacementError> {
    let key = coord.key();
    if !state.map.hexes.contains_key(&key) {
        return Err(OverlayPlacementError::HexNotRevealed(coord));
    }
    if state.map.overlay_tiles.contains_key(&key) {
        return Err(OverlayPlacementError::AlreadyOccupied(coord));
    }

    state.map.liberation_sites.remove(&key);
    let site_type = get_overlay_properties(overlay_type).site_type;
    state
        .map
        .overlay_tiles
        .insert(key.clone(), OverlayTile { overlay_type, coord });

    let hex = state
        .map
        .hexes
        .get_mut(&key)
        .expect("target hex existence verified above");
    hex.site = Some(Site {
        site_type,
        owner: None,
        is_conquered: false,
        is_burned: false,
        is_secret: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
    });
    hex.ruins_token = None;
    hex.rampaging_enemies.clear();
    hex.enemies.clear();
    hex.shield_tokens.clear();
    Ok(())
}

/// Whether `player_a` and `player_b` are allied teammates (2v2 team mode or cooperative scenario).
pub(crate) fn is_ally(state: &GameState, player_a: &PlayerId, player_b: &PlayerId) -> bool {
    crate::teams::are_allies(state, player_a, player_b)
}

/// Whether `site` is friendly to `player_id` (self-owned, or allied via `is_ally`).
pub(crate) fn is_friendly_site(state: &GameState, player_id: &PlayerId, site: &Site) -> bool {
    site.owner
        .as_ref()
        .is_some_and(|owner| owner == player_id || is_ally(state, player_id, owner))
}

/// Whether `site` is an ownable fortified site (Keep, or Mage Tower when enabled by scenario).
pub(crate) fn is_ownable_fortified_site(state: &GameState, site: &Site) -> bool {
    site.site_type == SiteType::Keep
        || (site.site_type == SiteType::MageTower && state.scenario_config.mage_towers_are_ownable)
}

/// Garrison token color for an owned fortified site assault.
fn owned_site_garrison_color(site_type: SiteType) -> EnemyColor {
    match site_type {
        SiteType::MageTower => EnemyColor::Violet,
        _ => EnemyColor::Gray,
    }
}

/// Number of garrison tokens drawn when assaulting an enemy-owned Keep or Mage Tower.
fn owned_site_garrison_draw_count(state: &GameState) -> u32 {
    if state.scenario_config.scale_owned_site_garrison_by_round {
        state.round.div_ceil(2).min(3)
    } else {
        1
    }
}

/// If `hex.site` is a conquered Keep (or ownable Mage Tower) owned by a non-friendly player,
/// returns that owner's `PlayerId`.
pub(crate) fn enemy_site_owner(state: &GameState, player_idx: usize, site: &Site) -> Option<PlayerId> {
    if !site.is_conquered || !is_ownable_fortified_site(state, site) {
        return None;
    }
    let owner = site.owner.as_ref()?;
    let player_id = &state.players[player_idx].id;
    if is_friendly_site(state, player_id, site) {
        None
    } else {
        Some(owner.clone())
    }
}

/// Reasons a hex cannot be entered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveBlockReason {
    /// Hex coordinate is not on the map.
    HexMissing,
    /// Terrain is impassable (lake, mountain, ocean).
    Impassable,
    /// Rampaging enemies block entry into this hex.
    Rampaging,
    /// City entry is blocked by scenario config (cities_can_be_entered == false).
    CityEntryBlocked,
    /// A rival-owned fortification is occupied and PvP is currently disallowed.
    PvPOccupied,
    /// Entering this occupied hex would provoke a rampaging enemy (forbidden by Rulebook 8a).
    ProvokesRampagingIntoOccupiedHex,
    /// A guarded site has no defenders available for the assault.
    NoGarrisonTokens,
}

/// Result of evaluating whether a hex can be entered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveEntryResult {
    /// Movement cost to enter this hex. None if blocked.
    pub cost: Option<u32>,
    /// If blocked, the reason why.
    pub block_reason: Option<MoveBlockReason>,
}

impl MoveEntryResult {
    fn passable(cost: u32) -> Self {
        Self {
            cost: Some(cost),
            block_reason: None,
        }
    }

    fn blocked(reason: MoveBlockReason) -> Self {
        Self {
            cost: None,
            block_reason: Some(reason),
        }
    }

    /// Returns true if the hex can be entered.
    pub fn is_passable(&self) -> bool {
        self.cost.is_some()
    }
}

/// Errors from move execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MoveError {
    /// Player has no position on the map.
    NoPosition,
    /// Target hex is not adjacent to player's current position.
    NotAdjacent,
    /// Player doesn't have enough move points.
    InsufficientMovePoints,
    /// Hex is blocked (impassable terrain, rampaging enemies, etc.)
    Blocked(MoveBlockReason),
    /// Combat entry failed during provocation.
    CombatFailed(CombatError),
    /// Entering an owner-occupied Keep or ownable Mage Tower is blocked because PvP is disallowed.
    PvpKeepBlocked(PvpBlockReason),
    /// Entering an occupied hex would provoke a rampaging enemy (forbidden by Rulebook 8a).
    ProvokesRampagingIntoOccupiedHex,
}

/// Errors from explore execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExploreError {
    /// Player has no position on the map.
    NoPosition,
    /// Player doesn't have enough move points (need 2).
    InsufficientMovePoints,
    /// No tiles left in any draw deck.
    NoTilesAvailable,
    /// Tile ID doesn't have a definition in mk-data.
    UnknownTile,
    /// Target area already has hexes placed.
    AreaAlreadyOccupied,
    /// Player is not on the edge of their tile facing the explore direction.
    NotOnTileEdge,
}

/// Info about rampaging enemies provoked by skirting past them.
#[derive(Debug, Clone)]
pub struct ProvocationInfo {
    /// Hex coordinates containing the rampaging enemies that were provoked.
    pub provoked_hexes: Vec<HexCoord>,
}

/// Result of executing a move.
#[derive(Debug)]
pub struct MoveResult {
    /// The terrain cost paid for this move.
    pub cost: u32,
    /// Whether any rampaging enemies were provoked (skirted past).
    pub provocation: Option<ProvocationInfo>,
    /// Whether an assault on a guarded site was triggered.
    pub assault: bool,
    /// Whether the move revealed hidden information or consumed RNG.
    pub revealed_information: bool,
}

// =============================================================================
// Terrain cost
// =============================================================================

/// Get the movement cost for a terrain type at the given time of day.
/// Returns None for impassable terrain (lake, mountain, ocean).
pub fn get_terrain_cost(terrain: Terrain, time_of_day: TimeOfDay) -> Option<u32> {
    match time_of_day {
        TimeOfDay::Day => terrain.day_cost(),
        TimeOfDay::Night => terrain.night_cost(),
    }
    .map(|c| c as u32)
}

/// Specificity tier for `ModifierEffect::TerrainCost` modifiers.
/// Higher specificity overrides lower specificity when selecting `replace_cost`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum TerrainModifierSpecificity {
    All = 0,
    Terrain = 1,
    Coordinate = 2,
}

fn terrain_cost_specificity(
    filter_terrain: mk_types::modifier::TerrainOrAll,
    filter_coord: Option<HexCoord>,
) -> TerrainModifierSpecificity {
    if filter_coord.is_some() {
        TerrainModifierSpecificity::Coordinate
    } else {
        match filter_terrain {
            mk_types::modifier::TerrainOrAll::All => TerrainModifierSpecificity::All,
            mk_types::modifier::TerrainOrAll::Specific(_) => TerrainModifierSpecificity::Terrain,
        }
    }
}

fn terrain_cost_matches(
    filter_terrain: mk_types::modifier::TerrainOrAll,
    filter_coord: Option<HexCoord>,
    terrain: Option<Terrain>,
    coord: Option<HexCoord>,
) -> bool {
    // Ocean coastline hexes are permanently impassable to all terrain-cost modifiers.
    if terrain == Some(Terrain::Ocean) {
        return false;
    }
    if let Some(target) = filter_coord {
        if coord != Some(target) {
            return false;
        }
    }
    match filter_terrain {
        mk_types::modifier::TerrainOrAll::All => true,
        mk_types::modifier::TerrainOrAll::Specific(tt) => terrain == Some(tt),
    }
}

fn apply_terrain_cost_modifiers(
    base_cost: Option<u32>,
    terrain: Option<Terrain>,
    coord: Option<HexCoord>,
    modifiers: &[mk_types::modifier::ActiveModifier],
    player_id: &mk_types::ids::PlayerId,
) -> Option<u32> {
    use mk_types::modifier::ModifierEffect;

    // Ocean coastline hexes can never be entered even via replace_cost modifiers.
    if terrain == Some(Terrain::Ocean) {
        return None;
    }

    let mut best_replace: Option<(TerrainModifierSpecificity, u32)> = None;
    let mut reductions: Vec<(i32, u32)> = Vec::new();
    let mut increases: i64 = 0;

    for m in modifiers_for(modifiers, ModifierTarget::Player(player_id)) {
        if let ModifierEffect::TerrainCost {
            terrain: t,
            amount,
            minimum,
            replace_cost,
            coordinate,
        } = &m.effect
        {
            if !terrain_cost_matches(*t, *coordinate, terrain, coord) {
                continue;
            }
            if let Some(rc) = replace_cost {
                let spec = terrain_cost_specificity(*t, *coordinate);
                best_replace = Some(match best_replace {
                    None => (spec, *rc),
                    Some((prev_spec, _)) if spec > prev_spec => (spec, *rc),
                    Some((prev_spec, prev_rc)) if spec == prev_spec => {
                        (prev_spec, prev_rc.min(*rc))
                    }
                    Some(prev) => prev,
                });
            } else if *amount < 0 {
                reductions.push((*amount, *minimum));
            } else if *amount > 0 {
                increases = increases.saturating_add(i64::from(*amount));
            }
        }
    }

    let start_cost = match (best_replace, base_cost) {
        (Some((_, rc)), _) => i64::from(rc),
        (None, Some(c)) => i64::from(c),
        (None, None) => return None,
    };

    let mut cost = start_cost.saturating_add(increases);

    reductions.sort_by_key(|&(_, minimum)| std::cmp::Reverse(minimum));
    for (amount, minimum) in reductions {
        let floor = cost.min(i64::from(minimum));
        cost = cost.saturating_add(i64::from(amount)).max(floor);
    }

    Some(cost.clamp(0, i64::from(u32::MAX)) as u32)
}

/// Get the effective movement cost for a terrain (and optional hex coordinate)
/// after applying all matching `TerrainCost` modifiers.
///
/// - When `replace_cost` modifiers match, the highest-specificity tier wins
///   (`Coordinate` > `Terrain` > `All`), breaking same-tier ties by lowest cost.
/// - Normally-impassable terrains remain impassable (`None`) unless a matching
///   `replace_cost` modifier exists.
/// - Additive reductions apply from highest `minimum` to lowest so looser floors
///   can apply after stricter floors regardless of modifier insertion order, and
///   a reduction never raises a cost already at or below its `minimum`.
pub fn get_effective_terrain_cost(
    terrain: Terrain,
    time_of_day: TimeOfDay,
    coord: Option<HexCoord>,
    modifiers: &[mk_types::modifier::ActiveModifier],
    player_id: &mk_types::ids::PlayerId,
) -> Option<u32> {
    let base_cost = get_terrain_cost(terrain, time_of_day);
    apply_terrain_cost_modifiers(base_cost, Some(terrain), coord, modifiers, player_id)
}

/// Resolve any site-level move-cost override for `coord` (overlay tile takes precedence
/// over city flat cost, so `InheritTerrain` overlays still inherit printed terrain).
fn site_move_cost_override(
    state: &GameState,
    coord: HexCoord,
    hex: &HexState,
) -> Option<OverlayMoveCost> {
    get_overlay_at(state, coord)
        .map(|o| get_overlay_properties(o.overlay_type).move_cost)
        .or_else(|| {
            let site = hex.site.as_ref()?;
            if site.site_type == SiteType::City
                || state.scenario_config.is_destroyed_city(site.site_type)
            {
                Some(OverlayMoveCost::Fixed(2))
            } else if site.site_type == SiteType::VolkaresCamp {
                Some(OverlayMoveCost::Fixed(
                    mk_data::sites::VOLKARE_CAMP_MOVE_COST,
                ))
            } else {
                None
            }
        })
}

fn has_fixed_cost_site(state: &GameState, coord: HexCoord, hex: &HexState) -> bool {
    matches!(
        site_move_cost_override(state, coord, hex),
        Some(OverlayMoveCost::Fixed(_))
    )
}

/// Unmodified Move cost of `coord` using fixed site/overlay cost when present,
/// otherwise printed terrain cost (ignoring movement cost/TerrainSafe modifiers).
pub(crate) fn unmodified_site_or_terrain_cost(
    state: &GameState,
    coord: HexCoord,
    hex: &HexState,
) -> Option<u32> {
    match site_move_cost_override(state, coord, hex) {
        Some(OverlayMoveCost::Fixed(cost)) => Some(cost),
        _ => get_terrain_cost(hex.terrain, state.time_of_day),
    }
}

/// Whether `player_idx` is barred from entering `coord` by an active `TerrainProhibition`
/// modifier (fixed-cost sites override the printed terrain, so prohibitions do not apply).
pub(crate) fn is_hex_prohibited_by_modifiers(
    state: &GameState,
    player_idx: usize,
    coord: HexCoord,
) -> bool {
    let Some(hex) = state.map.hexes.get(&coord.key()) else {
        return false;
    };
    !has_fixed_cost_site(state, coord, hex)
        && is_terrain_prohibited_by_modifiers(
            hex.terrain,
            &state.active_modifiers,
            &state.players[player_idx].id,
        )
}

fn is_terrain_prohibited_by_modifiers(
    terrain: Terrain,
    modifiers: &[mk_types::modifier::ActiveModifier],
    player_id: &mk_types::ids::PlayerId,
) -> bool {
    use mk_types::modifier::ModifierEffect;
    modifiers_for(modifiers, ModifierTarget::Player(player_id)).any(|modifier| {
        matches!(
            &modifier.effect,
            ModifierEffect::TerrainProhibition {
                prohibited_terrains
            } if prohibited_terrains.contains(&terrain)
        )
    })
}

fn hex_move_cost_without_prohibition(
    state: &GameState,
    player_idx: usize,
    coord: HexCoord,
    hex: &HexState,
) -> (Option<u32>, bool) {
    let player_id = &state.players[player_idx].id;

    match site_move_cost_override(state, coord, hex) {
        Some(OverlayMoveCost::Fixed(fixed_cost)) => {
            // Fixed-cost sites override the printed terrain, so
            // terrain-specific modifiers and TerrainProhibition do not apply.
            let cost = apply_terrain_cost_modifiers(
                Some(fixed_cost),
                None,
                Some(coord),
                &state.active_modifiers,
                player_id,
            );
            (cost, true)
        }
        None | Some(OverlayMoveCost::InheritTerrain) => {
            let cost = get_effective_terrain_cost(
                hex.terrain,
                state.time_of_day,
                Some(coord),
                &state.active_modifiers,
                player_id,
            );
            (cost, false)
        }
    }
}

/// Get the effective movement cost to enter `coord` for `player_idx`, respecting
/// any placed location overlay tile and `TerrainProhibition` modifiers.
///
/// Returns `None` if the hex is not revealed, is impassable, or is prohibited.
pub fn get_effective_hex_move_cost(
    state: &GameState,
    player_idx: usize,
    coord: HexCoord,
) -> Option<u32> {
    if is_hex_prohibited_by_modifiers(state, player_idx, coord) {
        return None;
    }
    let hex = state.map.hexes.get(&coord.key())?;
    hex_move_cost_without_prohibition(state, player_idx, coord, hex).0
}

/// Get the effective explore cost after applying ExploreCostReduction modifiers.
pub fn get_effective_explore_cost(
    modifiers: &[mk_types::modifier::ActiveModifier],
    player_id: &mk_types::ids::PlayerId,
) -> u32 {
    use mk_types::modifier::ModifierEffect;

    let mut cost = EXPLORE_BASE_COST as i32;
    for m in modifiers_for(modifiers, ModifierTarget::Player(player_id)) {
        if let ModifierEffect::ExploreCostReduction { amount } = &m.effect {
            cost -= amount;
        }
    }
    cost.max(0) as u32
}

/// Get the effective explore cost for `player_idx` in `state`, applying
/// `ExploreCostReduction` modifiers BEFORE multiplying by `explore_cost_multiplier`.
pub fn get_effective_explore_cost_for_state(state: &GameState, player_idx: usize) -> u32 {
    get_effective_explore_cost(&state.active_modifiers, &state.players[player_idx].id)
        * state.scenario_config.explore_cost_multiplier.max(1)
}

/// Total points available to pay an explore cost (adds raw `influence_points` when
/// `allow_influence_for_explore` is enabled — Reputation/City Shield bonuses never apply).
pub fn available_explore_points(state: &GameState, player_idx: usize) -> u32 {
    let player = &state.players[player_idx];
    if state.scenario_config.allow_influence_for_explore {
        player.move_points.saturating_add(player.influence_points)
    } else {
        player.move_points
    }
}

// =============================================================================
// evaluate_move_entry / evaluate_move_step
// =============================================================================

/// Evaluate whether a player can enter a target hex (ignoring step-edge walls).
///
/// Used directly by coordinate-level checks without a source hex; step movement
/// (`execute_move`, `enumerate_moves`, `state_encoder`) should call `evaluate_move_step`.
/// Checks in order:
/// 1. Hex must exist on the map
/// 2. Terrain must be passable (day/night cost table)
/// 3. No rampaging enemies blocking entry (both type slots AND drawn tokens present)
pub fn evaluate_move_entry(
    state: &GameState,
    player_idx: usize,
    coord: HexCoord,
) -> MoveEntryResult {
    // 1. Check hex exists
    let hex = match state.map.hexes.get(&coord.key()) {
        Some(h) => h,
        None => return MoveEntryResult::blocked(MoveBlockReason::HexMissing),
    };

    let player_id = &state.players[player_idx].id;

    // 2. Check terrain passability (overlay-aware)
    let (cost, is_fixed_overlay) = hex_move_cost_without_prohibition(state, player_idx, coord, hex);
    let cost = match cost {
        Some(c) => c,
        None => return MoveEntryResult::blocked(MoveBlockReason::Impassable),
    };

    // 3. Check rampaging enemies (stationary or active pursuing rampagers).
    // IgnoreRampagingProvoke bypasses the rampaging block entirely.
    if hex_has_active_rampaging(state, coord)
        && !is_rule_active(state, player_idx, mk_types::modifier::RuleOverride::IgnoreRampagingProvoke)
    {
        return MoveEntryResult::blocked(MoveBlockReason::Rampaging);
    }

    // Site-specific entry guards (city entry, destroyed city, rival-owned fortified sites)
    // do not apply when Volkare occupies the space: entering triggers Volkare combat instead.
    if !crate::volkare::is_volkare_at(state, coord) {
        if let Some(ref site) = hex.site {
            if site.site_type == SiteType::City && !state.scenario_config.cities_can_be_entered {
                return MoveEntryResult::blocked(MoveBlockReason::CityEntryBlocked);
            }
            if state.scenario_config.is_destroyed_city(site.site_type)
                && !site.is_conquered
                && hex.enemies.is_empty()
            {
                return MoveEntryResult::blocked(MoveBlockReason::NoGarrisonTokens);
            }
            // Enemy-owned Keep / ownable Mage Tower checks (PvP entry vs. empty-pile guard).
            if let Some(owner_id) = enemy_site_owner(state, player_idx, site) {
                let owner_present = state.players.iter().any(|p| {
                    !p.flags.contains(PlayerFlags::ELIMINATED)
                        && p.id == owner_id
                        && p.position == Some(coord)
                });
                if owner_present {
                    if crate::pvp::validate_pvp_keep_entry(state, player_idx, coord).is_err() {
                        return MoveEntryResult::blocked(MoveBlockReason::PvPOccupied);
                    }
                    // Owner present with PvP allowed: enters PvP without drawing garrison tokens.
                } else if hex.enemies.is_empty()
                    && !crate::site_entry::pile_has_tokens(
                        state,
                        owned_site_garrison_color(site.site_type),
                        1,
                    )
                {
                    return MoveEntryResult::blocked(MoveBlockReason::NoGarrisonTokens);
                }
            }
        }
    }

    // Terrain prohibition modifiers (e.g., Mist Form prohibits Hills/Mountain).
    // Fixed-cost overlays physically cover the printed terrain, so prohibitions do not apply.
    if !is_fixed_overlay
        && is_terrain_prohibited_by_modifiers(hex.terrain, &state.active_modifiers, player_id)
    {
        return MoveEntryResult::blocked(MoveBlockReason::Impassable);
    }

    MoveEntryResult::passable(cost)
}

/// Check whether a wall edge exists between two adjacent hexes.
pub fn has_wall_between(map: &MapState, a: HexCoord, b: HexCoord) -> bool {
    a.distance(b) == 1 && map.walls.contains(&HexEdge::new(a, b))
}

/// Evaluate whether a player can step from `from` to `to`, including wall-edge cost.
///
/// Calls `evaluate_move_entry` and adds `+1` when a wall separates `from` and `to`
/// (unless `SpaceBendingAdjacency` or `IgnoreWallCost` is active) after terrain discounts.
pub fn evaluate_move_step(
    state: &GameState,
    player_idx: usize,
    from: HexCoord,
    to: HexCoord,
) -> MoveEntryResult {
    let mut result = evaluate_move_entry(state, player_idx, to);
    if let Some(cost) = result.cost {
        let target_is_destroyed_city = get_effective_site_type(state, to)
            .is_some_and(|st| state.scenario_config.is_destroyed_city(st));
        if !target_is_destroyed_city
            && !is_rule_active(
                state,
                player_idx,
                mk_types::modifier::RuleOverride::SpaceBendingAdjacency,
            )
            && !is_rule_active(
                state,
                player_idx,
                mk_types::modifier::RuleOverride::IgnoreWallCost,
            )
            && has_wall_between(&state.map, from, to)
        {
            result.cost = Some(cost + 1);
        }
        if !crate::volkare_coop::is_in_pre_move(state, player_idx)
            && !is_multi_hero_space(state, to)
            && !crate::pvp::other_players_on_hex(state, player_idx, to).is_empty()
            && !find_provoked_rampaging_enemies(state, player_idx, from, to).is_empty()
        {
            return MoveEntryResult::blocked(MoveBlockReason::ProvokesRampagingIntoOccupiedHex);
        }
    }
    result
}

// =============================================================================
// Provocation detection
// =============================================================================

fn token_has_ambush(state: &GameState, token_id: &EnemyTokenId, variant_ambush: bool) -> bool {
    let enemy_id = enemy_id_from_token(token_id);
    get_enemy(&enemy_id).is_some_and(|def| {
        if variant_ambush {
            !combat_resolution::is_enemy_ability_nullified(
                def,
                token_id.as_str(),
                None,
                EnemyAbilityType::Ambush,
                &state.active_modifiers,
            )
        } else {
            combat_resolution::effective_enemy_has_ability(
                def,
                token_id.as_str(),
                None,
                EnemyAbilityType::Ambush,
                &state.active_modifiers,
            )
        }
    })
}

/// Whether scenario rules (Ambush Variant or Hidden Valley non-setup Elementalist rampagers)
/// grant Ambush to `enemy` on `hex` (ignoring printed Ambush and `AbilityNullifier`).
pub(crate) fn hex_enemy_has_scenario_ambush(
    state: &GameState,
    hex: &HexState,
    enemy: &HexEnemy,
) -> bool {
    if hex.rampaging_enemies.is_empty() {
        return false;
    }
    if state.scenario_config.ambush_variant && !mk_data::tiles::is_starting_tile(hex.tile_id) {
        return true;
    }
    state.scenario_config.ambush_non_setup_rampaging
        && !mk_data::tiles::is_starting_tile(hex.tile_id)
        && !state.map.setup_tile_ids.contains(&hex.tile_id)
        && mk_data::enemies::get_enemy(&enemy_id_from_token(&enemy.token_id))
            .is_some_and(|def| def.faction == Some(Faction::Elementalist))
}

/// Whether a rampaging enemy token has the Ambush ability (printed, granted by
/// the Ambush Variant on non-starting tiles, granted by Hidden Valley on non-setup
/// Elementalist rampagers, or granted by a modifier, and not suppressed by an
/// applicable `AbilityNullifier`).
pub fn hex_enemy_has_ambush(state: &GameState, hex: &HexState, enemy: &HexEnemy) -> bool {
    let variant_ambush = hex_enemy_has_scenario_ambush(state, hex, enemy);
    token_has_ambush(state, &enemy.token_id, variant_ambush)
}

/// Whether a pursuing rampaging enemy has active Ambush (respecting `from_setup_tile`
/// and `AbilityNullifier`).
pub(crate) fn pursuing_enemy_has_ambush(state: &GameState, p: &PursuingEnemy) -> bool {
    if p.is_flipped || p.rampaging_type.is_none() {
        return false;
    }
    let granted = state.scenario_config.ambush_variant
        || (state.scenario_config.ambush_non_setup_rampaging
            && !p.from_setup_tile
            && mk_data::enemies::get_enemy(p.enemy_id.as_str())
                .is_some_and(|def| def.faction == Some(Faction::Elementalist)));
    token_has_ambush(state, &p.token_id, granted)
}

/// Validate that an Ambush enemy at `enemy_coord` has a clear revealed route
/// to the Hero's destination `to` (distance 1 or 2).
pub(crate) fn ambush_route_clear(
    state: &GameState,
    enemy_coord: HexCoord,
    to: HexCoord,
) -> bool {
    match to.distance(enemy_coord) {
        1 => !has_wall_between(&state.map, to, enemy_coord),
        2 => {
            let enemy_neighbors = enemy_coord.neighbors();
            let to_neighbors = to.neighbors();
            enemy_neighbors.iter().any(|&mid| {
                if !to_neighbors.contains(&mid)
                    || has_wall_between(&state.map, enemy_coord, mid)
                    || has_wall_between(&state.map, mid, to)
                {
                    return false;
                }
                let Some(mid_hex) = state.map.hexes.get(&mid.key()) else {
                    return false;
                };
                get_terrain_cost(mid_hex.terrain, TimeOfDay::Day).is_some()
            })
        }
        _ => false,
    }
}

/// Find all hexes with rampaging enemies provoked by moving from `from` to `to`.
///
/// Pass 1 checks standard distance-1 common neighbors ("skirting") in `from.neighbors()` order.
/// Pass 2 checks Ambush 2-space provocation across `to.hexes_within_distance_2()` when a clear
/// revealed route exists. Returns empty when `from == to` or `IgnoreRampagingProvoke` is active.
pub fn find_provoked_rampaging_enemies(
    state: &GameState,
    player_idx: usize,
    from: HexCoord,
    to: HexCoord,
) -> Vec<HexCoord> {
    if from == to
        || is_rule_active(
            state,
            player_idx,
            mk_types::modifier::RuleOverride::IgnoreRampagingProvoke,
        )
    {
        return Vec::new();
    }

    let from_neighbors = from.neighbors();
    let to_neighbors = to.neighbors();

    let mut provoked = Vec::new();
    // Pass 1: standard adjacent skirting (preserves deterministic common-neighbor order).
    for &hex_coord in &from_neighbors {
        if to_neighbors.contains(&hex_coord)
            && !has_wall_between(&state.map, to, hex_coord)
            && hex_has_active_rampaging(state, hex_coord)
        {
            provoked.push(hex_coord);
        }
    }

    // Pass 2: Ambush 2-space provocation.
    for hex_coord in to.hexes_within_distance_2() {
        if provoked.contains(&hex_coord) {
            continue;
        }
        let from_dist = from.distance(hex_coord);
        let to_dist = to.distance(hex_coord);
        if !(1..=2).contains(&from_dist) || !(1..=2).contains(&to_dist) {
            continue;
        }
        let Some(hex) = state.map.hexes.get(&hex_coord.key()) else {
            continue;
        };
        let stationary_ambush = !hex.rampaging_enemies.is_empty()
            && !hex.enemies.is_empty()
            && hex
                .enemies
                .iter()
                .any(|e| hex_enemy_has_ambush(state, hex, e));
        let pursuing_ambush = state.pursuing_enemies.iter().any(|p| {
            p.coord == hex_coord && crate::movement::pursuing_enemy_has_ambush(state, p)
        });
        if !stationary_ambush && !pursuing_ambush {
            continue;
        }
        if ambush_route_clear(state, hex_coord, to) {
            provoked.push(hex_coord);
        }
    }

    provoked
}

// =============================================================================
// Assault helpers
// =============================================================================

/// Info about a detected assault on a guarded site.
pub(crate) struct AssaultInfo {
    /// Canonical hex holding garrison tokens and shields (anchor hex for Megapolis).
    anchor: HexCoord,
    /// Whether city defenders need to be drawn (ordinary cities defer garrison draws).
    needs_city_draw: bool,
    /// Primary city color for garrison lookup and combat bonuses (only set for cities).
    city_color: Option<BasicManaColor>,
    /// Secondary city color for Megapolis combat bonuses and garrison lookup.
    secondary_city_color: Option<BasicManaColor>,
    /// City level for garrison lookup.
    city_level: u32,
    /// Whether this is an assault on a Keep or ownable Mage Tower owned by another player.
    is_other_player_fortified_site: bool,
    /// Whether an active Faction Leader occupies the target space.
    is_faction_leader_assault: bool,
    /// Site type being assaulted.
    site_type: SiteType,
}

/// If `coord` belongs to a Megapolis, returns `(left_anchor_coord, right_partner_coord)`.
pub(crate) fn megapolis_hexes(
    state: &GameState,
    coord: HexCoord,
) -> Option<(HexCoord, HexCoord)> {
    if let Some(partner) = state.cities.get(&coord.key()).and_then(|c| c.partner_coord) {
        return Some((coord, partner));
    }
    state
        .cities
        .iter()
        .find(|(_, city)| city.partner_coord == Some(coord))
        .and_then(|(left_key, _)| state.map.hexes.get(left_key).map(|h| (h.coord, coord)))
}

/// Canonical city anchor coordinate (`left_coord` for either half of a Megapolis, else `coord`).
pub(crate) fn city_anchor_coord(state: &GameState, coord: HexCoord) -> HexCoord {
    megapolis_hexes(state, coord).map_or(coord, |(left, _)| left)
}

/// Primary and optional secondary city colors for the city at `coord` (anchor-resolved).
pub(crate) fn city_colors_at(
    state: &GameState,
    coord: HexCoord,
) -> (Option<BasicManaColor>, Option<BasicManaColor>) {
    let anchor = city_anchor_coord(state, coord);
    if let Some(city) = state.cities.get(&anchor.key()) {
        return (Some(city.color), city.secondary_color);
    }
    state
        .map
        .hexes
        .get(&anchor.key())
        .and_then(|h| h.site.as_ref())
        .map_or((None, None), |site| (site.city_color, None))
}

/// Returns true if `pos` is adjacent to `city_coord` (or to either half of a Megapolis
/// without occupying either half).
pub(crate) fn is_adjacent_to_city_or_megapolis(
    state: &GameState,
    pos: HexCoord,
    city_coord: HexCoord,
) -> bool {
    match megapolis_hexes(state, city_coord) {
        Some((left, right)) => {
            pos != left && pos != right && (pos.distance(left) == 1 || pos.distance(right) == 1)
        }
        None => pos.distance(city_coord) == 1,
    }
}

/// Detect whether moving to `target` triggers a site assault.
///
/// Returns `Some(AssaultInfo)` for an unconquered fortified site, destroyed city,
/// active Faction Leader space, or a conquered Keep (or ownable Mage Tower) owned by
/// a non-friendly player.
pub(crate) fn detect_assault(state: &GameState, player_idx: usize, target: HexCoord) -> Option<AssaultInfo> {
    let hex = state.map.hexes.get(&target.key())?;
    let site = hex.site.as_ref()?;

    if crate::cooperative_assault::active_faction_leader_at(state, target).is_some() {
        return Some(AssaultInfo {
            anchor: target,
            needs_city_draw: false,
            city_color: None,
            secondary_city_color: None,
            city_level: 0,
            is_other_player_fortified_site: false,
            is_faction_leader_assault: true,
            site_type: site.site_type,
        });
    }

    let props = get_site_properties(site.site_type);
    if !props.fortified && !state.scenario_config.is_destroyed_city(site.site_type) {
        return None;
    }

    let anchor = if site.site_type == SiteType::City {
        city_anchor_coord(state, target)
    } else {
        target
    };
    let anchor_hex = state.map.hexes.get(&anchor.key()).unwrap_or(hex);
    let anchor_site = anchor_hex.site.as_ref().unwrap_or(site);

    if anchor_site.is_conquered {
        if enemy_site_owner(state, player_idx, anchor_site).is_some() {
            return Some(AssaultInfo {
                anchor,
                needs_city_draw: false,
                city_color: None,
                secondary_city_color: None,
                city_level: 0,
                is_other_player_fortified_site: true,
                is_faction_leader_assault: false,
                site_type: site.site_type,
            });
        }
        return None;
    }

    let (city_color, secondary_city_color) = if site.site_type == SiteType::City {
        city_colors_at(state, anchor)
    } else {
        (site.city_color, None)
    };
    Some(AssaultInfo {
        anchor,
        needs_city_draw: site.site_type == SiteType::City
            && !state.scenario_config.destroyed_cities
            && anchor_hex.enemies.is_empty(),
        city_color,
        secondary_city_color,
        city_level: city_level_at(state, anchor),
        is_other_player_fortified_site: false,
        is_faction_leader_assault: false,
        site_type: site.site_type,
    })
}

/// Garrison level of the city at `coord` (anchor-resolved for Megapolis partners).
///
/// Uses the level fixed when the city was revealed (scenario `city_levels`, by
/// reveal order), falling back to the scenario's `default_city_level` (including
/// for legacy deserialized `CityState` entries where `level == 0`).
pub fn city_level_at(state: &GameState, coord: HexCoord) -> u32 {
    let anchor = city_anchor_coord(state, coord);
    state
        .cities
        .get(&anchor.key())
        .map(|city| city.level)
        .filter(|&level| level > 0)
        .unwrap_or(state.scenario_config.default_city_level)
}

pub(crate) fn rotated_world_coord(center: HexCoord, local: HexCoord, rotation: u8) -> HexCoord {
    let offset = rotate_hex_offset(local, rotation);
    HexCoord::new(center.q + offset.q, center.r + offset.r)
}

/// Resolve the city color for a revealed tile.
///
/// Returns `None` for destroyed cities or tiles without a `SiteType::City` hex.
/// When `state.scenario_config.random_cities` is enabled, pops the next color from
/// `state.map.tile_deck.city_colors`, falling back to `city_color_for_tile(tile_id)`
/// only if the pool is already empty.
pub(crate) fn resolve_revealed_city_color(
    state: &mut GameState,
    tile_id: TileId,
    tile_hexes: &[mk_data::tiles::TileHex],
) -> Option<BasicManaColor> {
    if state.scenario_config.destroyed_cities
        || crate::faction_scenarios::is_faction_leader_city_tile(
            state.scenario_config.faction_tile_rules,
            tile_id,
        )
        || !tile_hexes.iter().any(|h| h.site_type == Some(SiteType::City))
    {
        return None;
    }
    if state.scenario_config.random_cities
        && state.scenario_config.faction_tile_rules == FactionTileRules::None
    {
        return state
            .map
            .tile_deck
            .city_colors
            .pop()
            .or_else(|| mk_data::tiles::city_color_for_tile(tile_id));
    }
    mk_data::tiles::city_color_for_tile(tile_id)
}

fn megapolis_level_for_reveal(state: &GameState, reveal_index: usize) -> Option<u32> {
    let cfg = state.scenario_config.megapolis?;
    let active = match cfg.count {
        1 => reveal_index + 1 == state.scenario_config.city_tile_count as usize,
        2 => reveal_index < 2,
        _ => false,
    };
    active.then(|| {
        if reveal_index == 1 {
            cfg.second_level.unwrap_or(cfg.level)
        } else {
            cfg.level
        }
    })
}

fn resolve_megapolis_colors(
    state: &mut GameState,
    printed_color: BasicManaColor,
) -> Option<(BasicManaColor, BasicManaColor)> {
    let used: std::collections::BTreeSet<BasicManaColor> = state
        .cities
        .values()
        .flat_map(|c| [Some(c.color), c.secondary_color])
        .flatten()
        .collect();
    let unused: Vec<BasicManaColor> = [
        BasicManaColor::Green,
        BasicManaColor::Blue,
        BasicManaColor::White,
        BasicManaColor::Red,
    ]
    .into_iter()
    .filter(|c| !used.contains(c))
    .collect();
    if unused.len() < 2 {
        return None;
    }
    if unused.contains(&printed_color) {
        let candidates: Vec<BasicManaColor> = unused
            .into_iter()
            .filter(|&c| c != printed_color)
            .collect();
        let idx = state.rng.random_index(candidates.len())?;
        Some((printed_color, candidates[idx]))
    } else {
        // Two-Megapolis collision: printed color was randomly added to the 1st Megapolis,
        // so both hexes take the remaining two unused city colors.
        let idx = state.rng.random_index(2)?;
        Some((unused[idx], unused[1 - idx]))
    }
}

/// Record cities on a newly revealed tile, fixing each city's garrison level by
/// reveal order (`scenario_config.city_levels[n]`, else `default_city_level`).
#[cfg(test)]
pub(crate) fn register_revealed_cities(
    state: &mut GameState,
    tile_id: TileId,
    center: HexCoord,
    tile_hexes: &[mk_data::tiles::TileHex],
    rotation: u8,
) {
    let color = resolve_revealed_city_color(state, tile_id, tile_hexes);
    register_revealed_cities_with_color(state, center, tile_hexes, rotation, color);
}

/// Number of revealed City and Volkare's Camp slots combined, so city-replacement
/// scenarios index `scenario_config.city_levels` identically regardless of draw order.
fn revealed_city_slot_count(state: &GameState) -> usize {
    state.cities.len() + usize::from(state.volkare_camp.is_some())
}

/// Whether unconquered cities in this scenario draw garrison defenders.
///
/// Excludes scenarios where cities cannot be entered (First Reconnaissance, Conquer & Hold),
/// destroyed cities (Lost Relic), friendly cities (`cities_friendly_no_leader`), and Shades of
/// Tezla faction scenarios (where city tiles become either faction leader strongholds or friendly
/// cities in `apply_faction_tile_reveal_rules`).
fn city_draws_garrison_defenders(state: &GameState) -> bool {
    state.scenario_config.cities_can_be_entered
        && !state.scenario_config.destroyed_cities
        && !state.scenario_config.cities_friendly_no_leader
        && state.scenario_config.faction_tile_rules == FactionTileRules::None
}

/// Whether any non-eliminated player is within garrison reveal range of `coord`
/// (distance 1, or distance 2 when that player has `GarrisonRevealDistance2` active).
fn any_player_in_garrison_reveal_range(state: &GameState, coord: HexCoord) -> bool {
    state.players.iter().enumerate().any(|(idx, player)| {
        !player.flags.contains(PlayerFlags::ELIMINATED)
            && player.position.is_some_and(|pos| {
                let distance = pos.distance(coord);
                distance == 1
                    || (distance == 2
                        && is_rule_active(
                            state,
                            idx,
                            mk_types::modifier::RuleOverride::GarrisonRevealDistance2,
                        ))
            })
    })
}

/// Only cities with a resolved color have a city card and garrison.
/// Draws face-down defenders on reveal for both Megapolis and standard assaultable cities,
/// revealing them immediately if a player is already within garrison reveal range.
pub(crate) fn register_revealed_cities_with_color(
    state: &mut GameState,
    center: HexCoord,
    tile_hexes: &[mk_data::tiles::TileHex],
    rotation: u8,
    city_color: Option<BasicManaColor>,
) {
    let Some(color) = city_color else {
        return;
    };
    for tile_hex in tile_hexes {
        if tile_hex.site_type != Some(SiteType::City) {
            continue;
        }
        let coord = rotated_world_coord(center, tile_hex.local, rotation);
        let reveal_index = revealed_city_slot_count(state);
        if let Some(megapolis_level) = megapolis_level_for_reveal(state, reveal_index) {
            if let Some((left_color, right_color)) = resolve_megapolis_colors(state, color) {
                let right_coord = rotated_world_coord(
                    center,
                    tile_hex.local.neighbor(HexDirection::E),
                    rotation,
                );
                if let Some(left_hex) = state.map.hexes.get_mut(&coord.key()) {
                    if let Some(ref mut site) = left_hex.site {
                        site.city_color = Some(left_color);
                    }
                }
                if let Some(right_hex) = state.map.hexes.get_mut(&right_coord.key()) {
                    right_hex.terrain = Terrain::Plains;
                    right_hex.rampaging_enemies.clear();
                    right_hex.enemies.clear();
                    right_hex.ruins_token = None;
                    right_hex.shield_tokens.clear();
                    right_hex.site = Some(Site {
                        site_type: SiteType::City,
                        owner: None,
                        is_conquered: false,
                        is_burned: false,
                        is_secret: false,
                        city_color: Some(right_color),
                        mine_color: None,
                        deep_mine_colors: None,
                    });
                }
                state.cities.insert(
                    coord.key(),
                    CityState {
                        color: left_color,
                        garrison: Vec::new(),
                        level: megapolis_level,
                        secondary_color: Some(right_color),
                        partner_coord: Some(right_coord),
                    },
                );
                draw_city_defenders_for_colors(
                    state,
                    coord,
                    Some(left_color),
                    Some(right_color),
                    megapolis_level,
                );
                if any_player_in_garrison_reveal_range(state, coord)
                    || any_player_in_garrison_reveal_range(state, right_coord)
                {
                    if let Some(hex) = state.map.hexes.get_mut(&coord.key()) {
                        for enemy in &mut hex.enemies {
                            enemy.is_revealed = true;
                        }
                    }
                }
                continue;
            }
        }
        let level = state
            .scenario_config
            .city_levels
            .get(reveal_index)
            .copied()
            .unwrap_or(state.scenario_config.default_city_level);
        state.cities.insert(
            coord.key(),
            CityState {
                color,
                garrison: Vec::new(),
                level,
                secondary_color: None,
                partner_coord: None,
            },
        );
        if state.scenario_config.cities_friendly_no_leader {
            if let Some(hex) = state.map.hexes.get_mut(&coord.key()) {
                if let Some(ref mut site) = hex.site {
                    site.is_conquered = true;
                    site.owner = None;
                }
                for player in &state.players {
                    hex.shield_tokens.push(player.id.clone());
                }
            }
        } else if city_draws_garrison_defenders(state) {
            draw_city_defenders_for_colors(state, coord, Some(color), None, level);
            if any_player_in_garrison_reveal_range(state, coord) {
                if let Some(hex) = state.map.hexes.get_mut(&coord.key()) {
                    for enemy in &mut hex.enemies {
                        enemy.is_revealed = true;
                    }
                }
            }
        }
    }
}

/// Initialize General Volkare (static) and his face-down Clix army when
/// `CoreVolkare` is revealed in a city-replacement variant scenario (#499).
fn init_volkare_camp_on_reveal(
    state: &mut GameState,
    center: HexCoord,
    tile_hexes: &[mk_data::tiles::TileHex],
    rotation: u8,
) {
    if !state.scenario_config.uses_volkare_camp_city_replacement()
        || state.volkare_camp.is_some()
    {
        return;
    }
    let Some(tile_hex) = tile_hexes
        .iter()
        .find(|h| h.site_type == Some(SiteType::VolkaresCamp))
    else {
        return;
    };
    let camp_coord = rotated_world_coord(center, tile_hex.local, rotation);
    let raw_level = state
        .scenario_config
        .city_levels
        .get(revealed_city_slot_count(state))
        .copied()
        .unwrap_or(state.scenario_config.default_city_level);
    let level = raw_level.max(mk_data::volkare_army::VOLKARE_MIN_LEVEL);

    crate::volkare::spawn_volkare(state, Some(camp_coord), VolkareMovementMode::Static);
    let army = crate::volkare_army::create_volkare_army(
        level,
        false,
        &mut state.enemy_tokens,
        &mut state.rng,
    );
    if let Some(ref mut volkare) = state.volkare {
        volkare.army = Some(army);
    }
    state.volkare_camp = Some(VolkareCampState {
        coord: camp_coord,
        level,
        is_conquered: false,
        pursued_hexes: std::collections::BTreeMap::new(),
    });
}

/// Draw city garrison defenders onto the target hex.
///
/// For a Megapolis (`secondary_city_color` is `Some`), splits `city_level` into
/// `ceil(level / 2)` for the left color and `floor(level / 2)` for the right color,
/// combining both garrisons face-down on `target`.
pub(crate) fn draw_city_defenders_for_colors(
    state: &mut GameState,
    target: HexCoord,
    city_color: Option<BasicManaColor>,
    secondary_city_color: Option<BasicManaColor>,
    city_level: u32,
) {
    let Some(color) = city_color else {
        return; // No city color means no garrison to draw
    };
    if !state.map.hexes.contains_key(&target.key()) {
        return;
    }

    let garrison = match secondary_city_color {
        Some(secondary) => {
            let mut combined = get_scaled_city_garrison(color, city_level.div_ceil(2));
            combined.extend(get_scaled_city_garrison(secondary, city_level / 2));
            combined
        }
        None => get_scaled_city_garrison(color, city_level),
    };

    let mut drawn: Vec<HexEnemy> = Vec::new();
    for enemy_color in garrison {
        if let Some(token_id) = state
            .enemy_tokens
            .draw_token(enemy_color, &mut state.rng)
        {
            drawn.push(HexEnemy {
                token_id,
                color: enemy_color,
                is_revealed: false, // City defenders are face-down
            });
        }
    }

    if let Some(hex) = state.map.hexes.get_mut(&target.key()) {
        for enemy in drawn {
            if hex.enemies.is_full() {
                break;
            }
            hex.enemies.push(enemy);
        }
    }
}

/// Whether `coord` currently has at least one active rampaging enemy
/// (stationary hex rampaging token or face-up pursuing rampaging enemy).
pub(crate) fn hex_has_active_rampaging(state: &GameState, coord: HexCoord) -> bool {
    let has_stationary = state
        .map
        .hexes
        .get(&coord.key())
        .is_some_and(|hex| !hex.rampaging_enemies.is_empty() && !hex.enemies.is_empty());
    if has_stationary {
        return true;
    }
    state
        .pursuing_enemies
        .iter()
        .any(|p| p.coord == coord && !p.is_flipped && p.rampaging_type.is_some())
}

/// Collect combat enemy entries for all active rampaging enemies at `hex_coord`
/// (stationary hex rampaging tokens followed by face-up pursuing rampaging enemies).
pub(crate) fn collect_rampaging_entries_at_hex(
    state: &GameState,
    hex_coord: HexCoord,
) -> Vec<CombatEnemyEntry> {
    let mut entries = Vec::new();
    if let Some(hex) = state.map.hexes.get(&hex_coord.key()) {
        if !hex.rampaging_enemies.is_empty() {
            for e in &hex.enemies {
                entries.push(CombatEnemyEntry::map_token(
                    hex_coord,
                    e.token_id.clone(),
                    false,
                ));
            }
        }
    }
    for p in &state.pursuing_enemies {
        if p.coord == hex_coord && !p.is_flipped && p.rampaging_type.is_some() {
            entries.push(CombatEnemyEntry::pursuer(p.id, p.token_id.clone(), p.color));
        }
    }
    entries
}

/// Append `extra` combat entries to `entries`, skipping any `CombatEnemyOrigin::Pursuer`
/// whose `pursuer_id` is already present in `entries`.
pub(crate) fn extend_entries_dedup_pursuers(
    entries: &mut Vec<CombatEnemyEntry>,
    extra: impl IntoIterator<Item = CombatEnemyEntry>,
) {
    for entry in extra {
        let is_dup = match &entry.origin {
            mk_types::state::CombatEnemyOrigin::Pursuer { pursuer_id, .. } => {
                entries.iter().any(|existing| {
                    matches!(
                        &existing.origin,
                        mk_types::state::CombatEnemyOrigin::Pursuer { pursuer_id: id, .. }
                            if id == pursuer_id
                    )
                })
            }
            _ => false,
        };
        if !is_dup {
            entries.push(entry);
        }
    }
}

/// Filter `mover_ids` to exclude any pursuer already participating in `entries`.
pub(crate) fn filter_unengaged_pursuer_movers(
    mover_ids: Vec<u64>,
    entries: &[CombatEnemyEntry],
) -> Vec<u64> {
    mover_ids
        .into_iter()
        .filter(|mover_id| {
            !entries.iter().any(|entry| {
                matches!(
                    entry.origin,
                    mk_types::state::CombatEnemyOrigin::Pursuer { pursuer_id, .. }
                        if pursuer_id == *mover_id
                )
            })
        })
        .collect()
}

/// Find all hexes adjacent to `center` containing active rampaging enemies, sorted by `(q, r)`.
pub(crate) fn find_adjacent_rampaging_hexes(state: &GameState, center: HexCoord) -> Vec<HexCoord> {
    let mut hexes = Vec::new();
    for dir in &HexDirection::ALL {
        let neighbor = center.neighbor(*dir);
        if hex_has_active_rampaging(state, neighbor) {
            hexes.push(neighbor);
        }
    }
    hexes.sort_by(|a, b| a.q.cmp(&b.q).then(a.r.cmp(&b.r)));
    hexes
}

/// Collect `CombatEnemyEntry::map_token` entries for every enemy token on `hexes`.
pub(crate) fn collect_map_token_entries(
    state: &GameState,
    hexes: &[HexCoord],
    is_required_for_conquest: bool,
) -> Vec<CombatEnemyEntry> {
    hexes
        .iter()
        .flat_map(|&hex_coord| {
            state
                .map
                .hexes
                .get(&hex_coord.key())
                .map(|h| {
                    h.enemies
                        .iter()
                        .map(|e| {
                            CombatEnemyEntry::map_token(
                                hex_coord,
                                e.token_id.clone(),
                                is_required_for_conquest,
                            )
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        })
        .collect()
}

/// Return adjacent rampaging hexes around `target` that are not already in `excluded`.
fn optional_adjacent_rampaging_hexes(
    state: &GameState,
    target: HexCoord,
    excluded: &[HexCoord],
) -> Vec<HexCoord> {
    find_adjacent_rampaging_hexes(state, target)
        .into_iter()
        .filter(|h| !excluded.contains(h))
        .collect()
}

/// Parameters describing a site assault combat entry (supports Megapolis anchor separation).
pub(crate) struct AssaultCombatParams {
    pub assault_origin: HexCoord,
    pub entry_hex: HexCoord,
    pub combat_hex: HexCoord,
    pub city_color: Option<BasicManaColor>,
    pub secondary_city_color: Option<BasicManaColor>,
    pub is_other_player_fortified_site: bool,
}

/// Enter combat for both immediate assaults and assaults resumed after a challenge.
///
/// Derive the site rule from the target so the pending challenge needs no extra flags.
pub(crate) fn enter_assault_combat(
    state: &mut GameState,
    player_idx: usize,
    entries: &[CombatEnemyEntry],
    params: AssaultCombatParams,
) -> Result<(), CombatError> {
    let is_leader_assault =
        crate::cooperative_assault::active_faction_leader_at(state, params.combat_hex).is_some();
    let site_type = get_effective_site_type(state, params.combat_hex);
    let destroyed = site_type.is_some_and(|st| state.scenario_config.is_destroyed_city(st));
    let is_fortified = if is_leader_assault {
        site_type.is_some_and(mk_data::sites::is_fortified)
    } else {
        !destroyed
    };
    let night_mana_rules = site_type.is_some_and(mk_data::sites::is_dark_magic_site);
    let is_wall_fortified =
        !destroyed && has_wall_between(&state.map, params.assault_origin, params.entry_hex);
    let combat_context = if is_leader_assault
        && crate::liberation::is_location_unliberated(state, params.combat_hex)
    {
        CombatContext::LiberateLocation
    } else if destroyed {
        CombatContext::DestroyedCity
    } else if params.is_other_player_fortified_site {
        CombatContext::OtherPlayerFortifiedSite
    } else {
        CombatContext::Standard
    };
    let options = combat::EnterCombatOptions {
        is_wall_fortified,
        assault_origin: Some(params.assault_origin),
        city_color: params.city_color,
        secondary_city_color: params.secondary_city_color,
        night_mana_rules,
        combat_context,
        discard_enemies_on_failure: params.is_other_player_fortified_site,
        ..Default::default()
    };
    combat::execute_enter_combat_entries(
        state,
        player_idx,
        entries,
        is_fortified,
        Some(params.combat_hex),
        options,
    )
}

/// Enter Volkare assault combat for both immediate moves and assaults resumed after a
/// rampaging challenge selection.
pub(crate) fn enter_volkare_assault_combat(
    state: &mut GameState,
    player_idx: usize,
    rampaging_hexes: &[HexCoord],
    assault_origin: HexCoord,
    target: HexCoord,
) -> Result<(), CombatError> {
    let troop_token_ids: Vec<EnemyTokenId> = state
        .volkare
        .as_ref()
        .and_then(|v| v.army.as_ref())
        .map(|army| army.tokens.iter().map(|t| t.token_id.clone()).collect())
        .unwrap_or_default();

    let mut provoked_entries: Vec<CombatEnemyEntry> = rampaging_hexes
        .iter()
        .flat_map(|&h| {
            let walled = has_wall_between(&state.map, target, h);
            collect_rampaging_entries_at_hex(state, h)
                .into_iter()
                .map(move |entry| entry.with_wall_fortified(walled))
        })
        .collect();

    let pursuit_movers =
        crate::pursuit::snapshot_pursuit_turn(state, player_idx, true)?.map(|snap| {
            extend_entries_dedup_pursuers(&mut provoked_entries, snap.attacking_entries);
            let mover_ids = filter_unengaged_pursuer_movers(snap.mover_ids, &provoked_entries);
            (mover_ids, snap.unflipped_count)
        });

    let is_at_fortified_site = is_volkare_hex_fortified(state, target);
    let is_wall_fortified = has_wall_between(&state.map, assault_origin, target);
    combat::execute_enter_volkare_combat(
        state,
        player_idx,
        combat::VolkareCombatOptions {
            troop_token_ids,
            provoked_entries,
            pre_rolled_die: None,
            is_at_fortified_site,
            is_wall_fortified,
            assault_origin: Some(assault_origin),
            combat_hex_coord: Some(target),
            night_mana_rules: false,
            units_allowed: true,
        },
    )?;

    if let Some((mover_ids, unflipped_count)) = pursuit_movers {
        crate::pursuit::advance_pursuit_movers(
            state,
            player_idx,
            mover_ids,
            false,
            None,
            true,
            unflipped_count,
        );
    }

    Ok(())
}

/// Whether multiple heroes may share `hex` at the end of a turn (open Portal or conquered City).
fn allows_hero_stacking(state: &GameState, hex: &HexState) -> bool {
    hex.site.as_ref().is_some_and(|s| {
        (s.site_type == SiteType::Portal && !state.portal_closed)
            || (s.site_type == SiteType::City && s.is_conquered && !state.scenario_config.destroyed_cities)
    })
}

/// Whether `coord` allows multiple heroes to occupy it simultaneously
/// (conquered City, or open Portal before Day 1 ends in One to Return).
pub fn is_multi_hero_space(state: &GameState, coord: HexCoord) -> bool {
    state
        .map
        .hexes
        .get(&coord.key())
        .is_some_and(|hex| allows_hero_stacking(state, hex))
}

/// Whether `attacker_idx` may initiate PvP combat against an active rival on `target`.
pub fn can_initiate_pvp(state: &GameState, attacker_idx: usize, target: HexCoord) -> bool {
    crate::pvp::other_players_on_hex(state, attacker_idx, target)
        .into_iter()
        .any(|defender_idx| {
            crate::pvp::validate_pvp_conditions_at_hex(
                state,
                attacker_idx,
                defender_idx,
                target,
                false,
            )
            .is_ok()
        })
}

fn another_hero_at(state: &GameState, player_idx: usize, coord: HexCoord) -> bool {
    state.players.iter().enumerate()
        .any(|(idx, p)| idx != player_idx && !p.flags.contains(PlayerFlags::ELIMINATED) && p.position == Some(coord))
}

/// Whether `player_idx` shares a single-occupancy hex with an ally (2v2 teammate or
/// cooperative ally) and must perform Forced Withdrawal when ending their turn.
pub(crate) fn needs_forced_withdrawal_from_ally(state: &GameState, player_idx: usize) -> bool {
    let Some(player) = state.players.get(player_idx) else {
        return false;
    };
    let Some(pos) = player.position else {
        return false;
    };
    let Some(hex) = state.map.hexes.get(&pos.key()) else {
        return false;
    };
    if allows_hero_stacking(state, hex) {
        return false;
    }
    state.players.iter().enumerate().any(|(idx, other)| {
        idx != player_idx
            && !other.flags.contains(PlayerFlags::ELIMINATED)
            && other.position == Some(pos)
            && crate::teams::are_allies(state, &player.id, &other.id)
    })
}

/// Whether Volkare receives site fortification on `coord` (`Keep`, `MageTower`, or intact
/// `City`, conquered or unconquered — never `VolkaresCamp` or a destroyed city).
pub(crate) fn is_volkare_hex_fortified(state: &GameState, coord: HexCoord) -> bool {
    get_effective_site_type(state, coord).is_some_and(|st| {
        get_site_properties(st).fortified && !state.scenario_config.is_destroyed_city(st)
    })
}

/// Append a `from -> to` movement transition to `player.turn_move_history` for Forced Withdrawal.
pub(crate) fn record_move_step(player: &mut PlayerState, from: HexCoord, to: HexCoord) {
    if player.turn_move_history.last() != Some(&from) {
        player.turn_move_history.push(from);
    }
    player.turn_move_history.push(to);
}

fn grant_forced_withdrawal_wounds(state: &mut GameState, player_idx: usize, steps: usize) {
    let count = u32::try_from(steps).unwrap_or(u32::MAX);
    if count == 0 {
        return;
    }
    let player = &mut state.players[player_idx];
    crate::effect_queue::add_wounds_to_hand(player, count);
    player.wounds_received_this_turn.hand += count;
    if let Some(ref mut pile) = state.wound_pile_count {
        *pile = pile.saturating_sub(count);
    }
    crate::effect_queue::process_rush_of_adrenaline_on_wound(state, player_idx, count, None);
}

/// Rulebook "End of the Turn" step 2 (Forced Withdrawal):
/// If `player_idx` is not on a safe space, backtrack along `turn_move_history`
/// until reaching a safe space, adding 1 Wound to hand per space backtracked
/// (`WOUND_IMMUNITY_ACTIVE` does not block Forced Withdrawal wounds; wounds are
/// recorded in `wounds_received_this_turn.hand` so Banner of Protection applies).
///
/// Falls back to `apply_forced_withdrawal_from_ally_hex` if `turn_move_history` is
/// absent/exhausted while sharing a non-City/non-Portal hex with a cooperative ally.
pub(crate) fn apply_forced_withdrawal(state: &mut GameState, player_idx: usize) {
    while let Some(pos) = state.players[player_idx].position {
        if is_safe_space(state, player_idx, pos) {
            return;
        }
        while state.players[player_idx].turn_move_history.last() == Some(&pos) {
            state.players[player_idx].turn_move_history.pop();
        }
        let Some(prev) = state.players[player_idx].turn_move_history.pop() else {
            break; // Synthetic/no-move-history test safety guard
        };
        state.players[player_idx].position = Some(prev);
        grant_forced_withdrawal_wounds(state, player_idx, 1);
    }

    apply_forced_withdrawal_from_ally_hex(state, player_idx);
}

/// Apply Forced Withdrawal when ending a turn on an ally-occupied non-City,
/// non-Portal hex in a cooperative scenario without a backtracking move trail
/// (rulebook p.10 "Forced Withdrawal" & p.14 Team Rules).
///
/// Deterministically moves the player via BFS to the nearest revealed safe space
/// (expanding passable non-wall edges in `HexDirection::ALL` order) and adds
/// one Wound card to their hand per step withdrawn. Returns the step count
/// (`0` if no withdrawal was needed or no safe space exists on the map).
fn apply_forced_withdrawal_from_ally_hex(
    state: &mut GameState,
    player_idx: usize,
) -> usize {
    use std::collections::{BTreeSet, VecDeque};

    if !needs_forced_withdrawal_from_ally(state, player_idx) {
        return 0;
    }
    let Some(start) = state.players[player_idx].position else {
        return 0;
    };

    let mut visited = BTreeSet::new();
    visited.insert((start.q, start.r));
    let mut queue = VecDeque::new();
    queue.push_back((start, 0usize));

    let mut destination: Option<(HexCoord, usize)> = None;
    while let Some((cur, dist)) = queue.pop_front() {
        for &dir in &HexDirection::ALL {
            let next = cur.neighbor(dir);
            if has_wall_between(&state.map, cur, next) {
                continue;
            }
            if !visited.insert((next.q, next.r)) {
                continue;
            }
            let Some(next_hex) = state.map.hexes.get(&next.key()) else {
                continue;
            };
            let next_dist = dist + 1;
            if is_safe_space(state, player_idx, next) {
                destination = Some((next, next_dist));
                break;
            }
            if get_terrain_cost(next_hex.terrain, state.time_of_day).is_some()
                || has_fixed_cost_site(state, next, next_hex)
            {
                queue.push_back((next, next_dist));
            }
        }
        if destination.is_some() {
            break;
        }
    }

    let Some((dest, steps)) = destination else {
        return 0;
    };

    state.players[player_idx].position = Some(dest);
    grant_forced_withdrawal_wounds(state, player_idx, steps);
    steps
}

/// Whether `coord` is a safe space for `player_idx` to end a turn on.
///
/// Requires the hex to be revealed, accessible (`get_terrain_cost` is `Some`, a fixed-cost
/// overlay covers the printed terrain, or an active `TerrainSafe` modifier matches the
/// terrain), free of active rampaging enemies and assault targets (`detect_assault` is
/// `None`), unoccupied by Volkare, and unoccupied by other heroes unless the hex is an open
/// Portal or conquered City.
///
/// Note: `TerrainProhibition` (e.g. `Mist Form`, `Underground Travel`) restricts *entering*
/// prohibited terrains during movement/Flight rather than making `Hills`/`Swamp` unsafe at
/// Forced Withdrawal; callers entering a hex check `is_hex_prohibited_by_modifiers` separately.
pub fn is_safe_space(state: &GameState, player_idx: usize, coord: HexCoord) -> bool {
    let Some(hex) = state.map.hexes.get(&coord.key()) else {
        return false;
    };
    if hex.terrain == Terrain::Ocean {
        return false;
    }
    let player_id = &state.players[player_idx].id;
    if !has_fixed_cost_site(state, coord, hex) {
        let terrain_safe = state.active_modifiers.iter().any(|m| {
            crate::modifiers::modifier_applies_to_player(m, player_id)
                && matches!(
                    m.effect,
                    mk_types::modifier::ModifierEffect::TerrainSafe { terrain }
                        if terrain == mk_types::modifier::TerrainOrAll::All
                            || terrain == mk_types::modifier::TerrainOrAll::Specific(hex.terrain)
                )
        });
        if get_terrain_cost(hex.terrain, state.time_of_day).is_none() && !terrain_safe {
            return false;
        }
    }
    if hex_has_active_rampaging(state, coord) {
        return false;
    }
    if detect_assault(state, player_idx, coord).is_some() {
        return false;
    }
    if !allows_hero_stacking(state, hex) && another_hero_at(state, player_idx, coord) {
        return false;
    }
    if crate::volkare::is_volkare_figure_at(state, coord) {
        return false;
    }
    true
}

/// Reveal face-down guards as a hero moves into range.
///
/// During daytime: reveals garrison at all fortified sites (Keeps, Mage Towers, Cities).
/// At night: only Cities reveal their garrison (Cities are always visible).
/// Checks all hexes within reveal distance of `to` (default 1; `GarrisonRevealDistance2`
/// extends to 2) so garrisons that remained face-down (e.g., after a Night→Day transition
/// while already adjacent) still reveal on movement; already-revealed enemies are no-ops.
pub(crate) fn reveal_garrison_at_adjacent_sites(
    state: &mut GameState,
    player_idx: usize,
    from: HexCoord,
    to: HexCoord,
) -> bool {
    let is_day = state.time_of_day == TimeOfDay::Day;
    let mut revealed_any = false;

    let distance_2 = is_rule_active(
        state,
        player_idx,
        mk_types::modifier::RuleOverride::GarrisonRevealDistance2,
    );
    let in_range = |origin: HexCoord, coord: HexCoord| {
        let distance = origin.distance(coord);
        distance == 1 || (distance_2 && distance == 2)
    };

    let to_hexes: Vec<HexCoord> = if distance_2 {
        to.hexes_within_distance_2()
    } else {
        to.neighbors().to_vec()
    };

    let mut to_reveal: Vec<(HexCoord, bool)> = Vec::new();
    let mut volkare_camps_to_reveal: Vec<HexCoord> = Vec::new();
    for neighbor in to_hexes {
        let Some(site) = state
            .map
            .hexes
            .get(&neighbor.key())
            .and_then(|h| h.site.as_ref())
        else {
            continue;
        };
        let site_type = site.site_type;
        if site_type == SiteType::VolkaresCamp
            && !state.scenario_config.is_destroyed_city(site_type)
        {
            // Volkare's Camp reveals its army tokens Day or Night when a player enters range.
            if !in_range(from, neighbor) {
                volkare_camps_to_reveal.push(neighbor);
            }
            continue;
        }
        let anchor = city_anchor_coord(state, neighbor);
        // A relic guard is not a garrison. Its reveal requires actual adjacency.
        let reveal = if state.scenario_config.is_destroyed_city(site_type) {
            to.distance(neighbor) == 1
        } else {
            (is_day || site_type == SiteType::City)
                && get_site_properties(site_type).fortified
        };
        if reveal && !to_reveal.iter().any(|(c, _)| *c == anchor) {
            to_reveal.push((anchor, site_type == SiteType::City));
        }
    }

    for camp_coord in volkare_camps_to_reveal {
        if let Some(ref mut volkare) = state.volkare {
            if !volkare.is_defeated && volkare.position == Some(camp_coord) {
                if let Some(ref mut army) = volkare.army {
                    revealed_any |= crate::volkare_army::reveal_all_volkare_tokens(army);
                }
            }
        }
    }

    for (target_coord, is_city) in to_reveal {
        if is_city && city_draws_garrison_defenders(state) {
            let needs_draw = state
                .map
                .hexes
                .get(&target_coord.key())
                .is_some_and(|h| {
                    h.enemies.is_empty() && h.site.as_ref().is_some_and(|s| !s.is_conquered)
                });
            if needs_draw {
                let (c0, c1) = city_colors_at(state, target_coord);
                let level = city_level_at(state, target_coord);
                draw_city_defenders_for_colors(state, target_coord, c0, c1, level);
            }
        }
        if let Some(hex) = state.map.hexes.get_mut(&target_coord.key()) {
            for enemy in &mut hex.enemies {
                revealed_any |= !enemy.is_revealed;
                enemy.is_revealed = true;
            }
        }
    }
    revealed_any
}

// =============================================================================
// execute_move
// =============================================================================

/// Whether `to` is within *Space Bending* movement range (hex distance 1 or 2) of `from`.
pub(crate) fn is_space_bending_move_distance(from: HexCoord, to: HexCoord) -> bool {
    (1..=2).contains(&from.distance(to))
}

/// Execute a MOVE action — move the player to an adjacent hex.
///
/// Steps:
/// 1. Validate player has a position and target is adjacent (distance 1, or 1..=2 with Space Bending)
/// 2. Evaluate hex entry (terrain cost, rampaging, etc.)
/// 3. Check sufficient move points
/// 4. Detect provocation from rampaging enemies
/// 5. Update player position, deduct move points, set flags
pub fn execute_move(
    state: &mut GameState,
    player_idx: usize,
    target: HexCoord,
) -> Result<MoveResult, MoveError> {
    let from = state.players[player_idx]
        .position
        .ok_or(MoveError::NoPosition)?;

    // Must be adjacent (distance 1), or distance 1..=2 while SpaceBendingAdjacency is active.
    let in_range = if is_rule_active(
        state,
        player_idx,
        mk_types::modifier::RuleOverride::SpaceBendingAdjacency,
    ) {
        is_space_bending_move_distance(from, target)
    } else {
        from.distance(target) == 1
    };
    if !in_range {
        return Err(MoveError::NotAdjacent);
    }

    // Evaluate hex entry
    let entry = evaluate_move_step(state, player_idx, from, target);
    let cost = match entry.cost {
        Some(c) => c,
        None => {
            return Err(match entry.block_reason {
                Some(MoveBlockReason::ProvokesRampagingIntoOccupiedHex) => {
                    MoveError::ProvokesRampagingIntoOccupiedHex
                }
                Some(MoveBlockReason::PvPOccupied) => {
                    match crate::pvp::validate_pvp_keep_entry(state, player_idx, target) {
                        Err(reason) => MoveError::PvpKeepBlocked(reason),
                        Ok(_) => MoveError::Blocked(MoveBlockReason::PvPOccupied),
                    }
                }
                other => MoveError::Blocked(other.unwrap_or(MoveBlockReason::HexMissing)),
            });
        }
    };

    // Check move points
    if state.players[player_idx].move_points < cost {
        return Err(MoveError::InsufficientMovePoints);
    }

    // Check owner-occupied Keep / ownable Mage Tower PvP entry before mutating position.
    // Volkare takes precedence over any underlying site.
    let pvp_keep_owner = if crate::volkare::is_volkare_at(state, target) {
        None
    } else {
        crate::pvp::validate_pvp_keep_entry(state, player_idx, target)
            .map_err(MoveError::PvpKeepBlocked)?
    };

    // Detect provocation before mutating state
    let provoked_hexes = find_provoked_rampaging_enemies(state, player_idx, from, target);
    let provocation = if provoked_hexes.is_empty() {
        None
    } else {
        Some(ProvocationInfo { provoked_hexes })
    };

    // Apply the move
    let player = &mut state.players[player_idx];
    record_move_step(player, from, target);
    player.last_move_from = Some(from);
    player.position = Some(target);
    player.move_points -= cost;
    player.flags.insert(PlayerFlags::HAS_MOVED_THIS_TURN);
    player.units_recruited_this_interaction.clear();

    // ---- Assault detection (Volkare takes precedence over any underlying site / PvP) ----
    let mut assault = false;
    let mut revealed_information = false;

    if crate::volkare::is_volkare_at(state, target) {
        assault = true;
        let provoked_hexes = provocation
            .as_ref()
            .map(|p| p.provoked_hexes.clone())
            .unwrap_or_default();
        let optional_hexes = optional_adjacent_rampaging_hexes(state, target, &provoked_hexes);

        if optional_hexes.is_empty() {
            // Rolling Volkare's mana die via `state.rng` and revealing army tokens is irreversible.
            revealed_information = true;
            enter_volkare_assault_combat(state, player_idx, &provoked_hexes, from, target)
                .map_err(MoveError::CombatFailed)?;
        } else {
            // Defer Volkare reveal and mana die roll until optional rampaging challenges are confirmed.
            state.players[player_idx].pending.active =
                Some(mk_types::pending::ActivePending::ChallengeRampagingSelection(
                    mk_types::pending::PendingRampagingChallenge {
                        selected_hexes: provoked_hexes,
                        available_hexes: optional_hexes,
                        origin: mk_types::pending::RampagingChallengeOrigin::VolkareAssault {
                            assault_origin: from,
                            target,
                        },
                    },
                ));
        }

        // Entering Volkare's space immediately ends movement (0 Reputation penalty).
        state.players[player_idx].move_points = 0;
    } else if let Some(owner_idx) = pvp_keep_owner {
        // Entering an opponent's owner-occupied Keep / ownable Mage Tower immediately starts PvP
        // without drawing garrison tokens (still runs adjacent garrison reveal below).
        assault = true;
        if !state.scenario_config.no_rep_loss_for_keeps_and_towers {
            let player = &mut state.players[player_idx];
            player.reputation = (player.reputation - 1).max(mk_data::sites::MIN_REPUTATION);
        }
        crate::pvp::enter_pvp_combat(state, player_idx, owner_idx, target, Some(from), true);
    } else if let Some(info) = detect_assault(state, player_idx, target) {
        // ---- Assault detection ----
        assault = true;
        let anchor = info.anchor;
        if info.is_other_player_fortified_site
            || info.needs_city_draw
            || state
                .map
                .hexes
                .get(&anchor.key())
                .is_some_and(|h| h.enemies.iter().any(|e| !e.is_revealed))
        {
            revealed_information = true;
        }

        // Other-player Keep/Mage Tower assault: draw 1..=3 garrison tokens (Gray or Violet)
        if info.is_other_player_fortified_site {
            let color = owned_site_garrison_color(info.site_type);
            let draw_count = owned_site_garrison_draw_count(state);
            let mut drawn: Vec<HexEnemy> = Vec::new();
            for _ in 0..draw_count {
                if let Some(token_id) = state.enemy_tokens.draw_token(color, &mut state.rng) {
                    drawn.push(HexEnemy {
                        token_id,
                        color,
                        is_revealed: true,
                    });
                } else {
                    break;
                }
            }
            if let Some(hex) = state.map.hexes.get_mut(&anchor.key()) {
                for enemy in drawn {
                    if !hex.enemies.is_full() {
                        hex.enemies.push(enemy);
                    }
                }
            }
        }

        // Fallback draw for legacy/synthetic cities whose defenders were not pre-drawn on reveal
        if info.needs_city_draw {
            draw_city_defenders_for_colors(
                state,
                anchor,
                info.city_color,
                info.secondary_city_color,
                info.city_level,
            );
        }

        // Reveal all defenders on the anchor hex before either entering combat
        // or pausing in ChallengeRampagingSelection behind a reveal checkpoint.
        if let Some(hex) = state.map.hexes.get_mut(&anchor.key()) {
            for enemy in &mut hex.enemies {
                enemy.is_revealed = true;
            }
        }

        // Destroyed cities, unfortified leader spaces, and exempt Keeps/Mage Towers have no assault penalty.
        let skip_rep_loss = state.scenario_config.is_destroyed_city(info.site_type)
            || (info.is_faction_leader_assault && !mk_data::sites::is_fortified(info.site_type))
            || (state.scenario_config.no_rep_loss_for_keeps_and_towers
                && matches!(info.site_type, SiteType::Keep | SiteType::MageTower));
        if !skip_rep_loss {
            let player = &mut state.players[player_idx];
            player.reputation = (player.reputation - 1).max(mk_data::sites::MIN_REPUTATION);
        }

        // Collect site defender entries (required for conquest, linked to anchor hex)
        let mut site_entries = collect_map_token_entries(state, &[anchor], true);
        if info.is_faction_leader_assault {
            site_entries.extend(crate::liberation::leaders_at(state, target));
        }

        // Collect provoked rampaging enemy entries (linked to each provoked hex)
        let provoked_hexes = provocation
            .as_ref()
            .map(|p| p.provoked_hexes.clone())
            .unwrap_or_default();
        let provoked_entries: Vec<CombatEnemyEntry> = provoked_hexes
            .iter()
            .flat_map(|&h| collect_rampaging_entries_at_hex(state, h))
            .collect();

        if !site_entries.is_empty() || !provoked_entries.is_empty() {
            let optional_hexes = optional_adjacent_rampaging_hexes(state, target, &provoked_hexes);
            if optional_hexes.is_empty() {
                // Enter assault combat immediately with merged enemies (+ adjacent face-up pursuers)
                let pursuit_snapshot = crate::pursuit::snapshot_pursuit_turn(state, player_idx, true)
                    .map_err(MoveError::CombatFailed)?;
                let mut all_entries: Vec<CombatEnemyEntry> = site_entries
                    .into_iter()
                    .chain(provoked_entries)
                    .collect();
                if let Some(ref snap) = pursuit_snapshot {
                    extend_entries_dedup_pursuers(
                        &mut all_entries,
                        snap.attacking_entries.iter().cloned(),
                    );
                }

                enter_assault_combat(
                    state,
                    player_idx,
                    &all_entries,
                    AssaultCombatParams {
                        assault_origin: from,
                        entry_hex: target,
                        combat_hex: anchor,
                        city_color: info.city_color,
                        secondary_city_color: info.secondary_city_color,
                        is_other_player_fortified_site: info.is_other_player_fortified_site,
                    },
                )
                .map_err(MoveError::CombatFailed)?;
                if let Some(snap) = pursuit_snapshot {
                    let mover_ids = filter_unengaged_pursuer_movers(snap.mover_ids, &all_entries);
                    crate::pursuit::advance_pursuit_movers(
                        state,
                        player_idx,
                        mover_ids,
                        false,
                        None,
                        true,
                        snap.unflipped_count,
                    );
                }
            } else {
                state.players[player_idx].pending.active =
                    Some(mk_types::pending::ActivePending::ChallengeRampagingSelection(
                        mk_types::pending::PendingRampagingChallenge {
                            selected_hexes: provoked_hexes,
                            available_hexes: optional_hexes,
                            origin: mk_types::pending::RampagingChallengeOrigin::Assault {
                                assault_origin: from,
                                target,
                                city_color: info.city_color,
                                secondary_city_color: info.secondary_city_color,
                                is_other_player_fortified_site: info.is_other_player_fortified_site,
                            },
                        },
                    ));
            }

            // Rule 4a: Entering an unconquered fortified site immediately ends movement.
            state.players[player_idx].move_points = 0;
        }
    } else if let Some(ref prov) = provocation {
        // No assault — rampaging enemy provocation (collect enemies from ALL provoked hexes)
        let mut entries: Vec<CombatEnemyEntry> = prov
            .provoked_hexes
            .iter()
            .flat_map(|&h| collect_rampaging_entries_at_hex(state, h))
            .collect();
        if !entries.is_empty() {
            let optional_hexes =
                optional_adjacent_rampaging_hexes(state, target, &prov.provoked_hexes);
            if optional_hexes.is_empty() {
                let pursuit_snapshot =
                    crate::pursuit::snapshot_pursuit_turn(state, player_idx, false)
                        .map_err(MoveError::CombatFailed)?;
                if let Some(ref snap) = pursuit_snapshot {
                    extend_entries_dedup_pursuers(
                        &mut entries,
                        snap.attacking_entries.iter().cloned(),
                    );
                }
                combat::execute_enter_combat_entries(
                    state,
                    player_idx,
                    &entries,
                    false,
                    prov.provoked_hexes.first().copied(),
                    Default::default(),
                )
                .map_err(MoveError::CombatFailed)?;
                if let Some(snap) = pursuit_snapshot {
                    let mover_ids = filter_unengaged_pursuer_movers(snap.mover_ids, &entries);
                    crate::pursuit::advance_pursuit_movers(
                        state,
                        player_idx,
                        mover_ids,
                        false,
                        None,
                        true,
                        snap.unflipped_count,
                    );
                }
            } else {
                state.players[player_idx].pending.active =
                    Some(mk_types::pending::ActivePending::ChallengeRampagingSelection(
                        mk_types::pending::PendingRampagingChallenge {
                            selected_hexes: prov.provoked_hexes.clone(),
                            available_hexes: optional_hexes,
                            origin: mk_types::pending::RampagingChallengeOrigin::Provocation,
                        },
                    ));
            }

            // Rule 4c: Provocation immediately ends movement.
            state.players[player_idx].move_points = 0;
        }
    }

    // Adjacent city guards are also revealed by night.
    if reveal_garrison_at_adjacent_sites(state, player_idx, from, target) {
        revealed_information = true;
    }

    // Ruins token reveal: entering a hex with face-down ruins token reveals it
    if let Some(hex) = state.map.hexes.get_mut(&target.key()) {
        if let Some(ref mut ruins_token) = hex.ruins_token {
            if !ruins_token.is_revealed {
                ruins_token.is_revealed = true;
                revealed_information = true;
            }
        }
    }

    Ok(MoveResult {
        cost,
        provocation,
        assault,
        revealed_information,
    })
}

// =============================================================================
// Explore helpers
// =============================================================================

/// Base move point cost for exploring.
pub const EXPLORE_BASE_COST: u32 = 2;

/// Find the center coordinate of the tile containing a given hex position.
///
/// Iterates all placed tiles and checks if `pos` matches any of the 7 hex
/// positions within each tile.
pub fn find_tile_center(map: &MapState, pos: HexCoord) -> Option<HexCoord> {
    for tile in &map.tiles {
        for offset in &TILE_HEX_OFFSETS {
            let hex_coord = HexCoord::new(
                tile.center_coord.q + offset.q,
                tile.center_coord.r + offset.r,
            );
            if hex_coord == pos {
                return Some(tile.center_coord);
            }
        }
    }
    None
}

/// Calculate the center position for a new tile placed in a given direction
/// from a tile center. Uses TILE_PLACEMENT_OFFSETS to ensure tiles connect
/// with exactly 3 adjacent hex pairs.
pub fn calculate_tile_placement(tile_center: HexCoord, direction: HexDirection) -> HexCoord {
    let offset = TILE_PLACEMENT_OFFSETS
        .iter()
        .find(|(dir, _)| *dir == direction)
        .map(|(_, offset)| *offset)
        .expect("All 6 directions have placement offsets");

    HexCoord::new(tile_center.q + offset.q, tile_center.r + offset.r)
}

/// Place a tile's hexes onto the map at a given center coordinate and clockwise 60° rotation (`0..=5`).
#[cfg(test)]
pub(crate) fn place_tile_on_map(
    map: &mut MapState,
    tile_id: TileId,
    center: HexCoord,
    tile_hexes: &[mk_data::tiles::TileHex],
    rotation: u8,
) {
    let color = mk_data::tiles::city_color_for_tile(tile_id);
    place_tile_on_map_with_city_color(map, tile_id, center, tile_hexes, rotation, color);
}

/// Use the resolved color directly. Destroyed cities have no city color.
pub(crate) fn place_tile_on_map_with_city_color(
    map: &mut MapState,
    tile_id: TileId,
    center: HexCoord,
    tile_hexes: &[mk_data::tiles::TileHex],
    rotation: u8,
    city_color: Option<BasicManaColor>,
) {
    for tile_hex in tile_hexes {
        let coord = rotated_world_coord(center, tile_hex.local, rotation);
        let site = tile_hex.site_type.map(|st| Site {
            site_type: st,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: if st == SiteType::City {
                city_color
            } else {
                None
            },
            mine_color: tile_hex.mine_color,
            deep_mine_colors: if tile_hex.deep_mine_colors.is_empty() {
                None
            } else {
                let mut colors = ArrayVec::new();
                for &c in tile_hex.deep_mine_colors {
                    colors.push(c);
                }
                Some(colors)
            },
        });
        let mut rampaging_enemies = ArrayVec::new();
        for &rt in tile_hex.rampaging {
            rampaging_enemies.push(rt);
        }
        map.hexes.insert(
            coord.key(),
            HexState {
                coord,
                terrain: tile_hex.terrain,
                tile_id,
                site,
                rampaging_enemies,
                enemies: ArrayVec::new(), // TODO: draw from enemy token piles
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
    }

    for &(local, dir) in mk_data::tiles::get_tile_walls(tile_id) {
        let a = rotated_world_coord(center, local, rotation);
        let b = rotated_world_coord(center, local.neighbor(dir), rotation);
        map.walls.insert(HexEdge::new(a, b));
    }
}

// =============================================================================
// Enemy drawing on tile placement
// =============================================================================

/// Draw enemy tokens onto hexes of a newly placed tile.
///
/// For each hex on the tile:
/// - For each rampaging enemy type, draw a token of the matching color.
///   Rampaging enemies are always face-up (revealed).
/// - For sites with defenders (Keep, MageTower), draw
///   tokens based on site_defender_config. Fortified sites are face-down.
pub(crate) fn draw_enemies_on_tile(
    state: &mut GameState,
    tile_id: TileId,
    center: HexCoord,
    tile_hexes: &[mk_data::tiles::TileHex],
    rotation: u8,
    revealed_by: Option<&PlayerId>,
) {
    let pursuit_target = if state.scenario_config.pursuit_variant
        || state.scenario_config.faction_tile_rules == FactionTileRules::RealmOfTheDead
    {
        revealed_by
    } else {
        None
    };

    for tile_hex in tile_hexes {
        let coord = rotated_world_coord(center, tile_hex.local, rotation);
        // Megapolis covers the tile's `E` hex; ignore any printed rampaging/site symbols there.
        if city_anchor_coord(state, coord) != coord {
            continue;
        }

        let mut drawn: ArrayVec<HexEnemy, MAX_HEX_ENEMIES> = ArrayVec::new();

        // Draw from the tile definition even for simulations without a placed hex.
        if !tile_hex.rampaging.is_empty() {
            let replace_dragons = state.scenario_config.destroyed_cities && is_core_tile(tile_id);
            let rampagers = tile_hex.rampaging.iter().copied().map(|kind| {
                if replace_dragons && kind == RampagingEnemyType::Draconum {
                    RampagingEnemyType::OrcMarauder
                } else {
                    kind
                }
            });
            if let Some(hex) = state.map.hexes.get_mut(&coord.key()) {
                if pursuit_target.is_some() {
                    hex.rampaging_enemies.clear();
                } else if replace_dragons {
                    hex.rampaging_enemies = rampagers.clone().collect();
                }
            }
            let faction_rules = state.scenario_config.faction_tile_rules;
            let life_and_death_zone = (faction_rules == FactionTileRules::LifeAndDeath)
                .then(|| crate::faction_scenarios::slot_zone(state, center));
            for kind in rampagers {
                let color = rampaging_enemy_color(kind);
                let token_id = if let Some(zone) = life_and_death_zone {
                    let faction =
                        crate::faction_scenarios::resolve_zone_faction(zone, &mut state.rng);
                    mk_data::enemy_piles::draw_faction_enemy_or_substitute(
                        &mut state.enemy_tokens,
                        color,
                        faction,
                        &mut state.rng,
                    )
                    .map(|draw| draw.token_id)
                } else if faction_rules == FactionTileRules::RealmOfTheDead {
                    mk_data::enemy_piles::draw_faction_enemy_or_substitute(
                        &mut state.enemy_tokens,
                        color,
                        Faction::DarkCrusaders,
                        &mut state.rng,
                    )
                    .map(|draw| draw.token_id)
                } else if faction_rules == FactionTileRules::HiddenValley {
                    mk_data::enemy_piles::draw_faction_enemy_or_substitute(
                        &mut state.enemy_tokens,
                        color,
                        Faction::Elementalist,
                        &mut state.rng,
                    )
                    .map(|draw| draw.token_id)
                } else {
                    state.enemy_tokens.draw_token(color, &mut state.rng)
                };
                let Some(token_id) = token_id else {
                    continue;
                };
                if let Some(target_player_id) = pursuit_target {
                    crate::pursuit::assign_rampaging_pursuer(
                        state, token_id, coord, target_player_id.clone(), kind,
                    )
                    .expect("drawn rampaging enemy token must resolve");
                } else {
                    drawn.push(HexEnemy { token_id, color, is_revealed: true });
                }
            }
        }

        // 2. Draw for site defenders
        if let Some(site_type) = tile_hex.site_type {
            if state.scenario_config.is_destroyed_city(site_type) {
                if let Some(token_id) = state.enemy_tokens.draw_token(EnemyColor::Red, &mut state.rng) {
                    let is_revealed = state.players.iter().any(|player| {
                        !player.flags.contains(PlayerFlags::ELIMINATED)
                            && player.position.is_some_and(|pos| pos.distance(coord) == 1)
                    });
                    drawn.push(HexEnemy { token_id, color: EnemyColor::Red, is_revealed });
                }
            } else if state.scenario_config.mines_require_liberation && site_type == SiteType::Mine {
                let primary_color = if is_core_tile(tile_id) {
                    EnemyColor::Red
                } else {
                    EnemyColor::Green
                };
                if let Some(token_id) =
                    state.enemy_tokens.draw_token(primary_color, &mut state.rng)
                {
                    drawn.push(HexEnemy {
                        token_id,
                        color: primary_color,
                        is_revealed: true,
                    });
                }
                let brown_token_id = state
                    .enemy_tokens
                    .draw_token(EnemyColor::Brown, &mut state.rng)
                    .unwrap_or_else(|| EnemyTokenId::from(SUBSTITUTE_BROWN_TOKEN_ID));
                drawn.push(HexEnemy {
                    token_id: brown_token_id,
                    color: EnemyColor::Brown,
                    is_revealed: false,
                });
            } else if state.scenario_config.faction_tile_rules == FactionTileRules::HiddenValley
                && tile_id == TileId::Core7WhiteCity
                && site_type == SiteType::Keep
            {
                let is_revealed = state.time_of_day == TimeOfDay::Day
                    && any_player_in_garrison_reveal_range(state, coord);
                for _ in 0..2 {
                    if let Some(draw) = mk_data::enemy_piles::draw_faction_enemy_or_substitute(
                        &mut state.enemy_tokens,
                        EnemyColor::Green,
                        Faction::Elementalist,
                        &mut state.rng,
                    ) {
                        drawn.push(HexEnemy {
                            token_id: draw.token_id,
                            color: EnemyColor::Green,
                            is_revealed,
                        });
                    }
                }
            } else if let Some(config) = site_defender_config(site_type) {
                let is_revealed = is_site_enemy_revealed(site_type)
                    || (state.time_of_day == TimeOfDay::Day
                        && matches!(site_type, SiteType::Keep | SiteType::MageTower)
                        && any_player_in_garrison_reveal_range(state, coord));
                for _ in 0..config.count {
                    if let Some(token_id) =
                        state.enemy_tokens.draw_token(config.color, &mut state.rng)
                    {
                        drawn.push(HexEnemy {
                            token_id,
                            color: config.color,
                            is_revealed,
                        });
                    }
                }
            }
        }

        // Apply drawn enemies to the hex
        if !drawn.is_empty() {
            if let Some(hex) = state.map.hexes.get_mut(&coord.key()) {
                for enemy in drawn {
                    hex.enemies.push(enemy);
                }
            }
        }
    }
}


/// Draw a faction enemy token of `color` for `faction` and place it onto `coord`.
///
/// Checks that the hex exists and has room (`< MAX_HEX_ENEMIES`) before drawing,
/// so no token or reshuffle RNG is consumed if placement cannot succeed.
pub fn place_faction_enemy_on_hex(
    state: &mut GameState,
    coord: HexCoord,
    color: EnemyColor,
    faction: Faction,
    is_revealed: bool,
) -> Option<EnemyTokenId> {
    let key = coord.key();
    let has_room = state
        .map
        .hexes
        .get(&key)
        .is_some_and(|hex| !hex.enemies.is_full());
    if !has_room {
        return None;
    }

    let token_id = mk_data::enemy_piles::draw_enemy_token_for_faction(
        &mut state.enemy_tokens,
        color,
        faction,
        &mut state.rng,
    )?;
    if let Some(hex) = state.map.hexes.get_mut(&key) {
        hex.enemies.push(HexEnemy {
            token_id: token_id.clone(),
            color,
            is_revealed,
        });
    }
    Some(token_id)
}

/// Roll a mana die to pick a Shades of Tezla faction, then draw and place a matching enemy
/// of `color` onto `coord` if the hex exists and has room (`< MAX_HEX_ENEMIES`).
pub fn place_random_faction_enemy(
    state: &mut GameState,
    coord: HexCoord,
    color: EnemyColor,
    is_revealed: bool,
) -> mk_data::enemy_piles::RandomFactionDraw {
    let die_color = ManaColor::roll(&mut state.rng);
    let faction = Faction::from_mana_die(die_color);
    let token_id = place_faction_enemy_on_hex(state, coord, color, faction, is_revealed);
    mk_data::enemy_piles::RandomFactionDraw {
        die_color,
        faction,
        token_id,
    }
}

/// Draw ruins tokens onto Ancient Ruins hexes of a newly placed tile.
///
/// For each hex with `SiteType::AncientRuins`, pop a token from the ruins draw pile
/// (reshuffling discard→draw if empty) and place it face-down on the hex.
/// During daytime, tokens are placed face-up instead.
pub(crate) fn draw_ruins_tokens_on_tile(
    state: &mut GameState,
    center: HexCoord,
    tile_hexes: &[mk_data::tiles::TileHex],
    rotation: u8,
) {
    for tile_hex in tile_hexes {
        if tile_hex.site_type != Some(SiteType::AncientRuins) {
            continue;
        }

        let coord = rotated_world_coord(center, tile_hex.local, rotation);

        if let Some(token_id) = state.ruins_tokens.draw_token((), &mut state.rng) {
            let is_revealed = state.time_of_day == TimeOfDay::Day;
            if let Some(hex) = state.map.hexes.get_mut(&coord.key()) {
                hex.ruins_token = Some(RuinsToken {
                    token_id,
                    is_revealed,
                });
            }
        }
    }
}

// =============================================================================
// execute_explore
// =============================================================================

/// Roll a uniform clockwise 60° tile rotation (`0..=5`) for the Random Tile Orientation variant.
pub(crate) fn roll_tile_rotation(rng: &mut mk_types::rng::RngState) -> u8 {
    rng.next_int(0, 5) as u8
}

/// Draw 1 Advanced Action per monastery on a newly revealed tile.
pub(crate) fn draw_monastery_aas_on_tile(
    state: &mut GameState,
    tile_hexes: &[mk_data::tiles::TileHex],
) {
    for tile_hex in tile_hexes {
        if tile_hex.site_type == Some(SiteType::Monastery)
            && !state.decks.advanced_action_deck.is_empty()
        {
            let card_id = state.decks.advanced_action_deck.remove(0);
            state.offers.monastery_advanced_actions.push(card_id);
        }
    }
}

/// Execute an EXPLORE action — reveal a new tile adjacent to the player.
///
/// Steps:
/// 1. Validate player has enough move points (base cost 2)
/// 2. Find which tile the player is currently on
/// 3. Verify no overlap with existing hexes
/// 4. Draw next tile from countryside deck (then core if empty)
/// 5. Roll rotation if `random_tile_orientation` is enabled (otherwise 0)
/// 6. Place all 7 hexes on the map with terrain, sites, rampaging types
/// 7. Deduct move points
pub fn execute_explore(
    state: &mut GameState,
    player_idx: usize,
    target_center: HexCoord,
) -> Result<TileId, ExploreError> {
    let explore_cost = get_effective_explore_cost_for_state(state, player_idx);
    let explore_distance =
        if is_rule_active(state, player_idx, mk_types::modifier::RuleOverride::ExtendedExplore) {
            2
        } else {
            1
        };
    execute_explore_with_params(
        state,
        player_idx,
        target_center,
        None,
        explore_distance,
        explore_cost,
    )
}

/// Execute an EXPLORE action with an explicit clockwise 60° tile rotation (`rotation % 6`).
#[cfg(test)]
pub(crate) fn execute_explore_with_rotation(
    state: &mut GameState,
    player_idx: usize,
    target_center: HexCoord,
    rotation: u8,
) -> Result<TileId, ExploreError> {
    let explore_cost = get_effective_explore_cost_for_state(state, player_idx);
    let explore_distance =
        if is_rule_active(state, player_idx, mk_types::modifier::RuleOverride::ExtendedExplore) {
            2
        } else {
            1
        };
    execute_explore_with_params(
        state,
        player_idx,
        target_center,
        Some(rotation),
        explore_distance,
        explore_cost,
    )
}

/// Execute a free non-adjacent tile explore (Hidden Valley post-combat reward).
pub(crate) fn execute_free_explore(
    state: &mut GameState,
    player_idx: usize,
    target_center: HexCoord,
) -> Result<TileId, ExploreError> {
    execute_explore_inner(state, player_idx, target_center, None, None, 0)
}

/// Execute a tile reveal at `target_center` with explicit `(explore_distance, explore_cost)`.
///
/// When `rotation_override` is `Some(rot)`, uses `rot % 6` deterministically without rolling RNG.
/// When `rotation_override` is `None`, rolls `0..=5` after validation iff
/// Draw and reveal the next tile into `target_center` without charging move points or Fame.
///
/// Reused by player exploration (`execute_explore_with_params`) and Volkare Phase 1 reveals.
pub(crate) fn reveal_tile_at_slot(
    state: &mut GameState,
    target_center: HexCoord,
    rotation_override: Option<u8>,
    revealed_by: Option<&PlayerId>,
) -> Result<(TileId, u8, &'static [mk_data::tiles::TileHex]), ExploreError> {
    for offset in &TILE_HEX_OFFSETS {
        let coord = HexCoord::new(target_center.q + offset.q, target_center.r + offset.r);
        if state.map.hexes.contains_key(&coord.key()) {
            return Err(ExploreError::AreaAlreadyOccupied);
        }
    }

    // Draw next tile: Predefined maps pull strictly from the slot's designated tier pile.
    let tile_id = if state.scenario_config.map_shape == MapShape::Predefined {
        let slot = state
            .map
            .tile_slots
            .get(&target_center.key())
            .ok_or(ExploreError::NoTilesAvailable)?;
        if slot.filled {
            return Err(ExploreError::AreaAlreadyOccupied);
        }
        match slot.slot_tier {
            Some(PredefinedTileTier::Countryside) if !state.map.tile_deck.countryside.is_empty() => {
                state.map.tile_deck.countryside.remove(0)
            }
            Some(PredefinedTileTier::Core) if !state.map.tile_deck.core.is_empty() => {
                state.map.tile_deck.core.remove(0)
            }
            _ => return Err(ExploreError::NoTilesAvailable),
        }
    } else if !state.map.tile_deck.countryside.is_empty() {
        state.map.tile_deck.countryside.remove(0)
    } else if !state.map.tile_deck.core.is_empty() {
        let forbidden_city = state
            .map
            .tile_slots
            .get(&target_center.key())
            .is_some_and(|slot| crate::faction_scenarios::is_forbidden_city_slot(state, slot));
        if forbidden_city && mk_data::tiles::is_city_tile(state.map.tile_deck.core[0]) {
            let idx = state
                .map
                .tile_deck
                .core
                .iter()
                .position(|&t| !mk_data::tiles::is_city_tile(t))
                .ok_or(ExploreError::NoTilesAvailable)?;
            state.map.tile_deck.core.remove(idx)
        } else {
            state.map.tile_deck.core.remove(0)
        }
    } else {
        return Err(ExploreError::NoTilesAvailable);
    };

    let tile_hexes = get_tile_hexes(tile_id).ok_or(ExploreError::UnknownTile)?;

    // Roll rotation only after all validation passes and tile_id is resolved so failed
    // reveals never mutate state.rng.
    let rotation = match rotation_override {
        Some(explicit) => explicit % 6,
        None if state.scenario_config.random_tile_orientation => {
            roll_tile_rotation(&mut state.rng)
        }
        None => 0,
    };

    // Resolve revealed city color once so Site.city_color and CityState.color never diverge.
    let city_color = resolve_revealed_city_color(state, tile_id, tile_hexes);

    place_tile_on_map_with_city_color(
        &mut state.map,
        tile_id,
        target_center,
        tile_hexes,
        rotation,
        city_color,
    );
    register_revealed_cities_with_color(
        state,
        target_center,
        tile_hexes,
        rotation,
        city_color,
    );

    state.map.tiles.push(TilePlacement {
        tile_id,
        center_coord: target_center,
        revealed: true,
        rotation,
        revealed_by: revealed_by.cloned(),
    });

    if let Some(slot) = state.map.tile_slots.get_mut(&target_center.key()) {
        slot.filled = true;
    }
    crate::setup::ensure_open_slot_frontier(&mut state.map, state.scenario_config.map_shape);

    draw_enemies_on_tile(
        state,
        tile_id,
        target_center,
        tile_hexes,
        rotation,
        revealed_by,
    );

    crate::faction_scenarios::apply_faction_tile_reveal_rules(
        state,
        tile_id,
        target_center,
        tile_hexes,
        rotation,
    );

    // Initialize static General Volkare and Clix army when CoreVolkare reveals
    // in a city-replacement scenario (#499).
    init_volkare_camp_on_reveal(state, target_center, tile_hexes, rotation);

    if !state.scenario_config.liberation_rules.is_empty() {
        let coords: Vec<_> = tile_hexes
            .iter()
            .map(|hex| rotated_world_coord(target_center, hex.local, rotation))
            .collect();
        crate::liberation::apply_liberation_rules_on_coords(state, &coords);
    }

    draw_ruins_tokens_on_tile(state, target_center, tile_hexes, rotation);
    draw_monastery_aas_on_tile(state, tile_hexes);

    Ok((tile_id, rotation, tile_hexes))
}

/// `state.scenario_config.random_tile_orientation` is enabled (otherwise `0`).
///
/// Reused by normal exploration and *Mystical Map* (`distance = 3, cost = 0`).
pub(crate) fn execute_explore_with_params(
    state: &mut GameState,
    player_idx: usize,
    target_center: HexCoord,
    rotation_override: Option<u8>,
    explore_distance: u32,
    explore_cost: u32,
) -> Result<TileId, ExploreError> {
    execute_explore_inner(
        state,
        player_idx,
        target_center,
        rotation_override,
        Some(explore_distance),
        explore_cost,
    )
}

fn execute_explore_inner(
    state: &mut GameState,
    player_idx: usize,
    target_center: HexCoord,
    rotation_override: Option<u8>,
    explore_distance: Option<u32>,
    explore_cost: u32,
) -> Result<TileId, ExploreError> {
    if explore_cost > 0 && available_explore_points(state, player_idx) < explore_cost {
        return Err(ExploreError::InsufficientMovePoints);
    }

    // Validate player is near the target tile (skipped for Free Explore).
    if let Some(dist) = explore_distance {
        let pos = state.players[player_idx]
            .position
            .ok_or(ExploreError::NoPosition)?;
        let player_nearby = TILE_HEX_OFFSETS.iter().any(|offset| {
            let hex = HexCoord::new(target_center.q + offset.q, target_center.r + offset.r);
            pos.distance(hex) <= dist
        });
        if !player_nearby {
            return Err(ExploreError::NotOnTileEdge);
        }
    }

    let new_center = target_center;
    let exploring_player_id = state.players[player_idx].id.clone();
    let (tile_id, rotation, tile_hexes) = reveal_tile_at_slot(
        state,
        new_center,
        rotation_override,
        Some(&exploring_player_id),
    )?;

    // Deduct explore cost (Influence first in Hidden Valley so Move remains to step onto the new tile).
    if explore_cost > 0 {
        let player = &mut state.players[player_idx];
        if state.scenario_config.allow_influence_for_explore {
            let inf_spent = player.influence_points.min(explore_cost);
            player.influence_points -= inf_spent;
            player.move_points -= explore_cost - inf_spent;
        } else {
            player.move_points -= explore_cost;
        }
    }
    let city_tile = mk_data::tiles::is_city_tile(tile_id);
    let has_destroyed_city_site = tile_hexes
        .iter()
        .any(|h| h.site_type.is_some_and(|st| state.scenario_config.is_destroyed_city(st)));
    let mut fame = state.scenario_config.fame_per_tile_explored;
    if city_tile || has_destroyed_city_site {
        fame += state.scenario_config.fame_per_city_tile_explored;
    }
    if fame > 0 {
        crate::fame::award_fame(state, player_idx, fame);
    }

    // Secret Dungeon / Secret Tomb triggers (Dungeon Lords)
    let spawned_secret_pending = if state.scenario_config.secret_dungeons_enabled {
        let triggers = crate::dungeon_lords::collect_secret_site_triggers_for_tile(
            new_center,
            tile_hexes,
            rotation,
        );
        crate::dungeon_lords::enqueue_secret_site_triggers(state, triggers, player_idx, false)
    } else {
        false
    };

    // Scenario end trigger for city tiles
    if !state.scenario_end_triggered
        && state.scenario_config.end_trigger == ScenarioEndTrigger::CityRevealed
        && city_tile
    {
        state.scenario_end_triggered = true;
        state.final_turns_remaining =
            Some(crate::action_pipeline::final_turns_after_scenario_objective(state));
    }

    // Scenario end trigger for Mine Liberation (all tiles revealed and all mines liberated)
    crate::action_pipeline::check_mines_liberation_scenario_end(state);

    // Scenario end trigger for Dungeon Lords (when no secret-site choice awaits resolution)
    if !spawned_secret_pending {
        crate::dungeon_lords::check_dungeon_lords_scenario_end(state);
    }

    Ok(tile_id)
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use mk_data::city_garrison::get_scaled_city_garrison;
    use mk_data::cards::{CARD_CRYSTAL_MASTERY, CARD_POWER_OF_CRYSTALS};
    use mk_data::enemies::{ENEMY_DIGGERS, ENEMY_GUARDSMEN, ENEMY_PROWLERS, ENEMY_SORCERERS};
    use mk_data::enemy_piles::format_enemy_token_id;
    use crate::setup::create_solo_game;
    use mk_types::ids::*;

    /// Helper: create a solo game with specified move points.
    /// Resets map to just the starting tile and clears the tile deck,
    /// so explore tests start from a clean slate.
    fn setup_game_with_move_points(move_pts: u32) -> GameState {
        let mut state = create_solo_game(42, Hero::Arythea);
        state.round_phase = RoundPhase::PlayerTurns;
        state.players[0].move_points = move_pts;
        // Reset map to just the starting tile (initial countryside tiles removed)
        state.map = crate::setup::place_starting_tile(TileId::StartingA);
        state.map.tile_deck = TileDeck::default();
        state
    }

    // ---- Terrain cost tests ----

    #[test]
    fn terrain_cost_plains_day() {
        assert_eq!(get_terrain_cost(Terrain::Plains, TimeOfDay::Day), Some(2));
    }

    #[test]
    fn terrain_cost_forest_night() {
        assert_eq!(get_terrain_cost(Terrain::Forest, TimeOfDay::Night), Some(5));
    }

    #[test]
    fn terrain_cost_day_and_night_match_day_night_board() {
        let expected = [
            (Terrain::Plains, Some(2), Some(2)),
            (Terrain::Hills, Some(3), Some(3)),
            (Terrain::Forest, Some(3), Some(5)),
            (Terrain::Wasteland, Some(4), Some(4)),
            (Terrain::Desert, Some(5), Some(3)),
            (Terrain::Swamp, Some(5), Some(5)),
            (Terrain::Lake, None, None),
            (Terrain::Mountain, None, None),
            (Terrain::Ocean, None, None),
        ];
        for (terrain, day, night) in expected {
            assert_eq!(get_terrain_cost(terrain, TimeOfDay::Day), day, "{terrain:?} day cost");
            assert_eq!(get_terrain_cost(terrain, TimeOfDay::Night), night, "{terrain:?} night cost");
        }
    }

    #[test]
    fn terrain_cost_desert_day_vs_night() {
        // Desert is unusual: more expensive during day (5) than night (3)
        assert_eq!(get_terrain_cost(Terrain::Desert, TimeOfDay::Day), Some(5));
        assert_eq!(get_terrain_cost(Terrain::Desert, TimeOfDay::Night), Some(3));
    }

    #[test]
    fn terrain_cost_impassable() {
        assert_eq!(get_terrain_cost(Terrain::Lake, TimeOfDay::Day), None);
        assert_eq!(get_terrain_cost(Terrain::Mountain, TimeOfDay::Day), None);
        assert_eq!(get_terrain_cost(Terrain::Ocean, TimeOfDay::Night), None);
    }

    #[test]
    fn terrain_cost_all_passable_terrains() {
        // Verify all passable terrains have day and night costs
        for terrain in [
            Terrain::Plains,
            Terrain::Hills,
            Terrain::Forest,
            Terrain::Wasteland,
            Terrain::Desert,
            Terrain::Swamp,
        ] {
            assert!(
                get_terrain_cost(terrain, TimeOfDay::Day).is_some(),
                "{:?} should be passable during day",
                terrain
            );
            assert!(
                get_terrain_cost(terrain, TimeOfDay::Night).is_some(),
                "{:?} should be passable at night",
                terrain
            );
        }
    }

    // ---- evaluate_move_entry tests ----

    #[test]
    fn evaluate_entry_passable_plains() {
        let state = setup_game_with_move_points(10);
        // Plains hex at (1,0) on starting tile A
        let result = evaluate_move_entry(&state, 0, HexCoord::new(1, 0));
        assert!(result.is_passable());
        assert_eq!(result.cost, Some(2));
    }

    #[test]
    fn evaluate_entry_impassable_lake() {
        let state = setup_game_with_move_points(10);
        // Lake at (-1,0) on starting tile A
        let result = evaluate_move_entry(&state, 0, HexCoord::new(-1, 0));
        assert!(!result.is_passable());
        assert_eq!(result.block_reason, Some(MoveBlockReason::Impassable));
    }

    #[test]
    fn evaluate_entry_hex_missing() {
        let state = setup_game_with_move_points(10);
        let result = evaluate_move_entry(&state, 0, HexCoord::new(99, 99));
        assert!(!result.is_passable());
        assert_eq!(result.block_reason, Some(MoveBlockReason::HexMissing));
    }

    #[test]
    fn evaluate_entry_rampaging_blocks_when_enemies_drawn() {
        let mut state = setup_game_with_move_points(10);
        // Add rampaging type AND drawn enemy token
        let hex = state.map.hexes.get_mut("1,0").unwrap();
        hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
            color: EnemyColor::Green,
            is_revealed: true,
        });

        let result = evaluate_move_entry(&state, 0, HexCoord::new(1, 0));
        assert!(!result.is_passable());
        assert_eq!(result.block_reason, Some(MoveBlockReason::Rampaging));
    }

    #[test]
    fn evaluate_entry_rampaging_type_only_no_block() {
        let mut state = setup_game_with_move_points(10);
        // Rampaging type slots but no drawn enemies = no block
        let hex = state.map.hexes.get_mut("1,0").unwrap();
        hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
        // enemies array is empty

        let result = evaluate_move_entry(&state, 0, HexCoord::new(1, 0));
        assert!(result.is_passable());
    }

    // ---- execute_move tests ----

    #[test]
    fn move_to_adjacent_plains() {
        let mut state = setup_game_with_move_points(5);
        let result = execute_move(&mut state, 0, HexCoord::new(1, 0)).unwrap();

        assert_eq!(result.cost, 2);
        assert!(result.provocation.is_none());
        assert_eq!(state.players[0].position, Some(HexCoord::new(1, 0)));
        assert_eq!(state.players[0].move_points, 3); // 5 - 2
        assert!(state.players[0]
            .flags
            .contains(PlayerFlags::HAS_MOVED_THIS_TURN));
    }

    #[test]
    fn move_to_forest_costs_3_day() {
        let mut state = setup_game_with_move_points(5);
        // NE hex (1,-1) of starting tile A is forest
        let result = execute_move(&mut state, 0, HexCoord::new(1, -1)).unwrap();
        assert_eq!(result.cost, 3);
        assert_eq!(state.players[0].move_points, 2);
    }

    #[test]
    fn move_insufficient_points() {
        let mut state = setup_game_with_move_points(1);
        // Forest costs 3, player has 1
        let result = execute_move(&mut state, 0, HexCoord::new(1, -1));
        assert_eq!(result.unwrap_err(), MoveError::InsufficientMovePoints);
    }

    #[test]
    fn move_not_adjacent() {
        let mut state = setup_game_with_move_points(10);
        let result = execute_move(&mut state, 0, HexCoord::new(5, 5));
        assert_eq!(result.unwrap_err(), MoveError::NotAdjacent);
    }

    #[test]
    fn move_to_impassable_lake() {
        let mut state = setup_game_with_move_points(10);
        // W hex (-1,0) is lake on starting tile A
        let result = execute_move(&mut state, 0, HexCoord::new(-1, 0));
        assert_eq!(
            result.unwrap_err(),
            MoveError::Blocked(MoveBlockReason::Impassable)
        );
    }

    #[test]
    fn move_clears_recruited_units() {
        let mut state = setup_game_with_move_points(5);
        state.players[0]
            .units_recruited_this_interaction
            .push(UnitId::from("test_unit"));

        execute_move(&mut state, 0, HexCoord::new(1, 0)).unwrap();
        assert!(state.players[0].units_recruited_this_interaction.is_empty());
    }

    #[test]
    fn sequential_moves_deduct_correctly() {
        let mut state = setup_game_with_move_points(10);
        // Move from portal (0,0) to plains E (1,0): cost 2
        execute_move(&mut state, 0, HexCoord::new(1, 0)).unwrap();
        assert_eq!(state.players[0].move_points, 8);

        // Move from (1,0) to NE forest (1,-1): cost 3
        execute_move(&mut state, 0, HexCoord::new(1, -1)).unwrap();
        assert_eq!(state.players[0].move_points, 5);
    }

    #[test]
    fn night_movement_costs_for_plains_and_forest() {
        let mut state = setup_game_with_move_points(10);
        state.time_of_day = TimeOfDay::Night;
        // Plains costs 2 at night (unchanged from day).
        let plains_res = execute_move(&mut state, 0, HexCoord::new(1, 0)).unwrap();
        assert_eq!(plains_res.cost, 2);
        assert_eq!(state.players[0].move_points, 8);

        // Forest costs 5 at night (up from 3 during day).
        let forest_res = execute_move(&mut state, 0, HexCoord::new(1, -1)).unwrap();
        assert_eq!(forest_res.cost, 5);
        assert_eq!(state.players[0].move_points, 3);
    }

    // ---- Provocation tests ----

    #[test]
    fn provocation_detected_when_skirting() {
        let mut state = setup_game_with_move_points(10);
        // Place rampaging enemy with drawn token on NW hex (0,-1)
        let hex = state.map.hexes.get_mut("0,-1").unwrap();
        hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
            color: EnemyColor::Green,
            is_revealed: true,
        });

        // Move from (0,0) to NE (1,-1).
        // Both (0,0) and (1,-1) are adjacent to (0,-1).
        // This "skirts" the rampaging hex, provoking combat.
        let result = execute_move(&mut state, 0, HexCoord::new(1, -1)).unwrap();
        assert!(result.provocation.is_some());
        let provoked = result.provocation.unwrap();
        assert_eq!(provoked.provoked_hexes.len(), 1);
        assert_eq!(provoked.provoked_hexes[0], HexCoord::new(0, -1));
    }

    #[test]
    fn no_provocation_without_rampaging() {
        let mut state = setup_game_with_move_points(10);
        let result = execute_move(&mut state, 0, HexCoord::new(1, -1)).unwrap();
        assert!(result.provocation.is_none());
    }

    #[test]
    fn no_provocation_rampaging_type_only() {
        let mut state = setup_game_with_move_points(10);
        // Rampaging type but no drawn enemies — no provocation
        let hex = state.map.hexes.get_mut("0,-1").unwrap();
        hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);

        let result = execute_move(&mut state, 0, HexCoord::new(1, -1)).unwrap();
        assert!(result.provocation.is_none());
    }

    // ---- Tile center / placement tests ----

    #[test]
    fn find_tile_center_at_origin() {
        let state = setup_game_with_move_points(0);
        let center = find_tile_center(&state.map, HexCoord::new(0, 0));
        assert_eq!(center, Some(HexCoord::new(0, 0)));
    }

    #[test]
    fn find_tile_center_from_edge_hex() {
        let state = setup_game_with_move_points(0);
        // NE hex (1,-1) belongs to starting tile centered at (0,0)
        let center = find_tile_center(&state.map, HexCoord::new(1, -1));
        assert_eq!(center, Some(HexCoord::new(0, 0)));
    }

    #[test]
    fn find_tile_center_unknown_hex() {
        let state = setup_game_with_move_points(0);
        assert_eq!(find_tile_center(&state.map, HexCoord::new(99, 99)), None);
    }

    #[test]
    fn tile_placement_offsets() {
        // Verify all 6 directions produce correct centers
        let origin = HexCoord::new(0, 0);
        assert_eq!(
            calculate_tile_placement(origin, HexDirection::E),
            HexCoord::new(3, -2)
        );
        assert_eq!(
            calculate_tile_placement(origin, HexDirection::NE),
            HexCoord::new(1, -3)
        );
        assert_eq!(
            calculate_tile_placement(origin, HexDirection::NW),
            HexCoord::new(-2, -1)
        );
        assert_eq!(
            calculate_tile_placement(origin, HexDirection::W),
            HexCoord::new(-3, 2)
        );
        assert_eq!(
            calculate_tile_placement(origin, HexDirection::SW),
            HexCoord::new(-1, 3)
        );
        assert_eq!(
            calculate_tile_placement(origin, HexDirection::SE),
            HexCoord::new(2, 1)
        );
    }

    #[test]
    fn adjacent_tiles_connect_with_3_hex_pairs() {
        // Verify that placing a tile to the East creates exactly 3 adjacent hex pairs
        let _state = setup_game_with_move_points(0);
        let new_center = calculate_tile_placement(HexCoord::new(0, 0), HexDirection::E);

        // Collect all hex coords for each tile
        let old_hexes: Vec<HexCoord> = TILE_HEX_OFFSETS
            .iter()
            .map(|off| HexCoord::new(off.q, off.r))
            .collect();
        let new_hexes: Vec<HexCoord> = TILE_HEX_OFFSETS
            .iter()
            .map(|off| HexCoord::new(new_center.q + off.q, new_center.r + off.r))
            .collect();

        // Count adjacent pairs (distance 1)
        let mut adjacent_count = 0;
        for old in &old_hexes {
            for new in &new_hexes {
                if old.distance(*new) == 1 {
                    adjacent_count += 1;
                }
            }
        }
        assert_eq!(
            adjacent_count, 3,
            "Adjacent tiles should connect with exactly 3 hex pairs"
        );
    }

    // ---- Explore tests ----

    /// Move player to tile edge hex (1,-1) — NE edge, adjacent to E explore target.
    fn move_to_east_edge(state: &mut GameState) {
        state.players[0].position = Some(HexCoord::new(1, -1));
    }

    /// Test helper: derive from_tile_center from player 0's position.
    fn test_explore(
        state: &mut GameState,
        player_idx: usize,
        direction: HexDirection,
    ) -> Result<TileId, ExploreError> {
        let pos = state.players[player_idx].position.unwrap();
        let tile_center = find_tile_center(&state.map, pos).unwrap();
        let target_center = calculate_tile_placement(tile_center, direction);
        execute_explore(state, player_idx, target_center)
    }

    #[test]
    fn explore_places_new_tile() {
        let mut state = setup_game_with_move_points(5);
        move_to_east_edge(&mut state);
        state.map.tile_deck.countryside.push(TileId::Countryside1);

        test_explore(&mut state, 0, HexDirection::E).unwrap();

        // Verify new tile was placed
        assert_eq!(state.map.tiles.len(), 2);
        assert_eq!(state.map.tiles[1].tile_id, TileId::Countryside1);
        assert_eq!(state.map.tiles[1].center_coord, HexCoord::new(3, -2));

        // Verify 7 new hexes added (7 starting + 7 new = 14)
        assert_eq!(state.map.hexes.len(), 14);

        // Verify move points deducted
        assert_eq!(state.players[0].move_points, 3); // 5 - 2
    }

    #[test]
    fn explore_insufficient_move_points() {
        let mut state = setup_game_with_move_points(1);
        move_to_east_edge(&mut state);
        state.map.tile_deck.countryside.push(TileId::Countryside1);

        let result = test_explore(&mut state, 0, HexDirection::E);
        assert_eq!(result.unwrap_err(), ExploreError::InsufficientMovePoints);
    }

    #[test]
    fn explore_no_tiles_available() {
        let mut state = setup_game_with_move_points(5);
        move_to_east_edge(&mut state);
        // Empty tile decks
        let result = test_explore(&mut state, 0, HexDirection::E);
        assert_eq!(result.unwrap_err(), ExploreError::NoTilesAvailable);
    }

    #[test]
    fn explore_sets_rampaging_enemies() {
        let mut state = setup_game_with_move_points(5);
        move_to_east_edge(&mut state);
        state.map.tile_deck.countryside.push(TileId::Countryside1);
        // Countryside 1 has an orc marauder on its NW hex

        test_explore(&mut state, 0, HexDirection::E).unwrap();

        // New tile center at (3,-2). NW hex offset is (0,-1), so NW = (3,-3)
        let nw_hex = state.map.hexes.get("3,-3").unwrap();
        assert_eq!(nw_hex.rampaging_enemies.len(), 1);
        assert_eq!(nw_hex.rampaging_enemies[0], RampagingEnemyType::OrcMarauder);
    }

    #[test]
    fn explore_sets_mine_site_data() {
        let mut state = setup_game_with_move_points(5);
        move_to_east_edge(&mut state);
        state.map.tile_deck.countryside.push(TileId::Countryside2);
        // Countryside 2 has a green mine on its SW hex

        test_explore(&mut state, 0, HexDirection::E).unwrap();

        // New tile center at (3,-2). SW hex offset is (-1,1), so SW = (2,-1)
        let sw_hex = state.map.hexes.get("2,-1").unwrap();
        assert!(sw_hex.site.is_some());
        let site = sw_hex.site.as_ref().unwrap();
        assert_eq!(site.site_type, SiteType::Mine);
        assert_eq!(site.mine_color, Some(BasicManaColor::Green));
    }

    #[test]
    fn explore_removes_tile_from_deck() {
        let mut state = setup_game_with_move_points(5);
        move_to_east_edge(&mut state);
        state.map.tile_deck.countryside.push(TileId::Countryside1);
        state.map.tile_deck.countryside.push(TileId::Countryside2);

        test_explore(&mut state, 0, HexDirection::E).unwrap();

        // First tile drawn, second remains
        assert_eq!(state.map.tile_deck.countryside.len(), 1);
        assert_eq!(state.map.tile_deck.countryside[0], TileId::Countryside2);
    }

    #[test]
    fn explore_draws_from_core_when_countryside_empty() {
        let mut state = setup_game_with_move_points(5);
        move_to_east_edge(&mut state);
        // No countryside tiles; use core deck
        state.map.tile_deck.core.push(TileId::Countryside3);

        test_explore(&mut state, 0, HexDirection::E).unwrap();

        assert!(state.map.tile_deck.core.is_empty());
        assert_eq!(state.map.tiles.len(), 2);
    }

    #[test]
    fn explore_then_move_onto_new_tile() {
        let mut state = setup_game_with_move_points(10);
        move_to_east_edge(&mut state);
        state.map.tile_deck.countryside.push(TileId::Countryside1);

        // Explore east from edge hex (1,-1)
        test_explore(&mut state, 0, HexDirection::E).unwrap();
        assert_eq!(state.players[0].move_points, 8);

        // Move to a hex on the new tile.
        // From (1,-1), hex (2,-2) is new tile's NW edge (adjacent, distance 1)
        // Countryside 1 NW = Swamp, cost 3 day
        execute_move(&mut state, 0, HexCoord::new(2, -2)).unwrap();
        assert_eq!(state.players[0].move_points, 5); // 8 - 3 (swamp)
        assert_eq!(state.players[0].position, Some(HexCoord::new(2, -2)));
    }

    #[test]
    fn explore_two_directions() {
        let mut state = setup_game_with_move_points(10);
        move_to_east_edge(&mut state);
        state.map.tile_deck.countryside.push(TileId::Countryside1);
        state.map.tile_deck.countryside.push(TileId::Countryside2);

        // Explore east
        test_explore(&mut state, 0, HexDirection::E).unwrap();
        assert_eq!(state.map.tiles.len(), 2);

        // Explore northeast — player at (1,-1) is also near NE tile edge
        test_explore(&mut state, 0, HexDirection::NE).unwrap();
        assert_eq!(state.map.tiles.len(), 3);
        assert_eq!(state.map.hexes.len(), 21); // 7 + 7 + 7
        assert_eq!(state.players[0].move_points, 6); // 10 - 2 - 2
    }

    #[test]
    fn explore_from_center_rejected() {
        let mut state = setup_game_with_move_points(5);
        // Player at center (0,0) — distance > 1 from E tile's hexes
        state.players[0].position = Some(HexCoord::new(0, 0));
        state.map.tile_deck.countryside.push(TileId::Countryside1);

        let result = test_explore(&mut state, 0, HexDirection::E);
        assert_eq!(result.unwrap_err(), ExploreError::NotOnTileEdge);
    }

    #[test]
    fn explore_wrong_direction_from_edge_rejected() {
        let mut state = setup_game_with_move_points(5);
        // Player at NE edge (1,-1) — but trying to explore West (opposite direction).
        // Target would be behind the player, so they're not near it.
        move_to_east_edge(&mut state);
        state.map.tile_deck.countryside.push(TileId::Countryside1);

        let result = test_explore(&mut state, 0, HexDirection::W);
        assert_eq!(result.unwrap_err(), ExploreError::NotOnTileEdge);
    }

    // ---- Enemy drawing on explore tests ----

    #[test]
    fn explore_volkares_camp_places_sites_and_rampaging_enemies_without_city() {
        let mut state = setup_game_with_move_points(5);
        move_to_east_edge(&mut state);
        state.map.tile_deck.countryside.clear();
        state.map.tile_deck.core = vec![TileId::CoreVolkare];
        let city_count = state.cities.len();

        assert_eq!(
            test_explore(&mut state, 0, HexDirection::E).unwrap(),
            TileId::CoreVolkare
        );
        let center = &state.map.hexes["3,-2"];
        assert_eq!(center.terrain, Terrain::Plains);
        assert_eq!(
            center.site.as_ref().map(|site| site.site_type),
            Some(SiteType::VolkaresCamp)
        );
        let southeast = &state.map.hexes["3,-1"];
        assert_eq!(southeast.terrain, Terrain::Desert);
        assert_eq!(
            southeast.site.as_ref().map(|site| site.site_type),
            Some(SiteType::Village)
        );
        let east = &state.map.hexes["4,-2"];
        assert_eq!(east.terrain, Terrain::Wasteland);
        assert_eq!(east.enemies.len(), 1);
        assert_eq!(east.enemies[0].color, EnemyColor::Red);
        let northwest = &state.map.hexes["3,-3"];
        assert_eq!(northwest.terrain, Terrain::Forest);
        assert_eq!(northwest.enemies.len(), 1);
        assert_eq!(northwest.enemies[0].color, EnemyColor::Green);
        assert_eq!(state.cities.len(), city_count);
        assert_eq!(state.map.hexes.len(), 14);
    }


    #[test]
    fn explore_draws_rampaging_enemy_token() {
        let mut state = setup_game_with_move_points(5);
        move_to_east_edge(&mut state);
        // Countryside 1 has an OrcMarauder on NW hex
        state.map.tile_deck.countryside.push(TileId::Countryside1);

        test_explore(&mut state, 0, HexDirection::E).unwrap();

        // New tile center at (3,-2). NW offset = (0,-1), so NW = (3,-3)
        let nw_hex = state.map.hexes.get("3,-3").unwrap();
        assert_eq!(nw_hex.enemies.len(), 1, "NW hex should have 1 drawn enemy");
        assert_eq!(nw_hex.enemies[0].color, EnemyColor::Green);
        assert!(nw_hex.enemies[0].is_revealed, "Rampaging enemies are face-up");
    }

    #[test]
    fn explore_non_rampaging_hex_has_no_enemies() {
        let mut state = setup_game_with_move_points(5);
        move_to_east_edge(&mut state);
        // Countryside 1: center is MagicalGlade (no rampaging, no defenders)
        state.map.tile_deck.countryside.push(TileId::Countryside1);

        test_explore(&mut state, 0, HexDirection::E).unwrap();

        // Center hex at (3,-2) has no rampaging and MagicalGlade has no site defenders
        let center_hex = state.map.hexes.get("3,-2").unwrap();
        assert!(center_hex.enemies.is_empty());
    }

    #[test]
    fn explore_site_defender_drawn_for_mage_tower() {
        let mut state = setup_game_with_move_points(5);
        move_to_east_edge(&mut state);
        // Countryside 11 has MageTower at CENTER — draws 1 violet enemy, face-down
        state.map.tile_deck.countryside.push(TileId::Countryside11);

        test_explore(&mut state, 0, HexDirection::E).unwrap();

        let center_hex = state.map.hexes.get("3,-2").unwrap();
        assert_eq!(center_hex.enemies.len(), 1, "MageTower should have 1 defender");
        assert_eq!(center_hex.enemies[0].color, EnemyColor::Violet);
        assert!(!center_hex.enemies[0].is_revealed, "Fortified site enemies are face-down");
    }

    // ---- Provocation combat trigger tests ----

    #[test]
    fn provocation_triggers_combat_state() {
        let mut state = setup_game_with_move_points(10);
        // Place rampaging enemy with drawn token on NW hex (0,-1)
        let hex = state.map.hexes.get_mut("0,-1").unwrap();
        hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
            color: EnemyColor::Green,
            is_revealed: true,
        });

        // Move from (0,0) to NE (1,-1) — skirts past NW hex with rampaging
        let result = execute_move(&mut state, 0, HexCoord::new(1, -1)).unwrap();
        assert!(result.provocation.is_some());
        // Combat should now be active
        assert!(state.combat.is_some(), "Provocation should trigger combat");
        let combat = state.combat.as_ref().unwrap();
        assert_eq!(combat.enemies.len(), 1);
        assert_eq!(combat.enemies[0].enemy_id.as_str(), ENEMY_PROWLERS);
    }

    #[test]
    fn no_combat_without_provocation() {
        let mut state = setup_game_with_move_points(10);
        // Move to adjacent plains — no rampaging enemies nearby
        execute_move(&mut state, 0, HexCoord::new(1, 0)).unwrap();
        assert!(state.combat.is_none());
    }

    // ---- Assault tests ----

    /// Place an unconquered Keep with a gray defender on `coord`.
    fn place_keep_at(state: &mut GameState, coord: HexCoord) {
        let hex = state.map.hexes.get_mut(&coord.key()).unwrap();
        hex.site = Some(Site {
            site_type: SiteType::Keep,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_GUARDSMEN, 1)),
            color: EnemyColor::Gray,
            is_revealed: false,
        });
    }

    /// Place an unconquered Keep with a gray defender on the E hex (1,0).
    fn place_keep_at_e(state: &mut GameState) {
        place_keep_at(state, HexCoord::new(1, 0));
    }

    #[test]
    fn assault_keep_enters_combat() {
        let mut state = setup_game_with_move_points(10);
        place_keep_at_e(&mut state);

        let result = execute_move(&mut state, 0, HexCoord::new(1, 0)).unwrap();
        assert!(result.assault);
        assert!(state.combat.is_some(), "Assault should trigger combat");
        let combat = state.combat.as_ref().unwrap();
        assert!(combat.is_at_fortified_site);
        assert_eq!(combat.enemies.len(), 1);
        assert_eq!(combat.enemies[0].enemy_id.as_str(), ENEMY_GUARDSMEN);
        assert!(combat.enemies[0].is_required_for_conquest);
    }

    #[test]
    fn assault_keep_reputation_penalty() {
        let mut state = setup_game_with_move_points(10);
        place_keep_at_e(&mut state);
        let initial_rep = state.players[0].reputation;

        execute_move(&mut state, 0, HexCoord::new(1, 0)).unwrap();

        assert_eq!(
            state.players[0].reputation,
            initial_rep - 1,
            "Assault should apply -1 reputation"
        );
    }

    #[test]
    fn assault_keep_assault_origin() {
        let mut state = setup_game_with_move_points(10);
        place_keep_at_e(&mut state);

        execute_move(&mut state, 0, HexCoord::new(1, 0)).unwrap();

        let combat = state.combat.as_ref().unwrap();
        assert_eq!(
            combat.assault_origin,
            Some(HexCoord::new(0, 0)),
            "assault_origin should be the position before the move"
        );
    }

    #[test]
    fn assault_mage_tower_enters_combat() {
        let mut state = setup_game_with_move_points(10);
        let hex = state.map.hexes.get_mut("1,0").unwrap();
        hex.site = Some(Site {
            site_type: SiteType::MageTower,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_SORCERERS, 1)),
            color: EnemyColor::Violet,
            is_revealed: false,
        });

        let result = execute_move(&mut state, 0, HexCoord::new(1, 0)).unwrap();
        assert!(result.assault);
        assert!(state.combat.as_ref().unwrap().is_at_fortified_site);
    }

    #[test]
    fn conquered_keep_not_assaulted() {
        let mut state = setup_game_with_move_points(10);
        let hex = state.map.hexes.get_mut("1,0").unwrap();
        hex.site = Some(Site {
            site_type: SiteType::Keep,
            owner: Some(state.players[0].id.clone()),
            is_conquered: true,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });

        let result = execute_move(&mut state, 0, HexCoord::new(1, 0)).unwrap();
        assert!(!result.assault);
        assert!(state.combat.is_none());
    }

    #[test]
    fn city_entry_blocked_by_scenario() {
        let mut state = setup_game_with_move_points(10);
        // First Reconnaissance scenario doesn't allow city entry
        state.scenario_config.cities_can_be_entered = false;
        let hex = state.map.hexes.get_mut("1,0").unwrap();
        hex.site = Some(Site {
            site_type: SiteType::City,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: Some(BasicManaColor::Blue),
            mine_color: None,
            deep_mine_colors: None,
        });

        let result = execute_move(&mut state, 0, HexCoord::new(1, 0));
        assert_eq!(
            result.unwrap_err(),
            MoveError::Blocked(MoveBlockReason::CityEntryBlocked)
        );
    }

    #[test]
    fn assault_with_provocation_merges() {
        let mut state = setup_game_with_move_points(10);

        // Place unconquered Keep at NE (1,-1)
        let hex = state.map.hexes.get_mut("1,-1").unwrap();
        hex.site = Some(Site {
            site_type: SiteType::Keep,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_GUARDSMEN, 1)),
            color: EnemyColor::Gray,
            is_revealed: false,
        });

        // Place rampaging enemy on NW (0,-1) — adjacent to both (0,0) and (1,-1)
        let hex_nw = state.map.hexes.get_mut("0,-1").unwrap();
        hex_nw
            .rampaging_enemies
            .push(RampagingEnemyType::OrcMarauder);
        hex_nw.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
            color: EnemyColor::Green,
            is_revealed: true,
        });

        // Move from (0,0) to NE (1,-1) — assault + provocation
        let result = execute_move(&mut state, 0, HexCoord::new(1, -1)).unwrap();
        assert!(result.assault);
        assert!(result.provocation.is_some());

        let combat = state.combat.as_ref().unwrap();
        assert!(combat.is_at_fortified_site);
        assert_eq!(combat.enemies.len(), 2, "Both site defender and provoked enemy");

        // Site defender should be required for conquest
        assert!(
            combat.enemies[0].is_required_for_conquest,
            "Site defender is required for conquest"
        );
        // Provoked rampaging enemy is NOT required
        assert!(
            !combat.enemies[1].is_required_for_conquest,
            "Provoked rampaging enemy is NOT required for conquest"
        );
    }

    #[test]
    fn daytime_reveal_adjacent_garrison() {
        let mut state = setup_game_with_move_points(10);
        state.time_of_day = TimeOfDay::Day;

        // Place Keep with face-down enemy on NE (1,-1) — not adjacent to (0,0) via E direction
        // Actually (1,-1) IS adjacent to (0,0). We need a hex that becomes newly adjacent.
        // Player starts at (0,0). Move to E (1,0). Now (1,-1) was already adjacent to (0,0),
        // so it won't be "newly adjacent."
        // We need the keep at (2,-1) — adjacent to (1,0) but NOT to (0,0).
        // But (2,-1) might not exist. Let's explore a tile first.
        // Simpler: add a keep hex manually at (2,-1).
        state.map.hexes.insert(
            "2,-1".to_string(),
            HexState {
                coord: HexCoord::new(2, -1),
                terrain: Terrain::Plains,
                tile_id: TileId::Countryside3,
                site: Some(Site {
                    site_type: SiteType::Keep,
                    owner: None,
                    is_conquered: false,
                    is_burned: false,
                    is_secret: false,
                    city_color: None,
                    mine_color: None,
                    deep_mine_colors: None,
                }),
                rampaging_enemies: ArrayVec::new(),
                enemies: {
                    let mut e = ArrayVec::new();
                    e.push(HexEnemy {
                        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_GUARDSMEN, 2)),
                        color: EnemyColor::Gray,
                        is_revealed: false,
                    });
                    e
                },
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );

        // Move from (0,0) to E (1,0). (2,-1) is adjacent to (1,0) but NOT to (0,0).
        execute_move(&mut state, 0, HexCoord::new(1, 0)).unwrap();

        // The Keep at (2,-1) should now have its enemies revealed
        let keep_hex = state.map.hexes.get("2,-1").unwrap();
        assert!(
            keep_hex.enemies[0].is_revealed,
            "Daytime movement should reveal enemies at newly adjacent fortified sites"
        );
    }

    #[test]
    fn nighttime_no_garrison_reveal() {
        let mut state = setup_game_with_move_points(10);
        state.time_of_day = TimeOfDay::Night;

        // Same setup as daytime test
        state.map.hexes.insert(
            "2,-1".to_string(),
            HexState {
                coord: HexCoord::new(2, -1),
                terrain: Terrain::Plains,
                tile_id: TileId::Countryside3,
                site: Some(Site {
                    site_type: SiteType::Keep,
                    owner: None,
                    is_conquered: false,
                    is_burned: false,
                    is_secret: false,
                    city_color: None,
                    mine_color: None,
                    deep_mine_colors: None,
                }),
                rampaging_enemies: ArrayVec::new(),
                enemies: {
                    let mut e = ArrayVec::new();
                    e.push(HexEnemy {
                        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_GUARDSMEN, 2)),
                        color: EnemyColor::Gray,
                        is_revealed: false,
                    });
                    e
                },
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );

        execute_move(&mut state, 0, HexCoord::new(1, 0)).unwrap();

        // At night, enemies should stay hidden
        let keep_hex = state.map.hexes.get("2,-1").unwrap();
        assert!(
            !keep_hex.enemies[0].is_revealed,
            "Nighttime movement should NOT reveal garrison enemies"
        );
    }

    #[test]
    fn city_garrison_drawn_on_assault() {
        let mut state = setup_game_with_move_points(10);
        // Enable city entry
        state.scenario_config.cities_can_be_entered = true;
        state.scenario_config.default_city_level = 1;

        // Place a blue city on E hex (1,0) with NO pre-drawn enemies
        let hex = state.map.hexes.get_mut("1,0").unwrap();
        hex.site = Some(Site {
            site_type: SiteType::City,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: Some(BasicManaColor::Blue),
            mine_color: None,
            deep_mine_colors: None,
        });
        // No enemies pre-drawn (city defenders are drawn on assault)

        let result = execute_move(&mut state, 0, HexCoord::new(1, 0)).unwrap();
        assert!(result.assault);

        // Blue city level 1 garrison = [Gray, Violet]
        let combat = state.combat.as_ref().unwrap();
        assert_eq!(
            combat.enemies.len(),
            2,
            "Blue city level 1 should draw 2 defenders"
        );
        assert!(combat.is_at_fortified_site);
        // Both should be required for conquest
        assert!(combat.enemies[0].is_required_for_conquest);
        assert!(combat.enemies[1].is_required_for_conquest);
    }

    #[test]
    fn city_garrison_uses_level_fixed_at_reveal() {
        let mut state = setup_game_with_move_points(10);
        state.scenario_config.cities_can_be_entered = true;
        state.scenario_config.default_city_level = 1;

        let hex = state.map.hexes.get_mut("1,0").unwrap();
        hex.site = Some(Site {
            site_type: SiteType::City,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: Some(BasicManaColor::Blue),
            mine_color: None,
            deep_mine_colors: None,
        });
        // City revealed as the second city in Solo Conquest → level 8.
        state.cities.insert(
            HexCoord::new(1, 0).key(),
            CityState {
                color: BasicManaColor::Blue,
                garrison: Vec::new(),
                level: 8,
                secondary_color: None,
                partner_coord: None,
            },
        );

        let result = execute_move(&mut state, 0, HexCoord::new(1, 0)).unwrap();
        assert!(result.assault);

        let expected = get_scaled_city_garrison(BasicManaColor::Blue, 8).len();
        assert!(expected > get_scaled_city_garrison(BasicManaColor::Blue, 1).len());
        assert_eq!(state.combat.as_ref().unwrap().enemies.len(), expected);
    }

    mod lost_relic {
        use super::*;
        use crate::action_pipeline::apply_checked_action;
        use crate::client_state::to_client_state;
        use crate::undo::UndoStack;
        use mk_data::scenarios::{lost_relic_competitive_2p, SCENARIO_LOST_RELIC_COMPETITIVE_2P};
        use mk_types::legal_action::LegalAction;

        // First core slot between the NE and E countryside tiles on the open map.
        const CENTER: HexCoord = HexCoord::new(4, -5);

        fn at_frontier(tile: TileId) -> GameState {
            let mut state = crate::setup::create_multiplayer_game(
                42,
                &[Hero::Arythea, Hero::Tovak],
                lost_relic_competitive_2p(),
                SCENARIO_LOST_RELIC_COMPETITIVE_2P,
            );
            state.map.tile_deck.countryside =
                vec![TileId::Countryside1, TileId::Countryside3, TileId::Countryside4];
            state.map.tile_deck.core = vec![tile];
            crate::setup::place_initial_tiles(&mut state);
            state.round_phase = RoundPhase::PlayerTurns;
            for player in &mut state.players {
                player.pending = Default::default();
            }
            state.players[0].position = Some(HexCoord::new(3, -3));
            state.players[0].move_points = 12;
            state
        }

        #[track_caller]
        fn apply(state: &mut GameState, undo: &mut UndoStack, action: LegalAction) {
            let epoch = state.action_epoch;
            apply_checked_action(state, undo, 0, &action, epoch).unwrap();
        }

        #[test]
        fn guards_reveal_on_approach_and_provoked_orcs_are_not_required() {
            for time in [TimeOfDay::Day, TimeOfDay::Night] {
                let mut state = at_frontier(TileId::Core6BlueCity);
                state.time_of_day = time;
                state.players[0].fame = 13;
                let mut undo = UndoStack::new();
                let explore_epoch = state.action_epoch;
                let explore_res = apply_checked_action(
                    &mut state,
                    &mut undo,
                    0,
                    &LegalAction::Explore { target_center: CENTER },
                    explore_epoch,
                )
                .unwrap();
                assert_eq!(state.players[0].fame, 15);
                assert_eq!(state.players[0].level, 3);
                assert_eq!(state.players[0].armor, 3);
                assert_eq!(state.players[0].command_tokens, 2);
                assert!(state.players[0].pending.deferred.is_empty());
                assert!(!explore_res
                    .events
                    .iter()
                    .any(|e| matches!(e, mk_types::events::GameEvent::LevelUp { .. })));

                let mut eot_state = state.clone();
                let mut eot_undo = UndoStack::new();
                let play_epoch = eot_state.action_epoch;
                let card_id = eot_state.players[0].hand[0].clone();
                apply_checked_action(
                    &mut eot_state,
                    &mut eot_undo,
                    0,
                    &LegalAction::PlayCardBasic {
                        hand_index: 0,
                        card_id,
                    },
                    play_epoch,
                )
                .unwrap();
                let eot_epoch = eot_state.action_epoch;
                let eot_res = apply_checked_action(
                    &mut eot_state,
                    &mut eot_undo,
                    0,
                    &LegalAction::EndTurn,
                    eot_epoch,
                )
                .unwrap();
                assert_eq!(eot_state.players[0].fame, 16);
                assert_eq!(eot_state.players[0].level, 4);
                assert!(matches!(
                    eot_state.players[0].pending.active,
                    Some(mk_types::pending::ActivePending::LevelUpReward(ref reward))
                        if reward.level == 4
                ));
                assert!(eot_res
                    .events
                    .iter()
                    .any(|e| matches!(e, mk_types::events::GameEvent::LevelUp { .. })));
                let guard = &state.map.hexes[&CENTER.key()];
                assert!(state.cities.is_empty());
                assert!(guard.site.as_ref().unwrap().city_color.is_none());
                assert!(guard.rampaging_enemies.is_empty());
                assert_eq!(guard.enemies.len(), 1);
                assert_eq!(guard.enemies[0].color, EnemyColor::Red);
                let token = guard.enemies[0].token_id.clone();
                let view = to_client_state(&state, &state.players[1].id);
                let city = &view.map.hexes[&CENTER.key()];
                assert!(city.enemies[0].token_id.is_none());
                assert_eq!(city.site.as_ref().unwrap().is_destroyed, Some(true));
                assert!(city.site.as_ref().unwrap().city_level.is_none());
                let orc = &state.map.hexes[&CENTER.neighbor(HexDirection::W).key()];
                assert_eq!(orc.rampaging_enemies.as_slice(), &[RampagingEnemyType::OrcMarauder]);
                assert_eq!(orc.enemies[0].color, EnemyColor::Green);
                assert!(orc.enemies[0].is_revealed);

                let origin = CENTER.neighbor(HexDirection::SW);
                undo.save(&state);
                let cost = get_terrain_cost(Terrain::Hills, time).unwrap();
                apply(&mut state, &mut undo, LegalAction::Move { target: origin, cost });
                assert!(!undo.can_undo());
                let view = to_client_state(&state, &state.players[1].id);
                assert_eq!(view.map.hexes[&CENTER.key()].enemies[0].token_id, Some(token));

                apply(&mut state, &mut undo, LegalAction::Move { target: CENTER, cost: 2 });
                let combat = state.combat.as_ref().unwrap();
                assert_eq!(combat.assault_origin, Some(origin));
                assert_eq!(combat.combat_context, CombatContext::DestroyedCity);
                assert!(!combat.is_at_fortified_site);
                assert!(combat.city_color.is_none());
                assert_eq!(combat.enemies.len(), 2);
                assert!(combat.enemies[0].is_required_for_conquest);
                assert!(!combat.enemies[1].is_required_for_conquest);
                assert_eq!(state.players[0].reputation, 0);
                assert_eq!(state.players[0].move_points, 0);
            }
        }

        #[test]
        fn direct_entry_and_optional_challenge_only_require_defeating_the_guard() {
            let mut state = at_frontier(TileId::Core8RedCity);
            let mut undo = UndoStack::new();
            apply(&mut state, &mut undo, LegalAction::Explore { target_center: CENTER });
            let origin = HexCoord::new(2, -3);
            assert_eq!(origin.distance(CENTER), 2);
            state.players[0].position = Some(origin);
            add_rule_override(&mut state, mk_types::modifier::RuleOverride::SpaceBendingAdjacency);
            undo.save(&state);
            assert_eq!(get_effective_hex_move_cost(&state, 0, CENTER), Some(2));
            apply(&mut state, &mut undo, LegalAction::Move { target: CENTER, cost: 2 });
            assert!(!undo.can_undo());
            assert!(state.map.hexes[&CENTER.key()].enemies[0].is_revealed);
            assert_eq!(state.players[0].move_points, 0);
            let west = CENTER.neighbor(HexDirection::W);
            let rampager = state.map.hexes[&west.key()].enemies[0].token_id.clone();
            apply(&mut state, &mut undo, LegalAction::AddRampagingHex { hex: west });
            apply(&mut state, &mut undo, LegalAction::ConfirmRampagingChallenge);
            let combat = state.combat.as_ref().unwrap();
            assert_eq!(combat.assault_origin, Some(origin));
            assert_eq!(combat.combat_hex_coord, Some(CENTER));
            assert_eq!(combat.combat_context, CombatContext::DestroyedCity);
            assert!(!combat.is_at_fortified_site);
            assert!(combat.city_color.is_none());
            assert_eq!(combat.enemies.len(), 2);
            assert!(combat.enemies[0].is_required_for_conquest);
            assert!(!combat.enemies[1].is_required_for_conquest);
            assert_eq!(state.players[0].reputation, 0);

            // Start at Attack with enough physical damage for any drawn guard.
            state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
            let attack = &mut state.players[0].combat_accumulator.attack;
            attack.normal = 40;
            attack.normal_elements.physical = 40;
            apply(&mut state, &mut undo, LegalAction::SubsetSelect { index: 0 });
            apply(&mut state, &mut undo, LegalAction::SubsetConfirm);
            apply(&mut state, &mut undo, LegalAction::ResolveAttack);
            apply(&mut state, &mut undo, LegalAction::EndCombatPhase);
            assert_eq!(state.players[0].position, Some(CENTER));
            assert_eq!(state.players[0].relic_pieces, 1);
            assert_eq!(state.players[0].reputation, 0);
            assert!(state.map.hexes[&CENTER.key()].enemies.is_empty());
            assert_eq!(state.map.hexes[&CENTER.key()].shield_tokens.len(), 1);
            assert_eq!(state.map.hexes[&west.key()].enemies[0].token_id, rampager);
        }

        #[test]
        fn another_hero_reveals_guard_at_discovery_and_blocks_stacking_after_claim() {
            let mut state = at_frontier(TileId::Core7WhiteCity);
            state.players[1].position = Some(CENTER.neighbor(HexDirection::NE));
            state.time_of_day = TimeOfDay::Night;
            let mut undo = UndoStack::new();
            apply(&mut state, &mut undo, LegalAction::Explore { target_center: CENTER });
            let city = state.map.hexes.get_mut(&CENTER.key()).unwrap();
            assert!(city.enemies[0].is_revealed);
            city.site.as_mut().unwrap().is_conquered = true;
            city.enemies.clear();
            state.players[0].position = Some(CENTER.neighbor(HexDirection::NE));
            state.players[1].position = Some(CENTER);
            let enter = LegalAction::Move { target: CENTER, cost: 2 };
            assert!(!is_safe_space(&state, 0, CENTER));
            assert!(crate::legal_actions::enumerate_legal_actions(&state, 0).actions.contains(&enter));
            let mut occupied_move = state.clone();
            let mut occ_undo = UndoStack::new();
            apply(&mut occupied_move, &mut occ_undo, enter.clone());
            let occ_legal = crate::legal_actions::enumerate_legal_actions(&occupied_move, 0).actions;
            assert!(occ_legal.iter().any(|a| matches!(a, LegalAction::InitiatePvp { .. })));
            assert!(!occ_legal.contains(&LegalAction::EndTurn));
            state.players[1].position = Some(HexCoord::new(0, 0));
            assert!(is_safe_space(&state, 0, CENTER));
            apply(&mut state, &mut undo, enter);
            assert!(state.combat.is_none());
            assert!(state.map.hexes[&CENTER.key()].enemies.is_empty());
            assert_eq!(state.players[0].relic_pieces, 0);
        }

        #[test]
        fn non_city_core_from_mystical_map_awards_one_and_substitutes_green() {
            let mut state = at_frontier(TileId::Core4);
            assert_eq!(state.players[0].fame, 9);
            execute_explore_with_params(&mut state, 0, CENTER, None, 3, 0).unwrap();
            assert_eq!(state.players[0].fame, 10);
            let rampager = &state.map.hexes[&CENTER.key()];
            assert_eq!(rampager.rampaging_enemies.as_slice(), &[RampagingEnemyType::OrcMarauder]);
            assert_eq!(rampager.enemies[0].color, EnemyColor::Green);
        }
    }

    #[test]
    fn explored_cities_get_levels_in_reveal_order() {
        let mut state = setup_game_with_move_points(10);
        state.scenario_config.city_levels = vec![5, 8];
        state.scenario_config.default_city_level = 3;
        state.map.tile_deck.core = vec![TileId::Core5GreenCity, TileId::Core6BlueCity];

        move_to_east_edge(&mut state);
        test_explore(&mut state, 0, HexDirection::E).unwrap();
        // Move onto the new tile's far edge and explore again.
        let first_center = state.map.tiles.last().unwrap().center_coord;
        state.players[0].position = Some(HexCoord::new(first_center.q + 1, first_center.r - 1));
        test_explore(&mut state, 0, HexDirection::E).unwrap();

        let city_level_by_color = |state: &GameState, color: BasicManaColor| {
            let (key, city) = state
                .cities
                .iter()
                .find(|(_, c)| c.color == color)
                .expect("city registered on reveal");
            let hex = state.map.hexes.get(key).unwrap();
            assert_eq!(hex.site.as_ref().map(|s| s.site_type), Some(SiteType::City));
            assert_eq!(city_level_at(state, hex.coord), city.level);
            city.level
        };
        assert_eq!(state.cities.len(), 2);
        assert_eq!(city_level_by_color(&state, BasicManaColor::Green), 5, "first city");
        assert_eq!(city_level_by_color(&state, BasicManaColor::Blue), 8, "second city");
    }

    #[test]
    fn cities_beyond_configured_levels_use_default() {
        let mut state = setup_game_with_move_points(10);
        state.scenario_config.city_levels = vec![5];
        state.scenario_config.default_city_level = 3;
        let green = get_tile_hexes(TileId::Core5GreenCity).unwrap();
        let blue = get_tile_hexes(TileId::Core6BlueCity).unwrap();
        register_revealed_cities(&mut state, TileId::Core5GreenCity, HexCoord::new(20, 0), green, 0);
        register_revealed_cities(&mut state, TileId::Core6BlueCity, HexCoord::new(40, 0), blue, 0);

        let mut levels: Vec<(BasicManaColor, u32)> =
            state.cities.values().map(|c| (c.color, c.level)).collect();
        levels.sort_by_key(|(_, level)| *level);
        assert_eq!(levels, vec![(BasicManaColor::Blue, 3), (BasicManaColor::Green, 5)]);
        // Unregistered hexes fall back to the default level.
        assert_eq!(city_level_at(&state, HexCoord::new(-50, -50)), 3);
        // Legacy deserialized CityState with level == 0 also falls back to default.
        let legacy_coord = HexCoord::new(-40, -40);
        state.cities.insert(
            legacy_coord.key(),
            CityState {
                color: BasicManaColor::Red,
                garrison: Vec::new(),
                level: 0,
                secondary_color: None,
                partner_coord: None,
            },
        );
        assert_eq!(city_level_at(&state, legacy_coord), 3);
    }

    #[test]
    fn assault_reputation_floor_at_negative_seven() {
        let mut state = setup_game_with_move_points(10);
        place_keep_at_e(&mut state);
        state.players[0].reputation = -7;

        execute_move(&mut state, 0, HexCoord::new(1, 0)).unwrap();

        assert_eq!(
            state.players[0].reputation, -7,
            "Reputation should not go below -7"
        );
    }

    // ===========================================================================
    // Helper: add a RuleOverride modifier for the current player
    // ===========================================================================

    fn add_rule_override(state: &mut GameState, rule: mk_types::modifier::RuleOverride) {
        use mk_types::modifier::*;
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("test_rule"),
            source: ModifierSource::Card {
                card_id: CardId::from("test_card"),
                player_id: state.players[0].id.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::RuleOverride { rule },
            created_at_round: 0,
            created_by_player_id: state.players[0].id.clone(),
        });
    }

    // ===========================================================================
    // Step 1: IgnoreRampagingProvoke tests
    // ===========================================================================

    #[test]
    fn ignore_rampaging_allows_entry_into_rampaging_hex() {
        let mut state = setup_game_with_move_points(10);
        // Add rampaging enemy on E hex (1,0)
        let hex = state.map.hexes.get_mut("1,0").unwrap();
        hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
            color: EnemyColor::Green,
            is_revealed: true,
        });

        add_rule_override(
            &mut state,
            mk_types::modifier::RuleOverride::IgnoreRampagingProvoke,
        );

        let entry = evaluate_move_entry(&state, 0, HexCoord::new(1, 0));
        assert!(
            entry.is_passable(),
            "Should be passable with IgnoreRampagingProvoke"
        );
    }

    #[test]
    fn ignore_rampaging_no_provocation_when_skirting() {
        let mut state = setup_game_with_move_points(10);
        // Place rampaging enemy on NW hex (0,-1)
        let hex = state.map.hexes.get_mut("0,-1").unwrap();
        hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
            color: EnemyColor::Green,
            is_revealed: true,
        });

        add_rule_override(
            &mut state,
            mk_types::modifier::RuleOverride::IgnoreRampagingProvoke,
        );

        // Move from (0,0) to NE (1,-1) — would normally provoke
        let result = execute_move(&mut state, 0, HexCoord::new(1, -1)).unwrap();
        assert!(
            result.provocation.is_none(),
            "No provocation with IgnoreRampagingProvoke"
        );
        assert!(state.combat.is_none(), "No combat should be triggered");
    }

    #[test]
    fn ignore_rampaging_can_move_through_rampaging_hex() {
        let mut state = setup_game_with_move_points(10);
        // Add rampaging enemy on E hex (1,0)
        let hex = state.map.hexes.get_mut("1,0").unwrap();
        hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
            color: EnemyColor::Green,
            is_revealed: true,
        });

        add_rule_override(
            &mut state,
            mk_types::modifier::RuleOverride::IgnoreRampagingProvoke,
        );

        // Should succeed — rampaging block is bypassed
        let result = execute_move(&mut state, 0, HexCoord::new(1, 0)).unwrap();
        assert_eq!(state.players[0].position, Some(HexCoord::new(1, 0)));
        assert!(!result.assault);
        assert!(state.combat.is_none());
    }

    #[test]
    fn rampaging_still_blocks_without_modifier() {
        let mut state = setup_game_with_move_points(10);
        let hex = state.map.hexes.get_mut("1,0").unwrap();
        hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
            color: EnemyColor::Green,
            is_revealed: true,
        });

        // No modifier — rampaging should still block
        let entry = evaluate_move_entry(&state, 0, HexCoord::new(1, 0));
        assert!(!entry.is_passable());
        assert_eq!(entry.block_reason, Some(MoveBlockReason::Rampaging));
    }

    #[test]
    fn ignore_rampaging_assault_still_merges_provoked_but_empty() {
        let mut state = setup_game_with_move_points(10);

        // Place Keep on NE hex (1,-1)
        let hex = state.map.hexes.get_mut("1,-1").unwrap();
        hex.site = Some(Site {
            site_type: SiteType::Keep,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_GUARDSMEN, 1)),
            color: EnemyColor::Gray,
            is_revealed: false,
        });

        // Place rampaging on NW (0,-1) — would normally be provoked
        let hex_nw = state.map.hexes.get_mut("0,-1").unwrap();
        hex_nw
            .rampaging_enemies
            .push(RampagingEnemyType::OrcMarauder);
        hex_nw.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
            color: EnemyColor::Green,
            is_revealed: true,
        });

        add_rule_override(
            &mut state,
            mk_types::modifier::RuleOverride::IgnoreRampagingProvoke,
        );

        // Assault + no provocation → adjacent rampaging is offered as optional (not forced)
        let result = execute_move(&mut state, 0, HexCoord::new(1, -1)).unwrap();
        assert!(result.assault);
        assert!(
            result.provocation.is_none(),
            "No provocation with IgnoreRampagingProvoke"
        );
        assert!(state.combat.is_none());
        assert!(matches!(
            &state.players[0].pending.active,
            Some(mk_types::pending::ActivePending::ChallengeRampagingSelection(p))
                if p.selected_hexes.is_empty()
                    && p.available_hexes == vec![HexCoord::new(0, -1)]
        ));

        // Confirming without adding the optional hex enters combat with only the site defender.
        let mut undo = crate::undo::UndoStack::new();
        let epoch = state.action_epoch;
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &mk_types::legal_action::LegalAction::ConfirmRampagingChallenge,
            epoch,
        )
        .unwrap();
        let combat = state.combat.as_ref().unwrap();
        assert_eq!(
            combat.enemies.len(),
            1,
            "Only site defender, no provoked enemies"
        );
    }

    // ===========================================================================
    // Step 2: Assault/provocation ends remaining movement
    // ===========================================================================

    #[test]
    fn assault_zeroes_move_points() {
        let mut state = setup_game_with_move_points(10);
        place_keep_at_e(&mut state);

        execute_move(&mut state, 0, HexCoord::new(1, 0)).unwrap();

        assert_eq!(
            state.players[0].move_points, 0,
            "Assault should zero remaining move points"
        );
    }

    #[test]
    fn provocation_zeroes_move_points() {
        let mut state = setup_game_with_move_points(10);
        let hex = state.map.hexes.get_mut("0,-1").unwrap();
        hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
            color: EnemyColor::Green,
            is_revealed: true,
        });

        // Move from (0,0) to NE (1,-1) — provokes combat
        execute_move(&mut state, 0, HexCoord::new(1, -1)).unwrap();

        assert_eq!(
            state.players[0].move_points, 0,
            "Provocation should zero remaining move points"
        );
    }

    #[test]
    fn normal_move_preserves_remaining_points() {
        let mut state = setup_game_with_move_points(10);
        // Plains (cost 2) — no assault, no provocation
        execute_move(&mut state, 0, HexCoord::new(1, 0)).unwrap();

        assert_eq!(
            state.players[0].move_points, 8,
            "Normal move should only deduct terrain cost"
        );
    }

    // ===========================================================================
    // Step 3: SpaceBendingAdjacency tests
    // ===========================================================================

    #[test]
    fn space_bending_allows_distance_2_and_rejects_distance_3() {
        let mut state = setup_game_with_move_points(10);
        // Explore a tile to have distance-2 and distance-3 hexes from (0,0)
        state.players[0].position = Some(HexCoord::new(1, -1));
        state.map.tile_deck.countryside.push(TileId::Countryside1);
        test_explore(&mut state, 0, HexDirection::E).unwrap();
        state.players[0].position = Some(HexCoord::new(0, 0));
        state.players[0].move_points = 10;

        add_rule_override(
            &mut state,
            mk_types::modifier::RuleOverride::SpaceBendingAdjacency,
        );

        let dist2 = HexCoord::new(2, -1); // SW of (3,-2), plains
        let dist3 = HexCoord::new(3, -2); // center of explored tile
        assert_eq!(HexCoord::new(0, 0).distance(dist2), 2);
        assert_eq!(HexCoord::new(0, 0).distance(dist3), 3);

        let legal = crate::legal_actions::enumerate_legal_actions(&state, 0).actions;
        assert!(
            legal
                .iter()
                .any(|a| matches!(a, mk_types::legal_action::LegalAction::Move { target, .. } if *target == dist2)),
            "SpaceBending must enumerate distance-2 move"
        );
        assert!(
            !legal
                .iter()
                .any(|a| matches!(a, mk_types::legal_action::LegalAction::Move { target, .. } if *target == dist3)),
            "SpaceBending must not enumerate distance-3 move"
        );

        // Distance 3 must be rejected
        assert_eq!(
            execute_move(&mut state, 0, dist3).unwrap_err(),
            MoveError::NotAdjacent
        );
        assert_eq!(state.players[0].position, Some(HexCoord::new(0, 0)));

        // Distance 2 must succeed
        let result = execute_move(&mut state, 0, dist2);
        assert!(result.is_ok(), "SpaceBending should allow distance-2 moves");
        assert_eq!(state.players[0].position, Some(dist2));
    }

    fn plains_hex(coord: HexCoord) -> HexState {
        HexState {
            coord,
            terrain: Terrain::Plains,
            tile_id: TileId::Countryside1,
            site: None,
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        }
    }

    fn play_space_bending_basic(state: &mut GameState, undo: &mut crate::undo::UndoStack) {
        use mk_data::cards::CARD_SPACE_BENDING;
        use mk_types::legal_action::LegalAction;
        let hand_index = state.players[0]
            .hand
            .iter()
            .position(|id| id.as_str() == CARD_SPACE_BENDING)
            .expect("Space Bending must be in hand");
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Blue,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        let epoch = state.action_epoch;
        crate::action_pipeline::apply_checked_action(
            state,
            undo,
            0,
            &LegalAction::PlayCardBasic {
                hand_index,
                card_id: CardId::from(CARD_SPACE_BENDING),
            },
            epoch,
        )
        .expect("playing Space Bending basic must succeed");
    }

    #[test]
    fn space_bending_leaps_gaps_and_enforces_exact_distance_bounds() {
        use mk_types::legal_action::LegalAction;

        let mut state = setup_game_with_move_points(10);
        state.time_of_day = TimeOfDay::Day;
        state.map.hexes.clear();

        let origin = HexCoord::new(0, 0);
        let dist1 = HexCoord::new(-1, 0);
        let lake_gap = HexCoord::new(1, 0);
        let over_lake = HexCoord::new(2, 0);
        let dist3 = HexCoord::new(3, 0);
        let dist4 = HexCoord::new(4, 0);
        // (1,-1) intentionally left missing/unrevealed.
        let over_unrevealed = HexCoord::new(2, -2);
        let enemy_gap = HexCoord::new(0, 1);
        let over_enemy = HexCoord::new(0, 2);

        for coord in [origin, dist1, over_lake, dist3, dist4, over_unrevealed, over_enemy] {
            state.map.hexes.insert(coord.key(), plains_hex(coord));
        }
        let mut lake = plains_hex(lake_gap);
        lake.terrain = Terrain::Lake;
        state.map.hexes.insert(lake_gap.key(), lake);

        let mut occupied = plains_hex(enemy_gap);
        occupied.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
        occupied.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
            color: EnemyColor::Green,
            is_revealed: true,
        });
        state.map.hexes.insert(enemy_gap.key(), occupied);

        state.players[0].position = Some(origin);
        add_rule_override(
            &mut state,
            mk_types::modifier::RuleOverride::SpaceBendingAdjacency,
        );
        add_rule_override(
            &mut state,
            mk_types::modifier::RuleOverride::IgnoreRampagingProvoke,
        );

        let legal = crate::legal_actions::enumerate_legal_actions(&state, 0).actions;
        let has_move = |target: HexCoord| {
            legal
                .iter()
                .any(|a| matches!(a, LegalAction::Move { target: t, .. } if *t == target))
        };

        assert!(!has_move(origin), "distance-0 must not be enumerated");
        assert!(has_move(dist1), "distance-1 must be enumerated");
        assert!(has_move(over_lake), "distance-2 across lake must be enumerated");
        assert!(has_move(over_unrevealed), "distance-2 across unrevealed gap must be enumerated");
        assert!(has_move(over_enemy), "distance-2 across rampaging enemy must be enumerated");
        assert!(!has_move(dist3), "distance-3 must not be enumerated");
        assert!(!has_move(dist4), "distance-4 must not be enumerated");

        assert_eq!(
            execute_move(&mut state, 0, origin).unwrap_err(),
            MoveError::NotAdjacent
        );
        assert_eq!(
            execute_move(&mut state, 0, dist3).unwrap_err(),
            MoveError::NotAdjacent
        );
        assert_eq!(
            execute_move(&mut state, 0, dist4).unwrap_err(),
            MoveError::NotAdjacent
        );

        for target in [dist1, over_lake, over_unrevealed, over_enemy] {
            state.players[0].position = Some(origin);
            state.players[0].move_points = 10;
            execute_move(&mut state, 0, target).unwrap();
            assert_eq!(state.players[0].position, Some(target));
            assert_eq!(state.players[0].move_points, 8);
            assert!(state.combat.is_none());
        }
    }

    #[test]
    fn space_bending_rejects_pvp_target_at_distance_3_but_allows_distance_2() {
        use mk_types::legal_action::LegalAction;

        let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        state.scenario_config.pvp_enabled = true;
        state.round_phase = RoundPhase::PlayerTurns;
        state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
        state.current_player_index = 0;
        for p in &mut state.players {
            p.pending = Default::default();
        }
        let origin = HexCoord::new(0, 0);
        let dist2 = HexCoord::new(2, 0);
        let dist3 = HexCoord::new(3, 0);
        state.map.hexes.clear();
        for coord in [origin, dist2, dist3] {
            state.map.hexes.insert(coord.key(), plains_hex(coord));
        }

        state.players[0].position = Some(origin);
        state.players[0].move_points = 10;
        add_rule_override(
            &mut state,
            mk_types::modifier::RuleOverride::SpaceBendingAdjacency,
        );

        // PvP target at distance 3 must be rejected.
        state.players[1].position = Some(dist3);
        let legal_d3 = crate::legal_actions::enumerate_legal_actions(&state, 0).actions;
        assert!(
            !legal_d3
                .iter()
                .any(|a| matches!(a, LegalAction::Move { target, .. } if *target == dist3)),
            "PvP target at distance 3 must not be enumerated"
        );
        assert_eq!(
            execute_move(&mut state, 0, dist3).unwrap_err(),
            MoveError::NotAdjacent
        );
        assert!(state.pvp_combat.is_none());

        // Same PvP target at distance 2 must be enumerated and accepted.
        state.players[1].position = Some(dist2);
        let legal_d2 = crate::legal_actions::enumerate_legal_actions(&state, 0).actions;
        assert!(
            legal_d2
                .iter()
                .any(|a| matches!(a, LegalAction::Move { target, .. } if *target == dist2)),
            "PvP target at distance 2 must be enumerated"
        );
        execute_move(&mut state, 0, dist2).unwrap();
        assert_eq!(state.players[0].position, Some(dist2));
        let legal_after = crate::legal_actions::enumerate_legal_actions(&state, 0).actions;
        assert!(
            legal_after.iter().any(|a| {
                matches!(a, LegalAction::InitiatePvp { target_player_id } if *target_player_id == state.players[1].id)
            }),
            "distance-2 move onto rival should unlock InitiatePvp"
        );
    }

    #[test]
    fn space_bending_solo_conquest_seed_3_tovak_rejects_distance_3() {
        use mk_data::cards::{CARD_MARCH, CARD_SPACE_BENDING};
        use mk_data::scenarios::{solo_conquest, SCENARIO_SOLO_CONQUEST};
        use mk_types::legal_action::LegalAction;

        let mut state = crate::setup::create_solo_game_with_scenario(
            3,
            Hero::Tovak,
            solo_conquest(),
            SCENARIO_SOLO_CONQUEST,
        );
        crate::setup::place_initial_tiles(&mut state);
        state.round_phase = RoundPhase::PlayerTurns;
        state.players[0].pending = Default::default();
        state.players[0].position = Some(HexCoord::new(0, 0));
        state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_SPACE_BENDING)];

        let mut undo = crate::undo::UndoStack::new();
        let epoch = state.action_epoch;
        crate::action_pipeline::apply_checked_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_MARCH),
            },
            epoch,
        )
        .expect("playing March basic must succeed");
        play_space_bending_basic(&mut state, &mut undo);

        let target = HexCoord::new(2, -3);
        assert!(
            state.map.hexes.contains_key(&target.key()),
            "(2,-3) must be revealed on the Solo Conquest starting map"
        );
        assert_eq!(HexCoord::new(0, 0).distance(target), 3);
        let cost = evaluate_move_step(&state, 0, HexCoord::new(0, 0), target)
            .cost
            .expect("(2,-3) must be passable so rejection is strictly the distance bound");
        assert!(
            state.players[0].move_points >= cost,
            "move points must cover terrain cost so rejection is strictly the distance bound"
        );

        let legal = crate::legal_actions::enumerate_legal_actions(&state, 0).actions;
        assert!(
            !legal
                .iter()
                .any(|a| matches!(a, LegalAction::Move { target: t, .. } if *t == target)),
            "Solo Conquest (seed 3, Tovak) must not enumerate move from (0,0) to (2,-3)"
        );
        assert_eq!(
            execute_move(&mut state, 0, target).unwrap_err(),
            MoveError::NotAdjacent
        );
    }

    #[test]
    fn space_bending_basic_enables_distance_2_explore_and_rejects_distance_3() {
        use mk_data::cards::CARD_SPACE_BENDING;
        use mk_data::scenarios::{solo_conquest, SCENARIO_SOLO_CONQUEST};
        use mk_types::legal_action::LegalAction;
        use mk_types::modifier::RuleOverride;

        let mut state = crate::setup::create_solo_game_with_scenario(
            3,
            Hero::Tovak,
            solo_conquest(),
            SCENARIO_SOLO_CONQUEST,
        );
        crate::setup::place_initial_tiles(&mut state);
        state.round_phase = RoundPhase::PlayerTurns;
        state.players[0].pending = Default::default();
        state.players[0].hand = vec![CardId::from(CARD_SPACE_BENDING)];
        state.players[0].move_points = 4;

        let mut undo = crate::undo::UndoStack::new();
        play_space_bending_basic(&mut state, &mut undo);

        assert!(is_rule_active(&state, 0, RuleOverride::SpaceBendingAdjacency));
        assert!(is_rule_active(&state, 0, RuleOverride::ExtendedExplore));
        assert!(is_rule_active(&state, 0, RuleOverride::IgnoreRampagingProvoke));

        let target_center = HexCoord::new(4, -5);
        let min_dist = |from: HexCoord| {
            TILE_HEX_OFFSETS
                .iter()
                .map(|o| from.distance(HexCoord::new(target_center.q + o.q, target_center.r + o.r)))
                .min()
                .unwrap()
        };

        // Distance 3 explore from (0,-1) must be neither enumerated nor accepted.
        let dist3_pos = HexCoord::new(0, -1);
        assert_eq!(min_dist(dist3_pos), 3);
        state.players[0].position = Some(dist3_pos);
        let legal_d3 = crate::legal_actions::enumerate_legal_actions(&state, 0).actions;
        assert!(
            !legal_d3
                .iter()
                .any(|a| matches!(a, LegalAction::Explore { target_center: c } if *c == target_center)),
            "Space Bending must not enumerate distance-3 explore"
        );
        assert_eq!(
            execute_explore(&mut state, 0, target_center).unwrap_err(),
            ExploreError::NotOnTileEdge
        );

        // Distance 2 explore from (1,-2) must be enumerated and succeed.
        let dist2_pos = HexCoord::new(1, -2);
        assert_eq!(min_dist(dist2_pos), 2);
        state.players[0].position = Some(dist2_pos);
        let legal_d2 = crate::legal_actions::enumerate_legal_actions(&state, 0).actions;
        assert!(
            legal_d2
                .iter()
                .any(|a| matches!(a, LegalAction::Explore { target_center: c } if *c == target_center)),
            "Space Bending must enumerate distance-2 explore"
        );
        assert!(execute_explore(&mut state, 0, target_center).is_ok());
    }

    #[test]
    fn no_space_bending_rejects_distant_move() {
        let mut state = setup_game_with_move_points(10);
        // Explore a tile
        state.players[0].position = Some(HexCoord::new(1, -1));
        state.map.tile_deck.countryside.push(TileId::Countryside1);
        test_explore(&mut state, 0, HexDirection::E).unwrap();
        state.players[0].position = Some(HexCoord::new(0, 0));
        state.players[0].move_points = 10;

        // No modifier — distant moves should be rejected
        let result = execute_move(&mut state, 0, HexCoord::new(3, -2));
        assert_eq!(result.unwrap_err(), MoveError::NotAdjacent);
    }

    #[test]
    fn space_bending_still_checks_passability() {
        let mut state = setup_game_with_move_points(10);
        // Lake at (-1,0) — impassable even with SpaceBending
        add_rule_override(
            &mut state,
            mk_types::modifier::RuleOverride::SpaceBendingAdjacency,
        );

        let result = execute_move(&mut state, 0, HexCoord::new(-1, 0));
        assert_eq!(
            result.unwrap_err(),
            MoveError::Blocked(MoveBlockReason::Impassable)
        );
    }

    // ===========================================================================
    // Step 5: GarrisonRevealDistance2 tests
    // ===========================================================================

    #[test]
    fn garrison_revealed_at_distance_2_with_modifier() {
        let mut state = setup_game_with_move_points(10);
        state.time_of_day = TimeOfDay::Day;

        // Place a Keep at (2,-1) — distance 2 from (0,0)
        state.map.hexes.insert(
            "2,-1".to_string(),
            HexState {
                coord: HexCoord::new(2, -1),
                terrain: Terrain::Plains,
                tile_id: TileId::Countryside3,
                site: Some(Site {
                    site_type: SiteType::Keep,
                    owner: None,
                    is_conquered: false,
                    is_burned: false,
                    is_secret: false,
                    city_color: None,
                    mine_color: None,
                    deep_mine_colors: None,
                }),
                rampaging_enemies: ArrayVec::new(),
                enemies: {
                    let mut e = ArrayVec::new();
                    e.push(HexEnemy {
                        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_GUARDSMEN, 2)),
                        color: EnemyColor::Gray,
                        is_revealed: false,
                    });
                    e
                },
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );

        // Also place a Keep at (2,0) — distance 2 from (1,0), but NOT adjacent-1 to (1,0)
        // Actually, (2,0) IS distance 1 from (1,0). Let's use (3,-1) which is distance 2 from (1,0).
        state.map.hexes.insert(
            "3,-1".to_string(),
            HexState {
                coord: HexCoord::new(3, -1),
                terrain: Terrain::Plains,
                tile_id: TileId::Countryside3,
                site: Some(Site {
                    site_type: SiteType::Keep,
                    owner: None,
                    is_conquered: false,
                    is_burned: false,
                    is_secret: false,
                    city_color: None,
                    mine_color: None,
                    deep_mine_colors: None,
                }),
                rampaging_enemies: ArrayVec::new(),
                enemies: {
                    let mut e = ArrayVec::new();
                    e.push(HexEnemy {
                        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_GUARDSMEN, 3)),
                        color: EnemyColor::Gray,
                        is_revealed: false,
                    });
                    e
                },
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );

        add_rule_override(
            &mut state,
            mk_types::modifier::RuleOverride::GarrisonRevealDistance2,
        );

        // Move from (0,0) to E (1,0). Keep at (3,-1) is distance 2 from (1,0).
        execute_move(&mut state, 0, HexCoord::new(1, 0)).unwrap();

        let keep_hex = state.map.hexes.get("3,-1").unwrap();
        assert!(
            keep_hex.enemies[0].is_revealed,
            "Garrison at distance 2 should be revealed with GarrisonRevealDistance2"
        );
    }

    #[test]
    fn garrison_not_revealed_at_distance_2_without_modifier() {
        let mut state = setup_game_with_move_points(10);
        state.time_of_day = TimeOfDay::Day;

        // Place a Keep at (3,-1) — distance 2 from (1,0)
        state.map.hexes.insert(
            "3,-1".to_string(),
            HexState {
                coord: HexCoord::new(3, -1),
                terrain: Terrain::Plains,
                tile_id: TileId::Countryside3,
                site: Some(Site {
                    site_type: SiteType::Keep,
                    owner: None,
                    is_conquered: false,
                    is_burned: false,
                    is_secret: false,
                    city_color: None,
                    mine_color: None,
                    deep_mine_colors: None,
                }),
                rampaging_enemies: ArrayVec::new(),
                enemies: {
                    let mut e = ArrayVec::new();
                    e.push(HexEnemy {
                        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_GUARDSMEN, 3)),
                        color: EnemyColor::Gray,
                        is_revealed: false,
                    });
                    e
                },
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );

        // No modifier — garrison at distance 2 should stay hidden
        execute_move(&mut state, 0, HexCoord::new(1, 0)).unwrap();

        let keep_hex = state.map.hexes.get("3,-1").unwrap();
        assert!(
            !keep_hex.enemies[0].is_revealed,
            "Garrison at distance 2 should NOT be revealed without modifier"
        );
    }

    #[test]
    fn garrison_not_revealed_at_night_with_distance2_modifier() {
        let mut state = setup_game_with_move_points(10);
        state.time_of_day = TimeOfDay::Night;

        state.map.hexes.insert(
            "2,-1".to_string(),
            HexState {
                coord: HexCoord::new(2, -1),
                terrain: Terrain::Plains,
                tile_id: TileId::Countryside3,
                site: Some(Site {
                    site_type: SiteType::Keep,
                    owner: None,
                    is_conquered: false,
                    is_burned: false,
                    is_secret: false,
                    city_color: None,
                    mine_color: None,
                    deep_mine_colors: None,
                }),
                rampaging_enemies: ArrayVec::new(),
                enemies: {
                    let mut e = ArrayVec::new();
                    e.push(HexEnemy {
                        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_GUARDSMEN, 2)),
                        color: EnemyColor::Gray,
                        is_revealed: false,
                    });
                    e
                },
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );

        add_rule_override(
            &mut state,
            mk_types::modifier::RuleOverride::GarrisonRevealDistance2,
        );

        execute_move(&mut state, 0, HexCoord::new(1, 0)).unwrap();

        let keep_hex = state.map.hexes.get("2,-1").unwrap();
        assert!(
            !keep_hex.enemies[0].is_revealed,
            "Garrison should NOT be revealed at night regardless of modifier"
        );
    }

    // ===========================================================================
    // Step 6: Monastery AA on tile explore
    // ===========================================================================

    #[test]
    fn explore_monastery_draws_aa_to_offer() {
        let mut state = setup_game_with_move_points(5);
        move_to_east_edge(&mut state);
        // Countryside 5 has a Monastery on NE
        state.map.tile_deck.countryside.push(TileId::Countryside5);
        // Seed the AA deck
        state
            .decks
            .advanced_action_deck
            .push(CardId::from(CARD_CRYSTAL_MASTERY));
        state
            .decks
            .advanced_action_deck
            .push(CardId::from(CARD_POWER_OF_CRYSTALS));

        let initial_monastery_count = state.offers.monastery_advanced_actions.len();

        test_explore(&mut state, 0, HexDirection::E).unwrap();

        assert_eq!(
            state.offers.monastery_advanced_actions.len(),
            initial_monastery_count + 1,
            "Exploring tile with monastery should draw 1 AA"
        );
    }

    #[test]
    fn explore_no_monastery_no_aa_drawn() {
        let mut state = setup_game_with_move_points(5);
        move_to_east_edge(&mut state);
        // Countryside 1 has no monastery
        state.map.tile_deck.countryside.push(TileId::Countryside1);
        state
            .decks
            .advanced_action_deck
            .push(CardId::from(CARD_CRYSTAL_MASTERY));

        let initial_count = state.offers.monastery_advanced_actions.len();

        test_explore(&mut state, 0, HexDirection::E).unwrap();

        assert_eq!(
            state.offers.monastery_advanced_actions.len(),
            initial_count,
            "Exploring tile without monastery should not draw AA"
        );
    }

    #[test]
    fn explore_monastery_empty_deck_no_panic() {
        let mut state = setup_game_with_move_points(5);
        move_to_east_edge(&mut state);
        // Countryside 5 has a Monastery
        state.map.tile_deck.countryside.push(TileId::Countryside5);
        // AA deck is empty
        state.decks.advanced_action_deck.clear();

        let initial_count = state.offers.monastery_advanced_actions.len();

        // Should not panic
        test_explore(&mut state, 0, HexDirection::E).unwrap();

        assert_eq!(
            state.offers.monastery_advanced_actions.len(),
            initial_count,
            "No AA drawn when deck is empty"
        );
    }

    // ===========================================================================
    // Map shape exploration constraint tests
    // ===========================================================================

    #[test]
    fn explore_direction_rejected_for_wedge() {
        // Direction filtering is now handled by enumerate_explores (slot-based
        // for wedge maps), not by execute_explore. Verify that enumerate_explores
        // does not produce SW targets in a wedge map.
        let mut state = setup_game_with_move_points(5);
        state.players[0].position = Some(HexCoord::new(-1, 1));
        state.map.tile_deck.countryside.push(TileId::Countryside1);

        let legal = crate::legal_actions::enumerate_legal_actions(&state, 0);
        let has_explore = legal.actions.iter().any(|a| matches!(a, mk_types::legal_action::LegalAction::Explore { .. }));
        assert!(!has_explore, "Wedge map should not offer SW explore");
    }

    #[test]
    fn explore_slot_marked_filled() {
        let mut state = setup_game_with_move_points(5);
        move_to_east_edge(&mut state);
        state.map.tile_deck.countryside.push(TileId::Countryside1);

        // Regenerate tile slots (setup helper clears the map and deck)
        let total = 1 + state.map.tile_deck.countryside.len() as u32;
        state.map.tile_slots =
            crate::setup::generate_tile_slots(state.scenario_config.map_shape, total);

        // E tile center = (3,-2) — should be a slot in Wedge
        assert!(
            state.map.tile_slots.contains_key("3,-2"),
            "Wedge should have a slot at (3,-2)"
        );
        assert!(
            !state.map.tile_slots.get("3,-2").unwrap().filled,
            "Slot should start unfilled"
        );

        test_explore(&mut state, 0, HexDirection::E).unwrap();

        assert!(
            state.map.tile_slots.get("3,-2").unwrap().filled,
            "Slot should be marked filled after explore"
        );
    }

    #[test]
    fn explores_available_from_row1_tiles_after_initial_placement() {
        // Simulate what the RL env sees: create_solo_game + place_initial_tiles.
        // Verify that explore actions ARE available from row 1 tile edges.
        let mut state = create_solo_game(42, Hero::Arythea);
        crate::setup::place_initial_tiles(&mut state);
        state.round_phase = RoundPhase::PlayerTurns;
        state.players[0].move_points = 10;

        // Check all hexes across both row 1 tiles for explore availability
        let all_row1_hexes: [(i32, i32); 14] = [
            // NE tile (center 1,-3)
            (1, -3), (2, -4), (2, -3), (1, -2), (0, -2), (0, -3), (1, -4),
            // E tile (center 3,-2)
            (3, -2), (4, -3), (4, -2), (3, -1), (2, -1), (2, -2), (3, -3),
        ];

        let mut total_explore_positions = 0;
        for (q, r) in all_row1_hexes {
            state.players[0].position = Some(HexCoord::new(q, r));
            let undo = crate::undo::UndoStack::new();
            let legal = crate::legal_actions::enumerate_legal_actions_with_undo(&state, 0, &undo);
            let has_explore = legal.actions.iter()
                .any(|a| matches!(a, mk_types::legal_action::LegalAction::Explore { .. }));
            if has_explore {
                total_explore_positions += 1;
            }
        }
        // 6 hexes should have explore actions: NE tile (2,-4), (2,-3), (1,-4)
        // and E tile (4,-3), (4,-2), (3,-3)
        assert_eq!(
            total_explore_positions, 6,
            "6 hexes on row 1 tiles should have explore actions"
        );
    }

    #[test]
    fn issue_1210_terrain_and_explore_modifiers_scoped_to_owner() {
        let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        state.round_phase = RoundPhase::PlayerTurns;
        state.time_of_day = TimeOfDay::Day;

        let forest_coord = HexCoord::new(1, 0);
        state.map.hexes.insert(
            forest_coord.key(),
            HexState {
                coord: forest_coord,
                terrain: Terrain::Forest,
                tile_id: TileId::StartingA,
                site: None,
                rampaging_enemies: ArrayVec::new(),
                enemies: ArrayVec::new(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );

        let p0_id = state.players[0].id.clone();
        // Add SelfScope modifiers owned by player 0:
        // 1) TerrainCost -2 on Forest
        // 2) ExploreCostReduction -1
        // 3) TerrainProhibition on Plains
        state.active_modifiers.push(mk_types::modifier::ActiveModifier {
            id: mk_types::ids::ModifierId::from("m_forest"),
            source: mk_types::modifier::ModifierSource::Card {
                card_id: CardId::from("pathfinding"),
                player_id: p0_id.clone(),
            },
            duration: mk_types::modifier::ModifierDuration::Turn,
            scope: mk_types::modifier::ModifierScope::SelfScope,
            effect: mk_types::modifier::ModifierEffect::TerrainCost {
                terrain: mk_types::modifier::TerrainOrAll::Specific(Terrain::Forest),
                amount: -2,
                minimum: 1,
                replace_cost: None,
                coordinate: None,
            },
            created_at_round: 1,
            created_by_player_id: p0_id.clone(),
        });
        state.active_modifiers.push(mk_types::modifier::ActiveModifier {
            id: mk_types::ids::ModifierId::from("m_explore"),
            source: mk_types::modifier::ModifierSource::Card {
                card_id: CardId::from("pathfinding"),
                player_id: p0_id.clone(),
            },
            duration: mk_types::modifier::ModifierDuration::Turn,
            scope: mk_types::modifier::ModifierScope::SelfScope,
            effect: mk_types::modifier::ModifierEffect::ExploreCostReduction { amount: 1 },
            created_at_round: 1,
            created_by_player_id: p0_id.clone(),
        });

        // Player 0 gets forest reduction (3 -> 1)
        let p0_entry = evaluate_move_entry(&state, 0, forest_coord);
        assert_eq!(p0_entry.cost, Some(1));

        // Player 1 must NOT receive player 0's SelfScope forest reduction (stays 3)
        let p1_entry = evaluate_move_entry(&state, 1, forest_coord);
        assert_eq!(
            p1_entry.cost,
            Some(3),
            "Player 0's SelfScope TerrainCost modifier must not leak to Player 1"
        );
    }

    #[test]
    fn issue_1210_dual_provocation_enters_combat_with_all_provoked_hexes() {
        let mut state = create_solo_game(42, Hero::Arythea);
        state.round_phase = RoundPhase::PlayerTurns;
        state.time_of_day = TimeOfDay::Day;

        // Player moves from (0,0) -> (1,0).
        // Common neighbors of (0,0) and (1,0) are (1,-1) and (0,1).
        let from = HexCoord::new(0, 0);
        let to = HexCoord::new(1, 0);
        let ramp1 = HexCoord::new(1, -1);
        let ramp2 = HexCoord::new(0, 1);

        for coord in [from, to] {
            state.map.hexes.insert(
                coord.key(),
                HexState {
                    coord,
                    terrain: Terrain::Plains,
                    tile_id: TileId::StartingA,
                    site: None,
                    rampaging_enemies: ArrayVec::new(),
                    enemies: ArrayVec::new(),
                    ruins_token: None,
                    shield_tokens: Vec::new(),
                },
            );
        }

        for (coord, token) in [
            (ramp1, format_enemy_token_id(ENEMY_PROWLERS, 1)),
            (ramp2, format_enemy_token_id(ENEMY_DIGGERS, 1)),
        ] {
            let mut ramp = ArrayVec::new();
            ramp.push(RampagingEnemyType::OrcMarauder);
            let mut enemies = ArrayVec::new();
            enemies.push(HexEnemy {
                token_id: EnemyTokenId::from(token),
                color: EnemyColor::Green,
                is_revealed: true,
            });
            state.map.hexes.insert(
                coord.key(),
                HexState {
                    coord,
                    terrain: Terrain::Plains,
                    tile_id: TileId::StartingA,
                    site: None,
                    rampaging_enemies: ramp,
                    enemies,
                    ruins_token: None,
                    shield_tokens: Vec::new(),
                },
            );
        }

        state.players[0].position = Some(from);
        state.players[0].move_points = 5;

        execute_move(&mut state, 0, to).unwrap();
        let combat = state.combat.as_mut().expect("Should enter combat");
        assert_eq!(
            combat.enemies.len(),
            2,
            "Dual provocation must include enemies from BOTH provoked hexes"
        );
        // Defeat both enemies and end combat — BOTH provoked hexes must be cleared!
        for enemy in &mut combat.enemies {
            enemy.is_defeated = true;
        }
        combat.phase = CombatPhase::Attack;
        let rep_before = state.players[0].reputation;
        let epoch = state.action_epoch;
        let mut undo = crate::undo::UndoStack::new();
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &mk_types::legal_action::LegalAction::EndCombatPhase,
            epoch,
        )
        .unwrap();
        assert!(state.combat.is_none(), "Combat should have ended");
        assert!(
            state.map.hexes.get(&ramp1.key()).unwrap().enemies.is_empty(),
            "First provoked hex enemy token must be removed on defeat"
        );
        assert!(
            state.map.hexes.get(&ramp2.key()).unwrap().enemies.is_empty(),
            "Second provoked hex enemy token must be removed on defeat"
        );
        assert!(
            state.map.hexes.get(&ramp1.key()).unwrap().rampaging_enemies.is_empty()
                && state.map.hexes.get(&ramp2.key()).unwrap().rampaging_enemies.is_empty(),
            "Both provoked hex rampaging slots must be cleared"
        );
        assert_eq!(
            state.players[0].reputation,
            rep_before + 2,
            "Defeating both provoked Marauding Orcs should grant +2 reputation"
        );
    }

    // ===========================================================================
    // Ambush (2-space attack range) tests (#514)
    // ===========================================================================

    fn insert_test_hex(state: &mut GameState, coord: HexCoord, terrain: Terrain) {
        state.map.hexes.insert(
            coord.key(),
            HexState {
                coord,
                terrain,
                tile_id: TileId::StartingA,
                site: None,
                rampaging_enemies: ArrayVec::new(),
                enemies: ArrayVec::new(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
    }

    pub(crate) fn place_test_rampaging(
        state: &mut GameState,
        coord: HexCoord,
        enemy_id: &str,
        counter: u32,
    ) {
        insert_test_hex(state, coord, Terrain::Plains);
        let hex = state.map.hexes.get_mut(&coord.key()).unwrap();
        hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(enemy_id, counter)),
            color: EnemyColor::Green,
            is_revealed: true,
        });
    }

    pub(crate) fn grant_ambush_modifier(
        state: &mut GameState,
        scope: mk_types::modifier::ModifierScope,
    ) {
        use mk_types::modifier::*;
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("test_ambush"),
            source: ModifierSource::Card {
                card_id: CardId::from("test_card"),
                player_id: state.players[0].id.clone(),
            },
            duration: ModifierDuration::Turn,
            scope,
            effect: ModifierEffect::GrantEnemyAbility {
                ability: EnemyAbilityType::Ambush,
            },
            created_at_round: 0,
            created_by_player_id: state.players[0].id.clone(),
        });
    }

    #[test]
    fn ambush_d2_to_d2_clear_plains_provokes_only_when_ambush() {
        let mut state = setup_game_with_move_points(10);
        let from = HexCoord::new(0, 1);
        let to = HexCoord::new(0, 0);
        let mid = HexCoord::new(1, 0);
        let enemy = HexCoord::new(2, 0);

        for coord in [from, to, mid] {
            insert_test_hex(&mut state, coord, Terrain::Plains);
        }
        place_test_rampaging(&mut state, enemy, ENEMY_PROWLERS, 1);

        assert_eq!(from.distance(enemy), 2);
        assert_eq!(to.distance(enemy), 2);

        // Non-Ambush enemy does NOT provoke at d=2 -> d=2.
        assert!(
            find_provoked_rampaging_enemies(&state, 0, from, to).is_empty(),
            "Non-Ambush rampaging enemy must not provoke from distance 2"
        );

        // Ambush enemy provokes via clear revealed Plains at mid=(1,0).
        grant_ambush_modifier(&mut state, mk_types::modifier::ModifierScope::AllEnemies);
        let provoked = find_provoked_rampaging_enemies(&state, 0, from, to);
        assert_eq!(provoked, vec![enemy]);
    }

    #[test]
    fn ambush_d1_to_d2_and_d2_to_d1_provoke() {
        let mut state = setup_game_with_move_points(10);
        let enemy = HexCoord::new(2, 0);
        let mid_plains = HexCoord::new(1, 0);
        let to_d2 = HexCoord::new(0, 0);
        let from_d2 = HexCoord::new(0, 1);
        let to_d1 = HexCoord::new(1, 1);

        for coord in [mid_plains, to_d2, from_d2, to_d1] {
            insert_test_hex(&mut state, coord, Terrain::Plains);
        }
        place_test_rampaging(&mut state, enemy, ENEMY_PROWLERS, 1);
        grant_ambush_modifier(&mut state, mk_types::modifier::ModifierScope::AllEnemies);

        // Moving d=1 -> d=2: from=(1,0) is itself the clear revealed Plains between enemy and to=(0,0).
        assert_eq!(mid_plains.distance(enemy), 1);
        assert_eq!(to_d2.distance(enemy), 2);
        assert_eq!(
            find_provoked_rampaging_enemies(&state, 0, mid_plains, to_d2),
            vec![enemy]
        );

        // Moving d=2 -> d=1: provokes even when the other common neighbor (1,0) is Mountain,
        // because destination (1,1) is directly adjacent to enemy.
        state.map.hexes.get_mut(&mid_plains.key()).unwrap().terrain = Terrain::Mountain;
        assert_eq!(from_d2.distance(enemy), 2);
        assert_eq!(to_d1.distance(enemy), 1);
        assert_eq!(
            find_provoked_rampaging_enemies(&state, 0, from_d2, to_d1),
            vec![enemy]
        );
    }

    #[test]
    fn ambush_d3_to_d2_d2_to_d3_and_same_hex_do_not_provoke() {
        let mut state = setup_game_with_move_points(10);
        let d3 = HexCoord::new(0, 0);
        let d2 = HexCoord::new(1, 0);
        let mid = HexCoord::new(2, 0);
        let enemy = HexCoord::new(3, 0);

        for coord in [d3, d2, mid] {
            insert_test_hex(&mut state, coord, Terrain::Plains);
        }
        place_test_rampaging(&mut state, enemy, ENEMY_PROWLERS, 1);
        grant_ambush_modifier(&mut state, mk_types::modifier::ModifierScope::AllEnemies);

        assert_eq!(d3.distance(enemy), 3);
        assert_eq!(d2.distance(enemy), 2);

        assert!(
            find_provoked_rampaging_enemies(&state, 0, d3, d2).is_empty(),
            "Moving d=3 -> d=2 must not provoke Ambush"
        );
        assert!(
            find_provoked_rampaging_enemies(&state, 0, d2, d3).is_empty(),
            "Moving d=2 -> d=3 must not provoke Ambush"
        );
        assert!(
            find_provoked_rampaging_enemies(&state, 0, d2, d2).is_empty(),
            "No-op move (from == to) must not provoke"
        );
    }

    #[test]
    fn ambush_blocked_by_mountain_lake_ocean_or_unrevealed_intervening_hex() {
        let mut state = setup_game_with_move_points(10);
        let from = HexCoord::new(0, 1);
        let to = HexCoord::new(0, 0);
        let mid = HexCoord::new(1, 0);
        let enemy = HexCoord::new(2, 0);

        insert_test_hex(&mut state, from, Terrain::Plains);
        insert_test_hex(&mut state, to, Terrain::Plains);
        place_test_rampaging(&mut state, enemy, ENEMY_PROWLERS, 1);
        grant_ambush_modifier(&mut state, mk_types::modifier::ModifierScope::AllEnemies);

        for blocking_terrain in [Terrain::Mountain, Terrain::Lake, Terrain::Ocean] {
            insert_test_hex(&mut state, mid, blocking_terrain);
            assert!(
                find_provoked_rampaging_enemies(&state, 0, from, to).is_empty(),
                "Ambush must be blocked when single intervening hex is {:?}",
                blocking_terrain
            );
        }

        // Unrevealed intervening hex (absent from state.map.hexes) also blocks Ambush.
        state.map.hexes.remove(&mid.key());
        assert!(
            find_provoked_rampaging_enemies(&state, 0, from, to).is_empty(),
            "Ambush must be blocked when single intervening hex is unrevealed"
        );

        // Even when enemy has other revealed Plains neighbors that are NOT adjacent to `to`,
        // Ambush must remain blocked when every common neighbor of `enemy` and `to` is blocked.
        insert_test_hex(&mut state, HexCoord::new(1, 1), Terrain::Plains);
        insert_test_hex(&mut state, HexCoord::new(3, 0), Terrain::Plains);
        insert_test_hex(&mut state, mid, Terrain::Mountain);
        assert!(
            find_provoked_rampaging_enemies(&state, 0, from, to).is_empty(),
            "Non-common Plains neighbors of enemy must not satisfy Ambush route"
        );
    }

    #[test]
    fn ambush_diagonal_d2_falls_back_to_second_clear_mid() {
        let mut state = setup_game_with_move_points(10);
        let from = HexCoord::new(0, 0);
        let to = HexCoord::new(0, 1);
        let mid_a = HexCoord::new(1, 0);
        let mid_b = HexCoord::new(1, 1);
        let enemy = HexCoord::new(2, 0);

        insert_test_hex(&mut state, from, Terrain::Plains);
        insert_test_hex(&mut state, to, Terrain::Plains);
        insert_test_hex(&mut state, mid_b, Terrain::Plains);
        place_test_rampaging(&mut state, enemy, ENEMY_PROWLERS, 1);
        grant_ambush_modifier(&mut state, mk_types::modifier::ModifierScope::AllEnemies);

        assert_eq!(enemy.distance(to), 2);

        // mid_a blocked by Mountain, Lake, or unrevealed -> mid_b is clear Plains -> provokes.
        for blocking_terrain in [Terrain::Mountain, Terrain::Lake] {
            insert_test_hex(&mut state, mid_a, blocking_terrain);
            assert_eq!(
                find_provoked_rampaging_enemies(&state, 0, from, to),
                vec![enemy],
                "Diagonal Ambush must fall back to clear mid_b when mid_a is {:?}",
                blocking_terrain
            );
        }
        state.map.hexes.remove(&mid_a.key());
        assert_eq!(
            find_provoked_rampaging_enemies(&state, 0, from, to),
            vec![enemy],
            "Diagonal Ambush must fall back to clear mid_b when mid_a is unrevealed"
        );

        // Both mid_a and mid_b blocked -> does NOT provoke.
        insert_test_hex(&mut state, mid_a, Terrain::Mountain);
        insert_test_hex(&mut state, mid_b, Terrain::Lake);
        assert!(
            find_provoked_rampaging_enemies(&state, 0, from, to).is_empty(),
            "Diagonal Ambush must not provoke when both common neighbors are blocked"
        );
    }

    #[test]
    fn ambush_suppressed_by_ignore_rampaging_provoke() {
        let mut state = setup_game_with_move_points(10);
        let from = HexCoord::new(0, 1);
        let to = HexCoord::new(0, 0);
        let mid = HexCoord::new(1, 0);
        let enemy = HexCoord::new(2, 0);

        for coord in [from, to, mid] {
            insert_test_hex(&mut state, coord, Terrain::Plains);
        }
        place_test_rampaging(&mut state, enemy, ENEMY_PROWLERS, 1);
        grant_ambush_modifier(&mut state, mk_types::modifier::ModifierScope::AllEnemies);
        add_rule_override(
            &mut state,
            mk_types::modifier::RuleOverride::IgnoreRampagingProvoke,
        );

        assert!(
            find_provoked_rampaging_enemies(&state, 0, from, to).is_empty(),
            "IgnoreRampagingProvoke must suppress Ambush provocation"
        );
    }

    #[test]
    fn ambush_execute_move_enters_combat_and_zeroes_move_points() {
        let mut state = setup_game_with_move_points(10);
        let from = HexCoord::new(0, 1);
        let to = HexCoord::new(0, 0);
        let mid = HexCoord::new(1, 0);
        let enemy = HexCoord::new(2, 0);

        for coord in [from, to, mid] {
            insert_test_hex(&mut state, coord, Terrain::Plains);
        }
        place_test_rampaging(&mut state, enemy, ENEMY_PROWLERS, 1);
        grant_ambush_modifier(&mut state, mk_types::modifier::ModifierScope::AllEnemies);
        state.players[0].position = Some(from);

        let result = execute_move(&mut state, 0, to).unwrap();
        assert!(!result.assault);
        assert_eq!(
            result.provocation.as_ref().map(|p| p.provoked_hexes.as_slice()),
            Some([enemy].as_slice())
        );
        assert_eq!(state.players[0].move_points, 0);
        let combat = state.combat.as_ref().expect("Ambush must enter combat");
        assert_eq!(combat.enemies.len(), 1);
    }

    #[test]
    fn ambush_execute_move_merges_with_fortified_assault() {
        let mut state = setup_game_with_move_points(10);
        let from = HexCoord::new(0, 1);
        let to = HexCoord::new(0, 0);
        let mid = HexCoord::new(1, 0);
        let enemy = HexCoord::new(2, 0);

        for coord in [from, to, mid] {
            insert_test_hex(&mut state, coord, Terrain::Plains);
        }
        place_keep_at(&mut state, to);
        place_test_rampaging(&mut state, enemy, ENEMY_PROWLERS, 1);
        grant_ambush_modifier(&mut state, mk_types::modifier::ModifierScope::AllEnemies);
        state.players[0].position = Some(from);

        let result = execute_move(&mut state, 0, to).unwrap();
        assert!(result.assault);
        assert_eq!(
            result.provocation.as_ref().map(|p| p.provoked_hexes.as_slice()),
            Some([enemy].as_slice())
        );
        assert_eq!(state.players[0].move_points, 0);
        let combat = state.combat.as_ref().expect("Assault + Ambush must enter combat");
        assert_eq!(combat.enemies.len(), 2);
        assert!(combat.enemies[0].is_required_for_conquest);
        assert!(!combat.enemies[1].is_required_for_conquest);
    }

    #[test]
    fn ambush_suppressed_by_ability_nullifier() {
        use mk_types::modifier::*;
        let mut state = setup_game_with_move_points(10);
        let from = HexCoord::new(0, 1);
        let to = HexCoord::new(0, 0);
        let mid = HexCoord::new(1, 0);
        let enemy = HexCoord::new(2, 0);

        for coord in [from, to, mid] {
            insert_test_hex(&mut state, coord, Terrain::Plains);
        }
        place_test_rampaging(&mut state, enemy, ENEMY_PROWLERS, 1);
        grant_ambush_modifier(&mut state, ModifierScope::AllEnemies);
        assert_eq!(find_provoked_rampaging_enemies(&state, 0, from, to), vec![enemy]);

        let token_id = state.map.hexes.get(&enemy.key()).unwrap().enemies[0]
            .token_id
            .as_str()
            .to_string();
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("test_nullify_ambush"),
            source: ModifierSource::Card {
                card_id: CardId::from("test_card"),
                player_id: state.players[0].id.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::OneEnemy { enemy_id: token_id },
            effect: ModifierEffect::AbilityNullifier {
                ability: Some(EnemyAbilityType::Ambush),
                ignore_arcane_immunity: false,
            },
            created_at_round: 0,
            created_by_player_id: state.players[0].id.clone(),
        });
        assert!(
            find_provoked_rampaging_enemies(&state, 0, from, to).is_empty(),
            "AbilityNullifier for Ambush must prevent Ambush provocation"
        );
    }

    #[test]
    fn ambush_one_enemy_scope_grants_only_target_and_pass1_before_pass2_order() {
        let mut state = setup_game_with_move_points(10);
        let from = HexCoord::new(0, 0);
        let to = HexCoord::new(1, 0);
        let skirt_hex = HexCoord::new(1, -1);
        let ambush_hex = HexCoord::new(2, 0);
        let other_d2_hex = HexCoord::new(0, 2);
        let other_mid = HexCoord::new(0, 1);

        for coord in [from, to, other_mid] {
            insert_test_hex(&mut state, coord, Terrain::Plains);
        }
        place_test_rampaging(&mut state, skirt_hex, ENEMY_PROWLERS, 1);
        place_test_rampaging(&mut state, ambush_hex, ENEMY_DIGGERS, 1);
        place_test_rampaging(&mut state, other_d2_hex, ENEMY_PROWLERS, 2);

        assert_eq!(from.distance(other_d2_hex), 2);
        assert_eq!(to.distance(other_d2_hex), 2);

        let skirt_hex_state = state.map.hexes.get(&skirt_hex.key()).unwrap();
        let ambush_hex_state = state.map.hexes.get(&ambush_hex.key()).unwrap();
        let other_hex_state = state.map.hexes.get(&other_d2_hex.key()).unwrap();
        let skirt_enemy = skirt_hex_state.enemies[0].clone();
        let ambush_enemy = ambush_hex_state.enemies[0].clone();
        let other_enemy = other_hex_state.enemies[0].clone();

        // Without any modifier, hex_enemy_has_ambush returns false and only Pass 1 triggers.
        assert!(!hex_enemy_has_ambush(&state, skirt_hex_state, &skirt_enemy));
        assert!(!hex_enemy_has_ambush(&state, ambush_hex_state, &ambush_enemy));
        assert_eq!(
            find_provoked_rampaging_enemies(&state, 0, from, to),
            vec![skirt_hex]
        );

        // ModifierScope::OneEnemy grants Ambush only to `ambush_enemy` (not `other_enemy`).
        grant_ambush_modifier(
            &mut state,
            mk_types::modifier::ModifierScope::OneEnemy {
                enemy_id: ambush_enemy.token_id.as_str().to_string(),
            },
        );
        let skirt_hex_state = state.map.hexes.get(&skirt_hex.key()).unwrap();
        let ambush_hex_state = state.map.hexes.get(&ambush_hex.key()).unwrap();
        let other_hex_state = state.map.hexes.get(&other_d2_hex.key()).unwrap();
        assert!(hex_enemy_has_ambush(&state, ambush_hex_state, &ambush_enemy));
        assert!(!hex_enemy_has_ambush(&state, other_hex_state, &other_enemy));
        assert!(!hex_enemy_has_ambush(&state, skirt_hex_state, &skirt_enemy));

        // Pass 1 (skirt_hex) must appear before Pass 2 (ambush_hex), and non-Ambush
        // other_d2_hex (d=2 from both from and to, with clear Plains mid) must NOT provoke.
        assert_eq!(
            find_provoked_rampaging_enemies(&state, 0, from, to),
            vec![skirt_hex, ambush_hex]
        );

        // Confirm other_d2_hex DOES provoke once AllEnemies grants Ambush to it too.
        grant_ambush_modifier(&mut state, mk_types::modifier::ModifierScope::AllEnemies);
        assert_eq!(
            find_provoked_rampaging_enemies(&state, 0, from, to),
            vec![skirt_hex, ambush_hex, other_d2_hex]
        );
    }

    #[test]
    fn ambush_variant_grants_ambush_except_starting_tiles_and_non_rampaging() {
        let mut state = setup_game_with_move_points(10);
        state.scenario_config.ambush_variant = true;

        let from = HexCoord::new(0, 1);
        let to = HexCoord::new(0, 0);
        let mid = HexCoord::new(1, 0);
        let enemy_coord = HexCoord::new(2, 0);
        for coord in [from, to, mid] {
            insert_test_hex(&mut state, coord, Terrain::Plains);
        }

        // Countryside rampaging enemy gains Ambush and provokes at distance 2.
        place_test_rampaging(&mut state, enemy_coord, ENEMY_PROWLERS, 1);
        state
            .map
            .hexes
            .get_mut(&enemy_coord.key())
            .unwrap()
            .tile_id = TileId::Countryside1;
        assert_eq!(
            find_provoked_rampaging_enemies(&state, 0, from, to),
            vec![enemy_coord]
        );

        // Starting tiles (StartingA and StartingB) are excluded from Ambush Variant.
        for starting_tile in [TileId::StartingA, TileId::StartingB] {
            state
                .map
                .hexes
                .get_mut(&enemy_coord.key())
                .unwrap()
                .tile_id = starting_tile;
            let hex = state.map.hexes.get(&enemy_coord.key()).unwrap();
            assert!(
                !hex_enemy_has_ambush(&state, hex, &hex.enemies[0]),
                "{starting_tile:?} rampaging enemy must not gain variant Ambush"
            );
            assert!(
                find_provoked_rampaging_enemies(&state, 0, from, to).is_empty(),
                "{starting_tile:?} rampaging enemy must not provoke at distance 2"
            );
        }

        // Restore Countryside tile, confirm AbilityNullifier suppresses variant Ambush.
        state
            .map
            .hexes
            .get_mut(&enemy_coord.key())
            .unwrap()
            .tile_id = TileId::Countryside1;
        let token_id = state.map.hexes.get(&enemy_coord.key()).unwrap().enemies[0]
            .token_id
            .as_str()
            .to_string();
        state.active_modifiers.push(mk_types::modifier::ActiveModifier {
            id: ModifierId::from("test_nullify_variant_ambush"),
            source: mk_types::modifier::ModifierSource::Card {
                card_id: CardId::from("test_card"),
                player_id: state.players[0].id.clone(),
            },
            duration: mk_types::modifier::ModifierDuration::Turn,
            scope: mk_types::modifier::ModifierScope::OneEnemy { enemy_id: token_id },
            effect: mk_types::modifier::ModifierEffect::AbilityNullifier {
                ability: Some(EnemyAbilityType::Ambush),
                ignore_arcane_immunity: false,
            },
            created_at_round: 0,
            created_by_player_id: state.players[0].id.clone(),
        });
        assert!(find_provoked_rampaging_enemies(&state, 0, from, to).is_empty());
        state.active_modifiers.clear();

        // Non-rampaging site defenders (Keep, Dungeon, City) never gain Ambush.
        let defender_hex = state.map.hexes.get_mut(&enemy_coord.key()).unwrap();
        defender_hex.rampaging_enemies.clear();
        defender_hex.site = Some(Site {
            site_type: SiteType::Keep,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });
        let defender_hex = state.map.hexes.get(&enemy_coord.key()).unwrap();
        assert!(!hex_enemy_has_ambush(&state, defender_hex, &defender_hex.enemies[0]));
        assert!(find_provoked_rampaging_enemies(&state, 0, from, to).is_empty());

        // Restore rampaging flag and verify IgnoreRampagingProvoke suppresses variant Ambush.
        state
            .map
            .hexes
            .get_mut(&enemy_coord.key())
            .unwrap()
            .rampaging_enemies
            .push(RampagingEnemyType::OrcMarauder);
        add_rule_override(
            &mut state,
            mk_types::modifier::RuleOverride::IgnoreRampagingProvoke,
        );
        assert!(find_provoked_rampaging_enemies(&state, 0, from, to).is_empty());
        state.active_modifiers.clear();

        // ChallengeRampaging remains strictly distance-1 even with ambush_variant = true.
        state.players[0].position = Some(to);
        let legal = crate::legal_actions::enumerate_legal_actions(&state, 0);
        assert!(
            !legal
                .actions
                .iter()
                .any(|a| matches!(a, mk_types::legal_action::LegalAction::ChallengeRampaging { .. })),
            "ChallengeRampaging must remain distance-1 only under Ambush Variant"
        );
    }

    #[test]
    fn ambush_variant_applies_to_newly_explored_tiles() {
        let mut state = setup_game_with_move_points(10);
        state.scenario_config.ambush_variant = true;
        move_to_east_edge(&mut state);
        state.map.tile_deck.countryside = vec![TileId::Countryside2];

        let target_center = HexCoord::new(3, -2);
        execute_explore(&mut state, 0, target_center).unwrap();

        let mut checked = 0usize;
        for hex in state.map.hexes.values() {
            if hex.tile_id == TileId::Countryside2
                && !hex.rampaging_enemies.is_empty()
                && !hex.enemies.is_empty()
            {
                checked += 1;
                assert!(
                    hex_enemy_has_ambush(&state, hex, &hex.enemies[0]),
                    "newly explored tile rampaging enemy must immediately gain Ambush"
                );
            }
        }
        assert!(
            checked > 0,
            "Countryside2 should spawn at least one rampaging enemy to verify"
        );
    }

    #[test]
    fn ambush_variant_respects_walls_for_distance_1_and_distance_2() {
        let mut state = setup_game_with_move_points(10);
        state.scenario_config.ambush_variant = true;

        // Distance-1 Ambush (d=2 -> d=1): blocked by a wall between `to` and `enemy`.
        let from = HexCoord::new(0, 1);
        let to = HexCoord::new(0, 0);
        let enemy_d1 = HexCoord::new(1, -1);
        assert_eq!(from.distance(enemy_d1), 2);
        assert_eq!(to.distance(enemy_d1), 1);

        for coord in [from, to] {
            insert_test_hex(&mut state, coord, Terrain::Plains);
        }
        place_test_rampaging(&mut state, enemy_d1, ENEMY_PROWLERS, 1);
        state
            .map
            .hexes
            .get_mut(&enemy_d1.key())
            .unwrap()
            .tile_id = TileId::Countryside1;
        assert_eq!(
            find_provoked_rampaging_enemies(&state, 0, from, to),
            vec![enemy_d1]
        );

        let wall_d1 = HexEdge::new(to, enemy_d1);
        state.map.walls.insert(wall_d1);
        assert!(
            find_provoked_rampaging_enemies(&state, 0, from, to).is_empty(),
            "Wall between destination and distance-1 Ambush enemy must block provocation"
        );
        state.map.walls.remove(&wall_d1);
        state.map.hexes.remove(&enemy_d1.key());

        // Distance-2 Ambush (d=2 -> d=2 via single common neighbor `mid`): blocked by
        // a wall on either `(enemy, mid)` or `(mid, to)`.
        let mid = HexCoord::new(1, 0);
        let enemy_d2 = HexCoord::new(2, 0);
        assert_eq!(from.distance(enemy_d2), 2);
        assert_eq!(to.distance(enemy_d2), 2);

        insert_test_hex(&mut state, mid, Terrain::Plains);
        place_test_rampaging(&mut state, enemy_d2, ENEMY_PROWLERS, 1);
        state
            .map
            .hexes
            .get_mut(&enemy_d2.key())
            .unwrap()
            .tile_id = TileId::Countryside1;
        assert_eq!(
            find_provoked_rampaging_enemies(&state, 0, from, to),
            vec![enemy_d2]
        );

        let wall_enemy_mid = HexEdge::new(enemy_d2, mid);
        state.map.walls.insert(wall_enemy_mid);
        assert!(
            find_provoked_rampaging_enemies(&state, 0, from, to).is_empty(),
            "Wall between distance-2 Ambush enemy and mid hex must block provocation"
        );
        state.map.walls.remove(&wall_enemy_mid);

        let wall_mid_to = HexEdge::new(mid, to);
        state.map.walls.insert(wall_mid_to);
        assert!(
            find_provoked_rampaging_enemies(&state, 0, from, to).is_empty(),
            "Wall between mid hex and destination must block distance-2 Ambush provocation"
        );
    }

    #[test]
    fn execute_explore_with_rotation_rotates_hexes_cities_enemies_and_ruins() {
        let target_center = HexCoord::new(3, -2);
        // Independent world coords around (3,-2) in clockwise [NE, E, SE, SW, W, NW] order.
        let world_ring = [
            HexCoord::new(4, -3), // NE
            HexCoord::new(4, -2), // E
            HexCoord::new(3, -1), // SE
            HexCoord::new(2, -1), // SW
            HexCoord::new(2, -2), // W
            HexCoord::new(3, -3), // NW
        ];

        for raw_rotation in [1u8, 2, 3, 4, 5, 7] {
            let expected_rotation = raw_rotation % 6;
            let mut state = setup_game_with_move_points(10);
            move_to_east_edge(&mut state);
            state.map.tile_deck.countryside.clear();
            state.map.tile_deck.core = vec![TileId::Core8RedCity];

            let placed_id =
                execute_explore_with_rotation(&mut state, 0, target_center, raw_rotation).unwrap();
            assert_eq!(placed_id, TileId::Core8RedCity);

            let placement = state.map.tiles.last().unwrap();
            assert_eq!(placement.tile_id, TileId::Core8RedCity);
            assert_eq!(placement.center_coord, target_center);
            assert_eq!(placement.rotation, expected_rotation);

            // Center hex (Red City on Wasteland) stays fixed at (3,-2).
            let center_hex = state.map.hexes.get(&target_center.key()).unwrap();
            assert_eq!(center_hex.coord, target_center);
            assert_eq!(center_hex.terrain, Terrain::Wasteland);
            assert_eq!(
                center_hex.site.as_ref().map(|s| s.site_type),
                Some(SiteType::City)
            );
            assert_eq!(
                state.cities.get(&target_center.key()).map(|c| c.color),
                Some(BasicManaColor::Red),
                "city must be registered at center coord for rotation {expected_rotation}"
            );

            // Core8RedCity outer hexes in unrotated [NE, E, SE, SW, W, NW] order:
            //   0 (NE): Hills + Red Mine
            //   1 (E):  Desert
            //   2 (SE): Desert + Draconum
            //   3 (SW): Wasteland
            //   4 (W):  Wasteland + Draconum
            //   5 (NW): Desert + AncientRuins
            let rot = expected_rotation as usize;

            let mine_coord = world_ring[rot % 6];
            let mine_hex = state.map.hexes.get(&mine_coord.key()).unwrap();
            assert_eq!(mine_hex.terrain, Terrain::Hills);
            assert_eq!(
                mine_hex.site.as_ref().map(|s| s.site_type),
                Some(SiteType::Mine)
            );
            assert_eq!(
                mine_hex.site.as_ref().and_then(|s| s.mine_color),
                Some(BasicManaColor::Red)
            );

            let desert_e_coord = world_ring[(1 + rot) % 6];
            let desert_e_hex = state.map.hexes.get(&desert_e_coord.key()).unwrap();
            assert_eq!(desert_e_hex.terrain, Terrain::Desert);
            assert!(desert_e_hex.site.is_none());
            assert!(desert_e_hex.enemies.is_empty());

            let draconum_se_coord = world_ring[(2 + rot) % 6];
            let draconum_se_hex = state.map.hexes.get(&draconum_se_coord.key()).unwrap();
            assert_eq!(draconum_se_hex.terrain, Terrain::Desert);
            assert_eq!(
                draconum_se_hex.rampaging_enemies.as_slice(),
                &[RampagingEnemyType::Draconum]
            );
            assert_eq!(draconum_se_hex.enemies.len(), 1);

            let wasteland_sw_coord = world_ring[(3 + rot) % 6];
            let wasteland_sw_hex = state.map.hexes.get(&wasteland_sw_coord.key()).unwrap();
            assert_eq!(wasteland_sw_hex.terrain, Terrain::Wasteland);
            assert!(wasteland_sw_hex.enemies.is_empty());

            let draconum_w_coord = world_ring[(4 + rot) % 6];
            let draconum_w_hex = state.map.hexes.get(&draconum_w_coord.key()).unwrap();
            assert_eq!(draconum_w_hex.terrain, Terrain::Wasteland);
            assert_eq!(
                draconum_w_hex.rampaging_enemies.as_slice(),
                &[RampagingEnemyType::Draconum]
            );
            assert_eq!(draconum_w_hex.enemies.len(), 1);

            let ruins_coord = world_ring[(5 + rot) % 6];
            let ruins_hex = state.map.hexes.get(&ruins_coord.key()).unwrap();
            assert_eq!(ruins_hex.terrain, Terrain::Desert);
            assert_eq!(
                ruins_hex.site.as_ref().map(|s| s.site_type),
                Some(SiteType::AncientRuins)
            );
            assert!(
                ruins_hex.ruins_token.is_some(),
                "ruins token must land on rotated AncientRuins hex at rotation {expected_rotation}"
            );
        }
    }

    #[test]
    fn register_revealed_cities_rotates_off_center_city_coords() {
        let synthetic_city_tile = [mk_data::tiles::TileHex {
            local: HexCoord::new(1, -1), // NE offset
            terrain: Terrain::Plains,
            site_type: Some(SiteType::City),
            rampaging: &[],
            mine_color: None,
            deep_mine_colors: &[],
        }];
        let center = HexCoord::new(3, -2);
        let expected_coords = [
            (1u8, HexCoord::new(4, -2)), // NE -> E
            (2u8, HexCoord::new(3, -1)), // NE -> SE
            (3u8, HexCoord::new(2, -1)), // NE -> SW
            (4u8, HexCoord::new(2, -2)), // NE -> W
            (5u8, HexCoord::new(3, -3)), // NE -> NW
        ];

        for (rotation, expected_coord) in expected_coords {
            let mut state = setup_game_with_move_points(5);
            register_revealed_cities(
                &mut state,
                TileId::Core6BlueCity,
                center,
                &synthetic_city_tile,
                rotation,
            );

            assert!(
                state.cities.contains_key(&expected_coord.key()),
                "city must register at rotated coord {expected_coord:?} for rotation {rotation}"
            );
        }
    }

    #[test]
    fn standard_setup_and_explore_retain_zero_rotation() {
        let mut state = crate::setup::create_solo_game(42, Hero::Arythea);
        crate::setup::place_initial_tiles(&mut state);
        assert!(
            state.map.tiles.iter().all(|t| t.rotation == 0),
            "starting and initial tiles must retain rotation == 0"
        );

        state.players[0].move_points = 5;
        state.players[0].position = Some(HexCoord::new(2, -4));
        let target = HexCoord::new(4, -5);
        execute_explore(&mut state, 0, target).unwrap();
        assert!(
            state.map.tiles.iter().all(|t| t.rotation == 0),
            "standard execute_explore must place tiles with rotation == 0"
        );
    }

    #[test]
    fn has_wall_between_checks_adjacency_and_symmetry() {
        let mut map = MapState::default();
        let a = HexCoord::new(0, 0);
        let b = HexCoord::new(1, 0);
        let far = HexCoord::new(2, 0);

        map.walls.insert(HexEdge::new(b, a));
        assert!(has_wall_between(&map, a, b));
        assert!(has_wall_between(&map, b, a));
        assert!(!has_wall_between(&map, a, far));

        // Even if a non-adjacent edge were inserted directly, distance == 1 guard rejects it.
        map.walls.insert(HexEdge::new(a, far));
        assert!(!has_wall_between(&map, a, far));
    }

    #[test]
    fn evaluate_move_step_adds_wall_cost_after_discounts() {
        use mk_types::modifier::{
            ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
            RuleOverride, TerrainOrAll,
        };

        let mut state = setup_game_with_move_points(10);
        let from = HexCoord::new(0, 0);
        let to = HexCoord::new(1, 0);
        state.map.hexes.get_mut(&to.key()).unwrap().terrain = Terrain::Plains;
        state.map.walls.insert(HexEdge::new(from, to));

        // Base Plains cost is 2; wall adds +1 => 3.
        assert_eq!(evaluate_move_entry(&state, 0, to).cost, Some(2));
        assert_eq!(evaluate_move_step(&state, 0, from, to).cost, Some(3));

        // Terrain discount reduces Plains to minimum 1; wall +1 is applied AFTER discounts => 2.
        state.active_modifiers.push(ActiveModifier {
            id: mk_types::ids::ModifierId::from("test_discount"),
            source: ModifierSource::Card {
                card_id: mk_types::ids::CardId::from(mk_data::cards::CARD_SWIFTNESS),
                player_id: state.players[0].id.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::TerrainCost {
                terrain: TerrainOrAll::All,
                amount: -5,
                minimum: 1,
                replace_cost: None,
                coordinate: None,
            },
            created_at_round: 1,
            created_by_player_id: state.players[0].id.clone(),
        });
        assert_eq!(evaluate_move_entry(&state, 0, to).cost, Some(1));
        assert_eq!(evaluate_move_step(&state, 0, from, to).cost, Some(2));

        // SpaceBendingAdjacency bypasses the wall penalty.
        state.active_modifiers.push(ActiveModifier {
            id: mk_types::ids::ModifierId::from("test_space_bending"),
            source: ModifierSource::Card {
                card_id: mk_types::ids::CardId::from(mk_data::cards::CARD_SPACE_BENDING),
                player_id: state.players[0].id.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::RuleOverride {
                rule: RuleOverride::SpaceBendingAdjacency,
            },
            created_at_round: 1,
            created_by_player_id: state.players[0].id.clone(),
        });
        assert_eq!(evaluate_move_step(&state, 0, from, to).cost, Some(1));
    }

    #[test]
    fn enumerate_moves_and_execute_move_honor_walls() {
        let mut state = setup_game_with_move_points(3);
        let from = HexCoord::new(0, 0);
        let to = HexCoord::new(1, 0);
        state.players[0].position = Some(from);
        state.map.hexes.get_mut(&to.key()).unwrap().terrain = Terrain::Plains;
        state.map.walls.insert(HexEdge::new(from, to));

        let legal = crate::legal_actions::enumerate_legal_actions(&state, 0);
        assert!(
            legal.actions.contains(&mk_types::legal_action::LegalAction::Move {
                target: to,
                cost: 3,
            }),
            "Legal moves should reflect +1 wall cost (3 instead of 2)"
        );

        // With only 2 move points, stepping across the wall is neither legal nor executable.
        state.players[0].move_points = 2;
        let legal_insufficient = crate::legal_actions::enumerate_legal_actions(&state, 0);
        assert!(
            !legal_insufficient.actions.iter().any(|a| matches!(
                a,
                mk_types::legal_action::LegalAction::Move { target, .. } if *target == to
            )),
            "Move across wall should not be enumerated when move_points == 2"
        );
        assert!(matches!(
            execute_move(&mut state, 0, to),
            Err(MoveError::InsufficientMovePoints)
        ));
    }

    #[test]
    fn place_tile_on_map_populates_and_rotates_lost_legion_walls() {
        let center = HexCoord::new(3, -2);
        for tile_id in [
            TileId::Countryside12,
            TileId::Countryside13,
            TileId::Countryside14,
            TileId::Core9,
            TileId::Core10,
            TileId::CoreVolkare,
        ] {
            let tile_hexes = mk_data::tiles::get_tile_hexes(tile_id).unwrap();
            let expected_local = mk_data::tiles::get_tile_walls(tile_id);

            for rotation in 0..=5u8 {
                let mut map = MapState::default();
                place_tile_on_map(&mut map, tile_id, center, tile_hexes, rotation);

                assert_eq!(
                    map.walls.len(),
                    expected_local.len(),
                    "wall count mismatch for {tile_id:?} rotation {rotation}"
                );
                for &(local, dir) in expected_local {
                    let a = rotated_world_coord(center, local, rotation);
                    let b = rotated_world_coord(center, local.neighbor(dir), rotation);
                    assert!(
                        has_wall_between(&map, a, b),
                        "expected rotated wall between {a} and {b} for {tile_id:?} rot={rotation}"
                    );
                    assert!(
                        map.hexes.contains_key(&a.key()) && map.hexes.contains_key(&b.key()),
                        "wall endpoints must lie on placed tile hexes for {tile_id:?} rot={rotation}"
                    );
                }
            }
        }
    }

    #[test]
    fn place_faction_enemy_and_random_guard_full_and_missing_hex() {
        let mut state = setup_game_with_move_points(0);
        state.enemy_tokens = mk_data::enemy_piles::create_enemy_token_piles_with_options(
            &mut state.rng,
            true,
        );
        let coord = HexCoord::new(1, 0);
        let missing = HexCoord::new(99, 99);

        // Placement on a valid hex draws from the requested faction pile.
        let placed = place_faction_enemy_on_hex(
            &mut state,
            coord,
            EnemyColor::Green,
            Faction::Elementalist,
            true,
        )
        .expect("should place Elementalist green enemy");
        assert_eq!(
            mk_data::enemies::get_enemy(&mk_data::enemy_piles::enemy_id_from_token(&placed))
                .and_then(|d| d.faction),
            Some(Faction::Elementalist)
        );
        assert_eq!(
            state.enemy_tokens.faction_piles[&Faction::Elementalist].green_draw.len(),
            9
        );
        assert_eq!(state.enemy_tokens.green_draw.len(), 20);

        // Missing hex must not consume any token or RNG.
        let rng_before = state.rng.counter;
        assert!(place_faction_enemy_on_hex(
            &mut state,
            missing,
            EnemyColor::Green,
            Faction::DarkCrusaders,
            true,
        )
        .is_none());
        assert_eq!(state.rng.counter, rng_before);
        assert_eq!(
            state.enemy_tokens.faction_piles[&Faction::DarkCrusaders].green_draw.len(),
            10
        );

        // Fill hex to MAX_HEX_ENEMIES (16).
        {
            let hex = state.map.hexes.get_mut(&coord.key()).unwrap();
            while !hex.enemies.is_full() {
                hex.enemies.push(HexEnemy {
                    token_id: placed.clone(),
                    color: EnemyColor::Green,
                    is_revealed: true,
                });
            }
            assert_eq!(hex.enemies.len(), MAX_HEX_ENEMIES);
        }

        // Full hex: place_faction_enemy_on_hex draws nothing and consumes no RNG.
        let elem_len = state.enemy_tokens.faction_piles[&Faction::Elementalist].green_draw.len();
        let dc_len = state.enemy_tokens.faction_piles[&Faction::DarkCrusaders].green_draw.len();
        let rng_before = state.rng.counter;
        assert!(place_faction_enemy_on_hex(
            &mut state,
            coord,
            EnemyColor::Green,
            Faction::Elementalist,
            true,
        )
        .is_none());
        assert_eq!(state.rng.counter, rng_before);

        // Full hex: place_random_faction_enemy rolls the die but draws NO token.
        let draw = place_random_faction_enemy(&mut state, coord, EnemyColor::Green, true);
        assert_eq!(draw.faction, Faction::from_mana_die(draw.die_color));
        assert!(draw.token_id.is_none());
        assert_eq!(
            state.enemy_tokens.faction_piles[&Faction::Elementalist].green_draw.len(),
            elem_len
        );
        assert_eq!(
            state.enemy_tokens.faction_piles[&Faction::DarkCrusaders].green_draw.len(),
            dc_len
        );
    }

    fn create_test_state() -> GameState {
        create_solo_game(42, Hero::Arythea)
    }

    fn push_player_modifier(
        state: &mut GameState,
        effect: mk_types::modifier::ModifierEffect,
    ) {
        let player_id = state.players[0].id.clone();
        state.active_modifiers.push(mk_types::modifier::ActiveModifier {
            id: mk_types::ids::ModifierId::from(format!("test_mod_{}", state.active_modifiers.len())),
            source: mk_types::modifier::ModifierSource::Card {
                card_id: mk_types::ids::CardId::from(mk_data::cards::CARD_MARCH),
                player_id: player_id.clone(),
            },
            duration: mk_types::modifier::ModifierDuration::Turn,
            scope: mk_types::modifier::ModifierScope::SelfScope,
            effect,
            created_at_round: state.round,
            created_by_player_id: player_id,
        });
    }

    #[test]
    fn overlay_placement_validates_replaces_site_clears_encounters_and_roundtrips_undo() {
        let mut state = create_test_state();
        let mut undo = crate::undo::UndoStack::new();
        let unrevealed = HexCoord::new(99, 99);
        assert_eq!(
            place_overlay_tile(&mut state, OverlayTileType::Necropolis, unrevealed),
            Err(OverlayPlacementError::HexNotRevealed(unrevealed))
        );

        let coord = HexCoord::new(1, 0);
        let ruins_token_id = state.ruins_tokens.draw[0].clone();
        {
            let hex = state.map.hexes.get_mut(&coord.key()).unwrap();
            hex.site = Some(Site {
                site_type: SiteType::AncientRuins,
                owner: Some(state.players[0].id.clone()),
                is_conquered: true,
                is_burned: true,
                is_secret: false,
                city_color: Some(BasicManaColor::Blue),
                mine_color: Some(BasicManaColor::Red),
                deep_mine_colors: None,
            });
            hex.ruins_token = Some(RuinsToken {
                token_id: ruins_token_id,
                is_revealed: true,
            });
            hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
            hex.enemies.push(HexEnemy {
                token_id: mk_data::enemy_piles::format_enemy_token_id(mk_data::enemies::ENEMY_DIGGERS, 1).into(),
                color: EnemyColor::Green,
                is_revealed: true,
            });
            hex.shield_tokens.push(state.players[0].id.clone());
        }

        undo.save(&state);
        place_overlay_tile(&mut state, OverlayTileType::Necropolis, coord).unwrap();

        assert_eq!(
            get_overlay_at(&state, coord).map(|o| o.overlay_type),
            Some(OverlayTileType::Necropolis)
        );
        assert_eq!(get_effective_site_type(&state, coord), Some(SiteType::Necropolis));
        state.players[0].position = Some(coord);
        assert_eq!(player_site_type(&state, 0), Some(SiteType::Necropolis));

        let hex = state.map.hexes.get(&coord.key()).unwrap();
        let site = hex.site.as_ref().unwrap();
        assert_eq!(site.site_type, SiteType::Necropolis);
        assert!(site.owner.is_none());
        assert!(!site.is_conquered);
        assert!(!site.is_burned);
        assert!(site.city_color.is_none());
        assert!(site.mine_color.is_none());
        assert!(hex.ruins_token.is_none());
        assert!(hex.rampaging_enemies.is_empty());
        assert!(hex.enemies.is_empty());
        assert!(hex.shield_tokens.is_empty());

        // Second overlay on the same hex is rejected.
        assert_eq!(
            place_overlay_tile(&mut state, OverlayTileType::HiddenValley, coord),
            Err(OverlayPlacementError::AlreadyOccupied(coord))
        );

        // Undo snapshot restores the pre-overlay state cleanly.
        assert!(undo.restore_preserving_epoch(&mut state));
        assert!(get_overlay_at(&state, coord).is_none());
        assert_eq!(get_effective_site_type(&state, coord), Some(SiteType::AncientRuins));
        let restored = state.map.hexes.get(&coord.key()).unwrap();
        assert!(restored.ruins_token.is_some());
        assert_eq!(restored.rampaging_enemies.len(), 1);
        assert_eq!(restored.enemies.len(), 1);
        assert_eq!(restored.shield_tokens.len(), 1);
    }

    #[test]
    fn fixed_cost_overlay_overrides_terrain_blocks_specific_and_prohibition_but_keeps_all() {
        let mut state = create_test_state();
        let mountain_coord = HexCoord::new(1, 0);
        let lake_coord = HexCoord::new(0, 1);
        state.map.hexes.get_mut(&mountain_coord.key()).unwrap().terrain = Terrain::Mountain;
        state.map.hexes.get_mut(&lake_coord.key()).unwrap().terrain = Terrain::Lake;

        assert_eq!(get_effective_hex_move_cost(&state, 0, mountain_coord), None);
        assert_eq!(get_effective_hex_move_cost(&state, 0, lake_coord), None);

        place_overlay_tile(&mut state, OverlayTileType::Necropolis, mountain_coord).unwrap();
        place_overlay_tile(&mut state, OverlayTileType::HiddenValley, lake_coord).unwrap();

        // Day and night: both fixed-cost overlays are enterable for 2.
        state.time_of_day = TimeOfDay::Day;
        assert_eq!(get_effective_hex_move_cost(&state, 0, mountain_coord), Some(2));
        assert_eq!(evaluate_move_entry(&state, 0, mountain_coord).cost, Some(2));
        assert_eq!(get_effective_hex_move_cost(&state, 0, lake_coord), Some(2));
        state.time_of_day = TimeOfDay::Night;
        assert_eq!(get_effective_hex_move_cost(&state, 0, mountain_coord), Some(2));
        assert_eq!(get_effective_hex_move_cost(&state, 0, lake_coord), Some(2));

        // Terrain-specific modifiers and TerrainProhibition must NOT affect fixed-cost overlays.
        push_player_modifier(
            &mut state,
            mk_types::modifier::ModifierEffect::TerrainCost {
                terrain: mk_types::modifier::TerrainOrAll::Specific(Terrain::Mountain),
                amount: -2,
                minimum: 0,
                replace_cost: Some(0),
                coordinate: None,
            },
        );
        push_player_modifier(
            &mut state,
            mk_types::modifier::ModifierEffect::TerrainProhibition {
                prohibited_terrains: vec![Terrain::Mountain, Terrain::Hills],
            },
        );
        assert_eq!(get_effective_hex_move_cost(&state, 0, mountain_coord), Some(2));
        assert_eq!(evaluate_move_entry(&state, 0, mountain_coord).cost, Some(2));

        // TerrainOrAll::All modifiers (e.g., Weary +1, Wings of Night replace_cost: 1) MUST apply.
        push_player_modifier(
            &mut state,
            mk_types::modifier::ModifierEffect::TerrainCost {
                terrain: mk_types::modifier::TerrainOrAll::All,
                amount: 1,
                minimum: 0,
                replace_cost: None,
                coordinate: None,
            },
        );
        assert_eq!(get_effective_hex_move_cost(&state, 0, mountain_coord), Some(3));
        assert_eq!(evaluate_move_entry(&state, 0, mountain_coord).cost, Some(3));

        push_player_modifier(
            &mut state,
            mk_types::modifier::ModifierEffect::TerrainCost {
                terrain: mk_types::modifier::TerrainOrAll::All,
                amount: 0,
                minimum: 0,
                replace_cost: Some(1),
                coordinate: None,
            },
        );
        assert_eq!(get_effective_hex_move_cost(&state, 0, mountain_coord), Some(2)); // replace 1 + Weary 1
    }

    #[test]
    fn graveyard_overlay_inherits_terrain_costs_specific_modifiers_and_prohibition() {
        let mut state = create_test_state();
        let forest_coord = HexCoord::new(1, 0);
        let hills_coord = HexCoord::new(0, 1);
        state.map.hexes.get_mut(&forest_coord.key()).unwrap().terrain = Terrain::Forest;
        state.map.hexes.get_mut(&hills_coord.key()).unwrap().terrain = Terrain::Hills;

        place_overlay_tile(&mut state, OverlayTileType::Graveyard, forest_coord).unwrap();
        place_overlay_tile(&mut state, OverlayTileType::Graveyard, hills_coord).unwrap();

        // Day: Forest = 3, Hills = 3.
        state.time_of_day = TimeOfDay::Day;
        assert_eq!(get_effective_hex_move_cost(&state, 0, forest_coord), Some(3));
        assert_eq!(evaluate_move_entry(&state, 0, forest_coord).cost, Some(3));

        // Night: Forest = 5, Hills = 3.
        state.time_of_day = TimeOfDay::Night;
        assert_eq!(get_effective_hex_move_cost(&state, 0, forest_coord), Some(5));
        assert_eq!(get_effective_hex_move_cost(&state, 0, hills_coord), Some(3));

        // Specific Forest discount applies to Graveyard on Forest.
        push_player_modifier(
            &mut state,
            mk_types::modifier::ModifierEffect::TerrainCost {
                terrain: mk_types::modifier::TerrainOrAll::Specific(Terrain::Forest),
                amount: -2,
                minimum: 1,
                replace_cost: None,
                coordinate: None,
            },
        );
        assert_eq!(get_effective_hex_move_cost(&state, 0, forest_coord), Some(3));

        // Mist Form prohibiting Hills blocks Graveyard on Hills.
        push_player_modifier(
            &mut state,
            mk_types::modifier::ModifierEffect::TerrainProhibition {
                prohibited_terrains: vec![Terrain::Hills],
            },
        );
        assert_eq!(get_effective_hex_move_cost(&state, 0, hills_coord), None);
        assert_eq!(
            evaluate_move_entry(&state, 0, hills_coord).block_reason,
            Some(MoveBlockReason::Impassable)
        );
    }

    #[test]
    fn effective_hex_move_cost_returns_none_for_missing_hex() {
        let state = create_test_state();
        assert_eq!(
            get_effective_hex_move_cost(&state, 0, HexCoord::new(42, -42)),
            None
        );
    }

    #[test]
    fn random_cities_draws_all_four_distinct_colors_and_falls_back_on_fifth() {
        let mut config = mk_data::scenarios::full_conquest_4p();
        config.random_cities = true;
        let mut state = crate::setup::create_solo_game(77, Hero::Arythea);
        state.scenario_config = config;
        state.map.tile_deck.city_colors = vec![
            BasicManaColor::Red,
            BasicManaColor::White,
            BasicManaColor::Blue,
            BasicManaColor::Green,
        ];

        let city_tiles = [
            (TileId::Core5GreenCity, HexCoord::new(10, 0)),
            (TileId::Core6BlueCity, HexCoord::new(20, 0)),
            (TileId::Core7WhiteCity, HexCoord::new(30, 0)),
            (TileId::Core8RedCity, HexCoord::new(40, 0)),
        ];
        let mut drawn_colors = Vec::new();
        for (tile_id, center) in city_tiles {
            let hexes = get_tile_hexes(tile_id).unwrap();
            let color = resolve_revealed_city_color(&mut state, tile_id, hexes);
            assert!(color.is_some());
            place_tile_on_map_with_city_color(&mut state.map, tile_id, center, hexes, 0, color);
            register_revealed_cities_with_color(&mut state, center, hexes, 0, color);
            let hex_color = state.map.hexes[&center.key()]
                .site
                .as_ref()
                .and_then(|s| s.city_color);
            assert_eq!(hex_color, color);
            assert_eq!(state.cities[&center.key()].color, color.unwrap());
            drawn_colors.push(color.unwrap());
        }
        assert!(state.map.tile_deck.city_colors.is_empty());
        assert_eq!(
            drawn_colors,
            vec![
                BasicManaColor::Green,
                BasicManaColor::Blue,
                BasicManaColor::White,
                BasicManaColor::Red,
            ]
        );

        // Synthetic 5th city tile safely falls back to printed tile color without panicking.
        let fifth_hexes = get_tile_hexes(TileId::Core5GreenCity).unwrap();
        assert_eq!(
            resolve_revealed_city_color(&mut state, TileId::Core5GreenCity, fifth_hexes),
            Some(BasicManaColor::Green)
        );
    }

    #[test]
    fn random_cities_swapped_color_drives_garrison_combat_bonus_and_commerce() {
        use mk_types::legal_action::LegalAction;

        let mut state = setup_game_with_move_points(10);
        state.scenario_config.random_cities = true;
        state.scenario_config.cities_can_be_entered = true;
        state.scenario_config.default_city_level = 5;
        state.map.tile_deck.city_colors = vec![BasicManaColor::Red];
        state.decks.artifact_deck = vec![CardId::from("banner_of_glory")];
        state.offers.advanced_actions = vec![CardId::from("agility")];

        // Reveal Core5GreenCity (printed Green) centered at (1, 0) with Red popped from city_colors.
        let center = HexCoord::new(1, 0);
        let tile_hexes = get_tile_hexes(TileId::Core5GreenCity).unwrap();
        let resolved = resolve_revealed_city_color(&mut state, TileId::Core5GreenCity, tile_hexes);
        assert_eq!(resolved, Some(BasicManaColor::Red));
        place_tile_on_map_with_city_color(
            &mut state.map,
            TileId::Core5GreenCity,
            center,
            tile_hexes,
            0,
            resolved,
        );
        register_revealed_cities_with_color(
            &mut state,
            center,
            tile_hexes,
            0,
            resolved,
        );

        // 1. Site & CityState agree on Red (not printed Green).
        assert_eq!(
            state.map.hexes[&center.key()].site.as_ref().unwrap().city_color,
            Some(BasicManaColor::Red)
        );
        assert_eq!(state.cities[&center.key()].color, BasicManaColor::Red);

        // 2. Assault via execute_move draws the Red garrison at level 5 and sets combat city_color=Red.
        let result = execute_move(&mut state, 0, center).unwrap();
        assert!(result.assault);
        let expected_garrison = get_scaled_city_garrison(BasicManaColor::Red, 5);
        let actual_garrison: Vec<EnemyColor> = state.map.hexes[&center.key()]
            .enemies
            .iter()
            .map(|e| e.color)
            .collect();
        assert_eq!(actual_garrison, expected_garrison);
        let combat_city_color = state.combat.as_ref().unwrap().city_color;
        assert_eq!(combat_city_color, Some(BasicManaColor::Red));

        // 3. Defender bonus applies Red Brutal on Physical, NOT Green Poison.
        let dummy_enemy = mk_data::enemies::get_enemy("diggers").unwrap();
        assert_eq!(dummy_enemy.attack_element, Element::Physical);
        assert!(crate::combat_resolution::has_ability_with_city(
            dummy_enemy,
            EnemyAbilityType::Brutal,
            combat_city_color,
        ));
        assert!(!crate::combat_resolution::has_ability_with_city(
            dummy_enemy,
            EnemyAbilityType::Poison,
            combat_city_color,
        ));

        // 4. Conquering enables Red commerce (BuyArtifact), NOT Green (BuyCityAdvancedAction).
        state.combat = None;
        {
            let hex = state.map.hexes.get_mut(&center.key()).unwrap();
            hex.enemies.clear();
            let site = hex.site.as_mut().unwrap();
            site.is_conquered = true;
            site.owner = Some(state.players[0].id.clone());
        }
        state.players[0].position = Some(center);
        state.players[0].influence_points = 12;
        state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
        let actions = crate::legal_actions::enumerate_legal_actions(&state, 0);
        assert!(
            actions.actions.iter().any(|a| matches!(a, LegalAction::BuyArtifact)),
            "Swapped Red city on Core5GreenCity must offer BuyArtifact"
        );
        assert!(
            !actions
                .actions
                .iter()
                .any(|a| matches!(a, LegalAction::BuyCityAdvancedAction { .. })),
            "Swapped Red city on Core5GreenCity must NOT offer BuyCityAdvancedAction"
        );
    }

    #[test]
    fn random_cities_explore_sets_undo_checkpoint_and_place_initial_tiles_overrides() {
        use mk_types::legal_action::LegalAction;

        // Explore of a city tile with random_cities=true cannot be undone.
        let mut state = crate::setup::create_solo_game(42, Hero::Arythea);
        state.scenario_config.random_cities = true;
        state.map.tile_deck.countryside.clear();
        state.map.tile_deck.core = vec![TileId::Core5GreenCity];
        state.map.tile_deck.city_colors = vec![BasicManaColor::Blue];
        state.players[0].move_points = 10;
        let target = HexCoord::new(0, -3);
        state.players[0].position = Some(HexCoord::new(0, -1));
        state.map.tile_slots.insert(
            target.key(),
            TileSlot {
                coord: target,
                row: 1,
                column: 0,
                filled: false,
                slot_tier: None,
            },
        );
        let mut undo = crate::undo::UndoStack::new();
        undo.save(&state);
        assert!(undo.can_undo());

        let epoch = state.action_epoch;
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::Explore {
                target_center: target,
            },
            epoch,
        )
        .expect("explore should succeed");
        assert!(!undo.can_undo(), "exploring a random city must clear undo stack");
        assert_eq!(
            state.map.hexes[&target.key()].site.as_ref().unwrap().city_color,
            Some(BasicManaColor::Blue)
        );
        assert_eq!(state.cities[&target.key()].color, BasicManaColor::Blue);

        // Predefined revealed-map setup (Conquer and Hold Revealed) also uses city_colors.
        let mut ch_cfg = mk_data::scenarios::conquer_and_hold_2p_revealed();
        ch_cfg.random_cities = true;
        let mut ch_state =
            crate::setup::create_multiplayer_game(123, &[Hero::Arythea, Hero::Tovak], ch_cfg, "conquer_and_hold_2p_revealed");
        ch_state.map.tile_deck.city_colors = vec![
            BasicManaColor::Red,
            BasicManaColor::Green,
            BasicManaColor::Blue,
            BasicManaColor::White,
        ];
        crate::setup::place_initial_tiles(&mut ch_state);
        assert!(!ch_state.cities.is_empty());
        assert!(ch_state.map.tile_deck.city_colors.len() < 4);
        for (key, city) in &ch_state.cities {
            let hex_color = ch_state.map.hexes[key].site.as_ref().unwrap().city_color;
            assert_eq!(hex_color, Some(city.color));
        }
    }

    // ---- Random Tile Orientation (#477) ----

    #[test]
    fn random_tile_orientation_serde_defaults_false_and_skips_when_false() {
        let cfg = mk_data::scenarios::first_reconnaissance();
        let json = serde_json::to_value(&cfg).expect("serialize ScenarioConfig");
        assert!(
            json.get("random_tile_orientation").is_none(),
            "false random_tile_orientation should be omitted from JSON"
        );
        let roundtrip: mk_types::state::ScenarioConfig =
            serde_json::from_value(json).expect("deserialize ScenarioConfig without field");
        assert!(!roundtrip.random_tile_orientation);
    }

    #[test]
    fn roll_tile_rotation_covers_all_six_orientations() {
        let mut rng = mk_types::rng::RngState::new(42);
        let mut seen = [false; 6];
        for _ in 0..200 {
            let rot = roll_tile_rotation(&mut rng);
            assert!(rot < 6, "rotation must be in 0..=5, got {rot}");
            seen[rot as usize] = true;
        }
        assert!(seen.iter().all(|&s| s), "expected all 6 rotations, got {seen:?}");
    }

    #[test]
    fn random_tile_orientation_standard_keeps_zero_rotation_and_rng_parity() {
        let mut cfg = mk_data::scenarios::first_reconnaissance();
        cfg.random_tile_orientation = false;
        let mut state = crate::setup::create_solo_game_with_scenario(
            77,
            Hero::Arythea,
            cfg,
            mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE,
        );
        crate::setup::place_initial_tiles(&mut state);
        assert!(state.map.tiles.iter().all(|t| t.rotation == 0));

        // Find an actual empty slot adjacent to a revealed hex on the E initial tile.
        let (target, adjacent_pos) = state
            .map
            .tile_slots
            .values()
            .filter(|slot| !slot.filled)
            .find_map(|slot| {
                let adj = TILE_HEX_OFFSETS.iter().find_map(|off| {
                    let h = HexCoord::new(slot.coord.q + off.q, slot.coord.r + off.r);
                    h.neighbors().into_iter().find(|n| state.map.hexes.contains_key(&n.key()))
                })?;
                Some((slot.coord, adj))
            })
            .expect("expected an empty explorable slot after initial placement");

        state.players[0].position = Some(adjacent_pos);
        state.players[0].move_points = 5;
        let tile_id = state.map.tile_deck.countryside[0];
        let mut probe = state.clone();
        execute_explore_with_rotation(&mut probe, 0, target, 0).unwrap();

        let explored = execute_explore(&mut state, 0, target).unwrap();
        assert_eq!(explored, tile_id);
        assert_eq!(state.map.tiles.last().unwrap().rotation, 0);
        assert_eq!(state.rng, probe.rng);
    }

    #[test]
    fn random_tile_orientation_rotates_initial_tiles_and_keeps_starting_tile_zero() {
        let mut seen_rotations = [false; 6];
        let mut checked_rampaging = false;

        for seed in 1..40u32 {
            let mut cfg = mk_data::scenarios::first_reconnaissance();
            cfg.random_tile_orientation = true;
            let mut state = crate::setup::create_solo_game_with_scenario(
                seed,
                Hero::Arythea,
                cfg,
                mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE,
            );
            crate::setup::place_initial_tiles(&mut state);

            // Starting tile stays at rotation 0.
            let start = &state.map.tiles[0];
            assert_eq!(start.center_coord, HexCoord::new(0, 0));
            assert_eq!(start.rotation, 0);

            // Initial revealed tiles rotate in 0..=5 and match rotated hex contents.
            for placement in &state.map.tiles[1..] {
                assert!(placement.rotation < 6);
                seen_rotations[placement.rotation as usize] = true;
                let tile_hexes = mk_data::tiles::get_tile_hexes(placement.tile_id).unwrap();
                for th in tile_hexes {
                    let rotated = mk_types::hex::rotate_hex_offset(th.local, placement.rotation);
                    let world = HexCoord::new(
                        placement.center_coord.q + rotated.q,
                        placement.center_coord.r + rotated.r,
                    );
                    let hex = state.map.hexes.get(&world.key()).expect("rotated hex exists");
                    assert_eq!(hex.terrain, th.terrain);
                    assert_eq!(hex.rampaging_enemies.as_slice(), th.rampaging);
                    if placement.rotation != 0 && !th.rampaging.is_empty() {
                        assert_eq!(hex.enemies.len(), th.rampaging.len());
                        checked_rampaging = true;
                    }
                }
            }
        }

        assert!(
            seen_rotations[1..].iter().any(|&s| s),
            "expected at least one non-zero initial tile rotation across seeds"
        );
        assert!(
            seen_rotations.iter().all(|&s| s),
            "expected all 6 rotations across initial tiles, got {seen_rotations:?}"
        );
        assert!(checked_rampaging, "expected to verify rampaging enemies on a rotated initial tile");

        // Predefined revealed map (Conquer and Hold Revealed) also rotates revealed tiles.
        let mut ch_saw_nonzero = false;
        for seed in 1..20u32 {
            let mut ch_cfg = mk_data::scenarios::conquer_and_hold_2p_revealed();
            ch_cfg.random_tile_orientation = true;
            let mut ch_state = crate::setup::create_multiplayer_game(
                seed,
                &[Hero::Arythea, Hero::Tovak],
                ch_cfg,
                mk_data::scenarios::SCENARIO_CONQUER_AND_HOLD_2P_REVEALED,
            );
            crate::setup::place_initial_tiles(&mut ch_state);
            assert_eq!(ch_state.map.tiles[0].rotation, 0);
            if ch_state.map.tiles[1..].iter().any(|t| t.rotation != 0) {
                ch_saw_nonzero = true;
            }
            for placement in &ch_state.map.tiles[1..] {
                assert!(placement.rotation < 6);
                let tile_hexes = mk_data::tiles::get_tile_hexes(placement.tile_id).unwrap();
                for th in tile_hexes {
                    let rotated = mk_types::hex::rotate_hex_offset(th.local, placement.rotation);
                    let world = HexCoord::new(
                        placement.center_coord.q + rotated.q,
                        placement.center_coord.r + rotated.r,
                    );
                    assert_eq!(ch_state.map.hexes[&world.key()].terrain, th.terrain);
                    if th.site_type == Some(SiteType::City) {
                        assert!(ch_state.cities.contains_key(&world.key()));
                    }
                }
            }
        }
        assert!(ch_saw_nonzero, "expected non-zero rotation in predefined revealed map");
    }

    #[test]
    fn random_tile_orientation_explore_rotates_and_failed_explore_preserves_rng() {
        let mut seen_rotations = [false; 6];
        let mut checked_city = false;

        for seed in 1..40u32 {
            let mut state = setup_game_with_move_points(5);
            state.scenario_config.random_tile_orientation = true;
            state.rng = mk_types::rng::RngState::new(seed);
            move_to_east_edge(&mut state);
            state.map.tile_deck.countryside.clear();
            state.map.tile_deck.core = vec![TileId::Core6BlueCity];

            let mut expected_rng = state.rng;
            let expected_rot = roll_tile_rotation(&mut expected_rng);

            let target = calculate_tile_placement(HexCoord::new(0, 0), HexDirection::E);
            let tile_id = execute_explore(&mut state, 0, target).unwrap();
            assert_eq!(tile_id, TileId::Core6BlueCity);
            let placement = state.map.tiles.last().unwrap();
            assert_eq!(placement.rotation, expected_rot);
            seen_rotations[placement.rotation as usize] = true;

            let tile_hexes = mk_data::tiles::get_tile_hexes(tile_id).unwrap();
            for th in tile_hexes {
                let rotated = mk_types::hex::rotate_hex_offset(th.local, placement.rotation);
                let world = HexCoord::new(target.q + rotated.q, target.r + rotated.r);
                let hex = state.map.hexes.get(&world.key()).unwrap();
                assert_eq!(hex.terrain, th.terrain);
                if th.site_type == Some(SiteType::City) {
                    assert!(state.cities.contains_key(&world.key()));
                    checked_city = true;
                }
            }
        }

        assert!(seen_rotations.iter().all(|&s| s), "got {seen_rotations:?}");
        assert!(checked_city);

        // Explicit execute_explore_with_rotation ignores random_tile_orientation and does not roll RNG.
        let mut explicit = setup_game_with_move_points(5);
        explicit.scenario_config.random_tile_orientation = true;
        explicit.rng = mk_types::rng::RngState::new(99);
        move_to_east_edge(&mut explicit);
        explicit.map.tile_deck.countryside = vec![TileId::Countryside2]; // no enemies/ruins RNG
        let before_explicit = explicit.rng;
        let target = calculate_tile_placement(HexCoord::new(0, 0), HexDirection::E);
        execute_explore_with_rotation(&mut explicit, 0, target, 3).unwrap();
        assert_eq!(explicit.map.tiles.last().unwrap().rotation, 3);
        assert_eq!(explicit.rng, before_explicit);

        // Failed explores never mutate state.rng even when random_tile_orientation is true.
        let mut failed = setup_game_with_move_points(1);
        failed.scenario_config.random_tile_orientation = true;
        failed.rng = mk_types::rng::RngState::new(123);
        let initial_rng = failed.rng;
        move_to_east_edge(&mut failed);
        failed.map.tile_deck.countryside = vec![TileId::Countryside1];
        assert_eq!(
            execute_explore(&mut failed, 0, target),
            Err(ExploreError::InsufficientMovePoints)
        );
        assert_eq!(failed.rng, initial_rng);

        failed.players[0].move_points = 5;
        failed.players[0].position = Some(HexCoord::new(0, 0));
        assert_eq!(
            execute_explore(&mut failed, 0, target),
            Err(ExploreError::NotOnTileEdge)
        );
        assert_eq!(failed.rng, initial_rng);

        failed.players[0].position = Some(HexCoord::new(1, -1));
        assert_eq!(
            execute_explore(&mut failed, 0, HexCoord::new(0, 0)),
            Err(ExploreError::AreaAlreadyOccupied)
        );
        assert_eq!(failed.rng, initial_rng);

        failed.map.tile_deck.countryside.clear();
        failed.map.tile_deck.core.clear();
        assert_eq!(
            execute_explore(&mut failed, 0, target),
            Err(ExploreError::NoTilesAvailable)
        );
        assert_eq!(failed.rng, initial_rng);
    }

    #[test]
    fn volkare_presence_and_fortification_predicates() {
        let mut state = setup_game_with_move_points(5);
        let coord = HexCoord::new(1, 0);
        let other = HexCoord::new(0, 1);

        assert!(!crate::volkare::is_volkare_at(&state, coord));

        crate::volkare::spawn_volkare(&mut state, Some(coord), VolkareMovementMode::Static);
        // Without an attached army, is_volkare_at must be false.
        assert!(!crate::volkare::is_volkare_at(&state, coord));

        // Empty army is defeated -> false.
        state.volkare.as_mut().unwrap().army = Some(VolkareArmyState {
            level: 4,
            tokens: Vec::new(),
        });
        assert!(!crate::volkare::is_volkare_at(&state, coord));

        // Active army on `coord` -> true on `coord`, false elsewhere.
        state.volkare.as_mut().unwrap().army = Some(VolkareArmyState {
            level: 4,
            tokens: vec![HexEnemy {
                token_id: EnemyTokenId::from(mk_data::enemy_piles::format_enemy_token_id(
                    mk_data::enemies::ENEMY_PROWLERS,
                    1,
                )),
                color: EnemyColor::Green,
                is_revealed: false,
            }],
        });
        assert!(crate::volkare::is_volkare_at(&state, coord));
        assert!(!crate::volkare::is_volkare_at(&state, other));

        // Defeated Volkare -> false.
        crate::volkare::remove_volkare_from_map(&mut state);
        assert!(!crate::volkare::is_volkare_at(&state, coord));

        // is_volkare_hex_fortified: Keep/MageTower/City fortified regardless of conquest;
        // VolkaresCamp and non-fortified sites/open terrain are not fortified.
        let make_site = |site_type: SiteType, is_conquered: bool| Site {
            site_type,
            owner: None,
            is_conquered,
            is_burned: false,
            is_secret: false,
            city_color: (site_type == SiteType::City).then_some(BasicManaColor::Blue),
            mine_color: None,
            deep_mine_colors: None,
        };
        for (site, expected) in [
            (None, false),
            (Some(make_site(SiteType::VolkaresCamp, false)), false),
            (Some(make_site(SiteType::Village, false)), false),
            (Some(make_site(SiteType::Keep, false)), true),
            (Some(make_site(SiteType::Keep, true)), true),
            (Some(make_site(SiteType::MageTower, false)), true),
            (Some(make_site(SiteType::MageTower, true)), true),
            (Some(make_site(SiteType::City, false)), true),
            (Some(make_site(SiteType::City, true)), true),
        ] {
            state.map.hexes.get_mut(&coord.key()).unwrap().site = site;
            assert_eq!(
                is_volkare_hex_fortified(&state, coord),
                expected,
                "unexpected fortification for site"
            );
        }

        // Destroyed cities (Lost Relic) are not fortified for Volkare.
        state.scenario_config.destroyed_cities = true;
        state.map.hexes.get_mut(&coord.key()).unwrap().site = Some(make_site(SiteType::City, false));
        assert!(!is_volkare_hex_fortified(&state, coord));
        state.map.hexes.get_mut(&coord.key()).unwrap().site = Some(make_site(SiteType::City, true));
        assert!(!is_volkare_hex_fortified(&state, coord));
    }

    #[test]
    fn is_safe_space_checks_terrain_modifiers_sites_heroes_and_volkare() {
        let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        state.round_phase = RoundPhase::PlayerTurns;
        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();

        let make_hex = |coord: HexCoord, terrain: Terrain, site: Option<Site>| HexState {
            coord,
            terrain,
            tile_id: TileId::StartingA,
            site,
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        };
        let make_site = |site_type: SiteType, is_conquered: bool, owner: Option<PlayerId>| Site {
            site_type,
            owner,
            is_conquered,
            is_burned: false,
            is_secret: false,
            city_color: (site_type == SiteType::City).then_some(BasicManaColor::Red),
            mine_color: None,
            deep_mine_colors: None,
        };

        let plains = HexCoord::new(10, 0);
        let mountain = HexCoord::new(11, 0);
        let lake = HexCoord::new(12, 0);
        let missing = HexCoord::new(99, 99);
        state.map.hexes.insert(plains.key(), make_hex(plains, Terrain::Plains, None));
        state.map.hexes.insert(mountain.key(), make_hex(mountain, Terrain::Mountain, None));
        state.map.hexes.insert(lake.key(), make_hex(lake, Terrain::Lake, None));

        assert!(is_safe_space(&state, 0, plains));
        assert!(!is_safe_space(&state, 0, missing));
        assert!(!is_safe_space(&state, 0, mountain));
        assert!(!is_safe_space(&state, 0, lake));

        // TerrainSafe(Specific(Mountain)) makes Mountain safe while Lake stays unsafe.
        state.active_modifiers.push(mk_types::modifier::ActiveModifier {
            id: mk_types::ids::ModifierId::from("test_terrain_safe_mtn"),
            source: mk_types::modifier::ModifierSource::Card {
                card_id: mk_types::ids::CardId::from(mk_data::cards::CARD_MOUNTAIN_LORE),
                player_id: p0_id.clone(),
            },
            duration: mk_types::modifier::ModifierDuration::Turn,
            scope: mk_types::modifier::ModifierScope::SelfScope,
            effect: mk_types::modifier::ModifierEffect::TerrainSafe {
                terrain: mk_types::modifier::TerrainOrAll::Specific(Terrain::Mountain),
            },
            created_at_round: 1,
            created_by_player_id: p0_id.clone(),
        });
        assert!(is_safe_space(&state, 0, mountain));
        assert!(!is_safe_space(&state, 0, lake));

        // TerrainSafe(All) makes Lake safe too.
        state.active_modifiers[0].effect = mk_types::modifier::ModifierEffect::TerrainSafe {
            terrain: mk_types::modifier::TerrainOrAll::All,
        };
        assert!(is_safe_space(&state, 0, lake));
        state.active_modifiers.clear();

        // Active rampaging enemy makes Plains unsafe; clearing enemies makes it safe again.
        {
            let h = state.map.hexes.get_mut(&plains.key()).unwrap();
            h.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
            h.enemies.push(HexEnemy {
                token_id: EnemyTokenId::from(mk_data::enemy_piles::format_enemy_token_id(
                    mk_data::enemies::ENEMY_PROWLERS,
                    1,
                )),
                color: EnemyColor::Green,
                is_revealed: true,
            });
        }
        assert!(!is_safe_space(&state, 0, plains));
        {
            let h = state.map.hexes.get_mut(&plains.key()).unwrap();
            h.rampaging_enemies.clear();
            h.enemies.clear();
        }
        assert!(is_safe_space(&state, 0, plains));

        // Fortified site rules: unconquered Keep/MageTower/City unsafe, rival Keep unsafe,
        // self-owned Keep / conquered MageTower / conquered City / VolkaresCamp safe.
        for (site, expected) in [
            (make_site(SiteType::Keep, false, None), false),
            (make_site(SiteType::MageTower, false, None), false),
            (make_site(SiteType::City, false, None), false),
            (make_site(SiteType::Keep, true, Some(p1_id.clone())), false),
            (make_site(SiteType::Keep, true, Some(p0_id.clone())), true),
            (make_site(SiteType::Keep, true, None), true),
            (make_site(SiteType::MageTower, true, Some(p1_id.clone())), true),
            (make_site(SiteType::City, true, Some(p1_id.clone())), true),
            (make_site(SiteType::VolkaresCamp, false, None), true),
        ] {
            state.map.hexes.get_mut(&plains.key()).unwrap().site = Some(site);
            assert_eq!(is_safe_space(&state, 0, plains), expected);
        }
        state.map.hexes.get_mut(&plains.key()).unwrap().site = None;

        // Co-located active Hero makes Plains and closed Portal unsafe,
        // while open Portal and conquered City stay safe (and eliminated Hero is ignored).
        state.players[1].position = Some(plains);
        assert!(!is_safe_space(&state, 0, plains));

        state.map.hexes.get_mut(&plains.key()).unwrap().site =
            Some(make_site(SiteType::Portal, false, None));
        assert!(is_safe_space(&state, 0, plains));
        state.portal_closed = true;
        assert!(!is_safe_space(&state, 0, plains));
        state.portal_closed = false;

        state.map.hexes.get_mut(&plains.key()).unwrap().site =
            Some(make_site(SiteType::City, true, Some(p1_id)));
        assert!(is_safe_space(&state, 0, plains));

        state.map.hexes.get_mut(&plains.key()).unwrap().site = None;
        state.players[1].flags.insert(PlayerFlags::ELIMINATED);
        assert!(is_safe_space(&state, 0, plains));
        state.players[1].flags.remove(PlayerFlags::ELIMINATED);
        state.players[1].position = Some(HexCoord::new(0, 0));

        // Conquered destroyed city over impassable Lake is safe (fixed-cost site), while
        // unconquered destroyed city stays unsafe.
        state.scenario_config.destroyed_cities = true;
        state.map.hexes.get_mut(&lake.key()).unwrap().site =
            Some(make_site(SiteType::City, true, None));
        assert!(is_safe_space(&state, 0, lake));
        state.map.hexes.get_mut(&lake.key()).unwrap().site =
            Some(make_site(SiteType::City, false, None));
        assert!(!is_safe_space(&state, 0, lake));
        state.map.hexes.get_mut(&lake.key()).unwrap().site = None;
        state.scenario_config.destroyed_cities = false;

        // Volkare figure occupancy makes Plains unsafe until Volkare is defeated/removed.
        crate::volkare::spawn_volkare(&mut state, Some(plains), VolkareMovementMode::Static);
        assert!(crate::volkare::is_volkare_figure_at(&state, plains));
        assert!(!crate::volkare::is_volkare_at(&state, plains));
        assert!(!is_safe_space(&state, 0, plains));
        crate::volkare::remove_volkare_from_map(&mut state);
        assert!(!crate::volkare::is_volkare_figure_at(&state, plains));
        assert!(is_safe_space(&state, 0, plains));
    }

    #[test]
    fn needs_forced_withdrawal_from_ally_handles_out_of_bounds_index() {
        let state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        assert!(!needs_forced_withdrawal_from_ally(&state, state.players.len()));
    }

    // ---- Regression tests for B4 (standard City reveal + adjacent garrison reveal) ----

    #[test]
    fn standard_city_draws_defenders_on_reveal_and_reveals_when_adjacent_day_and_night() {
        use crate::client_state::to_client_state;
        use mk_data::scenarios::{solo_conquest, SCENARIO_SOLO_CONQUEST};

        for (time_of_day, tile_id, city_color) in [
            (TimeOfDay::Day, TileId::Core6BlueCity, BasicManaColor::Blue),
            (TimeOfDay::Night, TileId::Core5GreenCity, BasicManaColor::Green),
        ] {
            let mut state = crate::setup::create_solo_game_with_scenario(
                42,
                Hero::Arythea,
                solo_conquest(),
                SCENARIO_SOLO_CONQUEST,
            );
            state.round_phase = RoundPhase::PlayerTurns;
            state.time_of_day = time_of_day;
            state.map = crate::setup::place_starting_tile(TileId::StartingA);
            state.map.tile_deck = TileDeck::default();
            state.map.tile_deck.core.push(tile_id);
            state.players[0].position = Some(HexCoord::new(1, 0));
            state.players[0].move_points = 10;

            // Explore tile centered at (3, -2): player at (1, 0) is distance 2 from city center (3, -2).
            let city_center = HexCoord::new(3, -2);
            execute_explore(&mut state, 0, city_center).unwrap();

            let expected_garrison = get_scaled_city_garrison(city_color, 5);
            let city_hex = &state.map.hexes[&city_center.key()];
            assert_eq!(
                city_hex.enemies.len(),
                expected_garrison.len(),
                "Standard city must draw defenders on tile reveal ({time_of_day:?})"
            );
            assert!(
                city_hex.enemies.iter().all(|e| !e.is_revealed),
                "City defenders start face-down when player is at distance 2 ({time_of_day:?})"
            );
            let client_before = to_client_state(&state, &state.players[0].id);
            assert!(
                client_before.map.hexes[&city_center.key()]
                    .enemies
                    .iter()
                    .all(|e| e.token_id.is_none()),
                "Face-down city defenders must hide token_id in ClientState"
            );

            // Step from (1, 0) (dist 2) -> (2, -1) (dist 1, adjacent to city_center).
            let adj_hex = HexCoord::new(2, -1);
            assert_eq!(adj_hex.distance(city_center), 1);
            state.map.hexes.get_mut(&adj_hex.key()).unwrap().terrain = Terrain::Plains;
            state.map.hexes.get_mut(&adj_hex.key()).unwrap().rampaging_enemies.clear();
            state.map.hexes.get_mut(&adj_hex.key()).unwrap().enemies.clear();
            let mv = execute_move(&mut state, 0, adj_hex).unwrap();
            assert!(
                mv.revealed_information,
                "Moving adjacent to standard city must report revealed_information ({time_of_day:?})"
            );
            assert!(
                state.map.hexes[&city_center.key()]
                    .enemies
                    .iter()
                    .all(|e| e.is_revealed),
                "Moving adjacent to standard city must reveal all defenders ({time_of_day:?})"
            );
            let client_after = to_client_state(&state, &state.players[0].id);
            assert!(
                client_after.map.hexes[&city_center.key()]
                    .enemies
                    .iter()
                    .all(|e| e.token_id.is_some()),
                "Revealed city defenders must expose token_id in ClientState"
            );
        }
    }

    #[test]
    fn standard_city_reveals_immediately_when_player_already_adjacent_on_reveal() {
        use mk_data::scenarios::{solo_conquest, SCENARIO_SOLO_CONQUEST};

        let mut state = crate::setup::create_solo_game_with_scenario(
            42,
            Hero::Arythea,
            solo_conquest(),
            SCENARIO_SOLO_CONQUEST,
        );
        state.round_phase = RoundPhase::PlayerTurns;
        state.time_of_day = TimeOfDay::Night;
        state.map = crate::setup::place_starting_tile(TileId::StartingA);
        state.map.tile_deck = TileDeck::default();

        // Synthetic off-center city tile at local SW (-1, 1) -> (2, -1), distance 1 from player at (1, 0).
        let center = HexCoord::new(3, -2);
        let city_coord = HexCoord::new(2, -1);
        state.players[0].position = Some(HexCoord::new(1, 0));
        assert_eq!(HexCoord::new(1, 0).distance(city_coord), 1);
        let tile_hexes = [mk_data::tiles::TileHex {
            local: HexCoord::new(-1, 1),
            terrain: Terrain::Plains,
            site_type: Some(SiteType::City),
            rampaging: &[],
            mine_color: None,
            deep_mine_colors: &[],
        }];
        let color = Some(BasicManaColor::Blue);
        place_tile_on_map_with_city_color(
            &mut state.map,
            TileId::Core6BlueCity,
            center,
            &tile_hexes,
            0,
            color,
        );
        register_revealed_cities_with_color(&mut state, center, &tile_hexes, 0, color);

        let city_hex = &state.map.hexes[&city_coord.key()];
        let expected_len = get_scaled_city_garrison(BasicManaColor::Blue, 5).len();
        assert_eq!(city_hex.enemies.len(), expected_len);
        assert!(
            city_hex.enemies.iter().all(|e| e.is_revealed),
            "City garrison must reveal immediately when a player is already adjacent on tile reveal"
        );
    }

    // ---- Regression tests for B7 (Keep/MageTower Day explore reveal + adjacent-to-adjacent reveal) ----

    #[test]
    fn keep_and_mage_tower_reveal_on_day_tile_explore_when_adjacent() {
        use crate::client_state::to_client_state;
        use mk_data::scenarios::{hidden_valley_solo, SCENARIO_HIDDEN_VALLEY_SOLO};

        // 1. Keep on Countryside10 (local SW = (-1, 1) -> (2, -1), dist 1 from (1, 0))
        // 2. MageTower on Countryside9 (local SW = (-1, 1) -> (2, -1), dist 1 from (1, 0))
        for tile_id in [TileId::Countryside10, TileId::Countryside9] {
            let mut state = setup_game_with_move_points(10);
            state.time_of_day = TimeOfDay::Day;
            state.players[0].position = Some(HexCoord::new(1, 0));
            state.map.tile_deck.countryside = vec![tile_id];

            execute_explore(&mut state, 0, HexCoord::new(3, -2)).unwrap();

            let site_coord = HexCoord::new(2, -1);
            assert_eq!(HexCoord::new(1, 0).distance(site_coord), 1);
            let site_hex = &state.map.hexes[&site_coord.key()];
            assert_eq!(site_hex.enemies.len(), 1);
            assert!(
                site_hex.enemies[0].is_revealed,
                "{tile_id:?} garrison must reveal immediately during Day when player is adjacent"
            );
            let client = to_client_state(&state, &state.players[0].id);
            assert!(
                client.map.hexes[&site_coord.key()].enemies[0]
                    .token_id
                    .is_some(),
                "{tile_id:?} revealed garrison must expose token_id in ClientState"
            );
        }

        // 3. Hidden Valley Core7WhiteCity Keep (local W = (-1, 0) -> (2, -2), dist 1 from (1, -1))
        let mut hv = crate::setup::create_solo_game_with_scenario(
            42,
            Hero::Arythea,
            hidden_valley_solo(),
            SCENARIO_HIDDEN_VALLEY_SOLO,
        );
        hv.round_phase = RoundPhase::PlayerTurns;
        hv.time_of_day = TimeOfDay::Day;
        hv.map = crate::setup::place_starting_tile(TileId::StartingA);
        hv.map.tile_deck = TileDeck::default();
        hv.map.tile_deck.core = vec![TileId::Core7WhiteCity];
        hv.players[0].position = Some(HexCoord::new(1, -1));
        hv.players[0].move_points = 10;

        execute_explore(&mut hv, 0, HexCoord::new(3, -2)).unwrap();
        let keep_coord = HexCoord::new(2, -2);
        assert_eq!(HexCoord::new(1, -1).distance(keep_coord), 1);
        let keep_hex = &hv.map.hexes[&keep_coord.key()];
        assert_eq!(keep_hex.enemies.len(), 2);
        assert!(
            keep_hex.enemies.iter().all(|e| e.is_revealed),
            "Hidden Valley Core7WhiteCity Keep defenders must reveal immediately during Day when adjacent"
        );
    }

    #[test]
    fn day_move_between_adjacent_hexes_reveals_unrevealed_keep_garrison() {
        let mut state = setup_game_with_move_points(10);
        state.time_of_day = TimeOfDay::Day;
        state.players[0].position = Some(HexCoord::new(1, 0));

        // Keep at (2, -1) with unrevealed defender (e.g., player stood adjacent overnight).
        let keep_coord = HexCoord::new(2, -1);
        assert_eq!(HexCoord::new(1, 0).distance(keep_coord), 1);
        assert_eq!(HexCoord::new(1, -1).distance(keep_coord), 1);
        state.map.hexes.insert(
            keep_coord.key(),
            HexState {
                coord: keep_coord,
                terrain: Terrain::Plains,
                tile_id: TileId::Countryside10,
                site: Some(Site {
                    site_type: SiteType::Keep,
                    owner: None,
                    is_conquered: false,
                    is_burned: false,
                    is_secret: false,
                    city_color: None,
                    mine_color: None,
                    deep_mine_colors: None,
                }),
                rampaging_enemies: ArrayVec::new(),
                enemies: {
                    let mut e = ArrayVec::new();
                    e.push(HexEnemy {
                        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_GUARDSMEN, 2)),
                        color: EnemyColor::Gray,
                        is_revealed: false,
                    });
                    e
                },
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
        // Make (1, -1) cheap Plains so step succeeds cleanly.
        state.map.hexes.get_mut("1,-1").unwrap().terrain = Terrain::Plains;

        let mv = execute_move(&mut state, 0, HexCoord::new(1, -1)).unwrap();
        assert!(
            mv.revealed_information,
            "Stepping between two adjacent hexes of an unrevealed Day Keep must report revealed_information"
        );
        assert!(
            state.map.hexes[&keep_coord.key()].enemies[0].is_revealed,
            "Stepping between two adjacent hexes of an unrevealed Day Keep must reveal its garrison"
        );
    }

    // ---- Regression test for B6 (provoking rampaging into occupied multi-hero space) ----

    #[test]
    fn provoking_rampaging_into_occupied_multi_hero_space_allowed() {
        use mk_data::scenarios::{full_conquest_2p, SCENARIO_FULL_CONQUEST_2P};
        use mk_types::legal_action::LegalAction;

        for (label, is_city) in [("conquered_city", true), ("open_portal", false)] {
            let mut state = crate::setup::create_multiplayer_game(
                42,
                &[Hero::Arythea, Hero::Tovak],
                full_conquest_2p(),
                SCENARIO_FULL_CONQUEST_2P,
            );
            state.round_phase = RoundPhase::PlayerTurns;
            state.time_of_day = TimeOfDay::Day;
            state.map = crate::setup::place_starting_tile(TileId::StartingA);

            let from = HexCoord::new(0, 0);
            let to = HexCoord::new(1, 0);
            let orc_coord = HexCoord::new(0, 1);

            let site = if is_city {
                Site {
                    site_type: SiteType::City,
                    owner: Some(state.players[1].id.clone()),
                    is_conquered: true,
                    is_burned: false,
                    is_secret: false,
                    city_color: Some(BasicManaColor::Blue),
                    mine_color: None,
                    deep_mine_colors: None,
                }
            } else {
                Site {
                    site_type: SiteType::Portal,
                    owner: None,
                    is_conquered: false,
                    is_burned: false,
                    is_secret: false,
                    city_color: None,
                    mine_color: None,
                    deep_mine_colors: None,
                }
            };

            state.map.hexes.get_mut(&to.key()).unwrap().terrain = Terrain::Plains;
            state.map.hexes.get_mut(&to.key()).unwrap().site = Some(site);
            let orc_hex = state.map.hexes.get_mut(&orc_coord.key()).unwrap();
            orc_hex.terrain = Terrain::Plains;
            orc_hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
            orc_hex.enemies.push(HexEnemy {
                token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
                color: EnemyColor::Green,
                is_revealed: true,
            });

            state.players[0].position = Some(from);
            state.players[0].move_points = 10;
            state.players[1].position = Some(to);

            assert!(is_multi_hero_space(&state, to), "{label} must be a multi-hero space");
            assert!(is_safe_space(&state, 0, to), "{label} must be a safe space");

            let step = evaluate_move_step(&state, 0, from, to);
            assert!(
                step.cost.is_some() && step.block_reason.is_none(),
                "Provoking into occupied {label} must not be blocked (got {step:?})"
            );

            let undo = crate::undo::UndoStack::new();
            let legal = crate::legal_actions::enumerate_legal_actions_with_undo(&state, 0, &undo);
            assert!(
                legal
                    .actions
                    .iter()
                    .any(|a| matches!(a, LegalAction::Move { target, .. } if *target == to)),
                "LegalAction::Move to occupied {label} must be enumerated"
            );

            let mv = execute_move(&mut state, 0, to)
                .expect("Moving into occupied multi-hero space while provoking must succeed");
            assert!(mv.provocation.is_some());
            assert!(state.combat.is_some(), "Provocation must enter rampaging combat");
            assert_eq!(state.players[0].position, Some(to));
        }
    }

    #[test]
    fn city_reveal_respects_friendly_unenterable_destroyed_and_faction_exclusions() {
        use mk_data::scenarios::{
            life_and_death_solo, solo_conquest, SCENARIO_LIFE_AND_DEATH_SOLO,
            SCENARIO_SOLO_CONQUEST,
        };

        // 1. cities_friendly_no_leader = true -> conquered with shields, no defenders drawn
        let mut friendly = crate::setup::create_solo_game_with_scenario(
            42,
            Hero::Arythea,
            solo_conquest(),
            SCENARIO_SOLO_CONQUEST,
        );
        friendly.round_phase = RoundPhase::PlayerTurns;
        friendly.scenario_config.cities_friendly_no_leader = true;
        friendly.map = crate::setup::place_starting_tile(TileId::StartingA);
        friendly.map.tile_deck = TileDeck::default();
        friendly.map.tile_deck.core.push(TileId::Core6BlueCity);
        friendly.players[0].position = Some(HexCoord::new(1, -1));
        friendly.players[0].move_points = 10;
        let center = HexCoord::new(3, -2);
        execute_explore(&mut friendly, 0, center).unwrap();
        let hex = &friendly.map.hexes[&center.key()];
        assert!(hex.site.as_ref().unwrap().is_conquered);
        assert!(hex.enemies.is_empty(), "Friendly city must not draw defenders");

        // 2. cities_can_be_entered = false -> no defenders drawn
        let mut unenterable = setup_game_with_move_points(10);
        unenterable.scenario_config.cities_can_be_entered = false;
        unenterable.map.tile_deck.core.push(TileId::Core6BlueCity);
        unenterable.players[0].position = Some(HexCoord::new(1, -1));
        execute_explore(&mut unenterable, 0, center).unwrap();
        assert!(
            unenterable.map.hexes[&center.key()].enemies.is_empty(),
            "Unenterable city must not draw defenders"
        );

        // 3. destroyed_cities = true -> 1 Red relic guard only, no state.cities registration
        let mut destroyed = crate::setup::create_solo_game_with_scenario(
            42,
            Hero::Arythea,
            solo_conquest(),
            SCENARIO_SOLO_CONQUEST,
        );
        destroyed.round_phase = RoundPhase::PlayerTurns;
        destroyed.scenario_config.destroyed_cities = true;
        destroyed.map = crate::setup::place_starting_tile(TileId::StartingA);
        destroyed.map.tile_deck = TileDeck::default();
        destroyed.map.tile_deck.core.push(TileId::Core6BlueCity);
        destroyed.players[0].position = Some(HexCoord::new(1, -1));
        destroyed.players[0].move_points = 10;
        execute_explore(&mut destroyed, 0, center).unwrap();
        assert!(destroyed.cities.is_empty());
        assert_eq!(destroyed.map.hexes[&center.key()].enemies.len(), 1);
        assert_eq!(
            destroyed.map.hexes[&center.key()].enemies[0].color,
            EnemyColor::Red
        );

        // 4. Faction scenario (Life and Death): non-leader city tile becomes friendly with no defenders
        let mut faction = crate::setup::create_solo_game_with_scenario(
            42,
            Hero::Arythea,
            life_and_death_solo(),
            SCENARIO_LIFE_AND_DEATH_SOLO,
        );
        faction.round_phase = RoundPhase::PlayerTurns;
        faction.map = crate::setup::place_starting_tile(TileId::StartingA);
        faction.map.tile_deck = TileDeck::default();
        faction.map.tile_deck.core.push(TileId::Core6BlueCity);
        faction.players[0].position = Some(HexCoord::new(1, -1));
        faction.players[0].move_points = 10;
        execute_explore(&mut faction, 0, center).unwrap();
        let faction_hex = &faction.map.hexes[&center.key()];
        assert!(faction_hex.site.as_ref().unwrap().is_conquered);
        assert!(
            faction_hex.enemies.is_empty(),
            "Non-leader faction-scenario city must become friendly without standard defenders"
        );
    }

    #[test]
    fn keep_and_mage_tower_stay_hidden_on_night_explore_and_revealed_step_is_noop() {
        use mk_data::scenarios::{hidden_valley_solo, SCENARIO_HIDDEN_VALLEY_SOLO};

        // 1. Night tile explore with adjacent player keeps Keep & MageTower face-down.
        for tile_id in [TileId::Countryside10, TileId::Countryside9] {
            let mut state = setup_game_with_move_points(10);
            state.time_of_day = TimeOfDay::Night;
            state.players[0].position = Some(HexCoord::new(1, 0));
            state.map.tile_deck.countryside = vec![tile_id];

            execute_explore(&mut state, 0, HexCoord::new(3, -2)).unwrap();
            let site_hex = &state.map.hexes[&HexCoord::new(2, -1).key()];
            assert_eq!(site_hex.enemies.len(), 1);
            assert!(
                !site_hex.enemies[0].is_revealed,
                "{tile_id:?} garrison must stay face-down at Night even when player is adjacent"
            );
        }

        // 2. Hidden Valley Core7WhiteCity Keep stays face-down at Night when adjacent.
        let mut hv = crate::setup::create_solo_game_with_scenario(
            42,
            Hero::Arythea,
            hidden_valley_solo(),
            SCENARIO_HIDDEN_VALLEY_SOLO,
        );
        hv.round_phase = RoundPhase::PlayerTurns;
        hv.time_of_day = TimeOfDay::Night;
        hv.map = crate::setup::place_starting_tile(TileId::StartingA);
        hv.map.tile_deck = TileDeck::default();
        hv.map.tile_deck.core = vec![TileId::Core7WhiteCity];
        hv.players[0].position = Some(HexCoord::new(1, -1));
        hv.players[0].move_points = 10;
        execute_explore(&mut hv, 0, HexCoord::new(3, -2)).unwrap();
        let keep_hex = &hv.map.hexes[&HexCoord::new(2, -2).key()];
        assert_eq!(keep_hex.enemies.len(), 2);
        assert!(
            keep_hex.enemies.iter().all(|e| !e.is_revealed),
            "Hidden Valley Core7WhiteCity Keep must stay face-down at Night"
        );

        // 3. Stepping between two adjacent hexes of an ALREADY-revealed Day Keep does NOT report revealed_information.
        let mut state = setup_game_with_move_points(10);
        state.time_of_day = TimeOfDay::Day;
        state.players[0].position = Some(HexCoord::new(1, 0));
        state.map.tile_deck.countryside = vec![TileId::Countryside10];
        execute_explore(&mut state, 0, HexCoord::new(3, -2)).unwrap();
        assert!(state.map.hexes[&HexCoord::new(2, -1).key()].enemies[0].is_revealed);
        state.map.hexes.get_mut("1,-1").unwrap().terrain = Terrain::Plains;
        let mv = execute_move(&mut state, 0, HexCoord::new(1, -1)).unwrap();
        assert!(
            !mv.revealed_information,
            "Stepping while adjacent to an already-revealed Keep must not spuriously report revealed_information"
        );
    }

    #[test]
    fn provoking_rampaging_into_occupied_non_multi_hero_hex_remains_blocked() {
        use mk_data::scenarios::{full_conquest_2p, SCENARIO_FULL_CONQUEST_2P};

        for (label, site, portal_closed, destroyed_cities) in [
            ("plains", None, false, false),
            (
                "closed_portal",
                Some(Site {
                    site_type: SiteType::Portal,
                    owner: None,
                    is_conquered: false,
                    is_burned: false,
                    is_secret: false,
                    city_color: None,
                    mine_color: None,
                    deep_mine_colors: None,
                }),
                true,
                false,
            ),
            (
                "conquered_destroyed_city",
                Some(Site {
                    site_type: SiteType::City,
                    owner: None,
                    is_conquered: true,
                    is_burned: false,
                    is_secret: false,
                    city_color: None,
                    mine_color: None,
                    deep_mine_colors: None,
                }),
                false,
                true,
            ),
        ] {
            let mut state = crate::setup::create_multiplayer_game(
                42,
                &[Hero::Arythea, Hero::Tovak],
                full_conquest_2p(),
                SCENARIO_FULL_CONQUEST_2P,
            );
            state.round_phase = RoundPhase::PlayerTurns;
            state.time_of_day = TimeOfDay::Day;
            state.portal_closed = portal_closed;
            state.scenario_config.destroyed_cities = destroyed_cities;
            state.map = crate::setup::place_starting_tile(TileId::StartingA);

            let from = HexCoord::new(0, 0);
            let to = HexCoord::new(1, 0);
            let orc_coord = HexCoord::new(0, 1);

            state.map.hexes.get_mut(&to.key()).unwrap().terrain = Terrain::Plains;
            state.map.hexes.get_mut(&to.key()).unwrap().site = site;
            let orc_hex = state.map.hexes.get_mut(&orc_coord.key()).unwrap();
            orc_hex.terrain = Terrain::Plains;
            orc_hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
            orc_hex.enemies.push(HexEnemy {
                token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
                color: EnemyColor::Green,
                is_revealed: true,
            });

            state.players[0].position = Some(from);
            state.players[0].move_points = 10;
            state.players[1].position = Some(to);

            assert!(!is_multi_hero_space(&state, to), "{label} must NOT be a multi-hero space");
            assert_eq!(
                evaluate_move_step(&state, 0, from, to).block_reason,
                Some(MoveBlockReason::ProvokesRampagingIntoOccupiedHex),
                "Provoking into occupied {label} must remain blocked"
            );
            assert!(matches!(
                execute_move(&mut state, 0, to),
                Err(MoveError::ProvokesRampagingIntoOccupiedHex)
            ));
        }
    }

    #[test]
    fn explore_level_up_deferred_until_end_turn_keeps_armor_against_wolf_riders() {
        use crate::action_pipeline::apply_checked_action;
        use crate::undo::UndoStack;
        use mk_data::cards::{CARD_MARCH, CARD_WOUND};
        use mk_data::enemies::ENEMY_WOLF_RIDERS;
        use mk_data::scenarios::{lost_relic_competitive_2p, SCENARIO_LOST_RELIC_COMPETITIVE_2P};
        use mk_types::events::GameEvent;
        use mk_types::legal_action::LegalAction;
        use mk_types::state::CompetitiveVariantsConfig;

        const CENTER: HexCoord = HexCoord::new(4, -5);
        let mut cfg = lost_relic_competitive_2p();
        cfg.fame_per_level_crossed = 0;
        cfg.variants = CompetitiveVariantsConfig {
            ghostly_attacks: true,
            ..Default::default()
        };
        let mut state = crate::setup::create_multiplayer_game(
            42,
            &[Hero::Arythea, Hero::Tovak],
            cfg,
            SCENARIO_LOST_RELIC_COMPETITIVE_2P,
        );
        state.map.tile_deck.countryside =
            vec![TileId::Countryside1, TileId::Countryside3, TileId::Countryside4];
        state.map.tile_deck.core = vec![TileId::Core4];
        crate::setup::place_initial_tiles(&mut state);
        state.round_phase = RoundPhase::PlayerTurns;
        state.current_player_index = 0;
        state.turn_order = state.players.iter().map(|p| p.id.clone()).collect();
        for player in &mut state.players {
            player.pending = Default::default();
            player.deck = vec![CardId::from(CARD_MARCH); 5];
        }
        let l1_stats = mk_data::levels::get_level_stats(1);
        state.players[1].level = 1;
        state.players[1].armor = l1_stats.armor;
        state.players[1].hand_limit = l1_stats.hand_limit;
        state.players[1].command_tokens = l1_stats.command_slots;
        state.players[1].fame = 0;

        let l2_stats = mk_data::levels::get_level_stats(2);
        state.players[0].level = 2;
        state.players[0].armor = l2_stats.armor;
        state.players[0].hand_limit = l2_stats.hand_limit;
        state.players[0].command_tokens = l2_stats.command_slots;
        state.players[0].fame = 7;
        state.players[0].hand = vec![CardId::from(CARD_MARCH)];
        state.players[0].position = Some(HexCoord::new(3, -3));
        state.players[0].move_points = 12;

        let initial_brown = state
            .ghostly_attacks
            .as_ref()
            .unwrap()
            .brown_token
            .clone()
            .expect("brown token initialized");
        let mut undo = UndoStack::new();
        let hand_before = state.players[0].hand.len();

        let epoch = state.action_epoch;
        let explore_res = apply_checked_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::Explore {
                target_center: CENTER,
            },
            epoch,
        )
        .unwrap();

        assert_eq!(state.players[0].fame, 8);
        assert_eq!(state.players[0].level, 2);
        assert_eq!(state.players[0].armor, 2);
        assert_eq!(state.players[0].hand_limit, 5);
        assert_eq!(state.players[0].command_tokens, 1);
        assert!(state.players[0].pending.deferred.is_empty());
        assert!(state
            .ghostly_attacks
            .as_ref()
            .unwrap()
            .pending_turn_triggers
            .is_empty());
        assert!(state
            .ghostly_attacks
            .as_ref()
            .unwrap()
            .queued_attacks
            .is_empty());
        assert!(!explore_res
            .events
            .iter()
            .any(|e| matches!(e, GameEvent::LevelUp { .. })));

        // Enter combat with Wolf Riders (Attack 3 Physical, Swift) and take unblocked damage.
        let wolf_token = EnemyTokenId::from(format_enemy_token_id(ENEMY_WOLF_RIDERS, 1));
        crate::combat::execute_enter_combat(
            &mut state,
            0,
            &[wolf_token],
            false,
            None,
            Default::default(),
        )
        .unwrap();
        state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;

        let epoch = state.action_epoch;
        apply_checked_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::AssignDamageToHero {
                enemy_index: 0,
                attack_index: 0,
            },
            epoch,
        )
        .unwrap();

        let wounds = state.players[0]
            .hand
            .iter()
            .filter(|c| c.as_str() == CARD_WOUND)
            .count();
        assert_eq!(state.players[0].hand.len(), hand_before + 2);
        assert_eq!(wounds, 2);
        assert_eq!(state.players[0].level, 2);
        assert_eq!(state.players[0].armor, 2);

        // End combat (AssignDamage -> Attack -> end combat) and end the turn.
        let epoch = state.action_epoch;
        apply_checked_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch)
            .unwrap();
        let epoch = state.action_epoch;
        apply_checked_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch)
            .unwrap();
        assert!(state.combat.is_none());

        state.players[0]
            .flags
            .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
        let epoch = state.action_epoch;
        let eot_res =
            apply_checked_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

        assert_eq!(state.players[0].level, 3);
        assert_eq!(state.players[0].armor, 3);
        assert_eq!(state.players[0].hand_limit, 5);
        assert_eq!(state.players[0].command_tokens, 2);
        assert!(eot_res
            .events
            .iter()
            .any(|e| matches!(e, GameEvent::LevelUp { .. })));
        // Odd L2 -> L3 (vs P1 L1, d_all = 2) triggers one Brown Ghostly Attack revealed at turn end.
        let ga = state.ghostly_attacks.as_ref().unwrap();
        assert!(ga.pending_turn_triggers.is_empty());
        assert_eq!(
            ga.queued_attacks.get(&0).map(Vec::as_slice),
            Some([initial_brown].as_slice())
        );
    }

    #[test]
    fn explore_and_combat_multi_level_blitz_and_ghostly_trigger_defer_to_end_turn() {
        use crate::action_pipeline::apply_checked_action;
        use crate::undo::UndoStack;
        use mk_data::cards::CARD_MARCH;
        use mk_data::enemies::{ENEMY_PROWLERS, ENEMY_WOLF_RIDERS};
        use mk_data::scenarios::{lost_relic_competitive_2p, SCENARIO_LOST_RELIC_COMPETITIVE_2P};
        use mk_types::events::GameEvent;
        use mk_types::legal_action::LegalAction;
        use mk_types::pending::ActivePending;
        use mk_types::state::{CompetitiveVariantsConfig, GhostlyAttackTrigger};

        const CENTER: HexCoord = HexCoord::new(4, -5);
        let mut cfg = lost_relic_competitive_2p();
        cfg.fame_per_level_crossed = 1;
        cfg.variants = CompetitiveVariantsConfig {
            ghostly_attacks: true,
            ..Default::default()
        };
        let mut state = crate::setup::create_multiplayer_game(
            99,
            &[Hero::Arythea, Hero::Tovak],
            cfg,
            SCENARIO_LOST_RELIC_COMPETITIVE_2P,
        );
        state.map.tile_deck.countryside =
            vec![TileId::Countryside1, TileId::Countryside3, TileId::Countryside4];
        state.map.tile_deck.core = vec![TileId::Core4];
        crate::setup::place_initial_tiles(&mut state);
        state.round_phase = RoundPhase::PlayerTurns;
        state.current_player_index = 0;
        state.turn_order = state.players.iter().map(|p| p.id.clone()).collect();
        for player in &mut state.players {
            player.pending = Default::default();
            player.deck = vec![CardId::from(CARD_MARCH); 5];
        }
        let l1_stats = mk_data::levels::get_level_stats(1);
        state.players[1].level = 1;
        state.players[1].blitz_bonus_level = 1;
        state.players[1].armor = l1_stats.armor;
        state.players[1].hand_limit = l1_stats.hand_limit;
        state.players[1].command_tokens = l1_stats.command_slots;
        state.players[1].fame = 0;

        let l2_stats = mk_data::levels::get_level_stats(2);
        state.players[0].level = 2;
        state.players[0].blitz_bonus_level = 2;
        state.players[0].armor = l2_stats.armor;
        state.players[0].hand_limit = l2_stats.hand_limit;
        state.players[0].command_tokens = l2_stats.command_slots;
        state.players[0].fame = 7;
        state.players[0].hand = vec![CardId::from(CARD_MARCH)];
        state.players[0].position = Some(HexCoord::new(3, -3));
        state.players[0].move_points = 12;

        let initial_red = state
            .ghostly_attacks
            .as_ref()
            .unwrap()
            .red_token
            .clone()
            .expect("red token initialized");
        let mut undo = UndoStack::new();

        // 1. Play March, then explore non-city Core4 (+1 -> 8 Fame, crossing L3 threshold 8).
        let play_epoch = state.action_epoch;
        apply_checked_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_MARCH),
            },
            play_epoch,
        )
        .unwrap();
        let epoch = state.action_epoch;
        let explore_res = apply_checked_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::Explore {
                target_center: CENTER,
            },
            epoch,
        )
        .unwrap();
        assert_eq!(state.players[0].fame, 8);
        assert_eq!(state.players[0].level, 2);
        assert_eq!(state.players[0].armor, 2);
        assert_eq!(state.players[0].command_tokens, 1);
        assert!(state.players[0].pending.deferred.is_empty());
        assert!(state
            .ghostly_attacks
            .as_ref()
            .unwrap()
            .pending_turn_triggers
            .is_empty());
        assert!(!explore_res
            .events
            .iter()
            .any(|e| matches!(e, GameEvent::LevelUp { .. })));

        // 2. Combat defeating Prowlers (+2) and Wolf Riders (+3) -> 13 Fame (still mid-turn L2).
        let tokens = [
            EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
            EnemyTokenId::from(format_enemy_token_id(ENEMY_WOLF_RIDERS, 1)),
        ];
        crate::combat::execute_enter_combat(
            &mut state,
            0,
            &tokens,
            false,
            None,
            Default::default(),
        )
        .unwrap();
        state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
        let attack = &mut state.players[0].combat_accumulator.attack;
        attack.normal = 20;
        attack.normal_elements.physical = 20;

        for index in 0..2 {
            let epoch = state.action_epoch;
            apply_checked_action(
                &mut state,
                &mut undo,
                0,
                &LegalAction::SubsetSelect { index },
                epoch,
            )
            .unwrap();
        }
        if state.players[0].pending.has_active() {
            let epoch = state.action_epoch;
            apply_checked_action(&mut state, &mut undo, 0, &LegalAction::SubsetConfirm, epoch)
                .unwrap();
        }
        let epoch = state.action_epoch;
        apply_checked_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack, epoch)
            .unwrap();
        if state.combat.is_some() {
            let epoch = state.action_epoch;
            apply_checked_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch)
                .unwrap();
        }

        assert_eq!(state.players[0].fame, 13);
        assert_eq!(state.players[0].level, 2);
        assert_eq!(state.players[0].armor, 2);
        assert_eq!(state.players[0].command_tokens, 1);
        assert!(state.players[0].pending.deferred.is_empty());
        assert!(state
            .ghostly_attacks
            .as_ref()
            .unwrap()
            .pending_turn_triggers
            .is_empty());

        // 3. EndTurn cascades Blitz bonuses: L3 (+1 -> 14) -> L4 (+1 -> 15), pauses on L4 reward.
        let epoch = state.action_epoch;
        let eot_res =
            apply_checked_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

        assert_eq!(state.players[0].fame, 15);
        assert_eq!(state.players[0].level, 4);
        assert_eq!(state.players[0].armor, 3);
        assert_eq!(state.players[0].command_tokens, 2);
        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::LevelUpReward(ref reward)) if reward.level == 4
        ));
        assert!(eot_res
            .events
            .iter()
            .any(|e| matches!(e, GameEvent::LevelUp { .. })));
        // Ghostly trigger recorded once (highest: Red for L4 vs L1) and not revealed until reward resolves.
        let ga = state.ghostly_attacks.as_ref().unwrap();
        assert_eq!(
            ga.pending_turn_triggers.get(&0).copied(),
            Some(GhostlyAttackTrigger::Red)
        );
        assert!(ga.queued_attacks.is_empty());

        // 4. Resolve Level 4 reward -> reveal exactly the one Red token.
        let epoch = state.action_epoch;
        apply_checked_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ChooseLevelUpSkill {
                skill_index: 0,
                from_common_pool: false,
            },
            epoch,
        )
        .unwrap();
        let aa_id = state.offers.advanced_actions[0].clone();
        let epoch = state.action_epoch;
        apply_checked_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ChooseLevelUpAdvancedAction {
                advanced_action_id: aa_id,
            },
            epoch,
        )
        .unwrap();

        let ga_after = state.ghostly_attacks.as_ref().unwrap();
        assert!(ga_after.pending_turn_triggers.is_empty());
        assert_eq!(
            ga_after.queued_attacks.get(&0).map(Vec::as_slice),
            Some([initial_red].as_slice())
        );
    }

    #[test]
    fn ocean_remains_impassable_and_unsafe_under_all_terrain_modifiers() {
        use mk_types::modifier::{
            ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
            TerrainOrAll,
        };

        let mut state = create_test_state();
        let p0_id = state.players[0].id.clone();
        let ocean = HexCoord::new(10, 0);
        let lake = HexCoord::new(11, 0);
        insert_test_hex(&mut state, ocean, Terrain::Ocean);
        insert_test_hex(&mut state, lake, Terrain::Lake);

        state.active_modifiers.push(ActiveModifier {
            id: mk_types::ids::ModifierId::from("test_all_terrain_cost_1"),
            source: ModifierSource::Card {
                card_id: mk_types::ids::CardId::from(mk_data::cards::CARD_MIST_FORM),
                player_id: p0_id.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::TerrainCost {
                terrain: TerrainOrAll::All,
                amount: 0,
                minimum: 0,
                replace_cost: Some(1),
                coordinate: None,
            },
            created_at_round: 1,
            created_by_player_id: p0_id.clone(),
        });
        state.active_modifiers.push(ActiveModifier {
            id: mk_types::ids::ModifierId::from("test_all_terrain_safe"),
            source: ModifierSource::Card {
                card_id: mk_types::ids::CardId::from(mk_data::cards::CARD_MIST_FORM),
                player_id: p0_id.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::TerrainSafe {
                terrain: TerrainOrAll::All,
            },
            created_at_round: 1,
            created_by_player_id: p0_id.clone(),
        });

        assert_eq!(
            get_effective_terrain_cost(
                Terrain::Ocean,
                TimeOfDay::Day,
                Some(ocean),
                &state.active_modifiers,
                &p0_id,
            ),
            None
        );
        assert!(!is_safe_space(&state, 0, ocean));

        assert_eq!(
            get_effective_terrain_cost(
                Terrain::Lake,
                TimeOfDay::Day,
                Some(lake),
                &state.active_modifiers,
                &p0_id,
            ),
            Some(1)
        );
        assert!(is_safe_space(&state, 0, lake));
    }

    fn prepare_first_reconnaissance_city_reveal(state: &mut GameState) -> HexCoord {
        state.phase = GamePhase::Round;
        state.round_phase = RoundPhase::PlayerTurns;
        state.current_player_index = 0;
        state.map = crate::setup::place_starting_tile(TileId::StartingA);
        state.map.tile_deck = TileDeck {
            countryside: Vec::new(),
            core: vec![TileId::Core5GreenCity],
            ..TileDeck::default()
        };
        state.players[0].position = Some(HexCoord::new(1, 0));
        state.players[0].move_points = 2;
        HexCoord::new(3, -2)
    }

    #[test]
    fn first_reconnaissance_2p_city_reveal_gives_revealing_player_final_turn() {
        let mut state = crate::setup::create_multiplayer_game(
            42,
            &[Hero::Arythea, Hero::Tovak],
            mk_data::scenarios::first_reconnaissance_2p(),
            mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE_2P,
        );
        state.turn_order = state.players.iter().map(|p| p.id.clone()).collect();
        let target_center = prepare_first_reconnaissance_city_reveal(&mut state);
        state.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);

        let tile_id = execute_explore(&mut state, 0, target_center).unwrap();
        assert_eq!(tile_id, TileId::Core5GreenCity);
        assert!(state.scenario_end_triggered);
        assert_eq!(state.final_turns_remaining, Some(3));

        // P0 ends the revealing turn: 3 -> 2, advances to P1.
        assert!(matches!(
            crate::end_turn::end_turn(&mut state, 0).unwrap(),
            crate::end_turn::EndTurnResult::NextPlayer { next_player_idx: 1 }
        ));
        assert_eq!(state.final_turns_remaining, Some(2));
        assert!(!state.game_ended);

        // P1 takes their 1 final turn: 2 -> 1, advances back to P0.
        state.players[1]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        assert!(matches!(
            crate::end_turn::end_turn(&mut state, 1).unwrap(),
            crate::end_turn::EndTurnResult::NextPlayer { next_player_idx: 0 }
        ));
        assert_eq!(state.final_turns_remaining, Some(1));
        assert!(!state.game_ended);

        // P0 takes their 1 final turn: 1 -> 0, game ends.
        state.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        assert!(matches!(
            crate::end_turn::end_turn(&mut state, 0).unwrap(),
            crate::end_turn::EndTurnResult::GameEnded
        ));
        assert_eq!(state.final_turns_remaining, Some(0));
        assert!(state.game_ended);
    }

    #[test]
    fn first_reconnaissance_2p_city_reveal_ends_immediately_when_announced_round_ends() {
        let mut state = crate::setup::create_multiplayer_game(
            42,
            &[Hero::Arythea, Hero::Tovak],
            mk_data::scenarios::first_reconnaissance_2p(),
            mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE_2P,
        );
        state.turn_order = state.players.iter().map(|p| p.id.clone()).collect();
        let target_center = prepare_first_reconnaissance_city_reveal(&mut state);
        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();
        state.end_of_round_announced_by = Some(p0_id);
        state.players_with_final_turn = vec![p1_id];
        state.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);

        assert_eq!(
            execute_explore(&mut state, 0, target_center).unwrap(),
            TileId::Core5GreenCity
        );
        assert!(state.scenario_end_triggered);
        assert_eq!(state.final_turns_remaining, Some(3));

        // P0 finishes revealing turn (3 -> 2), P1 still owes their announced-round final turn.
        assert!(matches!(
            crate::end_turn::end_turn(&mut state, 0).unwrap(),
            crate::end_turn::EndTurnResult::NextPlayer { next_player_idx: 1 }
        ));
        assert_eq!(state.final_turns_remaining, Some(2));
        assert!(!state.game_ended);

        // P1 ends the announced round while 2 final turns remain -> game ends immediately.
        state.players[1]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        assert!(matches!(
            crate::end_turn::end_turn(&mut state, 1).unwrap(),
            crate::end_turn::EndTurnResult::GameEnded
        ));
        assert_eq!(state.final_turns_remaining, Some(0));
        assert!(state.game_ended);
    }

    #[test]
    fn first_reconnaissance_solo_city_reveal_gives_final_turn_and_skips_dummy() {
        let mut state = crate::setup::create_solo_game_with_scenario(
            42,
            Hero::Arythea,
            mk_data::scenarios::first_reconnaissance(),
            mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE,
        );
        assert!(state.dummy_player.is_some());
        assert_eq!(state.turn_order.len(), 2);
        let dummy_deck_len = state.dummy_player.as_ref().unwrap().deck.len();
        let dummy_discard_len = state.dummy_player.as_ref().unwrap().discard.len();

        let target_center = prepare_first_reconnaissance_city_reveal(&mut state);
        state.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);

        assert_eq!(
            execute_explore(&mut state, 0, target_center).unwrap(),
            TileId::Core5GreenCity
        );
        assert!(state.scenario_end_triggered);
        assert_eq!(state.final_turns_remaining, Some(2));

        // P0 ends revealing turn: 2 -> 1, Dummy is skipped, P0 gets their 1 final turn.
        assert!(matches!(
            crate::end_turn::end_turn(&mut state, 0).unwrap(),
            crate::end_turn::EndTurnResult::NextPlayer { next_player_idx: 0 }
        ));
        assert_eq!(state.final_turns_remaining, Some(1));
        assert!(!state.game_ended);
        let dummy = state.dummy_player.as_ref().unwrap();
        assert_eq!(dummy.deck.len(), dummy_deck_len);
        assert_eq!(dummy.discard.len(), dummy_discard_len);

        // P0 ends their final turn: 1 -> 0, game ends.
        state.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        assert!(matches!(
            crate::end_turn::end_turn(&mut state, 0).unwrap(),
            crate::end_turn::EndTurnResult::GameEnded
        ));
        assert_eq!(state.final_turns_remaining, Some(0));
        assert!(state.game_ended);
    }

    #[test]
    fn first_reconnaissance_solo_city_reveal_ends_immediately_when_round_ends() {
        // Case 1: Dummy already announced end of round before P0 reveals the city.
        let mut dummy_announced = crate::setup::create_solo_game_with_scenario(
            42,
            Hero::Arythea,
            mk_data::scenarios::first_reconnaissance(),
            mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE,
        );
        let target_center = prepare_first_reconnaissance_city_reveal(&mut dummy_announced);
        dummy_announced.end_of_round_announced_by =
            Some(PlayerId::from(crate::dummy_player::DUMMY_PLAYER_ID));
        dummy_announced.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);

        assert_eq!(
            execute_explore(&mut dummy_announced, 0, target_center).unwrap(),
            TileId::Core5GreenCity
        );
        assert_eq!(dummy_announced.final_turns_remaining, Some(2));
        assert!(matches!(
            crate::end_turn::end_turn(&mut dummy_announced, 0).unwrap(),
            crate::end_turn::EndTurnResult::GameEnded
        ));
        assert_eq!(dummy_announced.final_turns_remaining, Some(0));
        assert!(dummy_announced.game_ended);

        // Case 2: P0 announces end of round via solo_just_announced on the revealing turn.
        let mut solo_announced = crate::setup::create_solo_game_with_scenario(
            42,
            Hero::Arythea,
            mk_data::scenarios::first_reconnaissance(),
            mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE,
        );
        let p0_id = solo_announced.players[0].id.clone();
        let dummy_deck_len = solo_announced.dummy_player.as_ref().unwrap().deck.len();
        let dummy_discard_len = solo_announced.dummy_player.as_ref().unwrap().discard.len();
        let target_center = prepare_first_reconnaissance_city_reveal(&mut solo_announced);
        solo_announced.players[0].hand.clear();
        solo_announced.players[0].deck.clear();

        assert_eq!(
            execute_explore(&mut solo_announced, 0, target_center).unwrap(),
            TileId::Core5GreenCity
        );
        assert_eq!(solo_announced.final_turns_remaining, Some(2));
        assert!(matches!(
            crate::end_turn::forfeit_turn(&mut solo_announced, 0).unwrap(),
            crate::end_turn::EndTurnResult::GameEnded
        ));
        assert_eq!(solo_announced.end_of_round_announced_by, Some(p0_id));
        assert_eq!(solo_announced.final_turns_remaining, Some(0));
        assert!(solo_announced.game_ended);
        let dummy = solo_announced.dummy_player.as_ref().unwrap();
        assert_eq!(dummy.deck.len(), dummy_deck_len);
        assert_eq!(dummy.discard.len(), dummy_discard_len);
    }
}
