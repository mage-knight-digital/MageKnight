//! Unified site-entry and combat-site validation shared between `legal_actions`
//! and `action_pipeline`.
//!
//! Single source of truth for `EnterSite`, `BurnMonastery`, `PerformIncantation`,
//! and `PursueStragglers` preconditions, plus shared enemy-pile, incantation, and
//! pursuit helpers. All validators return zero-allocation `&'static str` errors so
//! hot-path legal-action enumeration does not allocate on rejection.

use mk_types::enums::{EnemyColor, MazePath, PursuitTarget, SiteType, TimeOfDay, ALL_ENEMY_COLORS};
use mk_types::hex::HexCoord;
use mk_types::ids::PlayerId;
use mk_types::state::{GameState, HexState, PlayerFlags};

use crate::commerce::{self, NonRepInteractionBlock};

// =============================================================================
// Shared enemy-pile, incantation, and pursuit helpers
// =============================================================================

/// Check if a color pile has at least `count` tokens available across draw and discard.
pub(crate) fn pile_has_tokens(state: &GameState, color: EnemyColor, count: u32) -> bool {
    let piles = &state.enemy_tokens;
    let (draw, discard) = match color {
        EnemyColor::Green => (&piles.green_draw, &piles.green_discard),
        EnemyColor::Gray => (&piles.gray_draw, &piles.gray_discard),
        EnemyColor::Brown => (&piles.brown_draw, &piles.brown_discard),
        EnemyColor::Violet => (&piles.violet_draw, &piles.violet_discard),
        EnemyColor::White => (&piles.white_draw, &piles.white_discard),
        EnemyColor::Red => (&piles.red_draw, &piles.red_discard),
    };
    (draw.len() + discard.len()) >= count as usize
}

/// Check if the enemy token piles have enough tokens to satisfy all requested colors,
/// aggregating duplicate color slots (e.g. `[Green, Green, Green]` requires at least 3 Green).
pub(crate) fn piles_have_tokens_for_colors(state: &GameState, colors: &[EnemyColor]) -> bool {
    ALL_ENEMY_COLORS.iter().all(|&color| {
        let required = colors.iter().filter(|&&c| c == color).count() as u32;
        required == 0 || pile_has_tokens(state, color, required)
    })
}

/// Count how many Magical Glade hexes currently hold `player_id`'s Shield token.
pub(crate) fn count_marked_magical_glades(state: &GameState, player_id: &PlayerId) -> usize {
    state
        .map
        .hexes
        .values()
        .filter(|hex| {
            hex.site
                .as_ref()
                .is_some_and(|s| s.site_type == SiteType::MagicalGlade)
                && hex.shield_tokens.contains(player_id)
        })
        .count()
}

/// Ordered enemy token colors to draw for a Druid Nights Incantation with `marked_glades`.
pub(crate) fn incantation_draw_plan(state: &GameState, marked_glades: usize) -> Vec<EnemyColor> {
    let night_number = (1..=state.round)
        .filter(|&r| {
            state
                .scenario_config
                .day_night_sequence
                .time_of_day_for_round(r)
                == TimeOfDay::Night
        })
        .count();
    let mut colors = Vec::new();
    if state.scenario_config.epic_third_night_pair_incantation && night_number >= 3 {
        for _ in 0..marked_glades {
            colors.push(EnemyColor::Brown);
            colors.push(EnemyColor::Red);
        }
    } else if night_number >= 2 {
        colors.resize(marked_glades, EnemyColor::Red);
    } else {
        colors.resize(marked_glades, EnemyColor::Brown);
    }
    colors
}

/// Enemy token colors drawn for a Hunting Stragglers `PursuitTarget` (#499).
pub(crate) fn pursuit_target_colors(target: PursuitTarget) -> &'static [EnemyColor] {
    match target {
        PursuitTarget::Green => &[EnemyColor::Green],
        PursuitTarget::Red => &[EnemyColor::Red],
        PursuitTarget::Both => &[EnemyColor::Green, EnemyColor::Red],
    }
}

// =============================================================================
// Shared outer-guard validation
// =============================================================================

#[derive(Clone, Copy)]
enum SiteActionKind {
    EnterSite,
    BurnMonastery,
    PerformIncantation,
    PursueStragglers,
}

impl SiteActionKind {
    const fn in_combat_err(self) -> &'static str {
        match self {
            Self::EnterSite => "EnterSite: already in combat",
            Self::BurnMonastery => "BurnMonastery: already in combat",
            Self::PerformIncantation => "PerformIncantation: already in combat",
            Self::PursueStragglers => "PursueStragglers: already in combat",
        }
    }

    const fn shared_hex_err(self) -> &'static str {
        match self {
            Self::EnterSite => "EnterSite: cannot enter site while sharing a non-exempt hex",
            Self::BurnMonastery => {
                "BurnMonastery: cannot burn monastery while sharing a non-exempt hex"
            }
            Self::PerformIncantation => {
                "PerformIncantation: cannot perform incantation while sharing a non-exempt hex"
            }
            Self::PursueStragglers => {
                "PursueStragglers: cannot pursue while sharing a non-exempt hex"
            }
        }
    }

    const fn resting_err(self) -> &'static str {
        match self {
            Self::EnterSite => "EnterSite: cannot enter site while resting",
            Self::BurnMonastery => "BurnMonastery: cannot burn monastery while resting",
            Self::PerformIncantation => "PerformIncantation: cannot perform while resting",
            Self::PursueStragglers => "PursueStragglers: cannot pursue while resting",
        }
    }

    const fn state_flags_err(self) -> &'static str {
        match self {
            Self::EnterSite => "EnterSite: cannot enter site in current state",
            Self::BurnMonastery => "BurnMonastery: cannot burn monastery in current state",
            Self::PerformIncantation => "PerformIncantation: cannot perform in current state",
            Self::PursueStragglers => "PursueStragglers: cannot pursue in current state",
        }
    }

    const fn no_position_err(self) -> &'static str {
        match self {
            Self::EnterSite => "EnterSite: player has no position",
            Self::BurnMonastery => "BurnMonastery: no position",
            Self::PerformIncantation => "PerformIncantation: no position",
            Self::PursueStragglers => "PursueStragglers: no position",
        }
    }

    const fn hex_not_found_err(self) -> &'static str {
        match self {
            Self::EnterSite => "EnterSite: hex not found",
            Self::BurnMonastery => "BurnMonastery: hex not found",
            Self::PerformIncantation => "PerformIncantation: hex not found",
            Self::PursueStragglers => "PursueStragglers: hex not found",
        }
    }
}

struct SiteActionContext<'a> {
    coord: HexCoord,
    hex_state: &'a HexState,
}

fn validate_non_rep_block(
    state: &GameState,
    player_idx: usize,
    kind: SiteActionKind,
) -> Result<(), &'static str> {
    match commerce::non_reputation_interaction_block(state, player_idx, false) {
        Some(NonRepInteractionBlock::InCombat) => Err(kind.in_combat_err()),
        Some(NonRepInteractionBlock::SharingNonExemptHex) => Err(kind.shared_hex_err()),
        Some(NonRepInteractionBlock::Resting) => Err(kind.resting_err()),
        None => Ok(()),
    }
}

fn validate_site_action_context<'a>(
    state: &'a GameState,
    player_idx: usize,
    kind: SiteActionKind,
    forbidden_flags: PlayerFlags,
) -> Result<SiteActionContext<'a>, &'static str> {
    validate_non_rep_block(state, player_idx, kind)?;
    let player = &state.players[player_idx];
    if player.flags.intersects(forbidden_flags) {
        return Err(kind.state_flags_err());
    }
    let coord = player.position.ok_or_else(|| kind.no_position_err())?;
    let hex_state = state
        .map
        .hexes
        .get(&coord.key())
        .ok_or_else(|| kind.hex_not_found_err())?;
    Ok(SiteActionContext { coord, hex_state })
}

// =============================================================================
// EnterSite planning
// =============================================================================

/// Validated execution plan for `LegalAction::EnterSite`.
///
/// Exhaustive across all enterable site categories so `action_pipeline::sites`
/// dispatches without a fallback catch-all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SiteEntryPlan {
    /// Unliberated Shades of Tezla location (Magical Glade, Hidden Valley, Graveyard, Necropolis).
    Liberation { coord: HexCoord },
    /// Maze or Labyrinth — opens unit selection or pre-combat move-spending sub-phase.
    MazeOrLabyrinth { coord: HexCoord, site_type: SiteType },
    /// Ancient Ruins with a revealed enemy token (`None` = fight existing hex enemies on re-entry).
    AncientRuins {
        coord: HexCoord,
        draw_colors: Option<&'static [EnemyColor]>,
    },
    /// Dungeon or Tomb (`None` = reveal pre-placed secret site enemy on hex).
    DungeonOrTomb {
        coord: HexCoord,
        draw: Option<(EnemyColor, u32)>,
    },
    /// Occupied unliberated Mine in the Mine Liberation scenario.
    MineLiberation { coord: HexCoord },
    /// Unconquered Monster Den or Spawning Grounds (`None` = fight existing hex enemies).
    MonsterDenOrSpawningGrounds {
        coord: HexCoord,
        draw: Option<(EnemyColor, u32)>,
    },
}

/// Validate all preconditions for `LegalAction::EnterSite` and produce an
/// exhaustive `SiteEntryPlan` before any state mutation or token draw.
pub(crate) fn plan_enter_site(
    state: &GameState,
    player_idx: usize,
) -> Result<SiteEntryPlan, &'static str> {
    let ctx = validate_site_action_context(
        state,
        player_idx,
        SiteActionKind::EnterSite,
        PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN,
    )?;
    let site = ctx
        .hex_state
        .site
        .as_ref()
        .ok_or("EnterSite: no site on hex")?;

    if crate::liberation::is_location_unliberated(state, ctx.coord) {
        return if crate::liberation::can_enter(state, ctx.coord) {
            Ok(SiteEntryPlan::Liberation { coord: ctx.coord })
        } else {
            Err("EnterSite: liberation location has no available guardians")
        };
    }

    match site.site_type {
        SiteType::Maze | SiteType::Labyrinth => {
            let hex_key = ctx.coord.key();
            let path_shields = state.map.maze_path_shields.get(&hex_key);
            let player_id = &state.players[player_idx].id;
            if path_shields.is_some_and(|m| m.values().any(|owner| owner == player_id)) {
                return Err("EnterSite: player already has a shield on this Maze/Labyrinth");
            }
            if path_shields.is_some_and(|m| m.len() >= MazePath::ALL.len()) {
                return Err("EnterSite: all paths in this Maze/Labyrinth are already conquered");
            }
            let enemies_cfg = mk_data::sites::adventure_site_enemies(site.site_type)
                .ok_or("EnterSite: missing Maze enemy config")?;
            if !pile_has_tokens(state, enemies_cfg.color, enemies_cfg.count) {
                return Err("EnterSite: no enemy tokens available for Maze/Labyrinth");
            }
            Ok(SiteEntryPlan::MazeOrLabyrinth {
                coord: ctx.coord,
                site_type: site.site_type,
            })
        }
        SiteType::AncientRuins => {
            if site.is_conquered {
                return Err("EnterSite: ancient ruins already conquered");
            }
            let ruins_token = ctx
                .hex_state
                .ruins_token
                .as_ref()
                .ok_or("EnterSite: no ruins token on hex")?;
            if !ruins_token.is_revealed {
                return Err("EnterSite: ruins token is not revealed");
            }
            let enemy_token =
                match mk_data::ruins_tokens::get_ruins_token(ruins_token.token_id.as_str()) {
                    Some(mk_data::ruins_tokens::RuinsTokenDef::Enemy(e)) => e,
                    _ => return Err("EnterSite: ruins token is not an enemy token"),
                };
            if !ctx.hex_state.enemies.is_empty() {
                Ok(SiteEntryPlan::AncientRuins {
                    coord: ctx.coord,
                    draw_colors: None,
                })
            } else {
                if !piles_have_tokens_for_colors(state, enemy_token.enemy_colors) {
                    return Err("EnterSite: insufficient enemy tokens available for ruins");
                }
                Ok(SiteEntryPlan::AncientRuins {
                    coord: ctx.coord,
                    draw_colors: Some(enemy_token.enemy_colors),
                })
            }
        }
        SiteType::Dungeon | SiteType::Tomb => {
            if state.scenario_config.forbid_conquered_dungeon_reentry && site.is_conquered {
                return Err("EnterSite: conquered dungeon/tomb cannot be re-entered");
            }
            if site.is_secret && !ctx.hex_state.enemies.is_empty() {
                Ok(SiteEntryPlan::DungeonOrTomb {
                    coord: ctx.coord,
                    draw: None,
                })
            } else {
                let config = mk_data::sites::adventure_site_enemies(site.site_type)
                    .ok_or("EnterSite: not an adventure site")?;
                if !pile_has_tokens(state, config.color, config.count) {
                    return Err("EnterSite: no enemy tokens available");
                }
                Ok(SiteEntryPlan::DungeonOrTomb {
                    coord: ctx.coord,
                    draw: Some((config.color, config.count)),
                })
            }
        }
        SiteType::Mine => {
            if !state.scenario_config.mines_require_liberation
                || site.is_conquered
                || ctx.hex_state.enemies.is_empty()
            {
                return Err("EnterSite: mine is not an occupied unliberated mine");
            }
            let has_fightable_enemy = ctx.hex_state.enemies.iter().any(|e| {
                e.token_id.as_str() != mk_data::enemy_piles::SUBSTITUTE_BROWN_TOKEN_ID
                    || pile_has_tokens(state, EnemyColor::Brown, 1)
            });
            if !has_fightable_enemy {
                return Err("EnterSite: no mine guardians available to fight");
            }
            Ok(SiteEntryPlan::MineLiberation { coord: ctx.coord })
        }
        SiteType::MonsterDen | SiteType::SpawningGrounds => {
            if site.is_conquered {
                return Err("EnterSite: adventure site is already conquered");
            }
            if !ctx.hex_state.enemies.is_empty() {
                Ok(SiteEntryPlan::MonsterDenOrSpawningGrounds {
                    coord: ctx.coord,
                    draw: None,
                })
            } else {
                let config = mk_data::sites::adventure_site_enemies(site.site_type)
                    .ok_or("EnterSite: not an adventure site")?;
                if !pile_has_tokens(state, config.color, config.count) {
                    return Err("EnterSite: no enemy tokens available");
                }
                Ok(SiteEntryPlan::MonsterDenOrSpawningGrounds {
                    coord: ctx.coord,
                    draw: Some((config.color, config.count)),
                })
            }
        }
        SiteType::Village
        | SiteType::Monastery
        | SiteType::MagicalGlade
        | SiteType::Keep
        | SiteType::MageTower
        | SiteType::DeepMine
        | SiteType::Portal
        | SiteType::City
        | SiteType::RefugeeCamp
        | SiteType::VolkaresCamp
        | SiteType::HiddenValley
        | SiteType::Necropolis
        | SiteType::Graveyard => Err("EnterSite: site cannot be entered"),
    }
}

// =============================================================================
// BurnMonastery, PerformIncantation, PursueStragglers validators
// =============================================================================

/// Validate all preconditions for `LegalAction::BurnMonastery` before deducting
/// reputation or drawing a Violet enemy token.
pub(crate) fn validate_burn_monastery(
    state: &GameState,
    player_idx: usize,
) -> Result<HexCoord, &'static str> {
    let ctx = validate_site_action_context(
        state,
        player_idx,
        SiteActionKind::BurnMonastery,
        PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN | PlayerFlags::HAS_COMBATTED_THIS_TURN,
    )?;
    let site = ctx
        .hex_state
        .site
        .as_ref()
        .ok_or("BurnMonastery: no site on hex")?;
    if site.site_type != SiteType::Monastery {
        return Err("BurnMonastery: site is not a monastery");
    }
    if site.is_burned {
        return Err("BurnMonastery: monastery is already burned");
    }
    if !pile_has_tokens(state, EnemyColor::Violet, 1) {
        return Err("BurnMonastery: no violet tokens");
    }
    Ok(ctx.coord)
}

/// Validated execution plan for Druid Nights `LegalAction::PerformIncantation`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct IncantationPlan {
    pub coord: HexCoord,
    pub draw_colors: Vec<EnemyColor>,
}

/// Validate all preconditions for `LegalAction::PerformIncantation`.
pub(crate) fn validate_perform_incantation(
    state: &GameState,
    player_idx: usize,
) -> Result<IncantationPlan, &'static str> {
    validate_non_rep_block(state, player_idx, SiteActionKind::PerformIncantation)?;
    if !state.scenario_config.incantation_enabled {
        return Err("PerformIncantation: incantation not enabled");
    }
    if state.time_of_day != TimeOfDay::Night {
        return Err("PerformIncantation: only allowed during Night");
    }
    let player = &state.players[player_idx];
    if player
        .flags
        .intersects(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN | PlayerFlags::KNOCKED_OUT)
    {
        return Err("PerformIncantation: cannot perform in current state");
    }
    if state.night_incantation_players.contains(&player.id) {
        return Err("PerformIncantation: already performed an Incantation this Night");
    }
    let coord = player
        .position
        .ok_or("PerformIncantation: no position")?;
    let hex_state = state
        .map
        .hexes
        .get(&coord.key())
        .ok_or("PerformIncantation: hex not found")?;
    if hex_state
        .site
        .as_ref()
        .is_some_and(|s| mk_data::sites::is_inhabited(s.site_type))
    {
        return Err("PerformIncantation: cannot perform on an inhabited space");
    }
    let marked_glades = count_marked_magical_glades(state, &player.id);
    if marked_glades == 0 {
        return Err("PerformIncantation: player has no marked Magical Glades");
    }
    let draw_colors = incantation_draw_plan(state, marked_glades);
    if !draw_colors
        .iter()
        .any(|&color| pile_has_tokens(state, color, 1))
    {
        return Err("PerformIncantation: no enemy tokens available to draw");
    }
    Ok(IncantationPlan { coord, draw_colors })
}

/// Validated execution plan for Volkare's Camp `LegalAction::PursueStragglers`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PursuitPlan {
    pub coord: HexCoord,
    pub colors: &'static [EnemyColor],
}

/// Validate all preconditions for `LegalAction::PursueStragglers`.
pub(crate) fn validate_pursue_stragglers(
    state: &GameState,
    player_idx: usize,
    target: PursuitTarget,
) -> Result<PursuitPlan, &'static str> {
    let ctx = validate_site_action_context(
        state,
        player_idx,
        SiteActionKind::PursueStragglers,
        PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN | PlayerFlags::KNOCKED_OUT,
    )?;
    let Some(camp) = crate::volkare::conquered_volkare_camp_at_or_adjacent(state, ctx.coord) else {
        return Err("PursueStragglers: not at or adjacent to a conquered Volkare's Camp");
    };
    if camp.pursued_hexes.contains_key(&ctx.coord.key()) {
        return Err("PursueStragglers: hex has already been pursued");
    }
    let colors = pursuit_target_colors(target);
    if !piles_have_tokens_for_colors(state, colors) {
        return Err("PursueStragglers: insufficient enemy tokens in pile");
    }
    Ok(PursuitPlan {
        coord: ctx.coord,
        colors,
    })
}
