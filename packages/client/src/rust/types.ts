import type { ClientPendingInfo, SkillId } from "@mage-knight/shared";

/**
 * Wire protocol types for the Rust mk-server WebSocket API.
 *
 * LegalAction uses serde's default externally-tagged enum encoding:
 *   - Struct variants: { "VariantName": { field1: ..., field2: ... } }
 *   - Unit variants: "VariantName"
 */

// =============================================================================
// LegalAction — externally-tagged serde enum
// =============================================================================

export const TACTIC_DECISION_DATA_LONG_NIGHT_ACTIVATE = "long_night_activate" as const;
export const TACTIC_DECISION_DATA_LONG_NIGHT_SKIP = "long_night_skip" as const;

export const PENDING_KIND_BANNER_PROTECTION = "banner_protection" as const;
export const PENDING_KIND_TRAINING = "training" as const;
export const PENDING_KIND_BOOK_OF_WISDOM = "book_of_wisdom" as const;
export const PENDING_KIND_TOME_OF_ALL_SPELLS = "tome_of_all_spells" as const;
export const PENDING_KIND_CIRCLET_OF_PROFICIENCY = "circlet_of_proficiency" as const;
export const PENDING_KIND_MANA_SEARCH = "mana_search" as const;

export const PENDING_PHASE_SELECT_CARD = "select_card" as const;
export const PENDING_PHASE_SELECT_SPELL = "select_spell" as const;

export type TacticDecisionData =
  | { type: "mana_steal"; die_index: number }
  | { type: "preparation"; deck_card_index: number }
  | { type: "sparing_power_stash" }
  | { type: "sparing_power_take" }
  | { type: typeof TACTIC_DECISION_DATA_LONG_NIGHT_ACTIVATE }
  | { type: typeof TACTIC_DECISION_DATA_LONG_NIGHT_SKIP };

/**
 * A fully parameterized, executable action from the Rust engine.
 *
 * Struct variants are objects like `{ PlayCardBasic: { hand_index: 0, card_id: "march" } }`.
 * Unit variants are plain strings like `"EndTurn"`.
 *
 * These are opaque tokens: the client receives them, presents choices via
 * extraction utilities, and sends the selected one back unchanged.
 */
export type LegalAction =
  // Card play
  | { SelectTactic: { tactic_id: string } }
  | { PlayCardBasic: { hand_index: number; card_id: string } }
  | { PlayCardPowered: { hand_index: number; card_id: string; mana_color: string | null } }
  | { PlayCardSideways: { hand_index: number; card_id: string; sideways_as: string } }
  // Movement & exploration
  | { Move: { target: { q: number; r: number }; cost: number } }
  | { Explore: { target_center: { q: number; r: number } } }
  // Choice resolution
  | { ResolveChoice: { choice_index: number } }
  | { ResolveDiscardForBonus: { choice_index: number; discard_count: number } }
  | { ResolveDecompose: { hand_index: number } }
  // Combat
  | { ChallengeRampaging: { hex: { q: number; r: number } } }
  | { DeclareBlock: { enemy_instance_id: string; attack_index: number } }
  | { SpendMoveOnCumbersome: { enemy_instance_id: string } }
  | { AssignDamageToHero: { enemy_index: number; attack_index: number } }
  | { AssignDamageToUnit: { enemy_index: number; attack_index: number; unit_instance_id: string } }
  | { ConvertMoveToAttack: { move_points: number; attack_type: string } }
  | { ConvertInfluenceToBlock: { influence_points: number; element: string | null } }
  | { PayThugsDamageInfluence: { unit_instance_id: string } }
  // Tactics
  | { ResolveTacticDecision: { data: TacticDecisionData } }
  // Sites & commerce
  | { InteractSite: { healing: number } }
  | { HealUnitAtSite: { unit_instance_id: string } }
  | { SpendHealingOnUnit: { unit_instance_id: string } }
  | { ResolveGladeWound: { choice: string } }
  | { RecruitUnit: { unit_id: string; offer_index: number; influence_cost: number } }
  | { BuySpell: { card_id: string; offer_index: number; mana_color: string } }
  | { LearnAdvancedAction: { card_id: string; offer_index: number } }
  | { BuyCityAdvancedAction: { card_id: string; offer_index: number } }
  | { AltarTribute: { mana_sources: unknown[] } }
  // Units
  | { ActivateUnit: { unit_instance_id: string; ability_index: number } }
  | { AssignBanner: { hand_index: number; card_id: string; unit_instance_id: string } }
  | { UseBannerCourage: { unit_instance_id: string } }
  | { UseBannerFear: { unit_instance_id: string; enemy_instance_id: string; attack_index: number } }
  | { PayHeroesAssaultInfluence: Record<string, never> }
  | { DisbandUnitForReward: { unit_instance_id: string; reward_unit_id: string } }
  | { ResolveUnitMaintenance: { unit_instance_id: string; keep_unit: boolean; crystal_color: string | null; new_mana_token_color: string | null } }
  // Rewards & level up
  | { SelectReward: { card_id: string; reward_index: number; unit_id: string | null } }
  | { SelectArtifact: { card_id: string } }
  | { ChooseLevelUpSkill: { skill_index: number; from_common_pool: boolean } }
  | { ChooseLevelUpAdvancedAction: { advanced_action_id: string } }
  // Skills
  | { UseSkill: { skill_id: string } }
  | { ReturnInteractiveSkill: { skill_id: string } }
  // Subset selection (multi-select UI)
  | { SubsetSelect: { index: number } }
  // Rest
  | { CompleteRest: { discard_hand_index: number | null } }
  // Mana & source operations
  | "InitiateManaSearch"
  | { ResolveSourceOpeningReroll: { reroll: boolean } }
  | { ResolveCrystalRollColor: { color: string } }
  | { ResolveCardEndTurnEffect: { decision: CardEndTurnDecisionWire } }
  // Artifact resolution
  | { ResolveTraining: { selection_index: number } }
  | { ResolveBookOfWisdom: { selection_index: number } }
  | { ResolveTomeOfAllSpells: { selection_index: number } }
  | { ResolveCircletOfProficiency: { selection_index: number } }
  | { ResolveMaximalEffect: { hand_index: number } }
  | { ResolveMeditation: { selection_index: number; place_on_top: boolean | null } }
  | { ResolveBannerProtection: { remove_all: boolean } }
  // Hex/terrain cost reduction
  | { ResolveHexCostReduction: { coordinate: { q: number; r: number } } }
  | { ResolveTerrainCostReduction: { terrain: string } }
  // Cooperative assault
  | { ProposeCooperativeAssault: { hex_coord: { q: number; r: number }; invited_player_idxs: number[]; distribution: [number, number][] } }
  | { RespondToCooperativeProposal: { accept: boolean } }
  // Site interaction (begins commerce)
  | "BeginInteraction"
  // Unit variants (no data)
  | "ActivateTactic"
  | "EndTurn"
  | "DeclareRest"
  | "EnterSite"
  | "PlunderSite"
  | "DeclinePlunder"
  | "ResolveAttack"
  | "EndCombatPhase"
  | "Undo"
  | "AnnounceEndOfRound"
  | "MeditationDoneSelecting"
  | "CancelCooperativeProposal"
  | "BurnMonastery"
  | "BuyArtifact"
  | "AddEliteToOffer"
  | "ForfeitUnitReward"
  | "ForfeitTurn"
  | "SubsetConfirm"
  | "BuyCityAdvancedActionFromDeck";

export type CardEndTurnDecisionWire =
  | { type: "accept" }
  | { type: "skip" }
  | { type: "select_discard"; discard_index: number | null };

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

/** Check if a LegalAction matches a given variant name. */
export function isAction(action: LegalAction, type: string): boolean {
  return actionType(action) === type;
}

// =============================================================================
// Wire protocol messages
// =============================================================================

export interface NewGamePlayer {
  readonly playerId: string;
  readonly hero: string;
}

export type LobbyStatus = "lobby" | "started";

export interface LobbySlot {
  readonly playerId: string | null;
  readonly heroId: string | null;
  readonly ready: boolean;
}

export interface LobbyState {
  readonly gameId: string;
  readonly scenarioId: string;
  readonly playerCount: number;
  readonly status: LobbyStatus;
  readonly slots: readonly LobbySlot[];
}

export interface RoomBootstrapResponse {
  readonly gameId: string;
  readonly playerId: string;
  readonly sessionToken: string;
  readonly lobby: LobbyState;
}

export interface RoomStateResponse {
  readonly lobby: LobbyState;
}

export interface CreateGameRequest {
  readonly playerCount: number;
  readonly scenarioId?: string;
  readonly seed?: number;
  readonly heroId?: string;
}

export interface JoinGameRequest {
  readonly sessionToken?: string;
}

export interface HttpErrorResponse {
  readonly error: string;
  readonly message: string;
}

/** Messages the client sends to the server. */
export type ClientMessage =
  | {
      type: "new_game";
      hero?: string;
      seed?: number;
      scenario?: string;
      launchMode?: string;
      scenarioId?: string;
      players?: readonly NewGamePlayer[];
      enabledExpansions?: readonly string[];
      abandonSessionId?: string;
      abandonSessionToken?: string;
    }
  | { type: "create_room"; playerCount: number; scenarioId?: string; seed?: number; heroId?: string }
  | { type: "join_game"; gameId: string; sessionToken?: string }
  | { type: "select_hero"; heroId: string }
  | { type: "resume_local_game"; sessionId: string; sessionToken: string; lastEpoch?: number }
  | { type: "action"; action: LegalAction; epoch: number }
  | { type: "ping" }
  | { type: "undo" };

export const SERVER_MSG_STATE_UPDATE = "state_update";
export const SERVER_MSG_LOCAL_SESSION_CREATED = "local_session_created";
export const SERVER_MSG_SESSION_JOINED = "session_joined";
export const SERVER_MSG_LOBBY_UPDATE = "lobby_update";
export const SERVER_MSG_GAME_STARTED = "game_started";
export const SERVER_MSG_ERROR = "error";
export const SERVER_MSG_PONG = "pong";

/** Messages the server sends to the client. */
export type ServerMessage =
  | { type: typeof SERVER_MSG_STATE_UPDATE; state: Record<string, unknown>; events: unknown[]; legal_actions: LegalAction[]; epoch: number }
  | { type: typeof SERVER_MSG_LOCAL_SESSION_CREATED; sessionId: string; sessionToken: string }
  | { type: typeof SERVER_MSG_SESSION_JOINED; gameId: string; playerId: string; sessionToken: string; lobby: LobbyState }
  | { type: typeof SERVER_MSG_LOBBY_UPDATE; lobby: LobbyState }
  | { type: typeof SERVER_MSG_GAME_STARTED; gameId: string }
  | { type: typeof SERVER_MSG_ERROR; message: string; errorCode?: string }
  | { type: typeof SERVER_MSG_PONG };

// =============================================================================
// Rust client state extensions (fields serialized by mk-server beyond legacy TS types)
// =============================================================================

export interface RustClientUnitFields {
  readonly level?: number;
  readonly woundCount?: number;
}

export interface RustClientPlayerFields {
  readonly handCount?: number;
  readonly isInteracting?: boolean;
  readonly reputationBonusAppliedThisTurn?: boolean;
}

export interface RustClientPendingFields {
  readonly skillIds?: readonly SkillId[];
  readonly phase?: string;
}

export type RustClientPendingInfo = ClientPendingInfo & RustClientPendingFields;

export interface RustClientGameStateFields {
  readonly viewerPlayerId?: string;
}
