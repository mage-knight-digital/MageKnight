//! Room registry, pre-game lobby state, session bootstrap, and online gameplay orchestration.

use axum::http::StatusCode;
use mk_engine::action_pipeline::{apply_checked_action, CheckedApplyError};
use mk_engine::client_state::to_client_state;
use mk_engine::end_turn::{concede_game, ConcedeError};
use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
use mk_engine::setup::{
    apply_friendly_variants, create_multiplayer_game, place_initial_tiles,
    try_create_multiplayer_auction_game_with_teams,
    try_create_multiplayer_game_with_teams,
};
use mk_engine::undo::UndoStack;
use mk_types::enums::{DayNightSequence, Hero, RampageVariant, Team, VolkareCampTileMode};
use mk_types::events::GameEvent;
use mk_types::ids::PlayerId;
use mk_types::legal_action::LegalAction;
use mk_types::scoring::AchievementMode;
use mk_types::state::{CustomMapConfig, FriendlyGameVariants, GameState, ScenarioConfig};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::{mpsc, oneshot};

use crate::protocol::{
    default_multiplayer_scenario_id, LobbySlot, LobbyState, LobbyStatus, RoomBootstrapResponse,
    ServerMessage, DEFAULT_PLAYER_ID, ERR_ACTION_NOT_LEGAL, ERR_CONCEDE_NOT_ALLOWED,
    ERR_DEBUG_UNAVAILABLE, ERR_GAME_ALREADY_STARTED, ERR_GAME_FULL, ERR_GAME_NOT_FOUND,
    ERR_GAME_NOT_STARTED, ERR_HERO_ALREADY_TAKEN, ERR_HERO_NOT_AVAILABLE, ERR_INTERNAL,
    ERR_INVALID_MAP_CONFIG, ERR_INVALID_PAYLOAD, ERR_INVALID_PLAYER_COUNT, ERR_INVALID_SCENARIO,
    ERR_INVALID_SESSION, ERR_NOT_IN_LOBBY, ERR_NOT_IN_ROOM, ERR_SERVER_AT_CAPACITY,
    ERR_SESSION_SUPERSEDED, ERR_SLOW_CLIENT, ERR_STALE_EPOCH, ERR_TEAMS_NOT_SUPPORTED,
    ERR_TEAM_NOT_BALANCED, MAX_ONLINE_PLAYERS, MIN_ONLINE_PLAYERS, PLAYER_ID_PREFIX,
    PROTOCOL_VERSION, REDACTED_ONLINE_SEED,
};

const GAME_ID_ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const GAME_ID_LEN: usize = 6;
const SESSION_TOKEN_BYTES: usize = 16;

pub const CONNECTION_QUEUE_CAPACITY: usize = 64;
pub const MIN_CONNECTION_QUEUE_CAPACITY: usize = 3;
pub const DEFAULT_MAX_ROOMS: usize = 1024;
pub const DEFAULT_ABANDONED_LOBBY_TTL: Duration = Duration::from_secs(15 * 60);
pub const DEFAULT_DISCONNECTED_GAME_TTL: Duration = Duration::from_secs(30 * 60);
pub const DEFAULT_ENDED_GAME_TTL: Duration = Duration::from_secs(5 * 60);
pub const ROOM_PRUNE_INTERVAL: Duration = Duration::from_secs(60);

static GENERATED_SEED_COUNTER: AtomicU32 = AtomicU32::new(0);

// =============================================================================
// Shared session/seed/scenario helpers
// =============================================================================

pub fn resolve_seed(seed: Option<u32>) -> u32 {
    seed.unwrap_or_else(generate_seed)
}

fn generate_seed() -> u32 {
    let mut bytes = [0u8; 4];
    if getrandom::fill(&mut bytes).is_ok() {
        return u32::from_le_bytes(bytes);
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or(0);
    let counter = GENERATED_SEED_COUNTER.fetch_add(1, Ordering::Relaxed);
    let mixed = nanos ^ nanos.rotate_left(17) ^ u64::from(counter);
    (mixed as u32) ^ ((mixed >> 32) as u32)
}

pub fn validate_multiplayer_scenario(
    player_count: usize,
    scenario_id: &str,
) -> Result<ScenarioConfig, LobbyError> {
    if !(MIN_ONLINE_PLAYERS..=MAX_ONLINE_PLAYERS).contains(&player_count) {
        return Err(LobbyError::InvalidPlayerCount(player_count));
    }

    let config = mk_data::scenarios::get_scenario(scenario_id)
        .ok_or_else(|| LobbyError::InvalidScenario(format!("Unknown scenarioId '{scenario_id}'.")))?;

    let count_u32 = player_count as u32;
    if count_u32 < config.min_players || count_u32 > config.max_players {
        return Err(LobbyError::InvalidScenario(format!(
            "Scenario '{scenario_id}' requires {}-{} players, got {player_count}.",
            config.min_players, config.max_players
        )));
    }

    Ok(config)
}

/// Validates and applies the Balanced Development scoring variant (`CoopLowestOnly`).
///
/// Only cooperative scenarios (`AchievementMode::is_coop()`) may enable Balanced Development.
pub fn apply_balanced_development(
    config: &mut ScenarioConfig,
    balanced_development: bool,
) -> Result<(), LobbyError> {
    if !balanced_development {
        return Ok(());
    }
    if let Some(scoring) = config.scoring_config.as_mut() {
        if scoring.achievements.mode.is_coop() {
            scoring.achievements.mode = AchievementMode::CoopLowestOnly;
            return Ok(());
        }
    }
    Err(LobbyError::InvalidScenario(
        "Balanced Development scoring is only available for cooperative scenarios.".to_string(),
    ))
}

/// Validates and applies an optional city level override (`1..=11`).
///
/// Rejects scenarios where cities cannot be entered or are friendly (no assaultable
/// garrison). Clears `city_levels` when overriding so scenarios with per-reveal
/// defaults (e.g. `solo_conquest`'s `[5, 8]`) apply `level` uniformly to every city.
pub fn apply_city_level_override(
    config: &mut ScenarioConfig,
    city_level: Option<u32>,
) -> Result<(), LobbyError> {
    let Some(level) = city_level else {
        return Ok(());
    };
    if !mk_data::city_garrison::is_valid_city_level(level) {
        return Err(LobbyError::InvalidCityLevel(level));
    }
    if !config.cities_can_be_entered
        || config.cities_friendly_no_leader
        || config.destroyed_cities
        || config.faction_tile_rules != mk_types::enums::FactionTileRules::None
    {
        return Err(LobbyError::InvalidScenario(
            "City level override is only available for scenarios with assaultable cities."
                .to_string(),
        ));
    }
    config.default_city_level = level;
    config.city_levels.clear();
    Ok(())
}

/// Validates and applies the optional Lost Legion "Volkare's Camp in Place of a City"
/// variant (`#499`).
///
/// Rejects non-`Excluded` modes on scenarios without assaultable unconquered cities
/// (`city_tile_count == 0`, `!cities_can_be_entered`, `cities_friendly_no_leader`,
/// or `destroyed_cities`) or non-city-replacement tile modes. Merges
/// `ExpansionId::LostLegion` into `enabled_expansions` when activated.
pub fn apply_volkare_camp_variant(
    config: &mut ScenarioConfig,
    mode: Option<VolkareCampTileMode>,
) -> Result<(), LobbyError> {
    let Some(mode) = mode else {
        return Ok(());
    };
    if config.volkare_camp_tile.is_city_replacement() && mode != config.volkare_camp_tile {
        return Err(LobbyError::InvalidScenario(
            "This scenario already requires Volkare's Camp as a city slot and cannot override its mode."
                .to_string(),
        ));
    }
    if mode == VolkareCampTileMode::Excluded {
        return Ok(());
    }
    if config.city_tile_count == 0
        || !config.cities_can_be_entered
        || config.cities_friendly_no_leader
        || config.destroyed_cities
        || !mode.is_city_replacement()
    {
        return Err(LobbyError::InvalidScenario(
            "Volkare's Camp city-replacement variant is only available for conquest scenarios with assaultable cities."
                .to_string(),
        ));
    }
    config.volkare_camp_tile = mode;
    if !config
        .enabled_expansions
        .contains(&mk_types::scoring::ExpansionId::LostLegion)
    {
        config
            .enabled_expansions
            .push(mk_types::scoring::ExpansionId::LostLegion);
    }
    Ok(())
}

/// Validates and applies the optional Shades of Tezla "Starting at a Higher Level" variant.
///
/// Rejects `higher_level_influence_per_level` when `starting_level` is omitted, and delegates
/// range checks (`2..=10` level, `0..=20` influence per level) to `mk-data`.
pub fn apply_higher_level_variant_option(
    config: &mut ScenarioConfig,
    starting_level: Option<u32>,
    higher_level_influence_per_level: Option<u32>,
) -> Result<(), LobbyError> {
    match (starting_level, higher_level_influence_per_level) {
        (None, Some(_)) => Err(LobbyError::InvalidScenario(
            "higherLevelInfluencePerLevel requires startingLevel to be set.".to_string(),
        )),
        (None, None) => Ok(()),
        (Some(level), influence_per_level) => {
            mk_data::scenarios::apply_higher_level_variant(config, level, influence_per_level)
                .map_err(LobbyError::InvalidScenario)
        }
    }
}

/// Validates and applies optional Volkare's Return / Blitz / Quest difficulty selectors.
pub fn apply_volkare_difficulty_option(
    config: &mut ScenarioConfig,
    player_count: usize,
    combat_level: Option<mk_types::enums::VolkareCombatLevel>,
    race_level: Option<mk_types::enums::VolkareRaceLevel>,
) -> Result<(), LobbyError> {
    if combat_level.is_none() && race_level.is_none() {
        return Ok(());
    }
    if config.volkare_quest.is_some() {
        let difficulty = mk_types::state::VolkareDifficultyConfig {
            combat_level: combat_level.unwrap_or(mk_types::enums::VolkareCombatLevel::Heroic),
            race_level: race_level.unwrap_or(mk_types::enums::VolkareRaceLevel::Tight),
        };
        mk_data::scenarios::apply_volkare_quest_difficulty(config, player_count, difficulty);
        return Ok(());
    }
    if config.volkare_return.is_none() {
        return Err(LobbyError::InvalidScenario(
            "Volkare difficulty options require a Volkare scenario.".to_string(),
        ));
    }
    let difficulty = mk_types::state::VolkareDifficultyConfig {
        combat_level: combat_level.unwrap_or_default(),
        race_level: race_level.unwrap_or_default(),
    };
    mk_data::scenarios::apply_volkare_difficulty(config, player_count, difficulty);
    Ok(())
}

/// Validates and applies competitive catch-up variant settings (`#503`, `#504`, `#505`).
pub fn apply_competitive_variants(
    config: &mut ScenarioConfig,
    player_count: usize,
    variants: Option<mk_types::state::CompetitiveVariantsConfig>,
) -> Result<(), LobbyError> {
    let Some(variants) = variants else {
        return Ok(());
    };
    let leader_variant_count = usize::from(variants.magical_seals.is_some())
        + usize::from(variants.ghostly_attacks)
        + usize::from(variants.envy_and_pity.is_some());
    if leader_variant_count > 1 {
        return Err(LobbyError::InvalidScenario(
            "Slowing Down the Leader variants (Magical Seals, Envy & Pity, and Ghostly Attacks) are mutually exclusive."
                .to_string(),
        ));
    }
    if variants.magical_seals.is_some() {
        if player_count < MIN_ONLINE_PLAYERS || mk_data::scenarios::is_cooperative_scenario(config) {
            return Err(LobbyError::InvalidScenario(
                "Magical Seals variant is only available for competitive multiplayer games (2-4 players)."
                    .to_string(),
            ));
        }
        if config.starting_level > 1 {
            return Err(LobbyError::InvalidScenario(
                "Magical Seals variant cannot be combined with Starting at a Higher Level."
                    .to_string(),
            ));
        }
    }
    if variants.ghostly_attacks
        && (player_count < MIN_ONLINE_PLAYERS || mk_data::scenarios::is_cooperative_scenario(config))
    {
        return Err(LobbyError::InvalidScenario(
            "Ghostly Attacks variant is only available for competitive multiplayer games (2-4 players)."
                .to_string(),
        ));
    }
    if variants.envy_and_pity.is_some()
        && (player_count < MIN_ONLINE_PLAYERS
            || mk_data::scenarios::is_cooperative_scenario(config))
    {
        return Err(LobbyError::InvalidScenario(
            "Envy & Pity variant is only available for competitive multiplayer games (2-4 players)."
                .to_string(),
        ));
    }
    config.variants = variants;
    Ok(())
}

/// Validates and applies the optional Megapolis (Double City) variant configuration.
pub fn apply_megapolis_option(
    config: &mut ScenarioConfig,
    megapolis: Option<mk_types::state::MegapolisConfig>,
) -> Result<(), LobbyError> {
    if let Some(megapolis) = megapolis {
        mk_data::scenarios::apply_megapolis_config(config, megapolis)
            .map_err(LobbyError::InvalidScenario)?;
    }
    Ok(())
}

/// Validates and applies optional custom map shape / tile count overrides.
/// Returns the normalized override containing only fields that differ from the
/// scenario's defaults (`None` when omitted or matching defaults).
pub fn apply_custom_map_override(
    config: &mut ScenarioConfig,
    custom_map: Option<&CustomMapConfig>,
) -> Result<Option<CustomMapConfig>, LobbyError> {
    let Some(custom) = custom_map else {
        return Ok(None);
    };
    let defaults = config.clone();
    mk_engine::setup::validate_and_apply_custom_map(config, custom)
        .map_err(|err| LobbyError::InvalidMapConfig(err.to_string()))?;
    Ok(mk_engine::setup::normalize_custom_map(&defaults, custom))
}

pub fn build_multiplayer_initial_events(
    state: &GameState,
    seed: u32,
    first_hero: Hero,
) -> Vec<GameEvent> {
    if let Some(ref auction) = state.hero_auction {
        return vec![GameEvent::HeroAuctionStarted {
            selection_order: auction.selection_order.clone(),
        }];
    }
    let active_player_id = mk_engine::legal_actions::active_player_id(state)
        .cloned()
        .or_else(|| state.turn_order.first().cloned())
        .unwrap_or_else(|| PlayerId::from(DEFAULT_PLAYER_ID));
    vec![
        GameEvent::GameStarted {
            seed,
            hero: first_hero,
        },
        GameEvent::TurnStarted {
            player_id: active_player_id,
            round: state.round,
            time_of_day: state.time_of_day,
        },
    ]
}

pub fn make_player_state_update(
    state: &GameState,
    undo_stack: &UndoStack,
    player_idx: usize,
    events: Vec<GameEvent>,
) -> ServerMessage {
    let player_id = state.players[player_idx].id.clone();
    let client_state = to_client_state(state, &player_id);
    let action_set = enumerate_legal_actions_with_undo(state, player_idx, undo_stack);
    ServerMessage::StateUpdate {
        epoch: action_set.epoch,
        legal_actions: action_set.actions,
        state: Box::new(client_state),
        events,
    }
}

// =============================================================================
// Errors
// =============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LobbyError {
    InvalidPlayerCount(usize),
    InvalidCityLevel(u32),
    InvalidMapConfig(String),
    InvalidPayload(String),
    InvalidScenario(String),
    DebugUnavailable(String),
    GameNotFound(String),
    GameAlreadyStarted(String),
    GameNotStarted(String),
    GameFull(String),
    InvalidSession,
    SessionSuperseded,
    SlowClient,
    HeroAlreadyTaken(Hero),
    HeroNotAvailable(mk_data::heroes::HeroSelectionError),
    TeamsNotSupported,
    TeamNotBalanced(String),
    NotInLobby,
    PlayerNotInRoom,
    StaleEpoch { expected: u64, got: u64 },
    ActionNotLegal,
    ConcedeNotAllowed(ConcedeError),
    ServerAtCapacity,
    Internal(String),
}

impl From<CheckedApplyError> for LobbyError {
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

impl LobbyError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidPlayerCount(_) => ERR_INVALID_PLAYER_COUNT,
            Self::InvalidCityLevel(_) | Self::InvalidPayload(_) => ERR_INVALID_PAYLOAD,
            Self::InvalidMapConfig(_) => ERR_INVALID_MAP_CONFIG,
            Self::InvalidScenario(_) => ERR_INVALID_SCENARIO,
            Self::DebugUnavailable(_) => ERR_DEBUG_UNAVAILABLE,
            Self::GameNotFound(_) => ERR_GAME_NOT_FOUND,
            Self::GameAlreadyStarted(_) => ERR_GAME_ALREADY_STARTED,
            Self::GameNotStarted(_) => ERR_GAME_NOT_STARTED,
            Self::GameFull(_) => ERR_GAME_FULL,
            Self::InvalidSession => ERR_INVALID_SESSION,
            Self::SessionSuperseded => ERR_SESSION_SUPERSEDED,
            Self::SlowClient => ERR_SLOW_CLIENT,
            Self::HeroAlreadyTaken(_) => ERR_HERO_ALREADY_TAKEN,
            Self::HeroNotAvailable(_) => ERR_HERO_NOT_AVAILABLE,
            Self::TeamsNotSupported => ERR_TEAMS_NOT_SUPPORTED,
            Self::TeamNotBalanced(_) => ERR_TEAM_NOT_BALANCED,
            Self::NotInLobby => ERR_NOT_IN_LOBBY,
            Self::PlayerNotInRoom => ERR_NOT_IN_ROOM,
            Self::StaleEpoch { .. } => ERR_STALE_EPOCH,
            Self::ActionNotLegal => ERR_ACTION_NOT_LEGAL,
            Self::ConcedeNotAllowed(_) => ERR_CONCEDE_NOT_ALLOWED,
            Self::ServerAtCapacity => ERR_SERVER_AT_CAPACITY,
            Self::Internal(_) => ERR_INTERNAL,
        }
    }

    pub fn message(&self) -> String {
        match self {
            Self::InvalidPlayerCount(count) => {
                format!(
                    "Online games require {MIN_ONLINE_PLAYERS}-{MAX_ONLINE_PLAYERS} players, got {count}."
                )
            }
            Self::InvalidCityLevel(level) => {
                format!(
                    "City level must be between {} and {}, got {level}.",
                    mk_data::city_garrison::MIN_CITY_LEVEL,
                    mk_data::city_garrison::MAX_CITY_LEVEL,
                )
            }
            Self::InvalidMapConfig(reason)
            | Self::InvalidPayload(reason)
            | Self::InvalidScenario(reason)
            | Self::DebugUnavailable(reason) => reason.clone(),
            Self::GameNotFound(game_id) => {
                format!("Game '{game_id}' was not found or has expired.")
            }
            Self::GameAlreadyStarted(game_id) => {
                format!("Game '{game_id}' has already started.")
            }
            Self::GameNotStarted(game_id) => {
                format!("Game '{game_id}' has not started yet.")
            }
            Self::GameFull(game_id) => format!("Game '{game_id}' is full."),
            Self::InvalidSession => "Invalid or unknown session token.".to_string(),
            Self::SessionSuperseded => {
                "Session has been superseded by a newer connection.".to_string()
            }
            Self::SlowClient => {
                "Connection fell behind and was closed. Reconnect to resync.".to_string()
            }
            Self::HeroAlreadyTaken(hero) => format!("Hero '{hero:?}' is already taken."),
            Self::HeroNotAvailable(err) => err.to_string(),
            Self::TeamsNotSupported => {
                "Team selection is only available for team scenarios.".to_string()
            }
            Self::TeamNotBalanced(reason) => reason.clone(),
            Self::NotInLobby => "Room is no longer in the lobby phase.".to_string(),
            Self::PlayerNotInRoom => "Player is not part of this room.".to_string(),
            Self::StaleEpoch { expected, got } => {
                format!("Stale epoch: state is at {expected}, you sent {got}. Re-fetch actions.")
            }
            Self::ActionNotLegal => "Action is not currently legal for this player.".to_string(),
            Self::ConcedeNotAllowed(err) => err.to_string(),
            Self::ServerAtCapacity => "Server room capacity reached. Try again later.".to_string(),
            Self::Internal(msg) => format!("Internal error: {msg}"),
        }
    }

    pub fn http_status(&self) -> StatusCode {
        match self {
            Self::InvalidPlayerCount(_)
            | Self::InvalidCityLevel(_)
            | Self::InvalidMapConfig(_)
            | Self::InvalidPayload(_)
            | Self::InvalidScenario(_)
            | Self::HeroAlreadyTaken(_)
            | Self::HeroNotAvailable(_)
            | Self::TeamsNotSupported
            | Self::TeamNotBalanced(_)
            | Self::NotInLobby
            | Self::ActionNotLegal => StatusCode::BAD_REQUEST,
            Self::InvalidSession => StatusCode::UNAUTHORIZED,
            Self::DebugUnavailable(_) => StatusCode::FORBIDDEN,
            Self::GameNotFound(_) | Self::PlayerNotInRoom => StatusCode::NOT_FOUND,
            Self::GameAlreadyStarted(_)
            | Self::GameNotStarted(_)
            | Self::GameFull(_)
            | Self::SessionSuperseded
            | Self::ConcedeNotAllowed(_)
            | Self::StaleEpoch { .. } => StatusCode::CONFLICT,
            Self::ServerAtCapacity | Self::SlowClient => StatusCode::SERVICE_UNAVAILABLE,
            Self::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

// =============================================================================
// Random ID / token generation & normalization
// =============================================================================

fn normalize_game_id(game_id: &str) -> String {
    game_id.trim().to_ascii_uppercase()
}

pub(crate) fn constant_time_eq(a: &str, b: &str) -> bool {
    let a_bytes = a.as_bytes();
    let b_bytes = b.as_bytes();
    let max_len = a_bytes.len().max(b_bytes.len());
    let mut diff = a_bytes.len() ^ b_bytes.len();
    for i in 0..max_len {
        let ab = a_bytes.get(i).copied().unwrap_or(0);
        let bb = b_bytes.get(i).copied().unwrap_or(0);
        diff |= usize::from(ab ^ bb);
    }
    diff == 0
}

pub(crate) fn generate_opaque_token() -> Result<String, String> {
    let mut bytes = [0u8; SESSION_TOKEN_BYTES];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    let mut out = String::with_capacity(SESSION_TOKEN_BYTES * 2);
    for byte in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{byte:02x}");
    }
    Ok(out)
}

fn generate_game_id(existing: &BTreeMap<String, RoomEntry>) -> Result<String, LobbyError> {
    let mut bytes = [0u8; GAME_ID_LEN];
    for _ in 0..64 {
        getrandom::fill(&mut bytes).map_err(|e| LobbyError::Internal(e.to_string()))?;
        let candidate: String = bytes
            .iter()
            .map(|b| GAME_ID_ALPHABET[(*b as usize) % GAME_ID_ALPHABET.len()] as char)
            .collect();
        if !existing.contains_key(&candidate) {
            return Ok(candidate);
        }
    }
    Err(LobbyError::Internal(
        "Failed to generate a unique game ID.".to_string(),
    ))
}

fn generate_session_token() -> Result<String, LobbyError> {
    generate_opaque_token().map_err(LobbyError::Internal)
}

// =============================================================================
// Room & Lobby State
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionCloseReason {
    Superseded,
    SlowClient,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoomLifecycleConfig {
    pub max_rooms: usize,
    pub abandoned_lobby_ttl: Duration,
    pub disconnected_game_ttl: Duration,
    pub ended_game_ttl: Duration,
    pub connection_queue_capacity: usize,
}

impl Default for RoomLifecycleConfig {
    fn default() -> Self {
        Self {
            max_rooms: DEFAULT_MAX_ROOMS,
            abandoned_lobby_ttl: DEFAULT_ABANDONED_LOBBY_TTL,
            disconnected_game_ttl: DEFAULT_DISCONNECTED_GAME_TTL,
            ended_game_ttl: DEFAULT_ENDED_GAME_TTL,
            connection_queue_capacity: CONNECTION_QUEUE_CAPACITY,
        }
    }
}

#[cfg(test)]
#[derive(Debug, Clone)]
pub struct ManualClock(std::sync::Arc<std::sync::Mutex<Instant>>);

#[cfg(test)]
impl ManualClock {
    pub fn new(initial: Instant) -> Self {
        Self(std::sync::Arc::new(std::sync::Mutex::new(initial)))
    }

    pub fn now(&self) -> Instant {
        *self.0.lock().expect("manual clock lock poisoned")
    }

    pub fn advance(&self, delta: Duration) {
        let mut guard = self.0.lock().expect("manual clock lock poisoned");
        *guard += delta;
    }
}

#[derive(Debug)]
enum RoomClock {
    System,
    #[cfg(test)]
    Manual(ManualClock),
}

impl RoomClock {
    fn now(&self) -> Instant {
        match self {
            Self::System => Instant::now(),
            #[cfg(test)]
            Self::Manual(clock) => clock.now(),
        }
    }
}

#[derive(Debug, Clone)]
struct RoomSlot {
    player_id: Option<String>,
    session_token: Option<String>,
    hero_id: Option<Hero>,
    team: Option<Team>,
    team_confirmed: bool,
    last_disconnect_reason: Option<(u64, ConnectionCloseReason)>,
}

impl RoomSlot {
    fn open(team: Option<Team>) -> Self {
        Self {
            player_id: None,
            session_token: None,
            hero_id: None,
            team,
            team_confirmed: false,
            last_disconnect_reason: None,
        }
    }

    fn to_lobby_slot(&self) -> LobbySlot {
        LobbySlot {
            player_id: self.player_id.clone(),
            hero_id: self.hero_id,
            team: self.team,
            team_confirmed: self.team.map(|_| self.team_confirmed),
            ready: self.player_id.is_some()
                && self.hero_id.is_some()
                && (self.team.is_none() || self.team_confirmed),
        }
    }
}

#[derive(Debug, Default)]
pub struct CreateRoomOptions {
    pub player_count: usize,
    pub scenario_id: Option<String>,
    pub seed: Option<u32>,
    pub hero_id: Option<Hero>,
    pub day_night_sequence: Option<DayNightSequence>,
    pub balanced_development: bool,
    pub city_level: Option<u32>,
    pub starting_level: Option<u32>,
    pub higher_level_influence_per_level: Option<u32>,
    pub volkare_combat_level: Option<mk_types::enums::VolkareCombatLevel>,
    pub volkare_race_level: Option<mk_types::enums::VolkareRaceLevel>,
    pub variants: Option<mk_types::state::CompetitiveVariantsConfig>,
    pub megapolis: Option<mk_types::state::MegapolisConfig>,
    pub random_cities: bool,
    pub ambush_variant: bool,
    pub random_tile_orientation: bool,
    pub pursuit_variant: bool,
    pub action_upgrades: bool,
    pub rampage_variant: RampageVariant,
    pub draft_at_start: bool,
    pub interactive_combat_enabled: bool,
    pub volkare_camp_tile: Option<VolkareCampTileMode>,
    pub friendly_variants: FriendlyGameVariants,
    pub randomize_teams: bool,
    pub auction_heroes: bool,
    pub custom_map: Option<CustomMapConfig>,
}

#[derive(Debug)]
struct StartedRoomGame {
    state: GameState,
    undo_stack: UndoStack,
}

#[derive(Debug)]
struct GameRoom {
    game_id: String,
    scenario_id: String,
    player_count: usize,
    seed: u32,
    day_night_sequence: DayNightSequence,
    balanced_development: bool,
    random_cities: bool,
    ambush_variant: bool,
    random_tile_orientation: bool,
    pursuit_variant: bool,
    action_upgrades: bool,
    rampage_variant: RampageVariant,
    draft_at_start: bool,
    interactive_combat_enabled: bool,
    volkare_camp_tile: Option<VolkareCampTileMode>,
    city_level: Option<u32>,
    starting_level: Option<u32>,
    higher_level_influence_per_level: Option<u32>,
    volkare_combat_level: Option<mk_types::enums::VolkareCombatLevel>,
    volkare_race_level: Option<mk_types::enums::VolkareRaceLevel>,
    variants: mk_types::state::CompetitiveVariantsConfig,
    megapolis: Option<mk_types::state::MegapolisConfig>,
    enabled_expansions: Vec<mk_types::scoring::ExpansionId>,
    auction_heroes: bool,
    friendly_variants: FriendlyGameVariants,
    custom_map: Option<CustomMapConfig>,
    slots: Vec<RoomSlot>,
    status: LobbyStatus,
    started_game: Option<StartedRoomGame>,
}

impl GameRoom {
    fn lobby_state(&self) -> LobbyState {
        LobbyState {
            game_id: self.game_id.clone(),
            scenario_id: self.scenario_id.clone(),
            player_count: self.player_count,
            status: self.status,
            slots: self.slots.iter().map(RoomSlot::to_lobby_slot).collect(),
            day_night_sequence: self.day_night_sequence.as_non_standard(),
            balanced_development: self.balanced_development,
            random_cities: self.random_cities,
            ambush_variant: self.ambush_variant,
            random_tile_orientation: self.random_tile_orientation,
            pursuit_variant: self.pursuit_variant,
            action_upgrades: self.action_upgrades,
            rampage_variant: self.rampage_variant,
            draft_at_start: self.draft_at_start,
            interactive_combat_enabled: self.interactive_combat_enabled,
            volkare_camp_tile: self.volkare_camp_tile,
            city_level: self.city_level,
            starting_level: self.starting_level,
            higher_level_influence_per_level: self.higher_level_influence_per_level,
            volkare_combat_level: self.volkare_combat_level,
            volkare_race_level: self.volkare_race_level,
            variants: (!self.variants.is_empty()).then_some(self.variants),
            megapolis: self.megapolis,
            enabled_expansions: self.enabled_expansions.clone(),
            auction_heroes: self.auction_heroes,
            friendly_variants: (!self.friendly_variants.is_empty())
                .then_some(self.friendly_variants),
            custom_map: self.custom_map,
        }
    }

    fn resolve_scenario_id(
        player_count: usize,
        scenario_id: Option<&str>,
    ) -> Result<String, LobbyError> {
        let resolved = match scenario_id {
            Some(id) if !id.is_empty() => id.to_string(),
            _ => default_multiplayer_scenario_id(player_count)
                .ok_or(LobbyError::InvalidPlayerCount(player_count))?
                .to_string(),
        };

        validate_multiplayer_scenario(player_count, &resolved)?;
        Ok(resolved)
    }

    fn slot_index_for_player(&self, player_id: &str) -> Option<usize> {
        self.slots
            .iter()
            .position(|slot| slot.player_id.as_deref() == Some(player_id))
    }

    fn slot_index_for_token(&self, session_token: &str) -> Option<usize> {
        self.slots.iter().position(|slot| {
            slot.session_token
                .as_deref()
                .is_some_and(|stored| constant_time_eq(stored, session_token))
        })
    }

    fn make_player_state_update(&self, player_idx: usize, events: Vec<GameEvent>) -> ServerMessage {
        let game = self
            .started_game
            .as_ref()
            .expect("make_player_state_update requires started game");
        make_player_state_update(&game.state, &game.undo_stack, player_idx, events)
    }

    fn start_game_if_ready(&mut self) -> Option<Vec<GameEvent>> {
        if self.status != LobbyStatus::Lobby {
            return None;
        }
        let all_seated = self.slots.iter().all(|slot| slot.player_id.is_some());
        if !all_seated {
            return None;
        }
        if !self.auction_heroes && !self.slots.iter().all(|slot| slot.hero_id.is_some()) {
            return None;
        }

        let heroes: Vec<Hero> = self
            .slots
            .iter()
            .filter_map(|slot| slot.hero_id)
            .collect();
        let mut scenario_config = mk_data::scenarios::get_scenario(&self.scenario_id)
            .expect("validated scenario must exist");
        let teams: Option<Vec<Team>> = if scenario_config.teams_enabled {
            if !self.slots.iter().all(|slot| slot.team_confirmed) {
                return None;
            }
            let collected: Vec<Team> = self.slots.iter().filter_map(|slot| slot.team).collect();
            if !mk_engine::teams::is_balanced_2v2(&collected) {
                return None;
            }
            Some(collected)
        } else {
            None
        };
        scenario_config.day_night_sequence = self.day_night_sequence.clone();
        scenario_config.random_cities = self.random_cities;
        scenario_config.ambush_variant |= self.ambush_variant;
        scenario_config.random_tile_orientation = self.random_tile_orientation;
        scenario_config.pursuit_variant |= self.pursuit_variant;
        if self.action_upgrades {
            mk_data::scenarios::apply_action_upgrades_variant(&mut scenario_config);
        }
        scenario_config.rampage_variant = self.rampage_variant;
        if self.draft_at_start {
            mk_data::scenarios::apply_draft_at_start_variant(&mut scenario_config);
        }
        scenario_config.interactive_combat_enabled =
            self.interactive_combat_enabled && self.player_count >= 2;
        apply_volkare_camp_variant(&mut scenario_config, self.volkare_camp_tile)
            .expect("validated volkare_camp_tile must apply");
        apply_friendly_variants(&mut scenario_config, self.friendly_variants);
        apply_balanced_development(&mut scenario_config, self.balanced_development)
            .expect("validated balanced_development must apply");
        apply_city_level_override(&mut scenario_config, self.city_level)
            .expect("validated city_level must apply");
        apply_higher_level_variant_option(
            &mut scenario_config,
            self.starting_level,
            self.higher_level_influence_per_level,
        )
        .expect("validated higher_level variant must apply");
        apply_volkare_difficulty_option(
            &mut scenario_config,
            self.player_count,
            self.volkare_combat_level,
            self.volkare_race_level,
        )
        .expect("validated volkare difficulty must apply");
        apply_competitive_variants(
            &mut scenario_config,
            self.player_count,
            (!self.variants.is_empty()).then_some(self.variants),
        )
        .expect("validated competitive variants must apply");
        apply_megapolis_option(&mut scenario_config, self.megapolis)
            .expect("validated megapolis variant must apply");
        apply_custom_map_override(&mut scenario_config, self.custom_map.as_ref())
            .expect("validated custom_map must apply");

        let mut state = if self.auction_heroes {
            try_create_multiplayer_auction_game_with_teams(
                self.seed,
                self.player_count,
                teams.as_deref(),
                scenario_config,
                &self.scenario_id,
            )
            .expect("validated auction game must build")
        } else {
            match teams.as_deref() {
                Some(assigned) => try_create_multiplayer_game_with_teams(
                    self.seed,
                    &heroes,
                    Some(assigned),
                    scenario_config,
                    &self.scenario_id,
                )
                .expect("validated team game must build"),
                None => {
                    create_multiplayer_game(self.seed, &heroes, scenario_config, &self.scenario_id)
                }
            }
        };
        place_initial_tiles(&mut state);

        // Redact the server RNG seed from online client broadcasts so peers cannot
        // reconstruct shuffled decks or opponent hands from Mulberry32.
        let first_hero = heroes.first().copied().unwrap_or(Hero::Arythea);
        let events = build_multiplayer_initial_events(&state, REDACTED_ONLINE_SEED, first_hero);
        self.status = LobbyStatus::Started;
        self.started_game = Some(StartedRoomGame {
            state,
            undo_stack: UndoStack::new(),
        });
        Some(events)
    }
}

#[derive(Debug)]
struct PlayerConnection {
    conn_id: u64,
    tx: mpsc::Sender<ServerMessage>,
    close_tx: Option<oneshot::Sender<ConnectionCloseReason>>,
}

#[derive(Debug)]
struct RoomEntry {
    room: GameRoom,
    connections: BTreeMap<String, PlayerConnection>,
    idle_since: Option<Instant>,
}

impl RoomEntry {
    fn is_ended(&self) -> bool {
        self.room
            .started_game
            .as_ref()
            .is_some_and(|game| game.state.game_ended)
    }

    fn ttl(&self, config: &RoomLifecycleConfig) -> Duration {
        if self.is_ended() {
            config.ended_game_ttl
        } else if self.room.status == LobbyStatus::Started {
            config.disconnected_game_ttl
        } else {
            config.abandoned_lobby_ttl
        }
    }

    fn is_expired(&self, now: Instant, config: &RoomLifecycleConfig) -> bool {
        if !self.connections.is_empty() {
            return false;
        }
        let Some(idle_since) = self.idle_since else {
            return false;
        };
        now.saturating_duration_since(idle_since) >= self.ttl(config)
    }

    fn mark_idle_if_empty(&mut self, now: Instant) {
        if self.connections.is_empty() {
            self.idle_since.get_or_insert(now);
        } else {
            self.idle_since = None;
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachedConnection {
    pub game_id: String,
    pub player_id: String,
    pub slot_idx: usize,
    pub conn_id: u64,
}

#[derive(Debug)]
pub struct RoomRegistry {
    rooms: BTreeMap<String, RoomEntry>,
    next_conn_id: u64,
    config: RoomLifecycleConfig,
    clock: RoomClock,
}

impl Default for RoomRegistry {
    fn default() -> Self {
        Self::with_config(RoomLifecycleConfig::default())
    }
}

impl RoomRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_config(config: RoomLifecycleConfig) -> Self {
        validate_lifecycle_config(&config);
        Self {
            rooms: BTreeMap::new(),
            next_conn_id: 0,
            config,
            clock: RoomClock::System,
        }
    }

    #[cfg(test)]
    pub fn with_max_rooms(max_rooms: usize) -> Self {
        Self::with_config(RoomLifecycleConfig {
            max_rooms,
            ..RoomLifecycleConfig::default()
        })
    }

    #[cfg(test)]
    pub fn with_config_and_clock(config: RoomLifecycleConfig, clock: ManualClock) -> Self {
        validate_lifecycle_config(&config);
        Self {
            rooms: BTreeMap::new(),
            next_conn_id: 0,
            config,
            clock: RoomClock::Manual(clock),
        }
    }

    pub fn connection_queue_capacity(&self) -> usize {
        self.config.connection_queue_capacity
    }

    pub fn prune_expired(&mut self) -> usize {
        let now = self.clock.now();
        self.prune_expired_at(now)
    }

    fn prune_expired_at(&mut self, now: Instant) -> usize {
        let before = self.rooms.len();
        let config = self.config;
        self.rooms.retain(|_, entry| !entry.is_expired(now, &config));
        before - self.rooms.len()
    }

    fn remove_if_expired(&mut self, key: &str, now: Instant) {
        let config = self.config;
        if self
            .rooms
            .get(key)
            .is_some_and(|entry| entry.is_expired(now, &config))
        {
            self.rooms.remove(key);
        }
    }

    #[cfg(test)]
    pub fn create_room_with_balanced(
        &mut self,
        player_count: usize,
        scenario_id: Option<String>,
        seed: Option<u32>,
        hero_id: Option<Hero>,
        day_night_sequence: Option<DayNightSequence>,
        balanced_development: bool,
    ) -> Result<RoomBootstrapResponse, LobbyError> {
        self.create_room_with_options(CreateRoomOptions {
            player_count,
            scenario_id,
            seed,
            hero_id,
            day_night_sequence,
            balanced_development,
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
            action_upgrades: false,
            rampage_variant: RampageVariant::None,
            draft_at_start: false,
            interactive_combat_enabled: false,
            volkare_camp_tile: None,
            friendly_variants: FriendlyGameVariants::default(),
            randomize_teams: false,
            auction_heroes: false,
            custom_map: None,
        })
    }

    pub fn create_room_with_options(
        &mut self,
        options: CreateRoomOptions,
    ) -> Result<RoomBootstrapResponse, LobbyError> {
        let CreateRoomOptions {
            player_count,
            scenario_id,
            seed,
            hero_id,
            day_night_sequence,
            balanced_development,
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
            action_upgrades,
            rampage_variant,
            draft_at_start,
            interactive_combat_enabled,
            volkare_camp_tile,
            friendly_variants,
            randomize_teams,
            auction_heroes,
            custom_map,
        } = options;
        let day_night_sequence = day_night_sequence.unwrap_or_default();
        day_night_sequence
            .validate()
            .map_err(LobbyError::InvalidScenario)?;
        let scenario_id = GameRoom::resolve_scenario_id(player_count, scenario_id.as_deref())?;
        let mut scenario_config = mk_data::scenarios::get_scenario(&scenario_id)
            .expect("validated scenario must exist");
        if !scenario_config.teams_enabled && randomize_teams {
            return Err(LobbyError::TeamsNotSupported);
        }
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
        let normalized_custom_map =
            apply_custom_map_override(&mut scenario_config, custom_map.as_ref())?;
        if auction_heroes {
            let available =
                mk_data::heroes::available_heroes(&scenario_config.enabled_expansions);
            if available.len() < player_count {
                return Err(LobbyError::InvalidScenario(format!(
                    "Auctioning the Heroes for {player_count} players requires at least {player_count} available heroes, got {}.",
                    available.len()
                )));
            }
        } else if let Some(hero) = hero_id {
            mk_data::heroes::validate_hero_available(hero, &scenario_config.enabled_expansions)
                .map_err(LobbyError::HeroNotAvailable)?;
        }

        let now = self.clock.now();

        if self.rooms.len() >= self.config.max_rooms {
            self.prune_expired_at(now);
            if self.rooms.len() >= self.config.max_rooms {
                self.rooms
                    .retain(|_, entry| !(entry.is_ended() && entry.connections.is_empty()));
                if self.rooms.len() >= self.config.max_rooms {
                    return Err(LobbyError::ServerAtCapacity);
                }
            }
        }

        let game_id = generate_game_id(&self.rooms)?;
        let session_token = generate_session_token()?;
        let creator_id = DEFAULT_PLAYER_ID.to_string();
        let resolved_seed = resolve_seed(seed);

        let initial_teams: Vec<Option<Team>> = if scenario_config.teams_enabled {
            let mut teams = mk_engine::teams::DEFAULT_2V2_TEAMS.to_vec();
            if randomize_teams {
                let mut rng = mk_types::rng::RngState::new(
                    resolved_seed.wrapping_mul(0x9E37_79B9) ^ 0x5445_414D,
                );
                rng.shuffle(&mut teams);
            }
            teams.into_iter().map(Some).collect()
        } else {
            vec![None; player_count]
        };

        let mut slots: Vec<RoomSlot> = initial_teams.into_iter().map(RoomSlot::open).collect();
        slots[0].player_id = Some(creator_id.clone());
        slots[0].session_token = Some(session_token.clone());
        slots[0].hero_id = if auction_heroes { None } else { hero_id };

        let room = GameRoom {
            game_id: game_id.clone(),
            scenario_id,
            player_count,
            seed: resolved_seed,
            day_night_sequence,
            balanced_development,
            random_cities,
            ambush_variant,
            random_tile_orientation,
            pursuit_variant,
            action_upgrades,
            rampage_variant,
            draft_at_start,
            interactive_combat_enabled,
            volkare_camp_tile,
            city_level,
            starting_level,
            higher_level_influence_per_level,
            volkare_combat_level,
            volkare_race_level,
            variants: variants.unwrap_or_default(),
            megapolis,
            enabled_expansions: scenario_config.enabled_expansions.clone(),
            auction_heroes,
            friendly_variants,
            custom_map: normalized_custom_map,
            slots,
            status: LobbyStatus::Lobby,
            started_game: None,
        };
        let lobby = room.lobby_state();

        self.rooms.insert(
            game_id.clone(),
            RoomEntry {
                room,
                connections: BTreeMap::new(),
                idle_since: Some(now),
            },
        );

        Ok(RoomBootstrapResponse {
            protocol_version: PROTOCOL_VERSION,
            game_id,
            player_id: creator_id,
            session_token,
            lobby,
        })
    }

    pub fn get_lobby(&mut self, game_id: &str) -> Result<LobbyState, LobbyError> {
        let now = self.clock.now();
        let key = normalize_game_id(game_id);
        self.remove_if_expired(&key, now);
        self.rooms
            .get(&key)
            .map(|entry| entry.room.lobby_state())
            .ok_or(LobbyError::GameNotFound(key))
    }

    /// Joins an open slot in a room, or idempotently rejoins using `session_token`.
    /// Returns `(bootstrap_response, is_new_join)`.
    pub fn join_or_rejoin_room(
        &mut self,
        game_id: &str,
        session_token: Option<&str>,
    ) -> Result<(RoomBootstrapResponse, bool), LobbyError> {
        let now = self.clock.now();
        let key = normalize_game_id(game_id);
        self.remove_if_expired(&key, now);

        let entry = self
            .rooms
            .get_mut(&key)
            .ok_or_else(|| LobbyError::GameNotFound(key.clone()))?;

        if let Some(token) = session_token {
            let slot_idx = entry
                .room
                .slot_index_for_token(token)
                .ok_or(LobbyError::InvalidSession)?;
            let player_id = entry.room.slots[slot_idx]
                .player_id
                .clone()
                .ok_or(LobbyError::InvalidSession)?;
            if entry.connections.is_empty() {
                entry.idle_since = Some(now);
            }
            return Ok((
                RoomBootstrapResponse {
                    protocol_version: PROTOCOL_VERSION,
                    game_id: entry.room.game_id.clone(),
                    player_id,
                    session_token: token.to_string(),
                    lobby: entry.room.lobby_state(),
                },
                false,
            ));
        }

        if entry.room.status == LobbyStatus::Started {
            return Err(LobbyError::GameAlreadyStarted(key));
        }

        let open_idx = entry
            .room
            .slots
            .iter()
            .position(|slot| slot.player_id.is_none())
            .ok_or(LobbyError::GameFull(key))?;

        let player_id = format!("{PLAYER_ID_PREFIX}{open_idx}");
        let new_token = generate_session_token()?;
        entry.room.slots[open_idx].player_id = Some(player_id.clone());
        entry.room.slots[open_idx].session_token = Some(new_token.clone());
        entry.room.slots[open_idx].last_disconnect_reason = None;

        let started_events = entry.room.start_game_if_ready();
        let lobby = entry.room.lobby_state();
        broadcast_to_connections(
            entry,
            &ServerMessage::LobbyUpdate {
                lobby: lobby.clone(),
            },
            &self.clock,
        );
        if let Some(events) = started_events {
            broadcast_to_connections(
                entry,
                &ServerMessage::GameStarted {
                    game_id: entry.room.game_id.clone(),
                },
                &self.clock,
            );
            broadcast_state_updates(entry, &events, &self.clock);
        }
        if entry.connections.is_empty() {
            entry.idle_since = Some(self.clock.now());
        }

        Ok((
            RoomBootstrapResponse {
                protocol_version: PROTOCOL_VERSION,
                game_id: entry.room.game_id.clone(),
                player_id,
                session_token: new_token,
                lobby,
            },
            true,
        ))
    }

    pub fn attach_connection(
        &mut self,
        game_id: &str,
        session_token: &str,
        tx: mpsc::Sender<ServerMessage>,
    ) -> Result<(AttachedConnection, oneshot::Receiver<ConnectionCloseReason>), LobbyError> {
        let now = self.clock.now();
        let key = normalize_game_id(game_id);
        self.remove_if_expired(&key, now);

        let entry = self
            .rooms
            .get_mut(&key)
            .ok_or(LobbyError::GameNotFound(key))?;

        let slot_idx = entry
            .room
            .slot_index_for_token(session_token)
            .ok_or(LobbyError::InvalidSession)?;
        let player_id = entry.room.slots[slot_idx]
            .player_id
            .clone()
            .ok_or(LobbyError::InvalidSession)?;

        let lobby = entry.room.lobby_state();
        let mut initial_messages = vec![ServerMessage::SessionJoined {
            game_id: entry.room.game_id.clone(),
            player_id: player_id.clone(),
            session_token: session_token.to_string(),
            lobby: lobby.clone(),
        }];

        match entry.room.status {
            LobbyStatus::Lobby => {
                initial_messages.push(ServerMessage::LobbyUpdate { lobby });
            }
            LobbyStatus::Started => {
                initial_messages.push(ServerMessage::GameStarted {
                    game_id: entry.room.game_id.clone(),
                });
                initial_messages.push(entry.room.make_player_state_update(slot_idx, Vec::new()));
            }
        }

        for msg in initial_messages {
            match tx.try_send(msg) {
                Ok(()) => {}
                Err(mpsc::error::TrySendError::Full(_)) => return Err(LobbyError::SlowClient),
                Err(mpsc::error::TrySendError::Closed(_)) => {
                    return Err(LobbyError::Internal(
                        "Connection receiver closed before attach completed.".to_string(),
                    ));
                }
            }
        }

        self.next_conn_id += 1;
        let conn_id = self.next_conn_id;
        let (close_tx, close_rx) = oneshot::channel();

        // Replacing an existing entry drops the old sender and signals why it was closed.
        if let Some(mut old_conn) = entry.connections.insert(
            player_id.clone(),
            PlayerConnection {
                conn_id,
                tx,
                close_tx: Some(close_tx),
            },
        ) {
            if let Some(old_close_tx) = old_conn.close_tx.take() {
                let _ = old_close_tx.send(ConnectionCloseReason::Superseded);
            }
        }
        entry.room.slots[slot_idx].last_disconnect_reason = None;
        entry.idle_since = None;

        Ok((
            AttachedConnection {
                game_id: entry.room.game_id.clone(),
                player_id,
                slot_idx,
                conn_id,
            },
            close_rx,
        ))
    }

    pub fn detach_connection(&mut self, game_id: &str, player_id: &str, conn_id: u64) {
        let now = self.clock.now();
        let key = normalize_game_id(game_id);
        let Some(entry) = self.rooms.get_mut(&key) else {
            return;
        };
        if entry
            .connections
            .get(player_id)
            .is_some_and(|conn| conn.conn_id == conn_id)
        {
            entry.connections.remove(player_id);
        }
        entry.mark_idle_if_empty(now);
    }

    pub fn select_hero(
        &mut self,
        game_id: &str,
        player_id: &str,
        conn_id: u64,
        hero_id: Hero,
    ) -> Result<(), LobbyError> {
        let now = self.clock.now();
        let key = normalize_game_id(game_id);
        self.remove_if_expired(&key, now);

        let entry = self
            .rooms
            .get_mut(&key)
            .ok_or(LobbyError::GameNotFound(key))?;

        verify_active_connection(entry, player_id, conn_id)?;

        if entry.room.status != LobbyStatus::Lobby {
            return Err(LobbyError::NotInLobby);
        }
        if entry.room.auction_heroes {
            return Err(LobbyError::ActionNotLegal);
        }

        mk_data::heroes::validate_hero_available(hero_id, &entry.room.enabled_expansions)
            .map_err(LobbyError::HeroNotAvailable)?;

        let slot_idx = entry
            .room
            .slot_index_for_player(player_id)
            .ok_or(LobbyError::PlayerNotInRoom)?;

        if entry.room.slots[slot_idx].hero_id == Some(hero_id) {
            return Ok(());
        }

        if entry
            .room
            .slots
            .iter()
            .enumerate()
            .any(|(idx, slot)| idx != slot_idx && slot.hero_id == Some(hero_id))
        {
            return Err(LobbyError::HeroAlreadyTaken(hero_id));
        }

        entry.room.slots[slot_idx].hero_id = Some(hero_id);
        let started_events = entry.room.start_game_if_ready();

        let lobby = entry.room.lobby_state();
        broadcast_to_connections(entry, &ServerMessage::LobbyUpdate { lobby }, &self.clock);

        if let Some(events) = started_events {
            broadcast_to_connections(
                entry,
                &ServerMessage::GameStarted {
                    game_id: entry.room.game_id.clone(),
                },
                &self.clock,
            );
            broadcast_state_updates(entry, &events, &self.clock);
        }

        Ok(())
    }

    pub fn select_team(
        &mut self,
        game_id: &str,
        player_id: &str,
        conn_id: u64,
        team: Team,
    ) -> Result<(), LobbyError> {
        let now = self.clock.now();
        let key = normalize_game_id(game_id);
        self.remove_if_expired(&key, now);

        let entry = self
            .rooms
            .get_mut(&key)
            .ok_or(LobbyError::GameNotFound(key))?;

        verify_active_connection(entry, player_id, conn_id)?;

        if entry.room.status != LobbyStatus::Lobby {
            return Err(LobbyError::NotInLobby);
        }

        let scenario_config = mk_data::scenarios::get_scenario(&entry.room.scenario_id)
            .expect("validated scenario must exist");
        if !scenario_config.teams_enabled {
            return Err(LobbyError::TeamsNotSupported);
        }

        let slot_idx = entry
            .room
            .slot_index_for_player(player_id)
            .ok_or(LobbyError::PlayerNotInRoom)?;

        if entry.room.slots[slot_idx].team == Some(team)
            && entry.room.slots[slot_idx].team_confirmed
        {
            return Ok(());
        }

        // Allow temporary unbalanced states (e.g. 3v1) so players can swap freely;
        // start_game_if_ready() gates launch on confirmed, balanced 2v2 teams.
        entry.room.slots[slot_idx].team = Some(team);
        entry.room.slots[slot_idx].team_confirmed = true;
        let started_events = entry.room.start_game_if_ready();

        let lobby = entry.room.lobby_state();
        broadcast_to_connections(entry, &ServerMessage::LobbyUpdate { lobby }, &self.clock);

        if let Some(events) = started_events {
            broadcast_to_connections(
                entry,
                &ServerMessage::GameStarted {
                    game_id: entry.room.game_id.clone(),
                },
                &self.clock,
            );
            broadcast_state_updates(entry, &events, &self.clock);
        }

        Ok(())
    }

    pub fn apply_action(
        &mut self,
        game_id: &str,
        player_id: &str,
        conn_id: u64,
        action: &LegalAction,
        epoch: u64,
    ) -> Result<(), LobbyError> {
        let now = self.clock.now();
        let key = normalize_game_id(game_id);
        self.remove_if_expired(&key, now);

        let entry = self
            .rooms
            .get_mut(&key)
            .ok_or_else(|| LobbyError::GameNotFound(key.clone()))?;

        verify_active_connection(entry, player_id, conn_id)?;

        let player_idx = entry
            .room
            .slot_index_for_player(player_id)
            .ok_or(LobbyError::PlayerNotInRoom)?;

        let events = {
            let game = entry
                .room
                .started_game
                .as_mut()
                .ok_or(LobbyError::GameNotStarted(key))?;

            let result = apply_checked_action(
                &mut game.state,
                &mut game.undo_stack,
                player_idx,
                action,
                epoch,
            )?;
            result.events
        };

        broadcast_state_updates(entry, &events, &self.clock);
        Ok(())
    }

    pub fn concede(
        &mut self,
        game_id: &str,
        player_id: &str,
        conn_id: u64,
    ) -> Result<(), LobbyError> {
        let now = self.clock.now();
        let key = normalize_game_id(game_id);
        self.remove_if_expired(&key, now);

        let entry = self
            .rooms
            .get_mut(&key)
            .ok_or_else(|| LobbyError::GameNotFound(key.clone()))?;

        verify_active_connection(entry, player_id, conn_id)?;

        let player_idx = entry
            .room
            .slot_index_for_player(player_id)
            .ok_or(LobbyError::PlayerNotInRoom)?;

        let events = {
            let game = entry
                .room
                .started_game
                .as_mut()
                .ok_or(LobbyError::GameNotStarted(key))?;

            concede_game(&mut game.state, &mut game.undo_stack, player_idx)
                .map_err(LobbyError::ConcedeNotAllowed)?
        };

        broadcast_state_updates(entry, &events, &self.clock);
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn mutate_room_game_and_broadcast(
        &mut self,
        game_id: &str,
        mutate: impl FnOnce(&mut GameState, &mut UndoStack),
    ) {
        let key = normalize_game_id(game_id);
        let entry = self
            .rooms
            .get_mut(&key)
            .expect("test room must exist in registry");
        {
            let game = entry
                .room
                .started_game
                .as_mut()
                .expect("test room game must be started");
            mutate(&mut game.state, &mut game.undo_stack);
        }
        broadcast_state_updates(entry, &[], &self.clock);
    }

    #[cfg(test)]
    pub(crate) fn inspect_room_game<T>(
        &self,
        game_id: &str,
        inspect: impl FnOnce(&GameState) -> T,
    ) -> T {
        let key = normalize_game_id(game_id);
        let entry = self
            .rooms
            .get(&key)
            .expect("test room must exist in registry");
        let game = entry
            .room
            .started_game
            .as_ref()
            .expect("test room game must be started");
        inspect(&game.state)
    }
}

fn validate_lifecycle_config(config: &RoomLifecycleConfig) {
    assert!(
        (MIN_CONNECTION_QUEUE_CAPACITY..=tokio::sync::Semaphore::MAX_PERMITS)
            .contains(&config.connection_queue_capacity),
        "connection_queue_capacity ({}) must be in {MIN_CONNECTION_QUEUE_CAPACITY}..={}",
        config.connection_queue_capacity,
        tokio::sync::Semaphore::MAX_PERMITS
    );
}

fn verify_active_connection(
    entry: &RoomEntry,
    player_id: &str,
    conn_id: u64,
) -> Result<(), LobbyError> {
    if let Some(conn) = entry.connections.get(player_id) {
        return if conn.conn_id == conn_id {
            Ok(())
        } else {
            Err(LobbyError::SessionSuperseded)
        };
    }

    if let Some(slot_idx) = entry.room.slot_index_for_player(player_id) {
        if entry.room.slots[slot_idx].last_disconnect_reason
            == Some((conn_id, ConnectionCloseReason::SlowClient))
        {
            return Err(LobbyError::SlowClient);
        }
    }

    Err(LobbyError::SessionSuperseded)
}

fn broadcast_per_connection<F>(entry: &mut RoomEntry, clock: &RoomClock, mut make_msg: F)
where
    F: FnMut(&GameRoom, &str) -> Option<ServerMessage>,
{
    let RoomEntry {
        room, connections, ..
    } = entry;
    connections.retain(|pid, conn| {
        let Some(msg) = make_msg(room, pid) else {
            return false;
        };
        match conn.tx.try_send(msg) {
            Ok(()) => true,
            Err(mpsc::error::TrySendError::Full(_)) => {
                if let Some(close_tx) = conn.close_tx.take() {
                    let _ = close_tx.send(ConnectionCloseReason::SlowClient);
                }
                if let Some(slot_idx) = room.slot_index_for_player(pid) {
                    room.slots[slot_idx].last_disconnect_reason =
                        Some((conn.conn_id, ConnectionCloseReason::SlowClient));
                }
                false
            }
            Err(mpsc::error::TrySendError::Closed(_)) => false,
        }
    });
    if entry.connections.is_empty() && entry.idle_since.is_none() {
        entry.idle_since = Some(clock.now());
    }
}

fn broadcast_to_connections(entry: &mut RoomEntry, msg: &ServerMessage, clock: &RoomClock) {
    broadcast_per_connection(entry, clock, |_, _| Some(msg.clone()));
}

fn broadcast_state_updates(entry: &mut RoomEntry, events: &[GameEvent], clock: &RoomClock) {
    broadcast_per_connection(entry, clock, |room, pid| {
        let player_idx = room.slot_index_for_player(pid)?;
        Some(room.make_player_state_update(player_idx, events.to_vec()))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use mk_data::scenarios::{
        SCENARIO_BLITZ_CONQUEST_2P, SCENARIO_CONQUER_AND_HOLD_2P,
        SCENARIO_CONQUER_AND_HOLD_2P_REVEALED, SCENARIO_CONQUER_AND_HOLD_3P,
        SCENARIO_CONQUER_AND_HOLD_3P_REVEALED, SCENARIO_CONQUER_AND_HOLD_4P,
        SCENARIO_CONQUER_AND_HOLD_4P_REVEALED, SCENARIO_FULL_CONQUEST_2P,
        SCENARIO_FULL_CONQUEST_3P, SCENARIO_FULL_CONQUEST_4P, SCENARIO_FULL_CONQUEST_5P,
        SCENARIO_MINE_LIBERATION_2P,
        SCENARIO_MINE_LIBERATION_3P, SCENARIO_MINE_LIBERATION_4P,
    };
    use mk_types::ids::TacticId;

    const TEST_PLAYER_1: &str = "player_1";

    fn drain_messages(rx: &mut mpsc::Receiver<ServerMessage>) -> Vec<ServerMessage> {
        let mut out = Vec::new();
        while let Ok(msg) = rx.try_recv() {
            out.push(msg);
        }
        out
    }

    fn connect_player(
        reg: &mut RoomRegistry,
        game_id: &str,
        session_token: &str,
    ) -> (AttachedConnection, mpsc::Receiver<ServerMessage>) {
        let (tx, mut rx) = mpsc::channel(reg.connection_queue_capacity());
        let (conn, _close_rx) = reg.attach_connection(game_id, session_token, tx).unwrap();
        let _ = drain_messages(&mut rx);
        (conn, rx)
    }

    #[test]
    fn opponent_state_update_does_not_reveal_scout_choice_index() {
        use mk_types::{
            enums::{EnemyColor, RoundPhase},
            ids::UnitInstanceId,
            pending::{ActivePending, UnitAbilityChoiceOption},
        };
        const SCOUT_UNIT: &str = "scouts_1";
        let mut state = mk_engine::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        state.round_phase = RoundPhase::PlayerTurns;
        state.players[0].pending.active = Some(ActivePending::UnitAbilityChoice {
            unit_instance_id: UnitInstanceId::from(SCOUT_UNIT),
            options: vec![
                UnitAbilityChoiceOption::ScoutPeekPile {
                    color: EnemyColor::Green,
                    fame_bonus: 0,
                },
                UnitAbilityChoiceOption::ScoutPeekPile {
                    color: EnemyColor::Red,
                    fame_bonus: 0,
                },
            ],
            wound_self: false,
            remaining_choices: 0,
        });
        let mut undo = UndoStack::new();
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let action = LegalAction::ResolveChoice { choice_index: 1 };
        let result =
            mk_engine::action_pipeline::apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch)
                .unwrap();
        let update = make_player_state_update(&state, &undo, 1, result.events);
        let serialized = serde_json::to_value(update).unwrap();
        let event = serialized["events"]
            .as_array()
            .unwrap()
            .iter()
            .find(|event| event["type"] == "choiceResolved")
            .unwrap();
        assert_eq!(event["choice_index"], 0);
        assert_eq!(event["chosen_description"], "Scout a draw pile");
    }

    fn setup_2p_tactic_privacy_room() -> (
        RoomRegistry,
        String,
        String,
        u64,
        mpsc::Receiver<ServerMessage>,
        mpsc::Receiver<ServerMessage>,
    ) {
        use mk_data::cards::{CARD_FIREBALL, CARD_MARCH, CARD_RAGE, CARD_STAMINA};
        use mk_types::{enums::RoundPhase, ids::CardId};

        let mut reg = RoomRegistry::new();
        let p0 = reg
            .create_room_with_balanced(2, None, Some(42), Some(Hero::Arythea), None, false)
            .unwrap();
        let (p1, _) = reg.join_or_rejoin_room(&p0.game_id, None).unwrap();
        let (c0, mut rx0) = connect_player(&mut reg, &p0.game_id, &p0.session_token);
        let (c1, mut rx1) = connect_player(&mut reg, &p0.game_id, &p1.session_token);
        reg.select_hero(&p0.game_id, &p1.player_id, c1.conn_id, Hero::Tovak)
            .unwrap();
        let _ = drain_messages(&mut rx0);
        let _ = drain_messages(&mut rx1);

        let entry = reg.rooms.get_mut(&p0.game_id).unwrap();
        let game = entry.room.started_game.as_mut().unwrap();
        game.state.round_phase = RoundPhase::PlayerTurns;
        let p0_id = game.state.players[0].id.clone();
        let p1_id = game.state.players[1].id.clone();
        game.state.turn_order = vec![p0_id, p1_id];
        game.state.current_player_index = 0;

        // Scrub opponent zones and public offers so full-message JSON exclusion checks
        // detect secret-card leakage without false positives from unrelated slots.
        game.state.players[0].discard.clear();
        game.state.players[1].hand = vec![CardId::from(CARD_MARCH)];
        game.state.players[1].deck = vec![CardId::from(CARD_STAMINA)];
        game.state.players[1].discard.clear();
        for offer in [
            &mut game.state.offers.spells,
            &mut game.state.offers.advanced_actions,
            &mut game.state.offers.monastery_advanced_actions,
        ] {
            offer.retain(|c| c.as_str() != CARD_FIREBALL && c.as_str() != CARD_RAGE);
        }

        (reg, p0.game_id, p0.player_id, c0.conn_id, rx0, rx1)
    }

    fn assert_tactic_state_update_privacy(
        owner_msg: ServerMessage,
        opp_msg: ServerMessage,
        actor_id: &str,
        expected_action_type: &str,
        expected_hand_count: usize,
        moved_card_ids: &[&str],
    ) {
        let owner_val = serde_json::to_value(owner_msg).unwrap();
        let opp_str = serde_json::to_string(&opp_msg).unwrap();
        let opp_val = serde_json::to_value(opp_msg).unwrap();

        for (label, val) in [("owner", &owner_val), ("opponent", &opp_val)] {
            let events = val["events"].as_array().unwrap();
            assert_eq!(events.len(), 1, "{label} should receive one event: {events:?}");
            assert_eq!(events[0]["type"], "actionTaken", "{label} event type");
            assert_eq!(events[0]["action_type"], expected_action_type, "{label} action_type");
            assert_eq!(events[0]["player_id"], actor_id, "{label} player_id");
            assert!(events[0].get("detail").is_none(), "{label} detail should be omitted");
            assert!(
                !events.iter().any(|e| e["type"] == "cardGained"),
                "{label} must not receive cardGained"
            );
        }

        let opp_hand = opp_val["state"]["players"][0]["hand"].as_array().unwrap();
        assert!(opp_hand.is_empty(), "opponent must not see acting player hand");
        assert_eq!(opp_val["state"]["players"][0]["handCount"], expected_hand_count);

        let owner_hand = owner_val["state"]["players"][0]["hand"].as_array().unwrap();
        assert_eq!(owner_hand.len(), expected_hand_count);
        for &card_id in moved_card_ids {
            assert!(
                !opp_str.contains(card_id),
                "opponent StateUpdate leaked {card_id}: {opp_str}"
            );
            assert!(
                owner_hand.iter().any(|c| c == card_id),
                "owner hand missing {card_id}: {owner_hand:?}"
            );
        }
    }

    #[test]
    fn opponent_state_update_does_not_leak_preparation_card() {
        use mk_data::cards::{CARD_FIREBALL, CARD_MARCH, CARD_STAMINA, CARD_SWIFTNESS};
        use mk_data::tactics::TACTIC_PREPARATION;
        use mk_types::{
            ids::CardId,
            legal_action::TacticDecisionData,
            pending::{ActivePending, PendingTacticDecision},
        };

        const ACTION_PREPARATION_SELECT: &str = "PreparationSelect";
        let (mut reg, game_id, p0_id, c0_conn_id, mut rx0, mut rx1) =
            setup_2p_tactic_privacy_room();

        let epoch = {
            let game = reg
                .rooms
                .get_mut(&game_id)
                .unwrap()
                .room
                .started_game
                .as_mut()
                .unwrap();
            let deck_snapshot = vec![
                CardId::from(CARD_STAMINA),
                CardId::from(CARD_FIREBALL),
                CardId::from(CARD_SWIFTNESS),
            ];
            game.state.players[0].selected_tactic = Some(TacticId::from(TACTIC_PREPARATION));
            game.state.players[0].hand = vec![CardId::from(CARD_MARCH)];
            game.state.players[0].deck = deck_snapshot.clone();
            game.state.players[0].pending.active = Some(ActivePending::TacticDecision(
                PendingTacticDecision::Preparation { deck_snapshot },
            ));
            game.state.action_epoch
        };

        let action = LegalAction::ResolveTacticDecision {
            data: TacticDecisionData::Preparation { deck_card_index: 1 },
        };
        reg.apply_action(&game_id, &p0_id, c0_conn_id, &action, epoch)
            .unwrap();

        let owner_msg = drain_messages(&mut rx0)
            .into_iter()
            .find(|m| matches!(m, ServerMessage::StateUpdate { .. }))
            .expect("owner StateUpdate");
        let opp_msg = drain_messages(&mut rx1)
            .into_iter()
            .find(|m| matches!(m, ServerMessage::StateUpdate { .. }))
            .expect("opponent StateUpdate");

        assert_tactic_state_update_privacy(
            owner_msg,
            opp_msg,
            &p0_id,
            ACTION_PREPARATION_SELECT,
            2,
            &[CARD_FIREBALL],
        );
    }

    #[test]
    fn opponent_state_update_does_not_leak_sparing_power_take_cards() {
        use mk_data::cards::{CARD_FIREBALL, CARD_MARCH, CARD_RAGE};
        use mk_data::tactics::TACTIC_SPARING_POWER;
        use mk_types::{
            ids::CardId,
            legal_action::TacticDecisionData,
            pending::{ActivePending, PendingTacticDecision},
            state::PlayerFlags,
        };

        const ACTION_SPARING_POWER_TAKE: &str = "SparingPowerTake";
        let (mut reg, game_id, p0_id, c0_conn_id, mut rx0, mut rx1) =
            setup_2p_tactic_privacy_room();

        let epoch = {
            let game = reg
                .rooms
                .get_mut(&game_id)
                .unwrap()
                .room
                .started_game
                .as_mut()
                .unwrap();
            game.state.players[0].selected_tactic = Some(TacticId::from(TACTIC_SPARING_POWER));
            game.state.players[0].hand = vec![CardId::from(CARD_MARCH)];
            game.state.players[0].tactic_state.sparing_power_stored =
                vec![CardId::from(CARD_RAGE), CardId::from(CARD_FIREBALL)];
            game.state.players[0]
                .flags
                .insert(PlayerFlags::BEFORE_TURN_TACTIC_PENDING);
            game.state.players[0].pending.active = Some(ActivePending::TacticDecision(
                PendingTacticDecision::SparingPower,
            ));
            game.state.action_epoch
        };

        let action = LegalAction::ResolveTacticDecision {
            data: TacticDecisionData::SparingPowerTake,
        };
        reg.apply_action(&game_id, &p0_id, c0_conn_id, &action, epoch)
            .unwrap();

        let owner_msg = drain_messages(&mut rx0)
            .into_iter()
            .find(|m| matches!(m, ServerMessage::StateUpdate { .. }))
            .expect("owner StateUpdate");
        let opp_msg = drain_messages(&mut rx1)
            .into_iter()
            .find(|m| matches!(m, ServerMessage::StateUpdate { .. }))
            .expect("opponent StateUpdate");

        assert_tactic_state_update_privacy(
            owner_msg,
            opp_msg,
            &p0_id,
            ACTION_SPARING_POWER_TAKE,
            3,
            &[CARD_RAGE, CARD_FIREBALL],
        );
    }

    #[test]
    fn create_room_validates_player_count_and_scenario() {
        let mut reg = RoomRegistry::new();

        assert_eq!(
            reg.create_room_with_balanced(1, None, Some(42), None, None, false).unwrap_err(),
            LobbyError::InvalidPlayerCount(1)
        );
        assert_eq!(
            reg.create_room_with_balanced(6, None, Some(42), None, None, false).unwrap_err(),
            LobbyError::InvalidPlayerCount(6)
        );

        for (count, expected_scenario) in [
            (2, SCENARIO_FULL_CONQUEST_2P),
            (3, SCENARIO_FULL_CONQUEST_3P),
            (4, SCENARIO_FULL_CONQUEST_4P),
            (5, SCENARIO_FULL_CONQUEST_5P),
        ] {
            let boot = reg.create_room_with_balanced(count, None, Some(42), None, None, false).unwrap();
            assert_eq!(boot.player_id, DEFAULT_PLAYER_ID);
            assert_eq!(boot.lobby.player_count, count);
            assert_eq!(boot.lobby.scenario_id, expected_scenario);
            assert_eq!(boot.lobby.status, LobbyStatus::Lobby);
            assert_eq!(boot.lobby.slots.len(), count);
            assert_eq!(
                boot.lobby.slots[0].player_id.as_deref(),
                Some(DEFAULT_PLAYER_ID)
            );
            assert!(!boot.lobby.slots[0].ready);
        }

        let blitz = reg
            .create_room_with_balanced(
                2,
                Some(SCENARIO_BLITZ_CONQUEST_2P.to_string()),
                Some(42),
                None,
                None,
                false,
            )
            .unwrap();
        assert_eq!(blitz.lobby.scenario_id, SCENARIO_BLITZ_CONQUEST_2P);

        for (count, scenario_id) in [
            (2, SCENARIO_MINE_LIBERATION_2P),
            (3, SCENARIO_MINE_LIBERATION_3P),
            (4, SCENARIO_MINE_LIBERATION_4P),
        ] {
            let room = reg
                .create_room_with_balanced(count, Some(scenario_id.to_string()), Some(42), None, None, false)
                .unwrap();
            assert_eq!(room.lobby.scenario_id, scenario_id);
            assert_eq!(room.lobby.slots.len(), count);
        }

        let mine_mismatch = reg.create_room_with_balanced(
            3,
            Some(SCENARIO_MINE_LIBERATION_2P.to_string()),
            Some(42),
            None,
            None,
                false,
            );
        assert!(matches!(mine_mismatch, Err(LobbyError::InvalidScenario(_))));

        for (count, scenario_id) in [
            (2, SCENARIO_CONQUER_AND_HOLD_2P),
            (3, SCENARIO_CONQUER_AND_HOLD_3P),
            (4, SCENARIO_CONQUER_AND_HOLD_4P),
            (2, SCENARIO_CONQUER_AND_HOLD_2P_REVEALED),
            (3, SCENARIO_CONQUER_AND_HOLD_3P_REVEALED),
            (4, SCENARIO_CONQUER_AND_HOLD_4P_REVEALED),
        ] {
            let room = reg
                .create_room_with_balanced(count, Some(scenario_id.to_string()), Some(42), None, None, false)
                .unwrap();
            assert_eq!(room.lobby.scenario_id, scenario_id);
            assert_eq!(room.lobby.slots.len(), count);
            let expected_teams = count == 4;
            assert!(
                room.lobby
                    .slots
                    .iter()
                    .all(|slot| slot.team.is_some() == expected_teams),
                "{scenario_id}: expected team slots = {expected_teams}"
            );
        }

        let mismatch = reg.create_room_with_balanced(
            2,
            Some(SCENARIO_FULL_CONQUEST_3P.to_string()),
            Some(42),
            None,
            None,
                false,
            );
        assert!(matches!(mismatch, Err(LobbyError::InvalidScenario(_))));
    }

    #[test]
    fn create_room_with_initial_hero_marks_creator_ready() {
        let mut reg = RoomRegistry::new();
        let boot = reg
            .create_room_with_balanced(2, None, Some(42), Some(Hero::Arythea), None, false)
            .unwrap();

        assert_eq!(boot.lobby.slots[0].hero_id, Some(Hero::Arythea));
        assert!(boot.lobby.slots[0].ready);
        assert_eq!(boot.lobby.slots[1].player_id, None);
        assert!(!boot.lobby.slots[1].ready);
    }

    #[test]
    fn join_broadcasts_lobby_update_and_hero_selection_enforces_uniqueness() {
        let mut reg = RoomRegistry::new();
        let p0 = reg.create_room_with_balanced(2, None, Some(42), None, None, false).unwrap();

        let (tx0, mut rx0) = mpsc::channel(CONNECTION_QUEUE_CAPACITY);
        let (c0, _close_rx0) = reg
            .attach_connection(&p0.game_id, &p0.session_token, tx0)
            .unwrap();
        let initial_msgs = drain_messages(&mut rx0);
        assert!(matches!(initial_msgs[0], ServerMessage::SessionJoined { .. }));
        assert!(matches!(initial_msgs[1], ServerMessage::LobbyUpdate { .. }));

        // Player 1 joins (case-insensitive game_id)
        let (p1, is_new) = reg
            .join_or_rejoin_room(&p0.game_id.to_lowercase(), None)
            .unwrap();
        assert!(is_new);
        assert_eq!(p1.player_id, TEST_PLAYER_1);
        assert_ne!(p1.session_token, p0.session_token);

        let p0_after_join = drain_messages(&mut rx0);
        assert_eq!(p0_after_join.len(), 1);
        match &p0_after_join[0] {
            ServerMessage::LobbyUpdate { lobby } => {
                assert_eq!(lobby.slots[1].player_id.as_deref(), Some(TEST_PLAYER_1));
                assert!(!lobby.slots[1].ready);
            }
            other => panic!("expected LobbyUpdate, got {other:?}"),
        }

        let (c1, mut rx1) = connect_player(&mut reg, &p0.game_id, &p1.session_token);

        // Player 0 picks Arythea
        reg.select_hero(&p0.game_id, &p0.player_id, c0.conn_id, Hero::Arythea)
            .unwrap();

        // Player 1 cannot pick Arythea while Player 0 holds her
        assert_eq!(
            reg.select_hero(&p0.game_id, &p1.player_id, c1.conn_id, Hero::Arythea)
                .unwrap_err(),
            LobbyError::HeroAlreadyTaken(Hero::Arythea)
        );

        // Re-selecting own current hero is a silent no-op (no redundant broadcast)
        let _ = drain_messages(&mut rx0);
        reg.select_hero(&p0.game_id, &p0.player_id, c0.conn_id, Hero::Arythea)
            .unwrap();
        assert!(drain_messages(&mut rx0).is_empty());

        // Switching to Goldyx frees Arythea
        reg.select_hero(&p0.game_id, &p0.player_id, c0.conn_id, Hero::Goldyx)
            .unwrap();

        // Now Player 1 can pick Arythea, which auto-starts the game
        reg.select_hero(&p0.game_id, &p1.player_id, c1.conn_id, Hero::Arythea)
            .unwrap();

        let p0_msgs = drain_messages(&mut rx0);
        let p1_msgs = drain_messages(&mut rx1);
        assert!(p0_msgs
            .iter()
            .any(|m| matches!(m, ServerMessage::GameStarted { .. })));
        assert!(p1_msgs
            .iter()
            .any(|m| matches!(m, ServerMessage::GameStarted { .. })));

        // Hero cannot be changed after game starts
        assert_eq!(
            reg.select_hero(&p0.game_id, &p0.player_id, c0.conn_id, Hero::Tovak)
                .unwrap_err(),
            LobbyError::NotInLobby
        );
    }

    #[test]
    fn auto_start_broadcasts_per_player_filtered_state_and_redacts_seed() {
        let mut reg = RoomRegistry::new();
        let p0 = reg
            .create_room_with_balanced(2, None, Some(42), Some(Hero::Tovak), None, false)
            .unwrap();
        let (p1, _) = reg.join_or_rejoin_room(&p0.game_id, None).unwrap();

        let (_c0, mut rx0) = connect_player(&mut reg, &p0.game_id, &p0.session_token);
        let (c1, mut rx1) = connect_player(&mut reg, &p0.game_id, &p1.session_token);

        reg.select_hero(&p0.game_id, &p1.player_id, c1.conn_id, Hero::Norowas)
            .unwrap();

        let p0_msgs = drain_messages(&mut rx0);
        let p1_msgs = drain_messages(&mut rx1);

        let (p0_state, p0_events, p0_actions) = match p0_msgs.last().unwrap() {
            ServerMessage::StateUpdate {
                state,
                events,
                legal_actions,
                ..
            } => (state, events, legal_actions),
            other => panic!("expected StateUpdate for player 0, got {other:?}"),
        };
        let (p1_state, p1_actions) = match p1_msgs.last().unwrap() {
            ServerMessage::StateUpdate {
                state,
                legal_actions,
                ..
            } => (state, legal_actions),
            other => panic!("expected StateUpdate for player 1, got {other:?}"),
        };

        // RNG seed is redacted from online client broadcasts
        assert!(p0_events.iter().any(|ev| matches!(
            ev,
            GameEvent::GameStarted {
                seed: REDACTED_ONLINE_SEED,
                hero: Hero::Tovak,
            }
        )));

        // Identities and heroes persist in slot order
        assert_eq!(p0_state.players[0].id.as_str(), DEFAULT_PLAYER_ID);
        assert_eq!(p0_state.players[0].hero, Hero::Tovak);
        assert_eq!(p0_state.players[1].id.as_str(), TEST_PLAYER_1);
        assert_eq!(p0_state.players[1].hero, Hero::Norowas);

        // Initial countryside tiles placed alongside starting tile
        assert!(p0_state.map.tiles.len() > 1);

        // Per-player hidden hand filtering
        assert!(!p0_state.players[0].hand.is_empty());
        assert!(p0_state.players[1].hand.is_empty());
        assert!(p0_state.players[1].hand_count > 0);

        assert!(p1_state.players[0].hand.is_empty());
        assert!(p1_state.players[0].hand_count > 0);
        assert!(!p1_state.players[1].hand.is_empty());

        // Tactic selection starts in reverse order (player_1 selects first)
        assert!(p0_actions.is_empty());
        assert!(p1_actions
            .iter()
            .any(|a| matches!(a, LegalAction::SelectTactic { .. })));
    }

    #[test]
    fn lost_relic_online_routes_private_setup_choices_before_tactics() {
        let mut reg = RoomRegistry::new();
        let scenario = mk_data::scenarios::SCENARIO_LOST_RELIC_COMPETITIVE_2P;
        let host = reg
            .create_room_with_balanced(
                2,
                Some(scenario.to_owned()),
                Some(42),
                Some(Hero::Tovak),
                None,
                false,
            )
            .unwrap();
        let (guest, _) = reg.join_or_rejoin_room(&host.game_id, None).unwrap();
        let (c0, mut rx0) = connect_player(&mut reg, &host.game_id, &host.session_token);
        let (c1, mut rx1) = connect_player(&mut reg, &host.game_id, &guest.session_token);
        reg.select_hero(&host.game_id, &guest.player_id, c1.conn_id, Hero::Braevalar)
            .unwrap();

        for step in 0..4 {
            let [ServerMessage::StateUpdate {
                state: host_view,
                legal_actions: host_actions,
                epoch,
                events,
            }, ServerMessage::StateUpdate {
                state: guest_view,
                legal_actions: guest_actions,
                ..
            }] = [
                drain_messages(&mut rx0).pop().unwrap(),
                drain_messages(&mut rx1).pop().unwrap(),
            ]
            else {
                panic!("expected both seat updates")
            };
            if step == 0 {
                assert!(events
                    .iter()
                    .any(|e| matches!(e, GameEvent::TurnStarted { player_id, .. }
                    if player_id.as_str() == DEFAULT_PLAYER_ID)));
                assert_eq!(host_view.players[1].hero, Hero::Braevalar);
                assert!(host_view.players.iter().all(|p| p.relic_pieces == Some(0)));
                assert_eq!(
                    host_view.players[0]
                        .pending
                        .as_ref()
                        .unwrap()
                        .level_up_data
                        .as_ref()
                        .unwrap()
                        .drawn_skills
                        .len(),
                    2
                );
                assert!(guest_view.players[0]
                    .pending
                    .as_ref()
                    .and_then(|p| p.level_up_data.as_ref())
                    .is_none());
            }
            let (owner, conn, actions, waiting) = if step < 2 {
                (&host, &c0, host_actions, guest_actions)
            } else {
                (&guest, &c1, guest_actions, host_actions)
            };
            assert!(waiting.is_empty());
            let selected = actions
                .iter()
                .find(|a| match step {
                    0 => matches!(
                        a,
                        LegalAction::ChooseLevelUpSkill {
                            from_common_pool: false,
                            ..
                        }
                    ),
                    1 => matches!(a, LegalAction::ChooseLevelUpAdvancedAction { .. }),
                    2 => matches!(
                        a,
                        LegalAction::ChooseLevelUpSkill {
                            from_common_pool: true,
                            ..
                        }
                    ),
                    _ => matches!(a, LegalAction::SelectTactic { .. }),
                })
                .unwrap();
            reg.apply_action(
                &host.game_id,
                &owner.player_id,
                conn.conn_id,
                selected,
                epoch,
            )
            .unwrap();
        }
    }

    #[test]
    fn late_joins_and_lobby_phase_actions_are_rejected() {
        let mut reg = RoomRegistry::new();
        let p0 = reg
            .create_room_with_balanced(2, None, Some(42), Some(Hero::Arythea), None, false)
            .unwrap();
        let (c0, _rx0) = connect_player(&mut reg, &p0.game_id, &p0.session_token);

        // Action & undo before game starts return GameNotStarted
        assert_eq!(
            reg.apply_action(
                &p0.game_id,
                &p0.player_id,
                c0.conn_id,
                &LegalAction::EndTurn,
                0,
            )
            .unwrap_err(),
            LobbyError::GameNotStarted(p0.game_id.clone())
        );
        assert_eq!(
            reg.apply_action(
                &p0.game_id,
                &p0.player_id,
                c0.conn_id,
                &LegalAction::Undo,
                0,
            )
            .unwrap_err(),
            LobbyError::GameNotStarted(p0.game_id.clone())
        );

        let (p1, _) = reg.join_or_rejoin_room(&p0.game_id, None).unwrap();
        let (c1, _rx1) = connect_player(&mut reg, &p0.game_id, &p1.session_token);

        // Unknown session token rejected
        assert_eq!(
            reg.join_or_rejoin_room(&p0.game_id, Some("bogus")).unwrap_err(),
            LobbyError::InvalidSession
        );

        // Room is full while still in lobby
        assert_eq!(
            reg.join_or_rejoin_room(&p0.game_id, None).unwrap_err(),
            LobbyError::GameFull(p0.game_id.clone())
        );

        // Start game
        reg.select_hero(&p0.game_id, &p1.player_id, c1.conn_id, Hero::Tovak)
            .unwrap();

        // Late join without token rejected after game start
        assert_eq!(
            reg.join_or_rejoin_room(&p0.game_id, None).unwrap_err(),
            LobbyError::GameAlreadyStarted(p0.game_id.clone())
        );
    }

    #[test]
    fn superseded_connection_is_rejected_and_stale_detach_is_ignored() {
        let mut reg = RoomRegistry::new();
        let p0 = reg
            .create_room_with_balanced(2, None, Some(42), Some(Hero::Arythea), None, false)
            .unwrap();

        // Idempotent rejoin in lobby does not consume slot 1
        let (rejoined, is_new) = reg
            .join_or_rejoin_room(&p0.game_id, Some(&p0.session_token))
            .unwrap();
        assert!(!is_new);
        assert_eq!(rejoined.player_id, DEFAULT_PLAYER_ID);
        assert_eq!(rejoined.lobby.slots[1].player_id, None);

        let (tx_old, mut rx_old) = mpsc::channel(CONNECTION_QUEUE_CAPACITY);
        let (old_conn, mut old_close_rx) = reg
            .attach_connection(&p0.game_id, &p0.session_token, tx_old)
            .unwrap();
        let _ = drain_messages(&mut rx_old);

        // Reconnect with same session token replaces old connection
        let (tx_new, mut rx_new) = mpsc::channel(CONNECTION_QUEUE_CAPACITY);
        let (new_conn, _new_close_rx) = reg
            .attach_connection(&p0.game_id, &p0.session_token, tx_new)
            .unwrap();
        assert_ne!(old_conn.conn_id, new_conn.conn_id);
        assert_eq!(
            old_close_rx.try_recv(),
            Ok(ConnectionCloseReason::Superseded)
        );
        assert_eq!(
            rx_old.try_recv().unwrap_err(),
            mpsc::error::TryRecvError::Disconnected
        );
        let new_msgs = drain_messages(&mut rx_new);
        assert!(matches!(new_msgs[0], ServerMessage::SessionJoined { .. }));
        assert!(matches!(new_msgs[1], ServerMessage::LobbyUpdate { .. }));

        // Superseded conn_id cannot mutate lobby
        assert_eq!(
            reg.select_hero(&p0.game_id, &p0.player_id, old_conn.conn_id, Hero::Goldyx)
                .unwrap_err(),
            LobbyError::SessionSuperseded
        );

        // Detaching the superseded conn_id must NOT remove the new connection
        reg.detach_connection(&p0.game_id, &old_conn.player_id, old_conn.conn_id);

        // Join player 1 and verify new_conn still receives broadcasts, then start game
        let (p1, _) = reg.join_or_rejoin_room(&p0.game_id, None).unwrap();
        let (c1, _) = connect_player(&mut reg, &p0.game_id, &p1.session_token);
        assert!(drain_messages(&mut rx_new)
            .iter()
            .any(|m| matches!(m, ServerMessage::LobbyUpdate { .. })));

        reg.select_hero(&p0.game_id, &p1.player_id, c1.conn_id, Hero::Tovak)
            .unwrap();
        assert!(drain_messages(&mut rx_new)
            .iter()
            .any(|m| matches!(m, ServerMessage::GameStarted { .. })));

        // Superseded conn_id cannot apply_action or undo once game has started
        assert_eq!(
            reg.apply_action(
                &p0.game_id,
                &p0.player_id,
                old_conn.conn_id,
                &LegalAction::EndTurn,
                0,
            )
            .unwrap_err(),
            LobbyError::SessionSuperseded
        );
        assert_eq!(
            reg.apply_action(
                &p0.game_id,
                &p0.player_id,
                old_conn.conn_id,
                &LegalAction::Undo,
                0,
            )
            .unwrap_err(),
            LobbyError::SessionSuperseded
        );

        // Mid-game rejoin delivers SessionJoined + GameStarted + StateUpdate
        let (tx_p1_re, mut rx_p1_re) = mpsc::channel(CONNECTION_QUEUE_CAPACITY);
        reg.attach_connection(&p0.game_id, &p1.session_token, tx_p1_re)
            .unwrap();
        let p1_re_msgs = drain_messages(&mut rx_p1_re);
        assert!(matches!(p1_re_msgs[0], ServerMessage::SessionJoined { .. }));
        assert!(matches!(p1_re_msgs[1], ServerMessage::GameStarted { .. }));
        assert!(matches!(p1_re_msgs[2], ServerMessage::StateUpdate { .. }));
    }

    #[test]
    fn online_gameplay_enforces_turns_stale_epoch_and_monotonic_undo() {
        let mut reg = RoomRegistry::new();
        let p0 = reg
            .create_room_with_balanced(2, None, Some(42), Some(Hero::Arythea), None, false)
            .unwrap();
        let (p1, _) = reg.join_or_rejoin_room(&p0.game_id, None).unwrap();

        let (c0, mut rx0) = connect_player(&mut reg, &p0.game_id, &p0.session_token);
        let (c1, mut rx1) = connect_player(&mut reg, &p0.game_id, &p1.session_token);

        reg.select_hero(&p0.game_id, &p1.player_id, c1.conn_id, Hero::Tovak)
            .unwrap();
        let _ = drain_messages(&mut rx0);
        let p1_start = drain_messages(&mut rx1);

        let (epoch0, p1_tactic) = match p1_start.last().unwrap() {
            ServerMessage::StateUpdate {
                epoch,
                legal_actions,
                ..
            } => (
                *epoch,
                legal_actions
                    .iter()
                    .find(|a| matches!(a, LegalAction::SelectTactic { .. }))
                    .cloned()
                    .unwrap(),
            ),
            other => panic!("expected StateUpdate, got {other:?}"),
        };

        // Non-active player (player_0) cannot act or undo
        assert_eq!(
            reg.apply_action(&p0.game_id, &p0.player_id, c0.conn_id, &p1_tactic, epoch0)
                .unwrap_err(),
            LobbyError::ActionNotLegal
        );
        assert_eq!(
            reg.apply_action(
                &p0.game_id,
                &p0.player_id,
                c0.conn_id,
                &LegalAction::Undo,
                epoch0,
            )
            .unwrap_err(),
            LobbyError::ActionNotLegal
        );

        // Stale epoch is rejected
        assert_eq!(
            reg.apply_action(
                &p0.game_id,
                &p1.player_id,
                c1.conn_id,
                &p1_tactic,
                epoch0 + 99,
            )
            .unwrap_err(),
            LobbyError::StaleEpoch {
                expected: epoch0,
                got: epoch0 + 99,
            }
        );

        // Player 1 selects tactic -> Player 0 selects tactic -> enters PlayerTurns
        reg.apply_action(&p0.game_id, &p1.player_id, c1.conn_id, &p1_tactic, epoch0)
            .unwrap();

        let p0_msgs = drain_messages(&mut rx0);
        let _ = drain_messages(&mut rx1);
        let (epoch1, p0_tactic) = match p0_msgs.last().unwrap() {
            ServerMessage::StateUpdate {
                epoch,
                legal_actions,
                ..
            } => (
                *epoch,
                legal_actions
                    .iter()
                    .find(|a| matches!(a, LegalAction::SelectTactic { .. }))
                    .cloned()
                    .unwrap(),
            ),
            other => panic!("expected StateUpdate for player 0, got {other:?}"),
        };
        assert!(epoch1 > epoch0);

        reg.apply_action(&p0.game_id, &p0.player_id, c0.conn_id, &p0_tactic, epoch1)
            .unwrap();

        let p0_turn_msgs = drain_messages(&mut rx0);
        let p1_turn_msgs = drain_messages(&mut rx1);
        let (turn_epoch, active_cid, active_pid, inactive_cid, inactive_pid, sideways_action) =
            match (p0_turn_msgs.last().unwrap(), p1_turn_msgs.last().unwrap()) {
                (
                    ServerMessage::StateUpdate {
                        state: s0,
                        epoch: e0,
                        legal_actions: a0,
                        ..
                    },
                    ServerMessage::StateUpdate {
                        legal_actions: a1, ..
                    },
                ) => {
                    if s0.current_player_id.as_str() == DEFAULT_PLAYER_ID {
                        let act = a0
                            .iter()
                            .find(|a| matches!(a, LegalAction::PlayCardSideways { .. }))
                            .cloned()
                            .unwrap();
                        (
                            *e0,
                            c0.conn_id,
                            p0.player_id.clone(),
                            c1.conn_id,
                            p1.player_id.clone(),
                            act,
                        )
                    } else {
                        let act = a1
                            .iter()
                            .find(|a| matches!(a, LegalAction::PlayCardSideways { .. }))
                            .cloned()
                            .unwrap();
                        (
                            *e0,
                            c1.conn_id,
                            p1.player_id.clone(),
                            c0.conn_id,
                            p0.player_id.clone(),
                            act,
                        )
                    }
                }
                _ => panic!("expected StateUpdates"),
            };

        // Active player plays a card sideways (reversible -> pushes onto undo_stack)
        reg.apply_action(
            &p0.game_id,
            &active_pid,
            active_cid,
            &sideways_action,
            turn_epoch,
        )
        .unwrap();

        let after_play_msgs = if active_pid == DEFAULT_PLAYER_ID {
            drain_messages(&mut rx0)
        } else {
            drain_messages(&mut rx1)
        };
        let _ = drain_messages(&mut rx0);
        let _ = drain_messages(&mut rx1);
        let post_play_epoch = match after_play_msgs.last().unwrap() {
            ServerMessage::StateUpdate { epoch, .. } => *epoch,
            other => panic!("expected StateUpdate, got {other:?}"),
        };
        assert!(post_play_epoch > turn_epoch);

        // Even with a non-empty undo_stack, the INACTIVE player cannot undo!
        let pre_reject_epoch = reg.inspect_room_game(&p0.game_id, |s| s.action_epoch);
        assert_eq!(
            reg.apply_action(
                &p0.game_id,
                &inactive_pid,
                inactive_cid,
                &LegalAction::Undo,
                post_play_epoch,
            )
            .unwrap_err(),
            LobbyError::ActionNotLegal
        );
        // Active player sending Undo with a stale epoch is rejected without mutating state.
        assert_eq!(
            reg.apply_action(
                &p0.game_id,
                &active_pid,
                active_cid,
                &LegalAction::Undo,
                turn_epoch,
            )
            .unwrap_err(),
            LobbyError::StaleEpoch {
                expected: post_play_epoch,
                got: turn_epoch,
            }
        );
        assert_eq!(
            reg.inspect_room_game(&p0.game_id, |s| s.action_epoch),
            pre_reject_epoch
        );

        // Active player undoes via epoch-bound Action -> broadcasts only Undone AND advances epoch by 1
        reg.apply_action(
            &p0.game_id,
            &active_pid,
            active_cid,
            &LegalAction::Undo,
            post_play_epoch,
        )
        .unwrap();
        let after_undo_msgs = if active_pid == DEFAULT_PLAYER_ID {
            drain_messages(&mut rx0)
        } else {
            drain_messages(&mut rx1)
        };
        let (post_undo_epoch, undo_events) = match after_undo_msgs.last().unwrap() {
            ServerMessage::StateUpdate { epoch, events, .. } => (*epoch, events),
            other => panic!("expected StateUpdate after undo, got {other:?}"),
        };
        assert_eq!(
            post_undo_epoch,
            post_play_epoch + 1,
            "Epoch must advance by 1 across undo (got {post_undo_epoch}, expected {})",
            post_play_epoch + 1
        );
        assert_eq!(
            undo_events,
            &vec![GameEvent::Undone {
                player_id: PlayerId::from(active_pid.as_str()),
            }]
        );

        // Second Undo when nothing remains to undo returns ActionNotLegal without changing epoch
        assert_eq!(
            reg.apply_action(
                &p0.game_id,
                &active_pid,
                active_cid,
                &LegalAction::Undo,
                post_undo_epoch,
            )
            .unwrap_err(),
            LobbyError::ActionNotLegal
        );
        assert_eq!(
            reg.inspect_room_game(&p0.game_id, |s| s.action_epoch),
            post_undo_epoch
        );

        // Reconnecting after undo delivers a StateUpdate at the monotonic post-undo epoch
        let active_token = if active_pid == DEFAULT_PLAYER_ID {
            &p0.session_token
        } else {
            &p1.session_token
        };
        let (tx_re, mut rx_re) = mpsc::channel(CONNECTION_QUEUE_CAPACITY);
        let (re_conn, _re_close_rx) = reg
            .attach_connection(&p0.game_id, active_token, tx_re)
            .unwrap();
        let active_cid = re_conn.conn_id;
        let re_msgs = drain_messages(&mut rx_re);
        let re_epoch = match re_msgs.last().unwrap() {
            ServerMessage::StateUpdate { epoch, .. } => *epoch,
            other => panic!("expected StateUpdate on reconnect after undo, got {other:?}"),
        };
        assert_eq!(re_epoch, post_undo_epoch);

        // Replaying the pre-undo epoch fails with StaleEpoch
        assert_eq!(
            reg.apply_action(
                &p0.game_id,
                &active_pid,
                active_cid,
                &sideways_action,
                turn_epoch,
            )
            .unwrap_err(),
            LobbyError::StaleEpoch {
                expected: post_undo_epoch,
                got: turn_epoch,
            }
        );

        // Re-applying with the new post-undo epoch succeeds
        reg.apply_action(
            &p0.game_id,
            &active_pid,
            active_cid,
            &sideways_action,
            post_undo_epoch,
        )
        .unwrap();
    }

    #[test]
    fn dead_receivers_are_pruned_and_room_capacity_is_enforced() {
        let mut reg = RoomRegistry::with_max_rooms(1);
        let p0 = reg
            .create_room_with_balanced(2, None, Some(42), Some(Hero::Arythea), None, false)
            .unwrap();

        // 2nd room hits capacity
        assert_eq!(
            reg.create_room_with_balanced(2, None, Some(43), Some(Hero::Tovak), None, false)
                .unwrap_err(),
            LobbyError::ServerAtCapacity
        );

        // Attach p0 (live) and p1 (drop receiver immediately to simulate dead socket)
        let (_c0, mut rx0) = connect_player(&mut reg, &p0.game_id, &p0.session_token);
        let (p1, _) = reg.join_or_rejoin_room(&p0.game_id, None).unwrap();
        let _ = drain_messages(&mut rx0);

        let (tx1, rx1) = mpsc::channel(CONNECTION_QUEUE_CAPACITY);
        let (c1, _close_rx1) = reg
            .attach_connection(&p0.game_id, &p1.session_token, tx1)
            .unwrap();
        drop(rx1);

        // Broadcast prunes dead p1 without failing p0
        let entry = reg.rooms.get_mut(&p0.game_id).unwrap();
        assert_eq!(entry.connections.len(), 2);
        let lobby_msg = ServerMessage::LobbyUpdate {
            lobby: entry.room.lobby_state(),
        };
        broadcast_to_connections(entry, &lobby_msg, &RoomClock::System);
        assert_eq!(entry.connections.len(), 1);
        assert!(entry.connections.contains_key(&p0.player_id));
        assert!(!drain_messages(&mut rx0).is_empty());

        // Ended room with no connections is evicted on new create_room
        let _ = c1;
        let p1_re = reg
            .join_or_rejoin_room(&p0.game_id, Some(&p1.session_token))
            .unwrap()
            .0;
        let (c1_live, _rx1_live) = connect_player(&mut reg, &p0.game_id, &p1_re.session_token);
        reg.select_hero(&p0.game_id, &p1.player_id, c1_live.conn_id, Hero::Tovak)
            .unwrap();

        {
            let entry = reg.rooms.get_mut(&p0.game_id).unwrap();
            entry.room.started_game.as_mut().unwrap().state.game_ended = true;
            entry.connections.clear();
        }

        let new_room = reg
            .create_room_with_balanced(2, None, Some(44), Some(Hero::Goldyx), None, false)
            .unwrap();
        assert!(reg.get_lobby(&new_room.game_id).is_ok());
        assert_eq!(
            reg.get_lobby(&p0.game_id).unwrap_err(),
            LobbyError::GameNotFound(p0.game_id)
        );
    }

    #[test]
    fn three_and_four_player_lobbies_auto_start_cleanly() {
        for (count, heroes) in [
            (3, vec![Hero::Arythea, Hero::Tovak, Hero::Goldyx]),
            (4, vec![Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas]),
        ] {
            let mut reg = RoomRegistry::new();
            let creator = reg
                .create_room_with_balanced(count, None, Some(100), Some(heroes[0]), None, false)
                .unwrap();

            let mut sessions = vec![creator.clone()];
            for _ in 1..count {
                let (joined, _) = reg.join_or_rejoin_room(&creator.game_id, None).unwrap();
                sessions.push(joined);
            }

            let mut conns = Vec::new();
            let mut receivers = Vec::new();
            for s in &sessions {
                let (conn, rx) = connect_player(&mut reg, &creator.game_id, &s.session_token);
                conns.push(conn);
                receivers.push(rx);
            }

            for idx in 1..count {
                reg.select_hero(
                    &creator.game_id,
                    &sessions[idx].player_id,
                    conns[idx].conn_id,
                    heroes[idx],
                )
                .unwrap();
            }

            let lobby = reg.get_lobby(&creator.game_id).unwrap();
            assert_eq!(lobby.status, LobbyStatus::Started);

            for (idx, rx) in receivers.iter_mut().enumerate() {
                let msgs = drain_messages(rx);
                assert!(msgs
                    .iter()
                    .any(|m| matches!(m, ServerMessage::GameStarted { .. })));
                let state = match msgs.last().unwrap() {
                    ServerMessage::StateUpdate { state, .. } => state,
                    other => panic!("expected StateUpdate for slot {idx}, got {other:?}"),
                };
                assert_eq!(state.players.len(), count);
                assert_eq!(state.players[idx].hero, heroes[idx]);
                assert!(!state.players[idx].hand.is_empty());
            }
        }
    }

    #[test]
    fn online_room_rejects_unavailable_expansion_heroes() {
        let mut reg = RoomRegistry::new();
        let err = reg
            .create_room_with_balanced(
                2,
                Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
                Some(42),
                Some(Hero::Wolfhawk),
                None,
                false,
            )
            .unwrap_err();
        assert!(matches!(err, LobbyError::HeroNotAvailable(_)));
        assert_eq!(err.code(), ERR_HERO_NOT_AVAILABLE);

        let p0 = reg
            .create_room_with_balanced(
                2,
                Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
                Some(42),
                Some(Hero::Arythea),
                None,
                false,
            )
            .unwrap();
        let (p1, _) = reg.join_or_rejoin_room(&p0.game_id, None).unwrap();
        let (c1, _) = connect_player(&mut reg, &p0.game_id, &p1.session_token);

        let select_err = reg
            .select_hero(&p0.game_id, &p1.player_id, c1.conn_id, Hero::Wolfhawk)
            .unwrap_err();
        assert!(matches!(select_err, LobbyError::HeroNotAvailable(_)));
        assert_eq!(select_err.code(), ERR_HERO_NOT_AVAILABLE);
    }

    #[test]
    fn full_outbound_queue_is_distinguished_from_session_superseded() {
        let mut reg = RoomRegistry::new();
        let p0 = reg
            .create_room_with_balanced(2, None, Some(42), Some(Hero::Arythea), None, false)
            .unwrap();
        let (p1, _) = reg.join_or_rejoin_room(&p0.game_id, None).unwrap();

        let (tx0, _rx0) = mpsc::channel(reg.connection_queue_capacity());
        let (c0, mut close_rx0) = reg
            .attach_connection(&p0.game_id, &p0.session_token, tx0)
            .unwrap();
        let (c1, _rx1) = connect_player(&mut reg, &p0.game_id, &p1.session_token);
        reg.select_hero(&p0.game_id, &p1.player_id, c1.conn_id, Hero::Tovak)
            .unwrap();

        // Overflow p0's outbound channel without draining _rx0.
        for _ in 0..=CONNECTION_QUEUE_CAPACITY {
            reg.mutate_room_game_and_broadcast(&p0.game_id, |_, _| {});
        }

        assert_eq!(
            close_rx0.try_recv(),
            Ok(ConnectionCloseReason::SlowClient),
            "evicted connection must receive explicit SlowClient close reason"
        );

        let err = reg
            .apply_action(
                &p0.game_id,
                &p0.player_id,
                c0.conn_id,
                &LegalAction::EndTurn,
                0,
            )
            .unwrap_err();
        assert_eq!(err, LobbyError::SlowClient);
        assert_eq!(err.code(), ERR_SLOW_CLIENT);

        let undo_err = reg
            .apply_action(
                &p0.game_id,
                &p0.player_id,
                c0.conn_id,
                &LegalAction::Undo,
                0,
            )
            .unwrap_err();
        assert_eq!(undo_err, LobbyError::SlowClient);

        // Reattaching with the same session token clears last_disconnect_reason and restores service.
        let (c0_re, _rx0_re) = connect_player(&mut reg, &p0.game_id, &p0.session_token);
        assert_ne!(c0_re.conn_id, c0.conn_id);
        assert_eq!(
            reg.apply_action(
                &p0.game_id,
                &p0.player_id,
                c0.conn_id,
                &LegalAction::EndTurn,
                0,
            )
            .unwrap_err(),
            LobbyError::SessionSuperseded
        );

        // Cleanly detaching the new connection does not resurrect SlowClient for the old conn_id.
        reg.detach_connection(&p0.game_id, &p0.player_id, c0_re.conn_id);
        assert_eq!(
            reg.apply_action(
                &p0.game_id,
                &p0.player_id,
                c0.conn_id,
                &LegalAction::EndTurn,
                0,
            )
            .unwrap_err(),
            LobbyError::SessionSuperseded
        );
    }

    #[test]
    fn abandoned_lobby_survives_before_grace_and_is_reclaimed_after() {
        let clock = ManualClock::new(Instant::now());
        let config = RoomLifecycleConfig {
            max_rooms: 1,
            abandoned_lobby_ttl: Duration::from_secs(60),
            disconnected_game_ttl: Duration::from_secs(120),
            ended_game_ttl: Duration::from_secs(30),
            connection_queue_capacity: CONNECTION_QUEUE_CAPACITY,
        };
        let mut reg = RoomRegistry::with_config_and_clock(config, clock.clone());

        let r1 = reg
            .create_room_with_balanced(2, None, Some(42), Some(Hero::Arythea), None, false)
            .unwrap();

        // Just before grace expires: room survives, read polling does not extend grace, cap holds.
        clock.advance(Duration::from_secs(59));
        assert!(reg.get_lobby(&r1.game_id).is_ok());
        assert_eq!(
            reg.create_room_with_balanced(2, None, Some(43), Some(Hero::Tovak), None, false)
                .unwrap_err(),
            LobbyError::ServerAtCapacity
        );

        // Crossing the 60s mark lets create_room reclaim r1 while r1 still occupies the only slot.
        clock.advance(Duration::from_secs(1));
        assert_eq!(reg.rooms.len(), 1);
        let r2 = reg
            .create_room_with_balanced(2, None, Some(44), Some(Hero::Goldyx), None, false)
            .unwrap();
        assert_eq!(
            reg.get_lobby(&r1.game_id).unwrap_err(),
            LobbyError::GameNotFound(r1.game_id.clone())
        );

        // A separate expired room is also reclaimed and reported expired on direct get_lobby lookup.
        assert!(reg.get_lobby(&r2.game_id).is_ok());
        clock.advance(Duration::from_secs(60));
        let err = reg.get_lobby(&r2.game_id).unwrap_err();
        assert_eq!(err, LobbyError::GameNotFound(r2.game_id.clone()));
        assert!(err.message().contains("expired"));
    }

    #[test]
    fn disconnected_game_survives_grace_rejoin_refreshes_and_live_room_never_expires() {
        let clock = ManualClock::new(Instant::now());
        let config = RoomLifecycleConfig {
            max_rooms: 2,
            abandoned_lobby_ttl: Duration::from_secs(30),
            disconnected_game_ttl: Duration::from_secs(120),
            ended_game_ttl: Duration::from_secs(10),
            connection_queue_capacity: CONNECTION_QUEUE_CAPACITY,
        };
        let mut reg = RoomRegistry::with_config_and_clock(config, clock.clone());

        // Room 1: started game with 1 live connection (p0 connected, p1 disconnected).
        let live_p0 = reg
            .create_room_with_balanced(2, None, Some(42), Some(Hero::Arythea), None, false)
            .unwrap();
        let (live_p1, _) = reg.join_or_rejoin_room(&live_p0.game_id, None).unwrap();
        let (_live_c0, _live_rx0) =
            connect_player(&mut reg, &live_p0.game_id, &live_p0.session_token);
        let (live_c1, live_rx1) =
            connect_player(&mut reg, &live_p0.game_id, &live_p1.session_token);
        reg.select_hero(
            &live_p0.game_id,
            &live_p1.player_id,
            live_c1.conn_id,
            Hero::Tovak,
        )
        .unwrap();
        drop(live_rx1);
        reg.detach_connection(&live_p0.game_id, &live_p1.player_id, live_c1.conn_id);

        // Room 2: started game where all players disconnect.
        let idle_p0 = reg
            .create_room_with_balanced(2, None, Some(43), Some(Hero::Goldyx), None, false)
            .unwrap();
        let (idle_p1, _) = reg.join_or_rejoin_room(&idle_p0.game_id, None).unwrap();
        let (idle_c0, _idle_rx0) =
            connect_player(&mut reg, &idle_p0.game_id, &idle_p0.session_token);
        let (idle_c1, _idle_rx1) =
            connect_player(&mut reg, &idle_p0.game_id, &idle_p1.session_token);
        reg.select_hero(
            &idle_p0.game_id,
            &idle_p1.player_id,
            idle_c1.conn_id,
            Hero::Norowas,
        )
        .unwrap();
        reg.detach_connection(&idle_p0.game_id, &idle_p0.player_id, idle_c0.conn_id);
        reg.detach_connection(&idle_p0.game_id, &idle_p1.player_id, idle_c1.conn_id);

        // Past abandoned_lobby_ttl and ended_game_ttl: both rooms survive and block new allocation.
        clock.advance(Duration::from_secs(40));
        assert_eq!(
            reg.create_room_with_balanced(2, None, Some(44), Some(Hero::Arythea), None, false)
                .unwrap_err(),
            LobbyError::ServerAtCapacity
        );

        // Just before disconnected_game_ttl (119s total): HTTP token rejoin refreshes idle window.
        clock.advance(Duration::from_secs(79));
        let (rejoined, is_new) = reg
            .join_or_rejoin_room(&idle_p0.game_id, Some(&idle_p0.session_token))
            .unwrap();
        assert!(!is_new);
        assert_eq!(rejoined.player_id, DEFAULT_PLAYER_ID);

        // Advancing 10s crosses original 120s deadline, yet room survives thanks to rejoin refresh.
        clock.advance(Duration::from_secs(10));
        assert!(reg.get_lobby(&idle_p0.game_id).is_ok());

        // Advancing full 120s without attaching WS reclaims idle_p0 while live_p0 survives.
        clock.advance(Duration::from_secs(120));
        assert_eq!(
            reg.get_lobby(&idle_p0.game_id).unwrap_err(),
            LobbyError::GameNotFound(idle_p0.game_id.clone())
        );
        assert!(reg.get_lobby(&live_p0.game_id).is_ok());

        // Even far beyond all TTLs, the live room still survives while the freed slot can be allocated.
        clock.advance(Duration::from_secs(600));
        assert!(reg.get_lobby(&live_p0.game_id).is_ok());
        let replacement = reg
            .create_room_with_balanced(2, None, Some(45), Some(Hero::Goldyx), None, false)
            .unwrap();
        assert!(reg.get_lobby(&replacement.game_id).is_ok());
    }

    #[test]
    fn broadcast_prune_and_ended_ttl_reclaim_rooms_on_schedule() {
        let clock = ManualClock::new(Instant::now());
        let config = RoomLifecycleConfig {
            max_rooms: 1,
            abandoned_lobby_ttl: Duration::from_secs(60),
            disconnected_game_ttl: Duration::from_secs(120),
            ended_game_ttl: Duration::from_secs(15),
            connection_queue_capacity: CONNECTION_QUEUE_CAPACITY,
        };
        let mut reg = RoomRegistry::with_config_and_clock(config, clock.clone());

        let p0 = reg
            .create_room_with_balanced(2, None, Some(42), Some(Hero::Arythea), None, false)
            .unwrap();
        let (p1, _) = reg.join_or_rejoin_room(&p0.game_id, None).unwrap();
        let (_c0, rx0) = connect_player(&mut reg, &p0.game_id, &p0.session_token);
        let (c1, rx1) = connect_player(&mut reg, &p0.game_id, &p1.session_token);
        reg.select_hero(&p0.game_id, &p1.player_id, c1.conn_id, Hero::Tovak)
            .unwrap();

        // Both clients drop without calling detach_connection; broadcast prunes them and stamps idle_since.
        drop(rx0);
        drop(rx1);
        reg.mutate_room_game_and_broadcast(&p0.game_id, |state, _| {
            state.game_ended = true;
        });

        // Before ended_game_ttl: prune_expired leaves room intact.
        clock.advance(Duration::from_secs(14));
        assert_eq!(reg.prune_expired(), 0);
        assert!(reg.get_lobby(&p0.game_id).is_ok());

        // At ended_game_ttl: prune_expired reclaims it.
        clock.advance(Duration::from_secs(1));
        assert_eq!(reg.prune_expired(), 1);
        assert_eq!(
            reg.get_lobby(&p0.game_id).unwrap_err(),
            LobbyError::GameNotFound(p0.game_id)
        );
    }

    #[test]
    #[should_panic(expected = "connection_queue_capacity")]
    fn room_lifecycle_config_rejects_queue_capacity_below_three() {
        let _ = RoomRegistry::with_config(RoomLifecycleConfig {
            connection_queue_capacity: 2,
            ..RoomLifecycleConfig::default()
        });
    }

    #[test]
    fn create_room_propagates_and_validates_day_night_sequence() {
        use mk_data::tactics::TACTIC_FROM_THE_DUSK;
        use mk_types::enums::{TimeOfDay, MAX_CUSTOM_DAY_NIGHT_PATTERN_LEN};

        let mut reg = RoomRegistry::new();

        // Empty custom pattern is rejected with InvalidScenario (400 / invalid_scenario).
        let empty_err = reg
            .create_room_with_balanced(
                2,
                None,
                Some(42),
                Some(Hero::Arythea),
                Some(DayNightSequence::Custom { pattern: vec![] }),
                false,
            )
            .unwrap_err();
        assert!(matches!(empty_err, LobbyError::InvalidScenario(_)));
        assert_eq!(empty_err.code(), ERR_INVALID_SCENARIO);
        assert_eq!(empty_err.http_status(), StatusCode::BAD_REQUEST);

        // Overlong custom pattern (> 16) is rejected.
        let too_long_err = reg
            .create_room_with_balanced(
                2,
                None,
                Some(42),
                Some(Hero::Arythea),
                Some(DayNightSequence::Custom {
                    pattern: vec![TimeOfDay::Day; MAX_CUSTOM_DAY_NIGHT_PATTERN_LEN + 1],
                }),
                false,
            )
            .unwrap_err();
        assert!(matches!(too_long_err, LobbyError::InvalidScenario(_)));

        // Standard sequence omits day_night_sequence from LobbyState.
        let standard = reg
            .create_room_with_balanced(
                2,
                None,
                Some(42),
                Some(Hero::Arythea),
                Some(DayNightSequence::Standard),
                false,
            )
            .unwrap();
        assert_eq!(standard.lobby.day_night_sequence, None);

        // Non-standard sequence (AllNight) surfaces in LobbyState and starts the game at Night.
        let p0 = reg
            .create_room_with_balanced(
                2,
                None,
                Some(42),
                Some(Hero::Arythea),
                Some(DayNightSequence::AllNight),
                false,
            )
            .unwrap();
        assert_eq!(p0.lobby.day_night_sequence, Some(DayNightSequence::AllNight));

        let (p1, _) = reg.join_or_rejoin_room(&p0.game_id, None).unwrap();
        let (_c0, mut rx0) = connect_player(&mut reg, &p0.game_id, &p0.session_token);
        let (c1, mut rx1) = connect_player(&mut reg, &p0.game_id, &p1.session_token);
        reg.select_hero(&p0.game_id, &p1.player_id, c1.conn_id, Hero::Tovak)
            .unwrap();

        let p0_msgs = drain_messages(&mut rx0);
        let p1_msgs = drain_messages(&mut rx1);
        let p0_state = match p0_msgs.last().unwrap() {
            ServerMessage::StateUpdate { state, .. } => state,
            other => panic!("expected StateUpdate for player 0, got {other:?}"),
        };
        assert_eq!(p0_state.time_of_day, TimeOfDay::Night);
        assert_eq!(p0_state.day_night_sequence, Some(DayNightSequence::AllNight));

        let p1_actions = match p1_msgs.last().unwrap() {
            ServerMessage::StateUpdate { legal_actions, .. } => legal_actions,
            other => panic!("expected StateUpdate for player 1, got {other:?}"),
        };
        assert!(p1_actions.iter().any(|a| matches!(
            a,
            LegalAction::SelectTactic { tactic_id } if tactic_id.as_str() == TACTIC_FROM_THE_DUSK
        )));
    }

    #[test]
    fn create_room_with_balanced_validates_coop_and_applies_coop_lowest_only() {
        use mk_data::scenarios::{SCENARIO_FULL_CONQUEST_2P, SCENARIO_FULL_COOPERATION_2P};

        let mut reg = RoomRegistry::new();

        // Competitive scenario rejects balanced_development = true.
        let err = reg
            .create_room_with_balanced(
                2,
                Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
                Some(42),
                Some(Hero::Arythea),
                None,
                true,
            )
            .unwrap_err();
        assert_eq!(err.code(), ERR_INVALID_SCENARIO);

        // Standard Full Cooperation leaves balanced_development = false and omits it from JSON.
        let standard = reg
            .create_room_with_balanced(
                2,
                Some(SCENARIO_FULL_COOPERATION_2P.to_string()),
                Some(42),
                Some(Hero::Arythea),
                None,
                false,
            )
            .unwrap();
        assert!(!standard.lobby.balanced_development);
        let standard_json = serde_json::to_value(&standard.lobby).unwrap();
        assert!(standard_json.get("balancedDevelopment").is_none());

        // Balanced Development Full Cooperation exposes flag in lobby and applies CoopLowestOnly on start.
        let p0 = reg
            .create_room_with_balanced(
                2,
                Some(SCENARIO_FULL_COOPERATION_2P.to_string()),
                Some(42),
                Some(Hero::Arythea),
                None,
                true,
            )
            .unwrap();
        assert!(p0.lobby.balanced_development);
        let balanced_json = serde_json::to_value(&p0.lobby).unwrap();
        assert_eq!(balanced_json["balancedDevelopment"], serde_json::json!(true));

        let (p1, _) = reg.join_or_rejoin_room(&p0.game_id, None).unwrap();
        assert!(p1.lobby.balanced_development);
        let (_c0, _rx0) = connect_player(&mut reg, &p0.game_id, &p0.session_token);
        let (c1, _rx1) = connect_player(&mut reg, &p0.game_id, &p1.session_token);
        reg.select_hero(&p0.game_id, &p1.player_id, c1.conn_id, Hero::Tovak)
            .unwrap();

        let started_lobby = reg.get_lobby(&p0.game_id).unwrap();
        assert_eq!(started_lobby.status, LobbyStatus::Started);
        assert!(started_lobby.balanced_development);
        let game = reg
            .rooms
            .get(&p0.game_id)
            .unwrap()
            .room
            .started_game
            .as_ref()
            .unwrap();
        assert_eq!(
            game.state
                .scenario_config
                .scoring_config
                .as_ref()
                .unwrap()
                .achievements
                .mode,
            AchievementMode::CoopLowestOnly
        );
    }

    #[test]
    fn create_room_with_options_validates_and_applies_city_level() {
        use mk_data::scenarios::SCENARIO_FULL_CONQUEST_2P;

        let mut reg = RoomRegistry::new();

        for invalid in [0, 12] {
            let err = reg
                .create_room_with_options(CreateRoomOptions {
                    player_count: 2,
                    scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
                    seed: Some(42),
                    hero_id: Some(Hero::Arythea),
                    city_level: Some(invalid),
                    ..Default::default()
                })
                .unwrap_err();
            assert_eq!(err.code(), ERR_INVALID_PAYLOAD);
            assert_eq!(err.http_status(), axum::http::StatusCode::BAD_REQUEST);
        }

        // Default leaves city_level = None and omits it from JSON.
        let default_room = reg
            .create_room_with_options(CreateRoomOptions {
                player_count: 2,
                scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
                seed: Some(42),
                hero_id: Some(Hero::Arythea),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(default_room.lobby.city_level, None);
        let default_json = serde_json::to_value(&default_room.lobby).unwrap();
        assert!(default_json.get("cityLevel").is_none());

        // Valid boundary values 1 and 11 are accepted.
        for boundary in [
            mk_data::city_garrison::MIN_CITY_LEVEL,
            mk_data::city_garrison::MAX_CITY_LEVEL,
        ] {
            let room = reg
                .create_room_with_options(CreateRoomOptions {
                    player_count: 2,
                    scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
                    seed: Some(42),
                    hero_id: Some(Hero::Arythea),
                    city_level: Some(boundary),
                    ..Default::default()
                })
                .unwrap();
            assert_eq!(room.lobby.city_level, Some(boundary));
        }

        // Custom city_level propagates to both players and applies on game start.
        let p0 = reg
            .create_room_with_options(CreateRoomOptions {
                player_count: 2,
                scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
                seed: Some(42),
                hero_id: Some(Hero::Arythea),
                city_level: Some(9),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(p0.lobby.city_level, Some(9));
        let p0_json = serde_json::to_value(&p0.lobby).unwrap();
        assert_eq!(p0_json["cityLevel"], serde_json::json!(9));

        let (p1, _) = reg.join_or_rejoin_room(&p0.game_id, None).unwrap();
        assert_eq!(p1.lobby.city_level, Some(9));
        let (_c0, _rx0) = connect_player(&mut reg, &p0.game_id, &p0.session_token);
        let (c1, _rx1) = connect_player(&mut reg, &p0.game_id, &p1.session_token);
        reg.select_hero(&p0.game_id, &p1.player_id, c1.conn_id, Hero::Tovak)
            .unwrap();

        let game = reg
            .rooms
            .get(&p0.game_id)
            .unwrap()
            .room
            .started_game
            .as_ref()
            .unwrap();
        assert_eq!(game.state.scenario_config.default_city_level, 9);
        assert!(game.state.scenario_config.city_levels.is_empty());
        assert_eq!(game.state.city_level, 9);
    }

    #[test]
    fn create_room_rejects_city_level_on_non_assaultable_scenarios_and_accepts_conquest() {
        use mk_data::scenarios::{
            SCENARIO_BLITZ_CONQUEST_2P, SCENARIO_CONQUER_AND_HOLD_2P,
            SCENARIO_FIRST_RECONNAISSANCE_2P, SCENARIO_FULL_CONQUEST_2P,
            SCENARIO_FULL_COOPERATION_2P, SCENARIO_MINE_LIBERATION_2P,
        };

        let mut reg = RoomRegistry::new();

        for rejected in [
            SCENARIO_FIRST_RECONNAISSANCE_2P,
            SCENARIO_CONQUER_AND_HOLD_2P,
            SCENARIO_MINE_LIBERATION_2P,
            mk_data::scenarios::SCENARIO_LOST_RELIC_COMPETITIVE_2P,
            mk_data::scenarios::SCENARIO_LIFE_AND_DEATH_COMPETITIVE_2P,
            mk_data::scenarios::SCENARIO_REALM_OF_THE_DEAD_COMP_2P,
            mk_data::scenarios::SCENARIO_HIDDEN_VALLEY_COMP_2P,
        ] {
            let err = reg
                .create_room_with_options(CreateRoomOptions {
                    player_count: 2,
                    scenario_id: Some(rejected.to_string()),
                    seed: Some(42),
                    hero_id: Some(Hero::Arythea),
                    city_level: Some(9),
                    ..Default::default()
                })
                .unwrap_err();
            assert_eq!(err.code(), ERR_INVALID_SCENARIO, "{rejected}");
            assert_eq!(err.http_status(), axum::http::StatusCode::BAD_REQUEST, "{rejected}");
        }

        for accepted in [
            SCENARIO_FULL_CONQUEST_2P,
            SCENARIO_BLITZ_CONQUEST_2P,
            SCENARIO_FULL_COOPERATION_2P,
        ] {
            let room = reg
                .create_room_with_options(CreateRoomOptions {
                    player_count: 2,
                    scenario_id: Some(accepted.to_string()),
                    seed: Some(42),
                    hero_id: Some(Hero::Arythea),
                    city_level: Some(9),
                    ..Default::default()
                })
                .unwrap();
            assert_eq!(room.lobby.city_level, Some(9), "{accepted}");
        }
    }

    #[test]
    fn realm_of_the_dead_preserves_pursuit_variant_when_option_false() {
        let mut reg = RoomRegistry::new();
        let p0 = reg
            .create_room_with_options(CreateRoomOptions {
                player_count: 2,
                scenario_id: Some(
                    mk_data::scenarios::SCENARIO_REALM_OF_THE_DEAD_COMP_2P.to_string(),
                ),
                seed: Some(42),
                hero_id: Some(Hero::Arythea),
                pursuit_variant: false,
                ..Default::default()
            })
            .unwrap();
        let (p1, _) = reg.join_or_rejoin_room(&p0.game_id, None).unwrap();
        let (_c0, _rx0) = connect_player(&mut reg, &p0.game_id, &p0.session_token);
        let (c1, _rx1) = connect_player(&mut reg, &p0.game_id, &p1.session_token);
        reg.select_hero(&p0.game_id, &p1.player_id, c1.conn_id, Hero::Tovak)
            .unwrap();
        let game = reg
            .rooms
            .get(&p0.game_id)
            .unwrap()
            .room
            .started_game
            .as_ref()
            .expect("2p room auto-starts");
        assert!(game.state.scenario_config.pursuit_variant);
    }

    // Silence unused-import warning when TacticId is only used in match arms or future tests.
    fn _tactic_id_type_check(_: TacticId) {}

    #[test]
    fn team_lobby_swap_deadlock_prevention_and_randomize_teams() {
        use mk_data::scenarios::{
            SCENARIO_FULL_CONQUEST_4P, SCENARIO_FULL_CONQUEST_4P_TEAMS,
        };

        let mut reg = RoomRegistry::new();

        // Non-team scenario rejects randomize_teams.
        let err = reg
            .create_room_with_options(CreateRoomOptions {
                player_count: 4,
                scenario_id: Some(SCENARIO_FULL_CONQUEST_4P.to_string()),
                seed: Some(42),
                randomize_teams: true,
                ..Default::default()
            })
            .unwrap_err();
        assert_eq!(err.code(), ERR_TEAMS_NOT_SUPPORTED);

        // Default team lobby seeds [TeamA, TeamB, TeamA, TeamB].
        let p0 = reg
            .create_room_with_options(CreateRoomOptions {
                player_count: 4,
                scenario_id: Some(SCENARIO_FULL_CONQUEST_4P_TEAMS.to_string()),
                seed: Some(42),
                hero_id: Some(Hero::Arythea),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(
            p0.lobby.slots.iter().map(|s| s.team).collect::<Vec<_>>(),
            vec![
                Some(Team::TeamA),
                Some(Team::TeamB),
                Some(Team::TeamA),
                Some(Team::TeamB),
            ]
        );

        let (p1, _) = reg.join_or_rejoin_room(&p0.game_id, None).unwrap();
        let (p2, _) = reg.join_or_rejoin_room(&p0.game_id, None).unwrap();
        let (p3, _) = reg.join_or_rejoin_room(&p0.game_id, None).unwrap();
        let (c0, mut rx0) = connect_player(&mut reg, &p0.game_id, &p0.session_token);
        let (c1, _rx1) = connect_player(&mut reg, &p0.game_id, &p1.session_token);
        let (c2, _rx2) = connect_player(&mut reg, &p0.game_id, &p2.session_token);
        let (c3, _rx3) = connect_player(&mut reg, &p0.game_id, &p3.session_token);

        // P1 switches to TeamA BEFORE all heroes are picked -> temporarily 3v1 allowed!
        reg.select_team(&p0.game_id, &p1.player_id, c1.conn_id, Team::TeamA)
            .unwrap();
        assert_eq!(
            reg.get_lobby(&p0.game_id)
                .unwrap()
                .slots
                .iter()
                .map(|s| s.team)
                .collect::<Vec<_>>(),
            vec![
                Some(Team::TeamA),
                Some(Team::TeamA),
                Some(Team::TeamA),
                Some(Team::TeamB),
            ]
        );

        // All 4 players pick heroes while teams are 3v1 -> game must NOT start yet.
        reg.select_hero(&p0.game_id, &p1.player_id, c1.conn_id, Hero::Tovak)
            .unwrap();
        reg.select_hero(&p0.game_id, &p2.player_id, c2.conn_id, Hero::Goldyx)
            .unwrap();
        reg.select_hero(&p0.game_id, &p3.player_id, c3.conn_id, Hero::Norowas)
            .unwrap();
        assert_eq!(
            reg.get_lobby(&p0.game_id).unwrap().status,
            LobbyStatus::Lobby
        );

        // Drain earlier messages on p0 socket.
        while rx0.try_recv().is_ok() {}

        // P2 switches to TeamB -> balanced 2v2, but P0 and P3 have not yet confirmed teams.
        reg.select_team(&p0.game_id, &p2.player_id, c2.conn_id, Team::TeamB)
            .unwrap();
        assert_eq!(
            reg.get_lobby(&p0.game_id).unwrap().status,
            LobbyStatus::Lobby
        );

        // P0 confirms default TeamA -> still waiting on P3.
        reg.select_team(&p0.game_id, &p0.player_id, c0.conn_id, Team::TeamA)
            .unwrap();
        assert_eq!(
            reg.get_lobby(&p0.game_id).unwrap().status,
            LobbyStatus::Lobby
        );

        // Drain earlier messages on p0 socket.
        while rx0.try_recv().is_ok() {}

        // P3 confirms default TeamB -> all teams confirmed and balanced 2v2 -> game starts!
        reg.select_team(&p0.game_id, &p3.player_id, c3.conn_id, Team::TeamB)
            .unwrap();
        let entry = reg.rooms.get(&p0.game_id).unwrap();
        assert_eq!(entry.room.status, LobbyStatus::Started);
        let started = entry.room.started_game.as_ref().unwrap();
        assert_eq!(
            started.state.players.iter().map(|p| p.team).collect::<Vec<_>>(),
            vec![
                Some(Team::TeamA),
                Some(Team::TeamA),
                Some(Team::TeamB),
                Some(Team::TeamB),
            ]
        );

        let mut saw_started = false;
        let mut saw_state = false;
        while let Ok(msg) = rx0.try_recv() {
            match msg {
                ServerMessage::GameStarted { .. } => saw_started = true,
                ServerMessage::StateUpdate { .. } => saw_state = true,
                _ => {}
            }
        }
        assert!(saw_started && saw_state);

        // Non-team scenario rejects select_team.
        let ffa = reg
            .create_room_with_options(CreateRoomOptions {
                player_count: 4,
                scenario_id: Some(SCENARIO_FULL_CONQUEST_4P.to_string()),
                seed: Some(99),
                ..Default::default()
            })
            .unwrap();
        let (fc0, _frx0) = connect_player(&mut reg, &ffa.game_id, &ffa.session_token);
        let err = reg
            .select_team(&ffa.game_id, &ffa.player_id, fc0.conn_id, Team::TeamB)
            .unwrap_err();
        assert_eq!(err.code(), ERR_TEAMS_NOT_SUPPORTED);

        // Deterministic randomize_teams keeps 2 TeamA and 2 TeamB and actually shuffles.
        let rand_a = reg
            .create_room_with_options(CreateRoomOptions {
                player_count: 4,
                scenario_id: Some(SCENARIO_FULL_CONQUEST_4P_TEAMS.to_string()),
                seed: Some(1234),
                randomize_teams: true,
                ..Default::default()
            })
            .unwrap();
        let rand_b = reg
            .create_room_with_options(CreateRoomOptions {
                player_count: 4,
                scenario_id: Some(SCENARIO_FULL_CONQUEST_4P_TEAMS.to_string()),
                seed: Some(1234),
                randomize_teams: true,
                ..Default::default()
            })
            .unwrap();
        let teams_a: Vec<Team> = rand_a.lobby.slots.iter().filter_map(|s| s.team).collect();
        let teams_b: Vec<Team> = rand_b.lobby.slots.iter().filter_map(|s| s.team).collect();
        assert!(mk_engine::teams::is_balanced_2v2(&teams_a));
        assert_eq!(teams_a, teams_b);

        let mut saw_non_default = false;
        for seed in 1u32..=16 {
            let room = reg
                .create_room_with_options(CreateRoomOptions {
                    player_count: 4,
                    scenario_id: Some(SCENARIO_FULL_CONQUEST_4P_TEAMS.to_string()),
                    seed: Some(seed),
                    randomize_teams: true,
                    ..Default::default()
                })
                .unwrap();
            let assigned: Vec<Team> = room.lobby.slots.iter().filter_map(|s| s.team).collect();
            assert!(mk_engine::teams::is_balanced_2v2(&assigned));
            if assigned.as_slice() != mk_engine::teams::DEFAULT_2V2_TEAMS {
                saw_non_default = true;
            }
        }
        assert!(
            saw_non_default,
            "expected randomize_teams to differ from DEFAULT_2V2_TEAMS for at least one seed in 1..=16"
        );
    }

    #[test]
    fn online_team_lobby_requires_team_confirmation_even_with_balanced_defaults() {
        use mk_data::scenarios::SCENARIO_FULL_CONQUEST_4P_TEAMS;

        let mut reg = RoomRegistry::new();
        let p0 = reg
            .create_room_with_options(CreateRoomOptions {
                player_count: 4,
                scenario_id: Some(SCENARIO_FULL_CONQUEST_4P_TEAMS.to_string()),
                seed: Some(77),
                hero_id: Some(Hero::Arythea),
                ..Default::default()
            })
            .unwrap();
        let (p1, _) = reg.join_or_rejoin_room(&p0.game_id, None).unwrap();
        let (p2, _) = reg.join_or_rejoin_room(&p0.game_id, None).unwrap();
        let (p3, _) = reg.join_or_rejoin_room(&p0.game_id, None).unwrap();
        let (c0, _rx0) = connect_player(&mut reg, &p0.game_id, &p0.session_token);
        let (c1, _rx1) = connect_player(&mut reg, &p0.game_id, &p1.session_token);
        let (c2, _rx2) = connect_player(&mut reg, &p0.game_id, &p2.session_token);
        let (c3, _rx3) = connect_player(&mut reg, &p0.game_id, &p3.session_token);

        reg.select_hero(&p0.game_id, &p1.player_id, c1.conn_id, Hero::Tovak)
            .unwrap();
        reg.select_hero(&p0.game_id, &p2.player_id, c2.conn_id, Hero::Goldyx)
            .unwrap();
        reg.select_hero(&p0.game_id, &p3.player_id, c3.conn_id, Hero::Norowas)
            .unwrap();

        let lobby = reg.get_lobby(&p0.game_id).unwrap();
        assert_eq!(lobby.status, LobbyStatus::Lobby);
        assert!(lobby.slots.iter().all(|s| s.team_confirmed == Some(false)));
        assert!(lobby.slots.iter().all(|s| !s.ready));

        reg.select_team(&p0.game_id, &p0.player_id, c0.conn_id, Team::TeamA)
            .unwrap();
        // Idempotent re-confirm on already confirmed team stays in lobby.
        reg.select_team(&p0.game_id, &p0.player_id, c0.conn_id, Team::TeamA)
            .unwrap();
        let lobby = reg.get_lobby(&p0.game_id).unwrap();
        assert_eq!(lobby.slots[0].team_confirmed, Some(true));
        assert!(lobby.slots[0].ready);
        assert_eq!(lobby.status, LobbyStatus::Lobby);

        reg.select_team(&p0.game_id, &p1.player_id, c1.conn_id, Team::TeamB)
            .unwrap();
        reg.select_team(&p0.game_id, &p2.player_id, c2.conn_id, Team::TeamA)
            .unwrap();
        assert_eq!(
            reg.get_lobby(&p0.game_id).unwrap().status,
            LobbyStatus::Lobby
        );

        reg.select_team(&p0.game_id, &p3.player_id, c3.conn_id, Team::TeamB)
            .unwrap();
        assert_eq!(
            reg.get_lobby(&p0.game_id).unwrap().status,
            LobbyStatus::Started
        );
    }

    #[test]
    fn hotseat_team_validation_default_custom_unbalanced_and_non_team() {
        use crate::local_sessions::GameSession;
        use crate::protocol::NewGamePlayer;
        use mk_data::scenarios::{
            SCENARIO_FULL_CONQUEST_4P, SCENARIO_FULL_CONQUEST_4P_TEAMS,
        };

        let make_players = |teams: [Option<Team>; 4]| -> Vec<NewGamePlayer> {
            [Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas]
                .into_iter()
                .enumerate()
                .map(|(i, hero)| NewGamePlayer {
                    player_id: format!("player_{i}"),
                    hero,
                    team: teams[i],
                })
                .collect()
        };

        // Omitted teams default to [A, B, A, B].
        let mut default_session = GameSession::new_hotseat(
            42,
            SCENARIO_FULL_CONQUEST_4P_TEAMS,
            &make_players([None, None, None, None]),
            &[],
            DayNightSequence::Standard,
            None,
            false,
        )
        .unwrap();
        match default_session.make_update() {
            ServerMessage::StateUpdate { state, .. } => {
                assert_eq!(
                    state.players.iter().map(|p| p.team).collect::<Vec<_>>(),
                    vec![
                        Some(Team::TeamA),
                        Some(Team::TeamB),
                        Some(Team::TeamA),
                        Some(Team::TeamB),
                    ]
                );
            }
            other => panic!("expected StateUpdate, got {other:?}"),
        }

        // Custom balanced 2v2 accepted.
        let mut custom_session = GameSession::new_hotseat(
            42,
            SCENARIO_FULL_CONQUEST_4P_TEAMS,
            &make_players([
                Some(Team::TeamA),
                Some(Team::TeamA),
                Some(Team::TeamB),
                Some(Team::TeamB),
            ]),
            &[],
            DayNightSequence::Standard,
            None,
            false,
        )
        .unwrap();
        match custom_session.make_update() {
            ServerMessage::StateUpdate { state, .. } => {
                assert_eq!(
                    state.players.iter().map(|p| p.team).collect::<Vec<_>>(),
                    vec![
                        Some(Team::TeamA),
                        Some(Team::TeamA),
                        Some(Team::TeamB),
                        Some(Team::TeamB),
                    ]
                );
            }
            other => panic!("expected StateUpdate, got {other:?}"),
        }

        // Unbalanced 3v1 rejected.
        let err = GameSession::new_hotseat(
            42,
            SCENARIO_FULL_CONQUEST_4P_TEAMS,
            &make_players([
                Some(Team::TeamA),
                Some(Team::TeamA),
                Some(Team::TeamA),
                Some(Team::TeamB),
            ]),
            &[],
            DayNightSequence::Standard,
            None,
            false,
        )
        .unwrap_err();
        assert_eq!(err.code(), ERR_TEAM_NOT_BALANCED);

        // Partial team assignment rejected.
        let err = GameSession::new_hotseat(
            42,
            SCENARIO_FULL_CONQUEST_4P_TEAMS,
            &make_players([Some(Team::TeamA), None, Some(Team::TeamB), None]),
            &[],
            DayNightSequence::Standard,
            None,
            false,
        )
        .unwrap_err();
        assert_eq!(err.code(), ERR_TEAM_NOT_BALANCED);

        // Non-team scenario rejects explicit teams.
        let err = GameSession::new_hotseat(
            42,
            SCENARIO_FULL_CONQUEST_4P,
            &make_players([
                Some(Team::TeamA),
                Some(Team::TeamB),
                Some(Team::TeamA),
                Some(Team::TeamB),
            ]),
            &[],
            DayNightSequence::Standard,
            None,
            false,
        )
        .unwrap_err();
        assert_eq!(err.code(), ERR_TEAMS_NOT_SUPPORTED);
    }

    #[test]
    fn random_tile_orientation_propagates_to_started_room_game() {
        use mk_data::scenarios::SCENARIO_FULL_CONQUEST_2P;

        let mut reg = RoomRegistry::new();
        let mut saw_nonzero = false;

        for seed in 1..20u32 {
            let p0 = reg
                .create_room_with_options(CreateRoomOptions {
                    player_count: 2,
                    scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
                    seed: Some(seed),
                    hero_id: Some(Hero::Arythea),
                    random_tile_orientation: true,
                    ..Default::default()
                })
                .unwrap();
            assert!(p0.lobby.random_tile_orientation);

            let (p1, _) = reg.join_or_rejoin_room(&p0.game_id, None).unwrap();
            assert!(p1.lobby.random_tile_orientation);
            let (_c0, _rx0) = connect_player(&mut reg, &p0.game_id, &p0.session_token);
            let (c1, _rx1) = connect_player(&mut reg, &p0.game_id, &p1.session_token);
            reg.select_hero(&p0.game_id, &p1.player_id, c1.conn_id, Hero::Tovak)
                .unwrap();

            let entry = reg.rooms.get(&p0.game_id).unwrap();
            assert_eq!(entry.room.status, LobbyStatus::Started);
            assert!(entry.room.lobby_state().random_tile_orientation);
            let started = entry.room.started_game.as_ref().unwrap();
            assert!(started.state.scenario_config.random_tile_orientation);
            assert_eq!(started.state.map.tiles[0].rotation, 0);
            if started.state.map.tiles[1..].iter().any(|t| t.rotation != 0) {
                saw_nonzero = true;
            }
        }

        assert!(saw_nonzero, "expected non-zero initial tile rotation in online room");
    }

    #[test]
    fn custom_map_normalizes_and_propagates_to_started_room_game() {
        use mk_data::scenarios::SCENARIO_FULL_CONQUEST_2P;
        use mk_types::enums::MapShape;

        let mut reg = RoomRegistry::new();
        let default_room = reg
            .create_room_with_options(CreateRoomOptions {
                player_count: 2,
                scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
                seed: Some(11),
                hero_id: Some(Hero::Arythea),
                custom_map: Some(CustomMapConfig {
                    map_shape: Some(MapShape::Wedge),
                    countryside_tile_count: Some(8),
                    core_tile_count: Some(1),
                    city_tile_count: Some(2),
                }),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(default_room.lobby.custom_map, None);

        let override_cfg = CustomMapConfig {
            map_shape: Some(MapShape::Open3),
            countryside_tile_count: Some(5),
            core_tile_count: Some(2),
            city_tile_count: Some(1),
        };
        let p0 = reg
            .create_room_with_options(CreateRoomOptions {
                player_count: 2,
                scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
                seed: Some(12),
                hero_id: Some(Hero::Arythea),
                custom_map: Some(override_cfg),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(p0.lobby.custom_map, Some(override_cfg));

        let (p1, _) = reg.join_or_rejoin_room(&p0.game_id, None).unwrap();
        assert_eq!(p1.lobby.custom_map, Some(override_cfg));
        let (_c0, _rx0) = connect_player(&mut reg, &p0.game_id, &p0.session_token);
        let (c1, _rx1) = connect_player(&mut reg, &p0.game_id, &p1.session_token);
        reg.select_hero(&p0.game_id, &p1.player_id, c1.conn_id, Hero::Tovak)
            .unwrap();

        let started = reg.rooms.get(&p0.game_id).unwrap().room.started_game.as_ref().unwrap();
        assert_eq!(started.state.scenario_config.map_shape, MapShape::Open3);
        assert_eq!(started.state.scenario_config.countryside_tile_count, 5);
        assert_eq!(started.state.scenario_config.core_tile_count, 2);
        assert_eq!(started.state.scenario_config.city_tile_count, 1);

        let err = reg
            .create_room_with_options(CreateRoomOptions {
                player_count: 2,
                scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
                seed: Some(13),
                hero_id: Some(Hero::Arythea),
                custom_map: Some(CustomMapConfig {
                    countryside_tile_count: Some(12),
                    ..Default::default()
                }),
                ..Default::default()
            })
            .unwrap_err();
        assert_eq!(err.code(), ERR_INVALID_MAP_CONFIG);
    }

    #[test]
    fn validates_all_one_to_return_scenarios_for_exact_player_counts() {
        let cases = [
            (2, mk_data::scenarios::SCENARIO_ONE_TO_RETURN_2P),
            (3, mk_data::scenarios::SCENARIO_ONE_TO_RETURN_3P),
            (4, mk_data::scenarios::SCENARIO_ONE_TO_RETURN_4P),
            (2, mk_data::scenarios::SCENARIO_ONE_TO_RETURN_EPIC_2P),
            (3, mk_data::scenarios::SCENARIO_ONE_TO_RETURN_EPIC_3P),
            (4, mk_data::scenarios::SCENARIO_ONE_TO_RETURN_EPIC_4P),
        ];
        for (player_count, scenario_id) in cases {
            let cfg = validate_multiplayer_scenario(player_count, scenario_id)
                .expect("matching player count should validate");
            assert_eq!(
                cfg.end_trigger,
                mk_types::enums::ScenarioEndTrigger::PortalReturn
            );
            assert!(cfg.pvp_enabled);
        }
        assert!(validate_multiplayer_scenario(3, mk_data::scenarios::SCENARIO_ONE_TO_RETURN_2P).is_err());
        assert!(validate_multiplayer_scenario(2, mk_data::scenarios::SCENARIO_ONE_TO_RETURN_EPIC_4P).is_err());
    }

    #[test]
    fn validates_and_applies_volkare_camp_city_replacement_variant() {
        for mode in [
            VolkareCampTileMode::CityReplacementGuaranteed,
            VolkareCampTileMode::CityReplacementFinalChallenge,
            VolkareCampTileMode::CityReplacementRandom,
        ] {
            let mut cfg = mk_data::scenarios::solo_conquest();
            assert!(!cfg.enabled_expansions.contains(&mk_types::scoring::ExpansionId::LostLegion));
            apply_volkare_camp_variant(&mut cfg, Some(mode)).expect("valid conquest mode");
            assert_eq!(cfg.volkare_camp_tile, mode);
            assert!(cfg.enabled_expansions.contains(&mk_types::scoring::ExpansionId::LostLegion));
        }

        let mut cfg = mk_data::scenarios::first_reconnaissance();
        assert!(apply_volkare_camp_variant(
            &mut cfg,
            Some(VolkareCampTileMode::CityReplacementGuaranteed),
        )
        .is_err());

        let mut cfg = mk_data::scenarios::solo_conquest();
        assert!(apply_volkare_camp_variant(
            &mut cfg,
            Some(VolkareCampTileMode::RequiredInCoreDeck),
        )
        .is_err());
        assert_eq!(cfg.volkare_camp_tile, VolkareCampTileMode::Excluded);

        let mut cfg = mk_data::scenarios::solo_conquest();
        cfg.destroyed_cities = true;
        assert!(apply_volkare_camp_variant(
            &mut cfg,
            Some(VolkareCampTileMode::CityReplacementRandom),
        )
        .is_err());

        // Scenarios that mandate Volkare's Camp (5-city scenarios) reject conflicting overrides,
        // including an explicit Excluded.
        let mut cfg_5p = mk_data::scenarios::full_conquest_5p();
        assert!(apply_volkare_camp_variant(
            &mut cfg_5p,
            Some(VolkareCampTileMode::Excluded),
        )
        .is_err());
        assert!(apply_volkare_camp_variant(
            &mut cfg_5p,
            Some(VolkareCampTileMode::CityReplacementFinalChallenge),
        )
        .is_err());
        assert!(apply_volkare_camp_variant(
            &mut cfg_5p,
            Some(VolkareCampTileMode::CityReplacementRandom),
        )
        .is_err());
        apply_volkare_camp_variant(
            &mut cfg_5p,
            Some(VolkareCampTileMode::CityReplacementGuaranteed),
        )
        .unwrap();

        // Excluded / None are no-ops.
        let mut cfg = mk_data::scenarios::first_reconnaissance();
        apply_volkare_camp_variant(&mut cfg, Some(VolkareCampTileMode::Excluded)).unwrap();
        apply_volkare_camp_variant(&mut cfg, None).unwrap();

        // End-to-end room creation propagates CityReplacementFinalChallenge and CityReplacementRandom.
        for mode in [
            VolkareCampTileMode::CityReplacementFinalChallenge,
            VolkareCampTileMode::CityReplacementRandom,
        ] {
            let mut reg = RoomRegistry::new();
            let p0 = reg
                .create_room_with_options(CreateRoomOptions {
                    player_count: 2,
                    scenario_id: Some(mk_data::scenarios::SCENARIO_FULL_CONQUEST_2P.to_string()),
                    seed: Some(7),
                    hero_id: Some(Hero::Arythea),
                    volkare_camp_tile: Some(mode),
                    ..Default::default()
                })
                .expect("create room with volkare_camp_tile");
            assert_eq!(p0.lobby.volkare_camp_tile, Some(mode));
            assert!(p0
                .lobby
                .enabled_expansions
                .contains(&mk_types::scoring::ExpansionId::LostLegion));

            let (p1, _) = reg.join_or_rejoin_room(&p0.game_id, None).unwrap();
            assert_eq!(p1.lobby.volkare_camp_tile, Some(mode));
            assert!(p1
                .lobby
                .enabled_expansions
                .contains(&mk_types::scoring::ExpansionId::LostLegion));
            let (_c0, _rx0) = connect_player(&mut reg, &p0.game_id, &p0.session_token);
            let (c1, _rx1) = connect_player(&mut reg, &p0.game_id, &p1.session_token);
            reg.select_hero(&p0.game_id, &p1.player_id, c1.conn_id, Hero::Wolfhawk)
                .expect("Wolfhawk must be selectable when volkare_camp_tile enables Lost Legion");

            let entry = reg.rooms.get(&p0.game_id).unwrap();
            let started = entry.room.started_game.as_ref().unwrap();
            assert_eq!(started.state.players[1].hero, Hero::Wolfhawk);
            assert_eq!(started.state.scenario_config.volkare_camp_tile, mode);
            assert!(started
                .state
                .scenario_config
                .enabled_expansions
                .contains(&mk_types::scoring::ExpansionId::LostLegion));
        }
    }

    #[test]
    fn five_player_room_exposes_lost_legion_and_auto_starts_with_wolfhawk() {
        let mut reg = RoomRegistry::new();
        let p0 = reg
            .create_room_with_options(CreateRoomOptions {
                player_count: 5,
                scenario_id: None,
                seed: Some(42),
                hero_id: Some(Hero::Arythea),
                ..Default::default()
            })
            .expect("create 5p room");
        assert_eq!(p0.lobby.scenario_id, SCENARIO_FULL_CONQUEST_5P);
        assert_eq!(
            p0.lobby.enabled_expansions,
            vec![mk_types::scoring::ExpansionId::LostLegion]
        );
        assert_eq!(p0.lobby.slots.len(), 5);

        let (_c0, _rx0) = connect_player(&mut reg, &p0.game_id, &p0.session_token);
        let joining_heroes = [Hero::Tovak, Hero::Goldyx, Hero::Norowas, Hero::Wolfhawk];
        for (idx, hero) in joining_heroes.into_iter().enumerate() {
            let (boot, _) = reg.join_or_rejoin_room(&p0.game_id, None).unwrap();
            assert_eq!(boot.player_id, format!("player_{}", idx + 1));
            assert_eq!(
                boot.lobby.enabled_expansions,
                vec![mk_types::scoring::ExpansionId::LostLegion]
            );
            let (conn, _rx) = connect_player(&mut reg, &p0.game_id, &boot.session_token);
            reg.select_hero(&p0.game_id, &boot.player_id, conn.conn_id, hero)
                .expect("hero selection succeeds");
            let status = reg.rooms.get(&p0.game_id).unwrap().room.status;
            if idx < 3 {
                assert_eq!(status, LobbyStatus::Lobby);
            } else {
                assert_eq!(status, LobbyStatus::Started);
            }
        }

        let entry = reg.rooms.get(&p0.game_id).unwrap();
        let started = entry.room.started_game.as_ref().unwrap();
        assert_eq!(started.state.players.len(), 5);
        assert_eq!(started.state.players[4].hero, Hero::Wolfhawk);
        assert_eq!(started.state.source.dice.len(), 7);
        assert_eq!(started.state.offers.units.len(), 7);
    }

    #[test]
    fn friendly_variants_propagate_to_started_room_game() {
        use mk_data::offers::COMPETITIVE_SPELL_IDS;
        use mk_data::scenarios::SCENARIO_FULL_CONQUEST_2P;
        use mk_data::skills::is_interactive_skill;

        let mut reg = RoomRegistry::new();
        let all_friendly = FriendlyGameVariants {
            no_interactive_spells: true,
            no_interactive_skills: true,
            no_pvp_combat: true,
            friendly_mana: true,
        };

        let p0 = reg
            .create_room_with_options(CreateRoomOptions {
                player_count: 2,
                scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
                seed: Some(7),
                hero_id: Some(Hero::Arythea),
                friendly_variants: all_friendly,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(p0.lobby.friendly_variants, Some(all_friendly));

        let (p1, _) = reg.join_or_rejoin_room(&p0.game_id, None).unwrap();
        assert_eq!(p1.lobby.friendly_variants, Some(all_friendly));
        let (_c0, _rx0) = connect_player(&mut reg, &p0.game_id, &p0.session_token);
        let (c1, _rx1) = connect_player(&mut reg, &p0.game_id, &p1.session_token);
        reg.select_hero(&p0.game_id, &p1.player_id, c1.conn_id, Hero::Tovak)
            .unwrap();

        let entry = reg.rooms.get(&p0.game_id).unwrap();
        assert_eq!(entry.room.status, LobbyStatus::Started);
        let started = entry.room.started_game.as_ref().unwrap();
        assert!(!started.state.scenario_config.pvp_enabled);
        assert!(started.state.scenario_config.friendly_mana);
        assert!(started.state.scenario_config.remove_competitive_spells);
        assert!(started.state.scenario_config.remove_interactive_skills);
        for id in COMPETITIVE_SPELL_IDS {
            assert!(!started.state.decks.spell_deck.iter().any(|c| c.as_str() == id));
            assert!(!started.state.offers.spells.iter().any(|c| c.as_str() == id));
        }
        for player in &started.state.players {
            assert!(player
                .remaining_hero_skills
                .iter()
                .all(|s| !is_interactive_skill(s.as_str())));
        }

        // Empty variants omit friendlyVariants on LobbyState.
        let default_room = reg
            .create_room_with_options(CreateRoomOptions {
                player_count: 2,
                scenario_id: Some(SCENARIO_FULL_CONQUEST_2P.to_string()),
                seed: Some(8),
                hero_id: Some(Hero::Arythea),
                ..Default::default()
            })
            .unwrap();
        assert!(default_room.lobby.friendly_variants.is_none());
    }
}
