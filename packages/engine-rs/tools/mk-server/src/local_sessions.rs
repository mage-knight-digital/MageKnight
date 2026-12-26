//! Persistent local (solo & hotseat) game sessions and reconnect recovery.

use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};
use tokio::sync::oneshot;

use mk_data::heroes::validate_hero_available;
use mk_engine::action_pipeline::{apply_checked_action, initial_events, CheckedApplyError};
use mk_engine::end_turn::{concede_game, ConcedeError};
use mk_engine::legal_actions::interactive_player_id;
use mk_engine::setup::{
    apply_friendly_variants, place_initial_tiles, try_create_multiplayer_auction_game_with_teams,
    try_create_multiplayer_game, try_create_multiplayer_game_with_teams,
    try_create_solo_game_with_scenario,
};
use mk_engine::undo::UndoStack;
use mk_env::training_scenario::{try_create_training_game_with_options, TrainingScenario};
use mk_types::enums::{DayNightSequence, Hero, RampageVariant, VolkareCampTileMode};
use mk_types::events::GameEvent;
use mk_types::ids::PlayerId;
use mk_types::legal_action::LegalAction;
use mk_types::scoring::ExpansionId;
use mk_types::state::{CustomMapConfig, FriendlyGameVariants, GameState};

use crate::lobby::{
    apply_balanced_development, apply_city_level_override, apply_competitive_variants,
    apply_custom_map_override, apply_higher_level_variant_option, apply_megapolis_option,
    apply_volkare_camp_variant, apply_volkare_difficulty_option, build_multiplayer_initial_events,
    constant_time_eq, generate_opaque_token, make_player_state_update, resolve_seed,
    validate_multiplayer_scenario, LobbyError,
};
use crate::protocol::{
    LaunchMode, NewGamePlayer, ServerMessage, DEFAULT_PLAYER_ID, ERR_ACTION_NOT_LEGAL,
    ERR_CONCEDE_NOT_ALLOWED, ERR_INTERNAL, ERR_INVALID_SESSION, ERR_LOCAL_SESSION_NOT_FOUND,
    ERR_SERVER_AT_CAPACITY,
    ERR_SESSION_SUPERSEDED, ERR_STALE_EPOCH, MAX_ONLINE_PLAYERS, MIN_ONLINE_PLAYERS,
    PLAYER_ID_PREFIX,
};

pub const DEFAULT_MAX_LOCAL_SESSIONS: usize = 1024;
pub const DEFAULT_MAX_LOCAL_SESSIONS_PER_CALLER: usize = 8;
pub const DEFAULT_DISCONNECTED_TTL: Duration = Duration::from_secs(15 * 60);
const MAX_RETAINED_EVENT_BATCHES: usize = 64;

/// Parse a scenario string: either a public named preset or (when dev debug is
/// enabled) a raw JSON `TrainingScenario`.
fn parse_scenario_string(s: &str, dev_debug_enabled: bool) -> Result<TrainingScenario, LobbyError> {
    match TrainingScenario::preset(s) {
        Some(preset) => Ok(preset),
        None if !dev_debug_enabled => Err(LobbyError::DebugUnavailable(
            "Custom scenarios are unavailable for this server or session.".to_string(),
        )),
        None => serde_json::from_str(s)
            .map_err(|e| LobbyError::InvalidPayload(format!("Unknown preset '{s}' and invalid JSON: {e}"))),
    }
}

fn merge_enabled_expansions(target: &mut Vec<ExpansionId>, extra: &[ExpansionId]) {
    for &exp in extra {
        if !target.contains(&exp) {
            target.push(exp);
        }
    }
}

// =============================================================================
// Solo / Hotseat game session
// =============================================================================

#[derive(Debug)]
pub(crate) struct GameSession {
    pub(crate) state: GameState,
    pub(crate) undo_stack: UndoStack,
    view: SessionView,
    /// Pending events from the last action, consumed by `make_update`.
    pending_events: Vec<GameEvent>,
    /// Bounded history of committed `(epoch, events)` batches for disconnect recovery.
    retained_event_batches: VecDeque<(u64, Vec<GameEvent>)>,
}

#[derive(Debug)]
enum SessionView {
    Solo { player_id: PlayerId },
    Hotseat,
}

impl GameSession {
    pub(crate) fn new_solo_with_options(
        seed: u32,
        hero: Hero,
        scenario: &TrainingScenario,
        enabled_expansions: &[ExpansionId],
        options: LocalSessionOptions,
    ) -> Result<Self, LobbyError> {
        let LocalSessionOptions {
            balanced_development: _,
            just_fame_variant,
            city_level,
            starting_level,
            higher_level_influence_per_level,
            volkare_combat_level,
            volkare_race_level,
            variants,
            megapolis,
            random_cities,
            ambush_variant,
            random_tile_orientation,
            pursuit_variant,
            rampage_variant,
            draft_at_start,
            interactive_combat_enabled,
            volkare_camp_tile: _,
            control_over_offers,
            action_upgrades,
            auction_heroes,
            friendly_variants,
            custom_map,
        } = options;
        if auction_heroes {
            return Err(LobbyError::InvalidScenario(
                "Auctioning the Heroes is only available for multiplayer games (2-5 players)."
                    .to_string(),
            ));
        }
        if starting_level.is_some() || higher_level_influence_per_level.is_some() {
            return Err(LobbyError::InvalidPayload(
                "Higher-Level Start variant is not supported on training drills.".to_string(),
            ));
        }
        if volkare_combat_level.is_some() || volkare_race_level.is_some() {
            return Err(LobbyError::InvalidPayload(
                "Volkare difficulty options are not supported on training drills.".to_string(),
            ));
        }
        if variants.as_ref().is_some_and(|v| !v.is_empty()) {
            return Err(LobbyError::InvalidScenario(
                "Competitive catch-up variants are only available for competitive multiplayer games (2-4 players)."
                    .to_string(),
            ));
        }
        if megapolis.is_some() {
            return Err(LobbyError::InvalidPayload(
                "Megapolis variant is not supported on training drills.".to_string(),
            ));
        }
        if custom_map.is_some() {
            return Err(LobbyError::InvalidMapConfig(
                "Custom map configuration is not supported on training drills.".to_string(),
            ));
        }
        if rampage_variant != RampageVariant::None {
            return Err(LobbyError::InvalidPayload(
                "Rampage! variant is not supported on training drills.".to_string(),
            ));
        }
        if action_upgrades {
            return Err(LobbyError::InvalidPayload(
                "Action Upgrades is not supported for training drills.".to_string(),
            ));
        }
        if draft_at_start {
            return Err(LobbyError::InvalidPayload(
                "Drafting at the Start variant is not supported on training drills.".to_string(),
            ));
        }
        if interactive_combat_enabled {
            return Err(LobbyError::InvalidPayload(
                "Interactive Combat requires at least 2 players.".to_string(),
            ));
        }
        let mut result = try_create_training_game_with_options(
            seed,
            hero,
            scenario,
            enabled_expansions,
            just_fame_variant,
            random_tile_orientation,
        )
        .map_err(LobbyError::InvalidPayload)?;
        result.state.scenario_config.ambush_variant |= ambush_variant;
        result.state.scenario_config.control_over_offers = control_over_offers;
        if let Some(level) = city_level {
            apply_city_level_override(&mut result.state.scenario_config, Some(level))?;
            result.state.city_level = level;
        }
        if random_cities {
            result.state.scenario_config.random_cities = true;
            result.state.map.tile_deck.city_colors = mk_data::tiles::build_city_colors_pool(
                &result.state.scenario_config,
                &mut result.state.rng,
            );
        }
        result.state.scenario_config.pursuit_variant |= pursuit_variant;
        apply_friendly_variants(&mut result.state.scenario_config, friendly_variants);
        let events = initial_events(&result.state, seed, hero);
        Ok(Self {
            state: result.state,
            undo_stack: result.undo_stack,
            view: SessionView::Solo {
                player_id: PlayerId::from(DEFAULT_PLAYER_ID),
            },
            pending_events: events,
            retained_event_batches: VecDeque::new(),
        })
    }

    /// Solo game for a named engine scenario (e.g. `solo_conquest`).
    #[cfg(test)]
    pub(crate) fn new_solo_scenario(
        seed: u32,
        hero: Hero,
        scenario_id: &str,
        enabled_expansions: &[ExpansionId],
        day_night_sequence: DayNightSequence,
        just_fame_variant: bool,
    ) -> Result<Self, String> {
        Self::new_solo_scenario_with_options(
            seed,
            hero,
            scenario_id,
            enabled_expansions,
            day_night_sequence,
            LocalSessionOptions {
                balanced_development: false,
                just_fame_variant,
                city_level: None,
                starting_level: None,
                higher_level_influence_per_level: None,
                volkare_combat_level: None,
                volkare_race_level: None,
                variants: None,
                megapolis: None,
                random_cities: false,
                ambush_variant: false,
                random_tile_orientation: false,
                pursuit_variant: false,
                rampage_variant: RampageVariant::None,
                draft_at_start: false,
                interactive_combat_enabled: false,
                volkare_camp_tile: None,
                control_over_offers: false,
                action_upgrades: false,
                auction_heroes: false,
                friendly_variants: FriendlyGameVariants::default(),
                custom_map: None,
            },
        )
        .map_err(|e| e.message())
    }

    pub(crate) fn new_solo_scenario_with_options(
        seed: u32,
        hero: Hero,
        scenario_id: &str,
        enabled_expansions: &[ExpansionId],
        day_night_sequence: DayNightSequence,
        options: LocalSessionOptions,
    ) -> Result<Self, LobbyError> {
        let LocalSessionOptions {
            balanced_development: _,
            just_fame_variant,
            city_level,
            starting_level,
            higher_level_influence_per_level,
            volkare_combat_level,
            volkare_race_level,
            variants,
            megapolis,
            random_cities,
            ambush_variant,
            random_tile_orientation,
            pursuit_variant,
            rampage_variant,
            draft_at_start,
            interactive_combat_enabled,
            volkare_camp_tile,
            control_over_offers,
            action_upgrades,
            auction_heroes,
            friendly_variants,
            custom_map,
        } = options;
        if auction_heroes {
            return Err(LobbyError::InvalidScenario(
                "Auctioning the Heroes is only available for multiplayer games (2-5 players)."
                    .to_string(),
            ));
        }
        if interactive_combat_enabled {
            return Err(LobbyError::InvalidPayload(
                "Interactive Combat requires at least 2 players.".to_string(),
            ));
        }
        day_night_sequence
            .validate()
            .map_err(LobbyError::InvalidPayload)?;
        let mut scenario_config = mk_data::scenarios::get_scenario(scenario_id)
            .ok_or_else(|| LobbyError::InvalidPayload(format!("Unknown scenarioId '{scenario_id}'.")))?;
        if scenario_config.min_players > 1 {
            return Err(LobbyError::InvalidPayload(format!(
                "Scenario '{scenario_id}' requires {}-{} players, got 1.",
                scenario_config.min_players, scenario_config.max_players
            )));
        }

        merge_enabled_expansions(&mut scenario_config.enabled_expansions, enabled_expansions);
        scenario_config.day_night_sequence = day_night_sequence;
        scenario_config.just_fame_variant = just_fame_variant;
        scenario_config.random_cities = random_cities;
        scenario_config.ambush_variant |= ambush_variant;
        scenario_config.random_tile_orientation = random_tile_orientation;
        scenario_config.pursuit_variant |= pursuit_variant;
        scenario_config.rampage_variant = rampage_variant;
        if draft_at_start {
            mk_data::scenarios::apply_draft_at_start_variant(&mut scenario_config);
        }
        scenario_config.control_over_offers = control_over_offers;
        if action_upgrades {
            mk_data::scenarios::apply_action_upgrades_variant(&mut scenario_config);
        }
        apply_friendly_variants(&mut scenario_config, friendly_variants);
        apply_city_level_override(&mut scenario_config, city_level)?;
        apply_volkare_camp_variant(&mut scenario_config, volkare_camp_tile)?;
        apply_higher_level_variant_option(
            &mut scenario_config,
            starting_level,
            higher_level_influence_per_level,
        )?;
        apply_volkare_difficulty_option(
            &mut scenario_config,
            1,
            volkare_combat_level,
            volkare_race_level,
        )?;
        apply_competitive_variants(&mut scenario_config, 1, variants)?;
        apply_megapolis_option(&mut scenario_config, megapolis)?;
        apply_custom_map_override(&mut scenario_config, custom_map.as_ref())?;
        let mut state =
            try_create_solo_game_with_scenario(seed, hero, scenario_config, scenario_id)
                .map_err(|e| LobbyError::InvalidPayload(e.to_string()))?;
        place_initial_tiles(&mut state);
        let events = initial_events(&state, seed, hero);
        Ok(Self {
            state,
            undo_stack: UndoStack::new(),
            view: SessionView::Solo {
                player_id: PlayerId::from(DEFAULT_PLAYER_ID),
            },
            pending_events: events,
            retained_event_batches: VecDeque::new(),
        })
    }

    #[cfg(test)]
    pub(crate) fn new_hotseat(
        seed: u32,
        scenario_id: &str,
        players: &[NewGamePlayer],
        enabled_expansions: &[ExpansionId],
        day_night_sequence: DayNightSequence,
        balanced_development: Option<bool>,
        just_fame_variant: bool,
    ) -> Result<Self, LobbyError> {
        Self::new_hotseat_with_options(
            seed,
            scenario_id,
            players,
            enabled_expansions,
            day_night_sequence,
            balanced_development,
            LocalSessionOptions {
                balanced_development: false,
                just_fame_variant,
                city_level: None,
                starting_level: None,
                higher_level_influence_per_level: None,
                volkare_combat_level: None,
                volkare_race_level: None,
                variants: None,
                megapolis: None,
                random_cities: false,
                ambush_variant: false,
                random_tile_orientation: false,
                pursuit_variant: false,
                rampage_variant: RampageVariant::None,
                draft_at_start: false,
                interactive_combat_enabled: false,
                volkare_camp_tile: None,
                control_over_offers: false,
                action_upgrades: false,
                auction_heroes: false,
                friendly_variants: FriendlyGameVariants::default(),
                custom_map: None,
            },
        )
    }

    pub(crate) fn new_hotseat_with_options(
        seed: u32,
        scenario_id: &str,
        players: &[NewGamePlayer],
        enabled_expansions: &[ExpansionId],
        day_night_sequence: DayNightSequence,
        balanced_development: Option<bool>,
        options: LocalSessionOptions,
    ) -> Result<Self, LobbyError> {
        let LocalSessionOptions {
            balanced_development: _,
            just_fame_variant,
            city_level,
            starting_level,
            higher_level_influence_per_level,
            volkare_combat_level,
            volkare_race_level,
            variants,
            megapolis,
            random_cities,
            ambush_variant,
            random_tile_orientation,
            pursuit_variant,
            rampage_variant,
            draft_at_start,
            interactive_combat_enabled,
            volkare_camp_tile,
            control_over_offers,
            action_upgrades,
            auction_heroes,
            friendly_variants,
            custom_map,
        } = options;
        if auction_heroes {
            return Err(LobbyError::InvalidPayload(
                "Use new_hotseat_auction_with_options when auctionHeroes is enabled.".to_string(),
            ));
        }
        if control_over_offers {
            return Err(LobbyError::InvalidPayload(
                "Control Over the Offers is only available in solo games.".to_string(),
            ));
        }
        day_night_sequence
            .validate()
            .map_err(LobbyError::InvalidPayload)?;
        let player_count = players.len();
        if !(MIN_ONLINE_PLAYERS..=MAX_ONLINE_PLAYERS).contains(&player_count) {
            return Err(LobbyError::InvalidPayload(format!(
                "Hotseat requires {MIN_ONLINE_PLAYERS}-{MAX_ONLINE_PLAYERS} players, got {player_count}."
            )));
        }

        for (index, player) in players.iter().enumerate() {
            let expected_player_id = format!("{PLAYER_ID_PREFIX}{index}");
            if player.player_id != expected_player_id {
                return Err(LobbyError::InvalidPayload(format!(
                    "Hotseat player at seat {} must use playerId '{}'.",
                    index + 1,
                    expected_player_id
                )));
            }
        }

        let mut scenario_config = validate_multiplayer_scenario(player_count, scenario_id)
            .map_err(|e| LobbyError::InvalidPayload(e.message()))?;

        merge_enabled_expansions(&mut scenario_config.enabled_expansions, enabled_expansions);
        scenario_config.day_night_sequence = day_night_sequence;
        scenario_config.just_fame_variant = just_fame_variant;
        scenario_config.random_cities = random_cities;
        scenario_config.ambush_variant |= ambush_variant;
        scenario_config.random_tile_orientation = random_tile_orientation;
        scenario_config.pursuit_variant |= pursuit_variant;
        if action_upgrades {
            mk_data::scenarios::apply_action_upgrades_variant(&mut scenario_config);
        }
        scenario_config.rampage_variant = rampage_variant;
        if draft_at_start {
            mk_data::scenarios::apply_draft_at_start_variant(&mut scenario_config);
        }
        scenario_config.interactive_combat_enabled =
            interactive_combat_enabled && player_count >= 2;
        apply_friendly_variants(&mut scenario_config, friendly_variants);
        apply_balanced_development(&mut scenario_config, balanced_development.unwrap_or(false))?;
        apply_city_level_override(&mut scenario_config, city_level)?;
        apply_volkare_camp_variant(&mut scenario_config, volkare_camp_tile)?;
        apply_higher_level_variant_option(
            &mut scenario_config,
            starting_level,
            higher_level_influence_per_level,
        )?;
        apply_volkare_difficulty_option(
            &mut scenario_config,
            player_count,
            volkare_combat_level,
            volkare_race_level,
        )?;
        apply_competitive_variants(&mut scenario_config, player_count, variants)?;
        apply_megapolis_option(&mut scenario_config, megapolis)?;
        apply_custom_map_override(&mut scenario_config, custom_map.as_ref())?;
        let heroes: Vec<Hero> = players.iter().map(|player| player.hero).collect();
        let any_team = players.iter().any(|player| player.team.is_some());
        let all_teams = players.iter().all(|player| player.team.is_some());
        let mut state = if scenario_config.teams_enabled {
            let assigned: Option<Vec<mk_types::enums::Team>> = if all_teams {
                Some(players.iter().filter_map(|p| p.team).collect())
            } else if any_team {
                return Err(LobbyError::TeamNotBalanced(
                    "All 4 players must specify a team when any team is set.".to_string(),
                ));
            } else {
                None
            };
            try_create_multiplayer_game_with_teams(
                seed,
                &heroes,
                assigned.as_deref(),
                scenario_config,
                scenario_id,
            )
            .map_err(|e| match e {
                mk_engine::setup::SetupError::InvalidTeamAssignment(msg) => {
                    LobbyError::TeamNotBalanced(msg)
                }
                other => LobbyError::InvalidPayload(other.to_string()),
            })?
        } else {
            if any_team {
                return Err(LobbyError::TeamsNotSupported);
            }
            try_create_multiplayer_game(seed, &heroes, scenario_config, scenario_id)
                .map_err(|e| LobbyError::InvalidPayload(e.to_string()))?
        };
        place_initial_tiles(&mut state);
        let first_hero = heroes
            .first()
            .copied()
            .ok_or_else(|| {
                LobbyError::InvalidPayload("Hotseat requires at least one hero.".to_string())
            })?;
        let events = build_multiplayer_initial_events(&state, seed, first_hero);

        Ok(Self {
            state,
            undo_stack: UndoStack::new(),
            view: SessionView::Hotseat,
            pending_events: events,
            retained_event_batches: VecDeque::new(),
        })
    }

    pub(crate) fn new_hotseat_auction_with_options(
        seed: u32,
        scenario_id: &str,
        player_count: usize,
        teams: Option<&[mk_types::enums::Team]>,
        enabled_expansions: &[ExpansionId],
        day_night_sequence: DayNightSequence,
        options: LocalSessionOptions,
    ) -> Result<Self, LobbyError> {
        let LocalSessionOptions {
            balanced_development,
            just_fame_variant,
            city_level,
            starting_level,
            higher_level_influence_per_level,
            volkare_combat_level,
            volkare_race_level,
            variants,
            megapolis,
            random_cities,
            ambush_variant,
            random_tile_orientation,
            pursuit_variant,
            rampage_variant,
            draft_at_start,
            interactive_combat_enabled,
            volkare_camp_tile,
            control_over_offers,
            action_upgrades,
            auction_heroes: _,
            friendly_variants,
            custom_map,
        } = options;
        if control_over_offers {
            return Err(LobbyError::InvalidPayload(
                "Control Over the Offers is only available in solo games.".to_string(),
            ));
        }
        day_night_sequence
            .validate()
            .map_err(LobbyError::InvalidPayload)?;
        if !(MIN_ONLINE_PLAYERS..=MAX_ONLINE_PLAYERS).contains(&player_count) {
            return Err(LobbyError::InvalidPayload(format!(
                "Hotseat Auctioning the Heroes requires {MIN_ONLINE_PLAYERS}-{MAX_ONLINE_PLAYERS} players, got {player_count}."
            )));
        }
        let mut scenario_config = validate_multiplayer_scenario(player_count, scenario_id)
            .map_err(|e| LobbyError::InvalidPayload(e.message()))?;
        merge_enabled_expansions(&mut scenario_config.enabled_expansions, enabled_expansions);
        scenario_config.day_night_sequence = day_night_sequence;
        scenario_config.just_fame_variant = just_fame_variant;
        scenario_config.random_cities = random_cities;
        scenario_config.ambush_variant |= ambush_variant;
        scenario_config.random_tile_orientation = random_tile_orientation;
        scenario_config.pursuit_variant = pursuit_variant;
        scenario_config.rampage_variant = rampage_variant;
        if draft_at_start {
            mk_data::scenarios::apply_draft_at_start_variant(&mut scenario_config);
        }
        scenario_config.interactive_combat_enabled =
            interactive_combat_enabled && player_count >= 2;
        if action_upgrades {
            mk_data::scenarios::apply_action_upgrades_variant(&mut scenario_config);
        }
        apply_friendly_variants(&mut scenario_config, friendly_variants);
        apply_balanced_development(&mut scenario_config, balanced_development)?;
        apply_city_level_override(&mut scenario_config, city_level)?;
        apply_volkare_camp_variant(&mut scenario_config, volkare_camp_tile)?;
        apply_higher_level_variant_option(
            &mut scenario_config,
            starting_level,
            higher_level_influence_per_level,
        )?;
        apply_volkare_difficulty_option(
            &mut scenario_config,
            player_count,
            volkare_combat_level,
            volkare_race_level,
        )?;
        apply_competitive_variants(&mut scenario_config, player_count, variants)?;
        apply_megapolis_option(&mut scenario_config, megapolis)?;
        apply_custom_map_override(&mut scenario_config, custom_map.as_ref())?;
        let mut state = try_create_multiplayer_auction_game_with_teams(
            seed,
            player_count,
            teams,
            scenario_config,
            scenario_id,
        )
        .map_err(|e| match e {
            mk_engine::setup::SetupError::InvalidTeamAssignment(msg) => {
                LobbyError::TeamNotBalanced(msg)
            }
            other => LobbyError::InvalidPayload(other.to_string()),
        })?;
        place_initial_tiles(&mut state);
        let events = build_multiplayer_initial_events(&state, seed, Hero::Arythea);

        Ok(Self {
            state,
            undo_stack: UndoStack::new(),
            view: SessionView::Hotseat,
            pending_events: events,
            retained_event_batches: VecDeque::new(),
        })
    }

    fn push_retained_events(&mut self, epoch: u64, events: Vec<GameEvent>) {
        if events.is_empty() {
            return;
        }
        self.retained_event_batches.push_back((epoch, events));
        while self.retained_event_batches.len() > MAX_RETAINED_EVENT_BATCHES {
            self.retained_event_batches.pop_front();
        }
    }

    pub(crate) fn make_update(&mut self) -> ServerMessage {
        let player_idx = self.view_player_idx();
        let events = std::mem::take(&mut self.pending_events);
        self.push_retained_events(self.state.action_epoch, events.clone());
        make_player_state_update(&self.state, &self.undo_stack, player_idx, events)
    }

    /// Authoritative snapshot for reconnecting clients, replaying only committed
    /// events newer than `last_observed_epoch` (or empty if already up-to-date).
    pub(crate) fn make_snapshot_update(&self, last_observed_epoch: Option<u64>) -> ServerMessage {
        let player_idx = self.view_player_idx();
        let missed_events: Vec<GameEvent> = match last_observed_epoch {
            Some(seen) if seen >= self.state.action_epoch => Vec::new(),
            Some(seen) => self
                .retained_event_batches
                .iter()
                .filter(|(epoch, _)| *epoch > seen)
                .flat_map(|(_, batch)| batch.iter().cloned())
                .collect(),
            None => self
                .retained_event_batches
                .iter()
                .flat_map(|(_, batch)| batch.iter().cloned())
                .collect(),
        };
        make_player_state_update(&self.state, &self.undo_stack, player_idx, missed_events)
    }

    fn resolve_action_player_idx(&self, action: &LegalAction) -> usize {
        if matches!(self.view, SessionView::Hotseat) {
            if matches!(action, LegalAction::CancelCooperativeProposal) {
                if let Some(proposal) = self.state.pending_cooperative_assault.as_ref() {
                    if proposal.proposer_idx < self.state.players.len() {
                        return proposal.proposer_idx;
                    }
                }
            }
            if matches!(action, LegalAction::CancelVolkareCoop) {
                if let Some(coop) = self.state.pending_volkare_coop.as_ref() {
                    if coop.proposer_idx < self.state.players.len() {
                        return coop.proposer_idx;
                    }
                }
            }
        }
        self.view_player_idx()
    }

    pub(crate) fn apply_action(
        &mut self,
        action: &LegalAction,
        epoch: u64,
    ) -> Result<(), CheckedApplyError> {
        let player_idx = self.resolve_action_player_idx(action);
        let result = apply_checked_action(
            &mut self.state,
            &mut self.undo_stack,
            player_idx,
            action,
            epoch,
        )?;
        self.pending_events = result.events;
        Ok(())
    }

    pub(crate) fn concede(&mut self) -> Result<(), ConcedeError> {
        let player_idx = self.view_player_idx();
        let events = concede_game(&mut self.state, &mut self.undo_stack, player_idx)?;
        self.pending_events = events;
        Ok(())
    }

    pub(crate) fn view_player_idx(&self) -> usize {
        let player_id = match &self.view {
            SessionView::Solo { player_id } => player_id.clone(),
            SessionView::Hotseat => self.hotseat_active_player_id(),
        };

        self.state
            .players
            .iter()
            .position(|player| player.id == player_id)
            .unwrap_or(0)
    }

    pub(crate) fn hotseat_active_player_id(&self) -> PlayerId {
        interactive_player_id(&self.state)
            .cloned()
            .unwrap_or_else(|| self.first_player_id())
    }

    fn first_player_id(&self) -> PlayerId {
        self.state
            .players
            .first()
            .map(|player| player.id.clone())
            .unwrap_or_else(|| PlayerId::from(DEFAULT_PLAYER_ID))
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct LocalSessionOptions {
    pub(crate) just_fame_variant: bool,
    pub(crate) balanced_development: bool,
    pub(crate) city_level: Option<u32>,
    pub(crate) random_cities: bool,
    pub(crate) ambush_variant: bool,
    pub(crate) random_tile_orientation: bool,
    pub(crate) pursuit_variant: bool,
    pub(crate) rampage_variant: RampageVariant,
    pub(crate) draft_at_start: bool,
    pub(crate) interactive_combat_enabled: bool,
    pub(crate) volkare_camp_tile: Option<VolkareCampTileMode>,
    pub(crate) control_over_offers: bool,
    pub(crate) action_upgrades: bool,
    pub(crate) starting_level: Option<u32>,
    pub(crate) higher_level_influence_per_level: Option<u32>,
    pub(crate) volkare_combat_level: Option<mk_types::enums::VolkareCombatLevel>,
    pub(crate) volkare_race_level: Option<mk_types::enums::VolkareRaceLevel>,
    pub(crate) variants: Option<mk_types::state::CompetitiveVariantsConfig>,
    pub(crate) auction_heroes: bool,
    pub(crate) friendly_variants: FriendlyGameVariants,
    pub(crate) megapolis: Option<mk_types::state::MegapolisConfig>,
    pub(crate) custom_map: Option<CustomMapConfig>,
}

#[derive(Debug, Default)]
pub(crate) struct NewGameParams {
    pub(crate) hero: Option<Hero>,
    pub(crate) seed: Option<u32>,
    pub(crate) scenario: Option<String>,
    pub(crate) launch_mode: Option<LaunchMode>,
    pub(crate) scenario_id: Option<String>,
    pub(crate) players: Option<Vec<NewGamePlayer>>,
    pub(crate) enabled_expansions: Option<Vec<ExpansionId>>,
    pub(crate) day_night_sequence: Option<DayNightSequence>,
    pub(crate) balanced_development: Option<bool>,
    pub(crate) dev_debug_enabled: bool,
    pub(crate) just_fame_variant: Option<bool>,
    pub(crate) random_cities: Option<bool>,
    pub(crate) ambush_variant: Option<bool>,
    pub(crate) random_tile_orientation: Option<bool>,
    pub(crate) pursuit_variant: Option<bool>,
    pub(crate) rampage_variant: Option<RampageVariant>,
    pub(crate) draft_at_start: Option<bool>,
    pub(crate) interactive_combat_enabled: Option<bool>,
    pub(crate) volkare_camp_tile: Option<VolkareCampTileMode>,
    pub(crate) control_over_offers: Option<bool>,
    pub(crate) action_upgrades: Option<bool>,
    pub(crate) city_level: Option<u32>,
    pub(crate) starting_level: Option<u32>,
    pub(crate) higher_level_influence_per_level: Option<u32>,
    pub(crate) volkare_combat_level: Option<mk_types::enums::VolkareCombatLevel>,
    pub(crate) volkare_race_level: Option<mk_types::enums::VolkareRaceLevel>,
    pub(crate) variants: Option<mk_types::state::CompetitiveVariantsConfig>,
    pub(crate) auction_heroes: Option<bool>,
    pub(crate) player_count: Option<usize>,
    pub(crate) friendly_variants: Option<FriendlyGameVariants>,
    pub(crate) megapolis: Option<mk_types::state::MegapolisConfig>,
    pub(crate) custom_map: Option<CustomMapConfig>,
}

pub(crate) fn create_session_from_new_game(
    params: NewGameParams,
) -> Result<GameSession, LobbyError> {
    if let Some(level) = params.city_level {
        if !mk_data::city_garrison::is_valid_city_level(level) {
            return Err(LobbyError::InvalidCityLevel(level));
        }
    }
    let seed = resolve_seed(params.seed);
    let enabled_expansions = params.enabled_expansions.unwrap_or_default();
    let day_night_sequence = params.day_night_sequence.unwrap_or_default();
    let balanced_development = params.balanced_development;
    let options = LocalSessionOptions {
        just_fame_variant: params.just_fame_variant.unwrap_or(false),
        balanced_development: params.balanced_development.unwrap_or(false),
        city_level: params.city_level,
        starting_level: params.starting_level,
        higher_level_influence_per_level: params.higher_level_influence_per_level,
        volkare_combat_level: params.volkare_combat_level,
        volkare_race_level: params.volkare_race_level,
        variants: params.variants,
        megapolis: params.megapolis,
        random_cities: params.random_cities.unwrap_or(false),
        ambush_variant: params.ambush_variant.unwrap_or(false),
        random_tile_orientation: params.random_tile_orientation.unwrap_or(false),
        pursuit_variant: params.pursuit_variant.unwrap_or(false),
        rampage_variant: params.rampage_variant.unwrap_or_default(),
        draft_at_start: params.draft_at_start.unwrap_or(false),
        interactive_combat_enabled: params.interactive_combat_enabled.unwrap_or(false),
        volkare_camp_tile: params.volkare_camp_tile,
        control_over_offers: params.control_over_offers.unwrap_or(false),
        action_upgrades: params.action_upgrades.unwrap_or(false),
        auction_heroes: params.auction_heroes.unwrap_or(false),
        friendly_variants: params.friendly_variants.unwrap_or_default(),
        custom_map: params.custom_map,
    };

    match params.launch_mode.unwrap_or(LaunchMode::Solo) {
        LaunchMode::Solo => {
            if balanced_development.unwrap_or(false) {
                return Err(LobbyError::InvalidScenario(
                    "Balanced Development scoring is only available for cooperative scenarios."
                        .to_string(),
                ));
            }
            let hero = params
                .hero
                .ok_or_else(|| LobbyError::InvalidPayload("Solo new_game requires hero.".to_string()))?;
            // A training preset (drills) takes precedence; otherwise a named
            // engine scenario; otherwise the default full game.
            match (params.scenario.as_deref(), params.scenario_id.as_deref()) {
                (Some(s), _) if !s.is_empty() => {
                    if options.action_upgrades {
                        return Err(LobbyError::InvalidPayload(
                            "Action Upgrades is not supported for training drills.".to_string(),
                        ));
                    }
                    validate_hero_available(hero, &enabled_expansions)
                        .map_err(|e| LobbyError::InvalidPayload(e.to_string()))?;
                    let training_scenario =
                        parse_scenario_string(s, params.dev_debug_enabled)?;
                    GameSession::new_solo_with_options(
                        seed,
                        hero,
                        &training_scenario,
                        &enabled_expansions,
                        options,
                    )
                }
                (_, Some(id)) if !id.is_empty() => GameSession::new_solo_scenario_with_options(
                    seed,
                    hero,
                    id,
                    &enabled_expansions,
                    day_night_sequence,
                    options,
                ),
                _ => GameSession::new_solo_scenario_with_options(
                    seed,
                    hero,
                    mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE,
                    &enabled_expansions,
                    day_night_sequence,
                    options,
                ),
            }
        }
        LaunchMode::Hotseat => {
            if params.scenario.as_deref().is_some_and(|s| !s.is_empty()) {
                return Err(LobbyError::InvalidPayload(
                    "Hotseat new_game does not support training scenario overrides.".to_string(),
                ));
            }
            let scenario_id = params.scenario_id.ok_or_else(|| {
                LobbyError::InvalidPayload("Hotseat new_game requires scenarioId.".to_string())
            })?;
            if options.auction_heroes {
                let player_count = params
                    .player_count
                    .or_else(|| params.players.as_ref().map(Vec::len))
                    .ok_or_else(|| {
                        LobbyError::InvalidPayload(
                            "Hotseat Auctioning the Heroes requires playerCount or players."
                                .to_string(),
                        )
                    })?;
                let teams = params.players.as_ref().and_then(|players| {
                    let any_team = players.iter().any(|p| p.team.is_some());
                    any_team.then(|| players.iter().filter_map(|p| p.team).collect::<Vec<_>>())
                });
                if let Some(ref players) = params.players {
                    let any_team = players.iter().any(|p| p.team.is_some());
                    let all_teams = players.iter().all(|p| p.team.is_some());
                    if any_team && !all_teams {
                        return Err(LobbyError::TeamNotBalanced(
                            "All 4 players must specify a team when any team is set.".to_string(),
                        ));
                    }
                    if players.len() != player_count {
                        return Err(LobbyError::InvalidPayload(
                            "players length must match playerCount.".to_string(),
                        ));
                    }
                }
                GameSession::new_hotseat_auction_with_options(
                    seed,
                    &scenario_id,
                    player_count,
                    teams.as_deref(),
                    &enabled_expansions,
                    day_night_sequence,
                    options,
                )
            } else {
                let players = params.players.ok_or_else(|| {
                    LobbyError::InvalidPayload("Hotseat new_game requires players.".to_string())
                })?;
                GameSession::new_hotseat_with_options(
                    seed,
                    &scenario_id,
                    &players,
                    &enabled_expansions,
                    day_night_sequence,
                    balanced_development,
                    options,
                )
            }
        }
        LaunchMode::Online => {
            if options.control_over_offers {
                return Err(LobbyError::InvalidPayload(
                    "Control Over the Offers is only available in solo games.".to_string(),
                ));
            }
            Err(LobbyError::InvalidPayload(
                "Online launch mode uses POST /games or create_room / join_game.".into(),
            ))
        }
    }
}

// =============================================================================
// Local session registry (reconnect persistence for solo & hotseat)
// =============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AttachedLocalSession {
    pub(crate) session_id: String,
    pub(crate) conn_id: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum LocalSessionError {
    NotFound,
    InvalidSession,
    SessionSuperseded,
    StaleEpoch { expected: u64, got: u64 },
    ActionNotLegal,
    ConcedeNotAllowed(ConcedeError),
    ServerAtCapacity,
    Internal(String),
}

impl From<CheckedApplyError> for LocalSessionError {
    fn from(err: CheckedApplyError) -> Self {
        match err {
            CheckedApplyError::StaleActionSet { expected, got } => {
                Self::StaleEpoch { expected, got }
            }
            CheckedApplyError::ActionNotLegal => Self::ActionNotLegal,
            CheckedApplyError::InternalError(msg) => Self::Internal(msg),
        }
    }
}

impl LocalSessionError {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Self::NotFound => ERR_LOCAL_SESSION_NOT_FOUND,
            Self::InvalidSession => ERR_INVALID_SESSION,
            Self::SessionSuperseded => ERR_SESSION_SUPERSEDED,
            Self::StaleEpoch { .. } => ERR_STALE_EPOCH,
            Self::ActionNotLegal => ERR_ACTION_NOT_LEGAL,
            Self::ConcedeNotAllowed(_) => ERR_CONCEDE_NOT_ALLOWED,
            Self::ServerAtCapacity => ERR_SERVER_AT_CAPACITY,
            Self::Internal(_) => ERR_INTERNAL,
        }
    }

    pub(crate) fn message(&self) -> String {
        match self {
            Self::NotFound => "Local game session was not found or has expired.".to_string(),
            Self::InvalidSession => "Local session credentials are invalid.".to_string(),
            Self::SessionSuperseded => {
                "This local game session was resumed on another connection.".to_string()
            }
            Self::StaleEpoch { expected, got } => {
                format!("Stale epoch: state is at {expected}, you sent {got}. Re-fetch actions.")
            }
            Self::ActionNotLegal => "Action is not legal in the current state.".to_string(),
            Self::ConcedeNotAllowed(err) => err.to_string(),
            Self::ServerAtCapacity => {
                "The game server is currently at local session capacity. Please try again in a moment."
                    .to_string()
            }
            Self::Internal(msg) => format!("Internal error: {msg}"),
        }
    }

    pub(crate) fn to_server_error(&self) -> ServerMessage {
        ServerMessage::error_with_code(self.message(), self.code())
    }
}

#[derive(Debug)]
struct LocalSessionEntry {
    owner_key: String,
    session_token: String,
    session: GameSession,
    active_conn_id: Option<u64>,
    disconnected_at: Option<Instant>,
    supersede_tx: Option<oneshot::Sender<()>>,
}

#[derive(Debug)]
pub(crate) struct LocalSessionRegistry {
    sessions: BTreeMap<String, LocalSessionEntry>,
    next_conn_id: u64,
    max_sessions: usize,
    max_sessions_per_caller: usize,
    disconnected_ttl: Duration,
}

impl Default for LocalSessionRegistry {
    fn default() -> Self {
        Self::with_config(
            DEFAULT_MAX_LOCAL_SESSIONS,
            DEFAULT_MAX_LOCAL_SESSIONS_PER_CALLER,
            DEFAULT_DISCONNECTED_TTL,
        )
    }
}

#[derive(Clone, Copy)]
pub(crate) struct AbandonTarget<'a> {
    pub(crate) session_id: &'a str,
    pub(crate) session_token: &'a str,
}

impl LocalSessionRegistry {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn with_config(
        max_sessions: usize,
        max_sessions_per_caller: usize,
        disconnected_ttl: Duration,
    ) -> Self {
        Self {
            sessions: BTreeMap::new(),
            next_conn_id: 0,
            max_sessions,
            max_sessions_per_caller,
            disconnected_ttl,
        }
    }

    pub(crate) fn prune_expired(&mut self, now: Instant) {
        let ttl = self.disconnected_ttl;
        self.sessions.retain(|_, entry| {
            if entry.active_conn_id.is_some() {
                return true;
            }
            entry
                .disconnected_at
                .is_none_or(|ts| now.saturating_duration_since(ts) < ttl)
        });
    }

    fn resolve_reusable_session_id(
        &self,
        replacing: Option<&AttachedLocalSession>,
        abandon: Option<AbandonTarget<'_>>,
    ) -> Result<Option<String>, LocalSessionError> {
        if let Some(binding) = replacing {
            let still_owned = self
                .sessions
                .get(&binding.session_id)
                .is_some_and(|entry| entry.active_conn_id == Some(binding.conn_id));
            if !still_owned {
                return Err(LocalSessionError::SessionSuperseded);
            }
            return Ok(Some(binding.session_id.clone()));
        }

        if let Some(target) = abandon {
            if let Some(entry) = self.sessions.get(target.session_id) {
                if constant_time_eq(&entry.session_token, target.session_token) {
                    return Ok(Some(target.session_id.to_string()));
                }
            }
        }

        Ok(None)
    }

    pub(crate) fn can_admit(
        &mut self,
        owner_key: &str,
        replacing: Option<&AttachedLocalSession>,
        abandon: Option<AbandonTarget<'_>>,
        now: Instant,
    ) -> Result<(), LocalSessionError> {
        self.prune_expired(now);

        let reusable_id = self.resolve_reusable_session_id(replacing, abandon)?;

        let caller_count = self
            .sessions
            .iter()
            .filter(|(id, entry)| {
                reusable_id.as_deref() != Some(id.as_str()) && entry.owner_key == owner_key
            })
            .count();
        if caller_count >= self.max_sessions_per_caller {
            return Err(LocalSessionError::ServerAtCapacity);
        }

        let active_total = self
            .sessions
            .keys()
            .filter(|id| reusable_id.as_deref() != Some(id.as_str()))
            .count();
        if active_total >= self.max_sessions {
            let reclaimable_ended = self
                .sessions
                .iter()
                .filter(|(id, entry)| {
                    reusable_id.as_deref() != Some(id.as_str())
                        && entry.active_conn_id.is_none()
                        && entry.session.state.game_ended
                })
                .count();
            if active_total.saturating_sub(reclaimable_ended) >= self.max_sessions {
                return Err(LocalSessionError::ServerAtCapacity);
            }
        }

        Ok(())
    }

    fn generate_unique_session_id(&self) -> Result<String, LocalSessionError> {
        for _ in 0..64 {
            let candidate = generate_opaque_token().map_err(LocalSessionError::Internal)?;
            if !self.sessions.contains_key(&candidate) {
                return Ok(candidate);
            }
        }
        Err(LocalSessionError::Internal(
            "Failed to generate a unique local session ID.".to_string(),
        ))
    }

    #[cfg(test)]
    pub(crate) fn create_session(
        &mut self,
        session: GameSession,
        now: Instant,
    ) -> Result<
        (
            AttachedLocalSession,
            String,
            oneshot::Receiver<()>,
            ServerMessage,
        ),
        LocalSessionError,
    > {
        self.create_session_for_owner(session, "test", None, None, now)
    }

    pub(crate) fn create_session_for_owner(
        &mut self,
        mut session: GameSession,
        owner_key: impl Into<String>,
        replacing: Option<&AttachedLocalSession>,
        abandon: Option<AbandonTarget<'_>>,
        now: Instant,
    ) -> Result<
        (
            AttachedLocalSession,
            String,
            oneshot::Receiver<()>,
            ServerMessage,
        ),
        LocalSessionError,
    > {
        let owner_key = owner_key.into();
        self.can_admit(&owner_key, replacing, abandon, now)?;
        let reusable_id = self.resolve_reusable_session_id(replacing, abandon)?;

        let session_id = self.generate_unique_session_id()?;
        let session_token = generate_opaque_token().map_err(LocalSessionError::Internal)?;
        self.next_conn_id += 1;
        let conn_id = self.next_conn_id;
        let update = session.make_update();
        let (supersede_tx, supersede_rx) = oneshot::channel();

        if let Some(old_id) = reusable_id {
            if let Some(mut old_entry) = self.sessions.remove(&old_id) {
                if replacing.is_none_or(|r| r.session_id != old_id) {
                    if let Some(tx) = old_entry.supersede_tx.take() {
                        let _ = tx.send(());
                    }
                }
            }
        }

        if self.sessions.len() >= self.max_sessions {
            self.sessions.retain(|_, entry| {
                !(entry.active_conn_id.is_none() && entry.session.state.game_ended)
            });
        }

        self.sessions.insert(
            session_id.clone(),
            LocalSessionEntry {
                owner_key,
                session_token: session_token.clone(),
                session,
                active_conn_id: Some(conn_id),
                disconnected_at: None,
                supersede_tx: Some(supersede_tx),
            },
        );

        Ok((
            AttachedLocalSession {
                session_id,
                conn_id,
            },
            session_token,
            supersede_rx,
            update,
        ))
    }

    pub(crate) fn resume_session(
        &mut self,
        session_id: &str,
        session_token: &str,
        last_observed_epoch: Option<u64>,
        now: Instant,
    ) -> Result<(AttachedLocalSession, oneshot::Receiver<()>, ServerMessage), LocalSessionError>
    {
        self.prune_expired(now);

        let entry = self
            .sessions
            .get_mut(session_id)
            .ok_or(LocalSessionError::NotFound)?;

        if !constant_time_eq(&entry.session_token, session_token) {
            return Err(LocalSessionError::InvalidSession);
        }

        self.next_conn_id += 1;
        let conn_id = self.next_conn_id;
        let (supersede_tx, supersede_rx) = oneshot::channel();
        entry.active_conn_id = Some(conn_id);
        entry.disconnected_at = None;
        if let Some(previous_tx) = entry.supersede_tx.replace(supersede_tx) {
            let _ = previous_tx.send(());
        }

        let snapshot = entry.session.make_snapshot_update(last_observed_epoch);
        Ok((
            AttachedLocalSession {
                session_id: session_id.to_string(),
                conn_id,
            },
            supersede_rx,
            snapshot,
        ))
    }

    pub(crate) fn apply_action(
        &mut self,
        binding: &AttachedLocalSession,
        action: &LegalAction,
        epoch: u64,
        now: Instant,
    ) -> Result<ServerMessage, LocalSessionError> {
        self.prune_expired(now);

        let entry = self
            .sessions
            .get_mut(&binding.session_id)
            .ok_or(LocalSessionError::NotFound)?;

        if entry.active_conn_id != Some(binding.conn_id) {
            return Err(LocalSessionError::SessionSuperseded);
        }

        entry.session.apply_action(action, epoch)?;
        Ok(entry.session.make_update())
    }

    pub(crate) fn concede(
        &mut self,
        binding: &AttachedLocalSession,
        now: Instant,
    ) -> Result<ServerMessage, LocalSessionError> {
        self.prune_expired(now);

        let entry = self
            .sessions
            .get_mut(&binding.session_id)
            .ok_or(LocalSessionError::NotFound)?;

        if entry.active_conn_id != Some(binding.conn_id) {
            return Err(LocalSessionError::SessionSuperseded);
        }

        entry
            .session
            .concede()
            .map_err(LocalSessionError::ConcedeNotAllowed)?;
        Ok(entry.session.make_update())
    }

    pub(crate) fn detach_connection(&mut self, binding: &AttachedLocalSession, now: Instant) {
        if let Some(entry) = self.sessions.get_mut(&binding.session_id) {
            if entry.active_conn_id == Some(binding.conn_id) {
                entry.active_conn_id = None;
                entry.disconnected_at = Some(now);
                entry.supersede_tx = None;
            }
        }
    }

    pub(crate) fn abandon_session(&mut self, binding: &AttachedLocalSession) {
        let should_remove = self
            .sessions
            .get(&binding.session_id)
            .is_some_and(|entry| entry.active_conn_id == Some(binding.conn_id));
        if should_remove {
            self.sessions.remove(&binding.session_id);
        }
    }
}
