//! Wire protocol and HTTP DTO types for `mk-server`.

use mk_data::scenarios::{
    SCENARIO_FULL_CONQUEST_2P, SCENARIO_FULL_CONQUEST_3P, SCENARIO_FULL_CONQUEST_4P,
    SCENARIO_FULL_CONQUEST_5P,
};
use mk_types::state::CompetitiveVariantsConfig;
use mk_types::client_state::ClientGameState;
use mk_types::enums::{
    DayNightSequence, Hero, RampageVariant, Team, VolkareCampTileMode, VolkareCombatLevel,
    VolkareRaceLevel,
};
use mk_types::events::GameEvent;
use mk_types::legal_action::LegalAction;
use mk_types::scoring::ExpansionId;
use mk_types::state::{CustomMapConfig, FriendlyGameVariants, MegapolisConfig};
use serde::{Deserialize, Serialize};

// =============================================================================
// Constants (No Magic Strings)
// =============================================================================

pub const DEFAULT_PLAYER_ID: &str = "player_0";
pub const PLAYER_ID_PREFIX: &str = "player_";

pub const PROTOCOL_VERSION: u32 = 4;
pub const PROTOCOL_VERSION_HEADER: &str = "X-MK-Protocol-Version";
pub const PROTOCOL_VERSION_QUERY_PARAM: &str = "protocolVersion";
pub const ERR_PROTOCOL_MISMATCH: &str = "protocol_mismatch";
pub const MSG_PROTOCOL_MISMATCH: &str = "Client version mismatch. Please refresh the page.";

pub const MIN_ONLINE_PLAYERS: usize = 2;
pub const MAX_ONLINE_PLAYERS: usize = mk_types::state::MAX_PLAYERS;
pub const REDACTED_ONLINE_SEED: u32 = 0;

pub const WS_CLOSE_POLICY_VIOLATION: u16 = 1008;
pub const WS_CLOSE_TRY_AGAIN_LATER: u16 = 1013;
pub const WS_CLOSE_SESSION_SUPERSEDED: u16 = 4001;

pub const ERR_INVALID_PLAYER_COUNT: &str = "invalid_player_count";
pub const ERR_INVALID_SCENARIO: &str = "invalid_scenario";
pub const ERR_INVALID_MAP_CONFIG: &str = "invalid_map_config";
pub const ERR_GAME_NOT_FOUND: &str = "game_not_found";
pub const ERR_GAME_ALREADY_STARTED: &str = "game_already_started";
pub const ERR_GAME_NOT_STARTED: &str = "game_not_started";
pub const ERR_GAME_FULL: &str = "game_full";
pub const ERR_INVALID_SESSION: &str = "invalid_session";
pub const ERR_LOCAL_SESSION_NOT_FOUND: &str = "local_session_not_found";
pub const ERR_SESSION_SUPERSEDED: &str = "session_superseded";
pub const ERR_HERO_ALREADY_TAKEN: &str = "hero_already_taken";
pub const ERR_HERO_NOT_AVAILABLE: &str = "hero_not_available";
pub const ERR_TEAMS_NOT_SUPPORTED: &str = "teams_not_supported";
pub const ERR_TEAM_NOT_BALANCED: &str = "team_not_balanced";
pub const ERR_NOT_IN_LOBBY: &str = "not_in_lobby";
pub const ERR_NOT_IN_ROOM: &str = "not_in_room";
pub const ERR_ACTION_NOT_LEGAL: &str = "action_not_legal";
pub const ERR_CONCEDE_NOT_ALLOWED: &str = "concede_not_allowed";
pub const ERR_STALE_EPOCH: &str = "stale_epoch";
pub const ERR_INVALID_PAYLOAD: &str = "invalid_payload";
pub const ERR_DEBUG_UNAVAILABLE: &str = "debug_unavailable";
pub const ERR_SERVER_AT_CAPACITY: &str = "server_at_capacity";
pub const ERR_SLOW_CLIENT: &str = "slow_client";
pub const ERR_INTERNAL: &str = "internal_error";

pub fn default_multiplayer_scenario_id(player_count: usize) -> Option<&'static str> {
    match player_count {
        2 => Some(SCENARIO_FULL_CONQUEST_2P),
        3 => Some(SCENARIO_FULL_CONQUEST_3P),
        4 => Some(SCENARIO_FULL_CONQUEST_4P),
        5 => Some(SCENARIO_FULL_CONQUEST_5P),
        _ => None,
    }
}

// =============================================================================
// Lobby & Bootstrap DTOs
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum LobbyStatus {
    Lobby,
    Started,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct LobbySlot {
    pub player_id: Option<String>,
    pub hero_id: Option<Hero>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub team: Option<Team>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub team_confirmed: Option<bool>,
    pub ready: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct LobbyState {
    pub game_id: String,
    pub scenario_id: String,
    pub player_count: usize,
    pub status: LobbyStatus,
    pub slots: Vec<LobbySlot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub day_night_sequence: Option<DayNightSequence>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub balanced_development: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub random_cities: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ambush_variant: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub random_tile_orientation: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pursuit_variant: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub action_upgrades: bool,
    #[serde(default, skip_serializing_if = "RampageVariant::is_none")]
    pub rampage_variant: RampageVariant,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub draft_at_start: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub interactive_combat_enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub volkare_camp_tile: Option<VolkareCampTileMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub city_level: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub starting_level: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub higher_level_influence_per_level: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub volkare_combat_level: Option<VolkareCombatLevel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub volkare_race_level: Option<VolkareRaceLevel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub variants: Option<CompetitiveVariantsConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub megapolis: Option<MegapolisConfig>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub enabled_expansions: Vec<ExpansionId>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub auction_heroes: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub friendly_variants: Option<FriendlyGameVariants>,
    /// Normalized custom map overrides differing from the scenario defaults (`None` if default).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub custom_map: Option<CustomMapConfig>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RoomBootstrapResponse {
    pub protocol_version: u32,
    pub game_id: String,
    pub player_id: String,
    pub session_token: String,
    pub lobby: LobbyState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RoomStateResponse {
    pub lobby: LobbyState,
}

#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct CreateGameRequest {
    pub player_count: usize,
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub scenario_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub seed: Option<u32>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub hero_id: Option<Hero>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub day_night_sequence: Option<DayNightSequence>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub balanced_development: Option<bool>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub random_cities: Option<bool>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub ambush_variant: Option<bool>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub random_tile_orientation: Option<bool>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub pursuit_variant: Option<bool>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub action_upgrades: Option<bool>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub rampage_variant: Option<RampageVariant>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub draft_at_start: Option<bool>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub interactive_combat_enabled: Option<bool>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub volkare_camp_tile: Option<VolkareCampTileMode>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub city_level: Option<u32>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub starting_level: Option<u32>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub higher_level_influence_per_level: Option<u32>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub volkare_combat_level: Option<VolkareCombatLevel>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub volkare_race_level: Option<VolkareRaceLevel>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub variants: Option<CompetitiveVariantsConfig>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub megapolis: Option<MegapolisConfig>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub randomize_teams: Option<bool>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub auction_heroes: Option<bool>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub friendly_variants: Option<FriendlyGameVariants>,
    /// Optional map shape and per-type tile count overrides (rejected on predefined maps).
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub custom_map: Option<CustomMapConfig>,
}

#[derive(Debug, Default, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct JoinGameRequest {
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub session_token: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct HttpErrorResponse {
    pub error: String,
    pub message: String,
}

// =============================================================================
// WebSocket Messages
// =============================================================================

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum LaunchMode {
    Solo,
    Hotseat,
    Online,
}

#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct NewGamePlayer {
    pub player_id: String,
    pub hero: Hero,
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub team: Option<Team>,
}

#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMessage {
    NewGame {
        #[serde(default)]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        hero: Option<Hero>,
        #[serde(default)]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        seed: Option<u32>,
        /// Optional JSON string for TrainingScenario (e.g. ExplorationDrill).
        #[serde(default)]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        scenario: Option<String>,
        #[serde(default, rename = "launchMode")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        launch_mode: Option<LaunchMode>,
        #[serde(default, rename = "scenarioId")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        scenario_id: Option<String>,
        #[serde(default)]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        players: Option<Vec<NewGamePlayer>>,
        #[serde(default, rename = "enabledExpansions")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        enabled_expansions: Option<Vec<ExpansionId>>,
        #[serde(default, rename = "dayNightSequence")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        day_night_sequence: Option<DayNightSequence>,
        #[serde(default, rename = "balancedDevelopment")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        balanced_development: Option<bool>,
        #[serde(default, rename = "justFameVariant")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        just_fame_variant: Option<bool>,
        #[serde(default, rename = "randomCities")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        random_cities: Option<bool>,
        #[serde(default, rename = "ambushVariant")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        ambush_variant: Option<bool>,
        #[serde(default, rename = "randomTileOrientation")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        random_tile_orientation: Option<bool>,
        #[serde(default, rename = "pursuitVariant")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        pursuit_variant: Option<bool>,
        #[serde(default, rename = "actionUpgrades")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        action_upgrades: Option<bool>,
        #[serde(default, rename = "rampageVariant")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        rampage_variant: Option<RampageVariant>,
        #[serde(default, rename = "draftAtStart")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        draft_at_start: Option<bool>,
        #[serde(default, rename = "interactiveCombatEnabled")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        interactive_combat_enabled: Option<bool>,
        #[serde(default, rename = "volkareCampTile")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        volkare_camp_tile: Option<VolkareCampTileMode>,
        #[serde(default, rename = "controlOverOffers")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        control_over_offers: Option<bool>,
        #[serde(default, rename = "cityLevel")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        city_level: Option<u32>,
        #[serde(default, rename = "startingLevel")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        starting_level: Option<u32>,
        #[serde(default, rename = "higherLevelInfluencePerLevel")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        higher_level_influence_per_level: Option<u32>,
        #[serde(default, rename = "volkareCombatLevel")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        volkare_combat_level: Option<VolkareCombatLevel>,
        #[serde(default, rename = "volkareRaceLevel")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        volkare_race_level: Option<VolkareRaceLevel>,
        #[serde(default)]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        variants: Option<CompetitiveVariantsConfig>,
        #[serde(default, rename = "auctionHeroes")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        auction_heroes: Option<bool>,
        #[serde(default, rename = "playerCount")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        player_count: Option<usize>,
        #[serde(default, rename = "friendlyVariants")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        friendly_variants: Option<FriendlyGameVariants>,
        #[serde(default)]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        megapolis: Option<MegapolisConfig>,
        /// Optional map shape and per-type tile count overrides (rejected on drills and predefined maps).
        #[serde(default, rename = "customMap")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        custom_map: Option<CustomMapConfig>,
        #[serde(default, rename = "abandonSessionId")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        abandon_session_id: Option<String>,
        #[serde(default, rename = "abandonSessionToken")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        abandon_session_token: Option<String>,
    },
    /// Dev-gated local playtest fixture launch (requires debug/dev-debug build,
    /// `MK_DEV_DEBUG=1`, an active local session, and no online room binding).
    DevLaunchFixture {
        #[serde(default)]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        hero: Option<Hero>,
        #[serde(default)]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        seed: Option<u32>,
        #[serde(default)]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        scenario: Option<String>,
        #[serde(default, rename = "launchMode")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        launch_mode: Option<LaunchMode>,
        #[serde(default, rename = "scenarioId")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        scenario_id: Option<String>,
        #[serde(default)]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        players: Option<Vec<NewGamePlayer>>,
        #[serde(default, rename = "enabledExpansions")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        enabled_expansions: Option<Vec<ExpansionId>>,
        #[serde(default, rename = "dayNightSequence")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        day_night_sequence: Option<DayNightSequence>,
        #[serde(default, rename = "balancedDevelopment")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        balanced_development: Option<bool>,
        #[serde(default, rename = "abandonSessionId")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        abandon_session_id: Option<String>,
        #[serde(default, rename = "abandonSessionToken")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        abandon_session_token: Option<String>,
    },
    Action {
        action: LegalAction,
        epoch: u64,
    },
    /// Out-of-band early concession for two-sided competitive matches (no epoch).
    Concede,
    Ping,
    CreateRoom {
        #[serde(rename = "playerCount")]
        player_count: usize,
        #[serde(default, rename = "scenarioId")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        scenario_id: Option<String>,
        #[serde(default)]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        seed: Option<u32>,
        #[serde(default, rename = "heroId")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        hero_id: Option<Hero>,
        #[serde(default, rename = "dayNightSequence")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        day_night_sequence: Option<DayNightSequence>,
        #[serde(default, rename = "balancedDevelopment")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        balanced_development: Option<bool>,
        #[serde(default, rename = "randomCities")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        random_cities: Option<bool>,
        #[serde(default, rename = "ambushVariant")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        ambush_variant: Option<bool>,
        #[serde(default, rename = "randomTileOrientation")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        random_tile_orientation: Option<bool>,
        #[serde(default, rename = "pursuitVariant")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        pursuit_variant: Option<bool>,
        #[serde(default, rename = "actionUpgrades")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        action_upgrades: Option<bool>,
        #[serde(default, rename = "rampageVariant")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        rampage_variant: Option<RampageVariant>,
        #[serde(default, rename = "draftAtStart")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        draft_at_start: Option<bool>,
        #[serde(default, rename = "interactiveCombatEnabled")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        interactive_combat_enabled: Option<bool>,
        #[serde(default, rename = "volkareCampTile")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        volkare_camp_tile: Option<VolkareCampTileMode>,
        #[serde(default, rename = "cityLevel")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        city_level: Option<u32>,
        #[serde(default, rename = "startingLevel")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        starting_level: Option<u32>,
        #[serde(default, rename = "higherLevelInfluencePerLevel")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        higher_level_influence_per_level: Option<u32>,
        #[serde(default, rename = "volkareCombatLevel")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        volkare_combat_level: Option<VolkareCombatLevel>,
        #[serde(default, rename = "volkareRaceLevel")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        volkare_race_level: Option<VolkareRaceLevel>,
        #[serde(default)]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        variants: Option<CompetitiveVariantsConfig>,
        #[serde(default)]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        megapolis: Option<MegapolisConfig>,
        #[serde(default, rename = "randomizeTeams")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        randomize_teams: Option<bool>,
        #[serde(default, rename = "auctionHeroes")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        auction_heroes: Option<bool>,
        #[serde(default, rename = "friendlyVariants")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        friendly_variants: Option<FriendlyGameVariants>,
        /// Optional map shape and per-type tile count overrides (rejected on predefined maps).
        #[serde(default, rename = "customMap")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        custom_map: Option<CustomMapConfig>,
    },
    JoinGame {
        #[serde(rename = "gameId")]
        game_id: String,
        #[serde(default, rename = "sessionToken")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        session_token: Option<String>,
    },
    SelectHero {
        #[serde(rename = "heroId")]
        hero_id: Hero,
    },
    SelectTeam {
        team: Team,
    },
    ResumeLocalGame {
        #[serde(rename = "sessionId")]
        session_id: String,
        #[serde(rename = "sessionToken")]
        session_token: String,
        #[serde(default, rename = "lastEpoch")]
        #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
        last_epoch: Option<u64>,
    },
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    Hello {
        #[serde(rename = "protocolVersion")]
        protocol_version: u32,
    },
    StateUpdate {
        state: Box<ClientGameState>,
        events: Vec<GameEvent>,
        legal_actions: Vec<LegalAction>,
        epoch: u64,
    },
    LocalSessionCreated {
        #[serde(rename = "sessionId")]
        session_id: String,
        #[serde(rename = "sessionToken")]
        session_token: String,
    },
    Error {
        message: String,
        #[serde(default, skip_serializing_if = "Option::is_none", rename = "errorCode")]
        #[cfg_attr(feature = "ts-export", ts(optional))]
        error_code: Option<String>,
    },
    Pong,
    SessionJoined {
        #[serde(rename = "gameId")]
        game_id: String,
        #[serde(rename = "playerId")]
        player_id: String,
        #[serde(rename = "sessionToken")]
        session_token: String,
        lobby: LobbyState,
    },
    LobbyUpdate {
        lobby: LobbyState,
    },
    GameStarted {
        #[serde(rename = "gameId")]
        game_id: String,
    },
}

impl ServerMessage {
    pub fn error(message: impl Into<String>) -> Self {
        Self::Error {
            message: message.into(),
            error_code: None,
        }
    }

    pub fn error_with_code(message: impl Into<String>, error_code: impl Into<String>) -> Self {
        Self::Error {
            message: message.into(),
            error_code: Some(error_code.into()),
        }
    }
}
