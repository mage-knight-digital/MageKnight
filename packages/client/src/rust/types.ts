import {
  DAY_NIGHT_MODE_CUSTOM,
  DAY_NIGHT_MODE_NIGHT_ARRIVAL,
  getNonStandardDayNightSequence,
  type DayNightSequenceConfig,
} from "@mage-knight/shared";
import type { DayNightSequence, LegalAction } from "./generated";
export {
  MAX_CUSTOM_DAY_NIGHT_PATTERN_LEN,
  PROTOCOL_VERSION,
} from "./generated/protocolVersion";

/**
 * Wire protocol types for the Rust `mk-server` WebSocket and HTTP APIs.
 *
 * Declarations in `./generated` are emitted from Rust serde definitions by
 * `mk-ts-gen` (`cargo run --locked -p mk-server --features ts-export --bin mk-ts-gen`).
 *
 * LegalAction uses serde's default externally-tagged enum encoding:
 *   - Struct variants: { "VariantName": { field1: ..., field2: ... } }
 *   - Unit variants: "VariantName"
 */

// =============================================================================
// Generated wire protocol types
// =============================================================================

export type {
  AchievementCategory,
  ActionUpgradePlayerScore,
  ActionUpgradesAction,
  ActionUpgradesPhase,
  CardId,
  ClientCombatAccumulator,
  ClientCombatEnemy,
  ClientCombatState,
  ClientCooperativeAssaultProposal,
  ClientCooperativeDistributionEntry,
  ClientEnemyAttack,
  ClientEnemyAttackDamage,
  ClientFactionLeaderState,
  ClientFactionToken,
  ClientGameState,
  ClientGhostlyAttacksState,
  ClientHeroAuctionAssignment,
  ClientHeroAuctionState,
  ClientHexEnemy,
  ClientHexState,
  ClientActionUpgradesData,
  ClientActionUpgradesState,
  ClientHigherLevelDraftData,
  HeroAuctionSubPhase,
  ClientInteractiveCombatState,
  ClientMapState,
  ClientMessage,
  ClientOffers,
  ClientPendingInfo,
  ClientPlayer,
  ClientPlayerUnit,
  ClientPursuingEnemy,
  ClientRecruitDiscount,
  ClientPvpCombatState,
  ClientPvpTargetOption,
  ClientPvpTargetPickerData,
  ClientPvpTargetPickerKind,
  ClientPvpUnitStats,
  ClientQueuedGhostlyAttack,
  PvpPendingAttack,
  PvpUnitContribution,
  ClientRuinsToken,
  ClientSite,
  ClientStolenDie,
  ClientTilePlacement,
  ClientTileSlot,
  ClientVolkareCampState,
  ClientVolkareCoopParticipant,
  ClientVolkareCoopState,
  CreateGameRequest,
  CustomMapConfig,
  DayNightSequence,
  ElementalValues,
  Faction,
  FactionTokenDiscardBonus,
  FactionTokenId,
  FinalScoreResult,
  FriendlyGameVariants,
  GameEvent,
  GhostlyAttackDecision,
  Hero,
  HexEdge,
  HigherLevelDraftAction,
  HttpErrorResponse,
  InteractiveCombatRevealStatus,
  JoinGameRequest,
  LearningDestination,
  LegalAction,
  LobbySlot,
  LobbyState,
  ManaColor,
  ManaSourceInfo,
  MapShape,
  MazeEntryState,
  MazePath,
  OverlayTileType,
  PlayerId,
  PlayerScoreResult,
  PursuitTarget,
  PvpArtifactLocation,
  PvpCombatOutcome,
  PvpCombatPhase,
  PvpDefenderAttendance,
  PvpSubPhase,
  RampageVariant,
  RoomBootstrapResponse,
  RoomStateResponse,
  RuinsTokenId,
  ScoringModuleType,
  ServerMessage,
  SiteType,
  SkillId,
  TacticId,
  Team,
  TeamScoreResult,
  TileId,
  UnitId,
  VolkareAttackDecision,
  VolkareCampTileMode,
  VolkareCoopDistributionEntry,
  VolkareCoopMode,
  VolkareCoopPhase,
} from "./generated";

// =============================================================================
// Runtime protocol constants (erased from TypeScript types)
// =============================================================================

export const TACTIC_DECISION_DATA_LONG_NIGHT_ACTIVATE = "long_night_activate" as const;
export const TACTIC_DECISION_DATA_LONG_NIGHT_SKIP = "long_night_skip" as const;

export const PENDING_KIND_BANNER_PROTECTION = "banner_protection" as const;
export const PENDING_KIND_DISCARD_FOR_BONUS = "discard_for_bonus" as const;
export const PENDING_KIND_SOURCE_OPENING_DIE_CHOICE = "source_opening_die_choice" as const;
export const PENDING_KIND_SOURCE_OPENING_REROLL = "source_opening_reroll" as const;
export const PENDING_KIND_UNIT_MAINTENANCE = "unit_maintenance" as const;
export const PENDING_KIND_CARD_END_TURN = "card_end_turn_effect" as const;
export const PENDING_KIND_REST_WOUND_DISCARD = "rest_wound_discard" as const;
export const PENDING_KIND_ATTACK_TARGETS = "attack_targets" as const;
export const PENDING_KIND_DISCARD_CARDS_FOR_ATTACK = "discard_cards_for_attack" as const;
export const PENDING_KIND_TRAINING = "training" as const;
export const PENDING_KIND_BOOK_OF_WISDOM = "book_of_wisdom" as const;
export const PENDING_KIND_TOME_OF_ALL_SPELLS = "tome_of_all_spells" as const;
export const PENDING_KIND_CIRCLET_OF_PROFICIENCY = "circlet_of_proficiency" as const;
export const PENDING_KIND_MANA_SEARCH = "mana_search" as const;
export const PENDING_KIND_SITE_REWARD_CHOICE = "site_reward_choice" as const;
export const PENDING_KIND_CRYSTAL_CHOICE = "crystal_choice" as const;
export const PENDING_KIND_TERRAIN_COST_REDUCTION = "terrain_cost_reduction" as const;
export const PENDING_KIND_CHALLENGE_RAMPAGING_SELECTION = "challenge_rampaging_selection" as const;
export const PENDING_KIND_PURSUIT_MOVE_CHOICE = "pursuit_move_choice" as const;
export const PENDING_KIND_CONTROL_OVER_OFFERS = "control_over_offers" as const;
export const PENDING_KIND_SELECT_SECRET_SITE_HEX = "select_secret_site_hex" as const;
export const PENDING_KIND_HIGHER_LEVEL_DRAFT = "higher_level_draft" as const;
export const PENDING_KIND_ACTION_UPGRADES = "action_upgrades" as const;
export const PENDING_KIND_INITIAL_AA_DRAFT = "initial_aa_draft" as const;
export const PENDING_KIND_DRAFTED_AA_DECK_INSERT = "drafted_aa_deck_insert" as const;
export const PENDING_KIND_FREE_EXPLORE = "free_explore" as const;

export const PENDING_PHASE_SELECT_CARD = "select_card" as const;
export const PENDING_PHASE_SELECT_SPELL = "select_spell" as const;
export const PENDING_PHASE_HEX_COST_REDUCTION = "hex" as const;
export const PENDING_PHASE_TERRAIN_COST_REDUCTION = "terrain" as const;

export const ACTION_ENTER_MAZE_PATH = "EnterMazePath" as const;
export const ACTION_ABANDON_MAZE_ENTRY = "AbandonMazeEntry" as const;
export const ACTION_PROPOSE_COOPERATIVE_ASSAULT = "ProposeCooperativeAssault" as const;
export const ACTION_RESPOND_TO_COOPERATIVE_PROPOSAL = "RespondToCooperativeProposal" as const;
export const ACTION_CANCEL_COOPERATIVE_PROPOSAL = "CancelCooperativeProposal" as const;
export const ACTION_PROPOSE_VOLKARE_COOP = "ProposeVolkareCoop" as const;
export const ACTION_RESPOND_TO_VOLKARE_COOP = "RespondToVolkareCoop" as const;
export const ACTION_CANCEL_VOLKARE_COOP = "CancelVolkareCoop" as const;
export const ACTION_DECLINE_VOLKARE_COOP_DEFENSE = "DeclineVolkareCoopDefense" as const;
export const VOLKARE_COOP_MODE_ASSAULT = "assault" as const;
export const VOLKARE_COOP_MODE_DEFENSE = "defense" as const;
export const VOLKARE_COOP_PHASE_PROPOSING = "proposing" as const;
export const VOLKARE_COOP_PHASE_AWAITING_RESPONSES = "awaiting_responses" as const;
export const VOLKARE_COOP_PHASE_AWAITING_ATTENTION = "awaiting_attention" as const;
export const VOLKARE_COOP_PHASE_PRE_MOVE = "pre_move" as const;
export const VOLKARE_COOP_PHASE_IN_COMBAT = "in_combat" as const;
export const ACTION_UNDO = "Undo" as const;
export const ACTION_ACTIVATE_TACTIC = "ActivateTactic" as const;
export const ACTION_INITIATE_MANA_SEARCH = "InitiateManaSearch" as const;
export const ACTION_SUBSET_CONFIRM = "SubsetConfirm" as const;
export const ACTION_RESOLVE_ATTACK = "ResolveAttack" as const;
export const ACTION_END_COMBAT_PHASE = "EndCombatPhase" as const;
export const ACTION_RESOLVE_VOLKARE_ATTACK = "ResolveVolkareAttack" as const;
export const VOLKARE_ATTACK_LIMITED = "face_volkare_limited" as const;
export const VOLKARE_ATTACK_FULL_TURN = "face_volkare_full_turn" as const;
export const VOLKARE_ATTACK_FLEE = "flee" as const;
export const ACTION_RESOLVE_GHOSTLY_ATTACK = "ResolveGhostlyAttack" as const;
export const GHOSTLY_ATTACK_FULL_TURN = "full_turn" as const;
export const GHOSTLY_ATTACK_LIMITED = "limited_combat" as const;
export const ACTION_RESOLVE_CARD_END_TURN = "ResolveCardEndTurnEffect" as const;
export const ACTION_RESOLVE_HEX_COST_REDUCTION = "ResolveHexCostReduction" as const;
export const ACTION_RESOLVE_TERRAIN_COST_REDUCTION = "ResolveTerrainCostReduction" as const;
export const ACTION_CHALLENGE_RAMPAGING = "ChallengeRampaging" as const;
export const ACTION_ADD_RAMPAGING_HEX = "AddRampagingHex" as const;
export const ACTION_CONFIRM_RAMPAGING_CHALLENGE = "ConfirmRampagingChallenge" as const;
export const ACTION_END_MOVEMENT = "EndMovement" as const;
export const ACTION_RESOLVE_PURSUIT_MOVE = "ResolvePursuitMove" as const;
export const ACTION_UNDERGROUND_TRAVEL = "UndergroundTravel" as const;
export const ACTION_SELECT_SECRET_SITE_HEX = "SelectSecretSiteHex" as const;
export const ACTION_RESOLVE_HIGHER_LEVEL_DRAFT = "ResolveHigherLevelDraft" as const;
export const ACTION_RESOLVE_ACTION_UPGRADES = "ResolveActionUpgrades" as const;
export const ACTION_RESOLVE_INITIAL_AA_DRAFT = "ResolveInitialAaDraft" as const;
export const ACTION_RESOLVE_DRAFTED_AA_INSERT = "ResolveDraftedAaInsert" as const;
export const ACTION_SKIP_FREE_EXPLORE = "SkipFreeExplore" as const;
export const ACTION_INITIATE_PVP = "InitiatePvp" as const;
export const ACTION_CHOOSE_PVP_ATTENDANCE = "ChoosePvpAttendance" as const;
export const ACTION_ASSIGN_PVP_DAMAGE_TO_HERO = "AssignPvpDamageToHero" as const;
export const ACTION_ASSIGN_PVP_DAMAGE_TO_UNIT = "AssignPvpDamageToUnit" as const;
export const ACTION_STEAL_PVP_ARTIFACT = "StealPvpArtifact" as const;
export const ACTION_FORCE_PVP_RETREAT = "ForcePvpRetreat" as const;
export const ACTION_USE_BANNER_FEAR = "UseBannerFear" as const;
export const ACTION_REMOVE_MAGICAL_SEAL = "RemoveMagicalSeal" as const;
export const ACTION_USE_FACTION_TOKEN = "UseFactionToken" as const;
export const ACTION_DISCARD_FACTION_TOKEN_FOR_BONUS = "DiscardFactionTokenForBonus" as const;
export const FACTION_TOKEN_BONUS_FAME = "fame" as const;
export const FACTION_TOKEN_BONUS_INFLUENCE = "influence" as const;
export const ACTION_RESOLVE_PITY_WOUND = "ResolvePityWound" as const;
export const ACTION_PICK_AUCTION_HERO = "PickAuctionHero" as const;
export const ACTION_BID_HERO_AUCTION = "BidHeroAuction" as const;
export const ACTION_PASS_HERO_AUCTION = "PassHeroAuction" as const;
export const ACTION_SELECT_INTERACTIVE_COMBAT_COLOR = "SelectInteractiveCombatColor" as const;
export const PENDING_KIND_PITY_WOUND = "pity_wound_choice" as const;
export const PENDING_KIND_PLUNDER = "plunder_decision" as const;
export const SITE_TYPE_KEEP = "keep" as const;
export const SITE_TYPE_MAGE_TOWER = "mage_tower" as const;
export const SITE_TYPE_MAZE = "maze" as const;
export const CARD_BANNER_OF_FORTITUDE = "banner_of_fortitude" as const;
export const PVP_PHASE_DEFENDER_ATTENDANCE = "defender_attendance" as const;
export const PVP_PHASE_RANGED_SIEGE = "ranged_siege" as const;
export const PVP_PHASE_MELEE = "melee" as const;
export const PVP_SUB_PHASE_ATTACK = "attack" as const;
export const PVP_SUB_PHASE_BLOCK = "block" as const;
export const PVP_SUB_PHASE_ASSIGN_DAMAGE = "assign_damage" as const;
export const PVP_OUTCOME_VICTORY_BY_RETREAT = "victory_by_retreat" as const;
export const PVP_OUTCOME_DRAW = "draw" as const;
export const SKILL_NOROWAS_BONDS_OF_LOYALTY = "norowas_bonds_of_loyalty" as const;
export const PVP_ATTENDANCE_FULL = "full" as const;
export const PVP_ATTENDANCE_PARTIAL = "partial" as const;
export const PVP_ARTIFACT_LOCATION_DISCARD = "discard" as const;
export const PVP_ARTIFACT_LOCATION_PLAY_AREA = "play_area" as const;
export const PVP_ARTIFACT_LOCATION_WOUNDED_UNIT = "wounded_unit" as const;
export const PVP_TARGET_PICKER_SELECT_COMBAT_ENEMY = "select_combat_enemy" as const;
export const PVP_TARGET_PICKER_KNOW_YOUR_PREY = "know_your_prey_target" as const;
export const PVP_TARGET_PICKER_BURNING_SHIELD = "burning_shield_wound" as const;
export const PVP_TARGET_PICKER_SHIELD_BASH = "shield_bash_armor" as const;
export const PVP_TARGET_PICKER_WINGS_OF_NIGHT = "wings_of_night_target" as const;
export const PVP_TARGET_PICKER_BANNER_OF_FEAR = "banner_of_fear_target" as const;
export const PVP_TARGET_PICKER_POSSESS_ENEMY = "possess_enemy_target" as const;

export const CLIENT_MSG_SELECT_TEAM = "select_team" as const;

export const SERVER_MSG_HELLO = "hello" as const;
export const SERVER_MSG_STATE_UPDATE = "state_update" as const;
export const SERVER_MSG_LOCAL_SESSION_CREATED = "local_session_created" as const;
export const SERVER_MSG_SESSION_JOINED = "session_joined" as const;
export const SERVER_MSG_LOBBY_UPDATE = "lobby_update" as const;
export const SERVER_MSG_GAME_STARTED = "game_started" as const;
export const SERVER_MSG_ERROR = "error" as const;
export const SERVER_MSG_PONG = "pong" as const;

export const SESSION_MODE_LOCAL = "local" as const;
export const SESSION_MODE_ONLINE = "online" as const;
export const SESSION_MODE_REPLAY = "replay" as const;
export type SessionMode =
  | typeof SESSION_MODE_LOCAL
  | typeof SESSION_MODE_ONLINE
  | typeof SESSION_MODE_REPLAY;
export type LiveSessionMode = Exclude<SessionMode, typeof SESSION_MODE_REPLAY>;

export const RUST_EVENT_GAME_STARTED = "gameStarted" as const;
export const RUST_EVENT_TURN_STARTED = "turnStarted" as const;
export const RUST_EVENT_TURN_ENDED = "turnEnded" as const;
export const RUST_EVENT_ROUND_ENDED = "roundEnded" as const;
export const RUST_EVENT_DARKNESS_CHECK = "darknessCheck" as const;
export const RUST_EVENT_PVP_COMBAT_ENDED = "pvpCombatEnded" as const;
export const RUST_EVENT_PVP_DAMAGE_ASSIGNED = "pvpDamageAssigned" as const;
export const RUST_EVENT_PVP_ATTACK_CANCELLED = "pvpAttackCancelled" as const;

// =============================================================================
// Helper functions
// =============================================================================

/** Get the variant name from a LegalAction. */
export function actionType(action: LegalAction): string {
  if (typeof action === "string") return action;
  return Object.keys(action)[0]!;
}

/** Get the data payload from a struct-variant LegalAction. */
export function actionData(action: LegalAction): Record<string, unknown> | undefined {
  if (typeof action === "string") return undefined;
  return Object.values(action)[0] as Record<string, unknown>;
}

/** Convert a shared DayNightSequenceConfig into the wire DayNightSequence (omitting Standard). */
export function toWireDayNightSequence(
  sequence?: DayNightSequenceConfig
): DayNightSequence | undefined {
  const nonStandard = getNonStandardDayNightSequence(sequence);
  if (!nonStandard) {
    return undefined;
  }
  if (nonStandard.mode === DAY_NIGHT_MODE_CUSTOM) {
    return { mode: DAY_NIGHT_MODE_CUSTOM, pattern: [...nonStandard.pattern] };
  }
  if (nonStandard.mode === DAY_NIGHT_MODE_NIGHT_ARRIVAL) {
    return {
      mode: DAY_NIGHT_MODE_NIGHT_ARRIVAL,
      rerollInitialMana: nonStandard.rerollInitialMana,
    };
  }
  return { mode: nonStandard.mode };
}

const WIRE_ACTION_VARIANT_PATTERN = /^[A-Z][A-Za-z0-9]*$/;

/**
 * Envelope-level check that a value matches externally-tagged wire `LegalAction` JSON:
 * either a PascalCase unit-variant string or a single-key plain object `{ [PascalCase]: PlainObject }`.
 */
export function isWireLegalAction(entry: unknown): entry is LegalAction {
  if (typeof entry === "string") {
    return WIRE_ACTION_VARIANT_PATTERN.test(entry);
  }
  if (typeof entry === "object" && entry !== null && !Array.isArray(entry)) {
    const keys = Object.keys(entry);
    if (keys.length !== 1) return false;
    const key = keys[0]!;
    if (!WIRE_ACTION_VARIANT_PATTERN.test(key)) return false;
    const payload = (entry as Record<string, unknown>)[key];
    return typeof payload === "object" && payload !== null && !Array.isArray(payload);
  }
  return false;
}

/** Effective command slot count including Norowas's Bonds of Loyalty (+1 slot). */
export function getEffectiveCommandSlots(player: {
  readonly commandTokens: number;
  readonly skills: readonly string[];
}): number {
  return (
    player.commandTokens +
    (player.skills.includes(SKILL_NOROWAS_BONDS_OF_LOYALTY) ? 1 : 0)
  );
}

/** Check if a LegalAction matches a given variant name. */
export function isAction(action: LegalAction, type: string): boolean {
  return actionType(action) === type;
}
