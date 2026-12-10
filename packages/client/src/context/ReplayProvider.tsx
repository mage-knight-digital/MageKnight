import {
  useState,
  useCallback,
  useEffect,
  useRef,
  useMemo,
  type ReactNode,
} from "react";
import { isRustEvent, type ClientGameState, type RustEvent } from "@mage-knight/shared";
import {
  ACTION_LOG_TYPE_EVENTS,
  GameContext,
  capActionLogEntries,
  deriveSeedFromEvents,
  type ActionLogEntry,
  type GameContextValue,
} from "./GameContext";
import { SESSION_MODE_REPLAY, type LegalAction } from "../rust";
import {
  describeDebugLegalAction,
  isWireLegalAction,
} from "../components/DebugPanel/debugReport";
import {
  REPLAY_ACTION_FORMAT_DEBUG_STRING,
  REPLAY_ACTION_FORMAT_LEGAL_ACTION,
  REPLAY_ACTION_FORMAT_NONE,
  REPLAY_ARTIFACT_VERSION_CURRENT,
  REPLAY_ARTIFACT_VERSION_LEGACY,
  ReplayContext,
  type PolicyActionEntry,
  type PolicyInfo,
  type ReplayActionFormat,
  type ReplayArtifactActionFormat,
  type ReplayContextValue,
} from "./ReplayContext";

export {
  REPLAY_ACTION_FORMAT_DEBUG_STRING,
  REPLAY_ACTION_FORMAT_LEGAL_ACTION,
  REPLAY_ACTION_FORMAT_NONE,
  REPLAY_ARTIFACT_VERSION_CURRENT,
  REPLAY_ARTIFACT_VERSION_LEGACY,
  type PolicyActionEntry,
  type PolicyInfo,
  type ReplayActionFormat,
  type ReplayArtifactActionFormat,
};

// ---------------------------------------------------------------------------
// Artifact types (matches Python SDK reporting.py and mk-cli --to-artifact)
// ---------------------------------------------------------------------------

interface ArtifactRunMetadata {
  seed: number;
  outcome: string;
  steps: number;
  reason?: string;
}

interface ArtifactMessageLogPayloadBase {
  events?: unknown[];
  state?: ClientGameState;
  chosen_action_index?: number;
}

export interface LegacyDebugArtifactMessageLogEntry {
  player_id: string;
  message_type: string;
  payload: ArtifactMessageLogPayloadBase & {
    legal_actions?: readonly string[];
    chosen_action?: string;
  };
  policy_info?: PolicyInfo;
}

export interface LegalActionArtifactMessageLogEntry {
  player_id: string;
  message_type: string;
  payload: ArtifactMessageLogPayloadBase & {
    legal_actions?: readonly LegalAction[];
    chosen_action?: LegalAction;
  };
  policy_info?: PolicyInfo;
}

export interface LegacyDebugArtifactData {
  artifact_version?: typeof REPLAY_ARTIFACT_VERSION_LEGACY;
  action_format?: typeof REPLAY_ACTION_FORMAT_DEBUG_STRING;
  run: ArtifactRunMetadata;
  actionTrace?: unknown[];
  messageLog: readonly LegacyDebugArtifactMessageLogEntry[];
}

export interface LegalActionArtifactData {
  artifact_version?: typeof REPLAY_ARTIFACT_VERSION_CURRENT;
  action_format: typeof REPLAY_ACTION_FORMAT_LEGAL_ACTION;
  run: ArtifactRunMetadata;
  actionTrace?: unknown[];
  messageLog: readonly LegalActionArtifactMessageLogEntry[];
}

export type ArtifactData = LegacyDebugArtifactData | LegalActionArtifactData;

// ---------------------------------------------------------------------------
// Frame extraction
// ---------------------------------------------------------------------------

interface ReplayFrame {
  state: ClientGameState;
  events: readonly RustEvent[];
  legalActions: LegalAction[];
  displayLegalActions: readonly string[];
  chosenActionDisplay: string | null;
  chosenLegalAction: LegalAction | null;
  chosenActionIndex: number | null;
  policyInfo?: PolicyInfo;
}

type ActionFieldKind =
  | "string"
  | "number"
  | "boolean"
  | "hex"
  | "string_or_null"
  | "number_or_null"
  | "boolean_or_null"
  | "array"
  | "object";

const UNIT_LEGAL_ACTION_VARIANTS = new Set<string>([
  "ActivateTactic",
  "InitiateManaSearch",
  "BeginInteraction",
  "BeginPeacefulMomentHealing",
  "EnterSite",
  "PlunderSite",
  "DeclinePlunder",
  "SubsetConfirm",
  "EndTurn",
  "DeclareRest",
  "MeditationDoneSelecting",
  "ResolveAttack",
  "EndCombatPhase",
  "AnnounceEndOfRound",
  "CancelCooperativeProposal",
  "BurnMonastery",
  "BuyArtifact",
  "BuyCityAdvancedActionFromDeck",
  "AddEliteToOffer",
  "PayHeroesAssaultInfluence",
  "ForfeitUnitReward",
  "ForfeitTurn",
  "Undo",
]);

const STRUCT_LEGAL_ACTION_SCHEMAS: Record<string, Readonly<Record<string, ActionFieldKind>>> = {
  SelectTactic: { tactic_id: "string" },
  PlayCardBasic: { hand_index: "number", card_id: "string" },
  PlayCardPowered: { hand_index: "number", card_id: "string", mana_color: "string_or_null" },
  PlayCardSideways: { hand_index: "number", card_id: "string", sideways_as: "string" },
  Move: { target: "hex", cost: "number" },
  Explore: { target_center: "hex" },
  ResolveChoice: { choice_index: "number" },
  ResolveDiscardForBonus: { choice_index: "number", discard_count: "number" },
  ResolveDecompose: { hand_index: "number" },
  ChallengeRampaging: { hex: "hex" },
  DeclareBlock: { enemy_instance_id: "string", attack_index: "number" },
  SpendMoveOnCumbersome: { enemy_instance_id: "string" },
  ResolveTacticDecision: { data: "object" },
  InteractSite: { healing: "number" },
  HealUnitAtSite: { unit_instance_id: "string" },
  SpendHealingOnUnit: { unit_instance_id: "string" },
  ResolveGladeWound: { choice: "string" },
  RecruitUnit: { unit_id: "string", offer_index: "number", influence_cost: "number" },
  ActivateUnit: { unit_instance_id: "string", ability_index: "number" },
  AssignDamageToHero: { enemy_index: "number", attack_index: "number" },
  AssignDamageToUnit: { enemy_index: "number", attack_index: "number", unit_instance_id: "string" },
  ChooseLevelUpSkill: { skill_index: "number", from_common_pool: "boolean" },
  ChooseLevelUpAdvancedAction: { advanced_action_id: "string" },
  SubsetSelect: { index: "number" },
  ResolveCardEndTurnEffect: { decision: "object" },
  ResolveBannerProtection: { remove_all: "boolean" },
  CompleteRest: { discard_hand_index: "number_or_null" },
  UseSkill: { skill_id: "string" },
  ReturnInteractiveSkill: { skill_id: "string" },
  ResolveSourceOpeningReroll: { reroll: "boolean" },
  ResolveTraining: { selection_index: "number" },
  ResolveBookOfWisdom: { selection_index: "number" },
  ResolveTomeOfAllSpells: { selection_index: "number" },
  ResolveCircletOfProficiency: { selection_index: "number" },
  ResolveMaximalEffect: { hand_index: "number" },
  ResolveMeditation: { selection_index: "number", place_on_top: "boolean_or_null" },
  ProposeCooperativeAssault: {
    hex_coord: "hex",
    invited_player_idxs: "array",
    distribution: "array",
  },
  RespondToCooperativeProposal: { accept: "boolean" },
  BuySpell: { card_id: "string", offer_index: "number", mana_color: "string" },
  LearnAdvancedAction: { card_id: "string", offer_index: "number" },
  SelectReward: { card_id: "string", reward_index: "number", unit_id: "string_or_null" },
  AltarTribute: { mana_sources: "array" },
  AssignBanner: { hand_index: "number", card_id: "string", unit_instance_id: "string" },
  UseBannerCourage: { unit_instance_id: "string" },
  UseBannerFear: {
    unit_instance_id: "string",
    enemy_instance_id: "string",
    attack_index: "number",
  },
  BuyCityAdvancedAction: { card_id: "string", offer_index: "number" },
  ConvertMoveToAttack: { move_points: "number", attack_type: "string" },
  ConvertInfluenceToBlock: { influence_points: "number", element: "string_or_null" },
  ApplyBlockBoost: { element: "string" },
  PayThugsDamageInfluence: { unit_instance_id: "string" },
  ResolveUnitMaintenance: {
    unit_instance_id: "string",
    keep_unit: "boolean",
    crystal_color: "string_or_null",
    new_mana_token_color: "string_or_null",
  },
  ResolveHexCostReduction: { coordinate: "hex" },
  ResolveTerrainCostReduction: { terrain: "string" },
  ResolveCrystalRollColor: { color: "string" },
  SelectArtifact: { card_id: "string" },
  DisbandUnitForReward: { unit_instance_id: "string", reward_unit_id: "string" },
};

function isActionFieldValid(value: unknown, kind: ActionFieldKind): boolean {
  switch (kind) {
    case "string":
      return typeof value === "string" && value.length > 0;
    case "number":
      return typeof value === "number" && Number.isFinite(value);
    case "boolean":
      return typeof value === "boolean";
    case "hex": {
      if (typeof value !== "object" || value === null || Array.isArray(value)) {
        return false;
      }
      const hex = value as Record<string, unknown>;
      return (
        typeof hex["q"] === "number" &&
        Number.isFinite(hex["q"]) &&
        typeof hex["r"] === "number" &&
        Number.isFinite(hex["r"])
      );
    }
    case "string_or_null":
      return value === null || (typeof value === "string" && value.length > 0);
    case "number_or_null":
      return value === null || (typeof value === "number" && Number.isFinite(value));
    case "boolean_or_null":
      return value === null || typeof value === "boolean";
    case "array":
      return Array.isArray(value);
    case "object":
      return typeof value === "object" && value !== null && !Array.isArray(value);
  }
}

export function isValidReplayLegalAction(entry: unknown): entry is LegalAction {
  if (!isWireLegalAction(entry)) {
    return false;
  }
  if (typeof entry === "string") {
    return UNIT_LEGAL_ACTION_VARIANTS.has(entry);
  }
  const [variant] = Object.keys(entry);
  if (!variant || !Object.hasOwn(STRUCT_LEGAL_ACTION_SCHEMAS, variant)) {
    return false;
  }
  const schema = STRUCT_LEGAL_ACTION_SCHEMAS[variant]!;
  const payload = (entry as Record<string, unknown>)[variant] as Record<string, unknown>;
  for (const [field, kind] of Object.entries(schema)) {
    if (!isActionFieldValid(payload[field], kind)) {
      return false;
    }
  }
  return true;
}

const STATE_UPDATE_MESSAGE_TYPE = "state_update" as const;

export function resolveArtifactActionFormat(artifact: ArtifactData): ReplayActionFormat {
  if (artifact.action_format === REPLAY_ACTION_FORMAT_LEGAL_ACTION) {
    return REPLAY_ACTION_FORMAT_LEGAL_ACTION;
  }
  if (artifact.action_format === REPLAY_ACTION_FORMAT_DEBUG_STRING) {
    return REPLAY_ACTION_FORMAT_DEBUG_STRING;
  }
  for (const entry of artifact.messageLog) {
    if (
      entry.message_type === STATE_UPDATE_MESSAGE_TYPE &&
      (entry.payload?.legal_actions !== undefined || entry.payload?.chosen_action !== undefined)
    ) {
      return REPLAY_ACTION_FORMAT_DEBUG_STRING;
    }
  }
  return REPLAY_ACTION_FORMAT_NONE;
}

function extractFrames(
  artifact: ArtifactData,
  playerId: string,
  actionFormat: ReplayActionFormat
): ReplayFrame[] {
  const frames: ReplayFrame[] = [];
  for (const entry of artifact.messageLog) {
    if (
      entry.player_id === playerId &&
      entry.message_type === STATE_UPDATE_MESSAGE_TYPE &&
      entry.payload?.state
    ) {
      const rawEvents = Array.isArray(entry.payload.events)
        ? entry.payload.events
        : [];
      const chosenActionIndex =
        typeof entry.payload.chosen_action_index === "number" &&
        Number.isSafeInteger(entry.payload.chosen_action_index) &&
        entry.payload.chosen_action_index >= 0
          ? entry.payload.chosen_action_index
          : null;

      let legalActions: LegalAction[] = [];
      let displayLegalActions: readonly string[] = [];
      let chosenLegalAction: LegalAction | null = null;
      let chosenActionDisplay: string | null = null;

      if (actionFormat === REPLAY_ACTION_FORMAT_LEGAL_ACTION) {
        const rawLegalActions: readonly unknown[] = Array.isArray(entry.payload.legal_actions)
          ? entry.payload.legal_actions
          : [];
        legalActions = rawLegalActions.filter(isValidReplayLegalAction);
        const rawChosen: unknown = entry.payload.chosen_action;
        if (isValidReplayLegalAction(rawChosen)) {
          chosenLegalAction = rawChosen;
          chosenActionDisplay = describeDebugLegalAction(rawChosen).label;
        }
      } else {
        const rawLegalActions: readonly unknown[] = Array.isArray(entry.payload.legal_actions)
          ? entry.payload.legal_actions
          : [];
        displayLegalActions = rawLegalActions.filter(
          (item): item is string => typeof item === "string"
        );
        const rawChosen: unknown = entry.payload.chosen_action;
        chosenActionDisplay = typeof rawChosen === "string" ? rawChosen : null;
      }

      frames.push({
        state: entry.payload.state,
        events: rawEvents.filter(
          (event): event is RustEvent =>
            isRustEvent(event) && isValidReplayEventPayload(event)
        ),
        legalActions,
        displayLegalActions,
        chosenActionDisplay,
        chosenLegalAction,
        chosenActionIndex,
        policyInfo: entry.policy_info,
      });
    }
  }
  return frames;
}

/** Get unique player IDs from the artifact message log */
export function getPlayerIds(artifact: ArtifactData): string[] {
  const ids = new Set<string>();
  for (const entry of artifact.messageLog) {
    if (entry.message_type === "state_update" && entry.payload?.state) {
      ids.add(entry.player_id);
    }
  }
  return [...ids];
}

/** Basic structural validation of artifact JSON */
export function isValidArtifact(data: unknown): data is ArtifactData {
  if (typeof data !== "object" || data === null) return false;
  const obj = data as Record<string, unknown>;
  return (
    typeof obj["run"] === "object" &&
    obj["run"] !== null &&
    Array.isArray(obj["messageLog"])
  );
}

export const REPLAY_ERROR_INVALID_STRUCTURE = "invalid_structure" as const;
export const REPLAY_ERROR_LIGHTWEIGHT_FORMAT = "lightweight_replay" as const;
export const REPLAY_ERROR_NO_FRAMES = "no_frames" as const;
export const REPLAY_ERROR_LEGACY_EVENTS = "legacy_events" as const;

export type ReplayArtifactErrorCode =
  | typeof REPLAY_ERROR_INVALID_STRUCTURE
  | typeof REPLAY_ERROR_LIGHTWEIGHT_FORMAT
  | typeof REPLAY_ERROR_NO_FRAMES
  | typeof REPLAY_ERROR_LEGACY_EVENTS;

export type ReplayArtifactValidationResult =
  | {
      readonly ok: true;
      readonly artifact: ArtifactData;
      readonly playerIds: readonly string[];
    }
  | {
      readonly ok: false;
      readonly code: ReplayArtifactErrorCode;
      readonly message: string;
    };

function isValidReplayPlayer(player: unknown): boolean {
  if (typeof player !== "object" || player === null) {
    return false;
  }
  const rec = player as { id?: unknown; hero?: unknown };
  return typeof rec.id === "string" && typeof rec.hero === "string";
}

type FieldPair = readonly [snakeCase: string, camelCase?: string];

const KNOWN_EVENT_STRING_FIELDS: Record<string, readonly FieldPair[]> = {
  gameStarted: [["hero"]],
  turnStarted: [["player_id", "playerId"], ["time_of_day", "timeOfDay"]],
  turnEnded: [["player_id", "playerId"]],
  gameEnded: [["reason"]],
  tacticSelected: [["player_id", "playerId"], ["tactic_id", "tacticId"]],
  cardPlayed: [
    ["player_id", "playerId"],
    ["card_id", "cardId"],
    ["effect_description", "effectDescription"],
    ["mana_color", "manaColor"],
  ],
  cardGained: [["player_id", "playerId"], ["card_id", "cardId"]],
  playerMoved: [["player_id", "playerId"]],
  tileExplored: [["player_id", "playerId"], ["direction"], ["tile_id", "tileId"]],
  combatStarted: [["player_id", "playerId"]],
  combatEnded: [["player_id", "playerId"]],
  combatPhaseChanged: [["phase"], ["summary"]],
  combatPhaseEnded: [["player_id", "playerId"], ["phase"], ["summary"]],
  blockDeclared: [["player_id", "playerId"], ["enemy_id", "enemyId"]],
  attackResolved: [["player_id", "playerId"], ["attack_type", "attackType"]],
  damageAssigned: [
    ["player_id", "playerId"],
    ["enemy_id", "enemyId"],
    ["target_unit_id", "targetUnitId"],
  ],
  enemyDefeated: [["player_id", "playerId"], ["enemy_id", "enemyId"]],
  siteEntered: [["player_id", "playerId"], ["site_type", "siteType"]],
  siteInteractionStarted: [["player_id", "playerId"], ["site_type", "siteType"]],
  siteInteractionCompleted: [
    ["player_id", "playerId"],
    ["site_type", "siteType"],
    ["interaction"],
    ["card_id", "cardId"],
  ],
  siteConquered: [["player_id", "playerId"], ["site_type", "siteType"]],
  rewardSelected: [["player_id", "playerId"], ["card_id", "cardId"]],
  choiceResolved: [
    ["player_id", "playerId"],
    ["card_id", "cardId"],
    ["skill_id", "skillId"],
    ["chosen_description", "chosenDescription"],
  ],
  fameGained: [["player_id", "playerId"]],
  levelUp: [["player_id", "playerId"]],
  skillGained: [["player_id", "playerId"], ["skill_id", "skillId"]],
  reputationChanged: [["player_id", "playerId"]],
  woundTaken: [["player_id", "playerId"]],
  unitRecruited: [["player_id", "playerId"], ["unit_id", "unitId"]],
  unitActivated: [
    ["player_id", "playerId"],
    ["unit_id", "unitId"],
    ["effect_description", "effectDescription"],
  ],
  unitWounded: [["player_id", "playerId"], ["unit_id", "unitId"]],
  unitDestroyed: [["player_id", "playerId"], ["unit_id", "unitId"]],
  crystalGained: [["player_id", "playerId"], ["color"]],
  rested: [["player_id", "playerId"]],
  restCompleted: [["player_id", "playerId"]],
  skillUsed: [
    ["player_id", "playerId"],
    ["skill_id", "skillId"],
    ["effect_description", "effectDescription"],
  ],
  interactiveSkillReturned: [["player_id", "playerId"], ["skill_id", "skillId"]],
  subsetSelectionStarted: [["player_id", "playerId"], ["kind"]],
  subsetSelectionConfirmed: [["player_id", "playerId"], ["kind"]],
  actionTaken: [["player_id", "playerId"], ["action_type", "actionType"], ["detail"]],
  undone: [["player_id", "playerId"]],
};

function isOptionalString(value: unknown): boolean {
  return value === undefined || typeof value === "string";
}

function isValidStringArrayOrUndefined(value: unknown): boolean {
  return (
    value === undefined ||
    (Array.isArray(value) && value.every((item) => typeof item === "string"))
  );
}

function isValidReplayEventPayload(event: RustEvent): boolean {
  if (!isOptionalString(event["player_id"]) || !isOptionalString(event["playerId"])) {
    return false;
  }

  const stringFields = Object.hasOwn(KNOWN_EVENT_STRING_FIELDS, event.type)
    ? KNOWN_EVENT_STRING_FIELDS[event.type]
    : undefined;
  if (!stringFields) {
    return true;
  }

  for (const [snake, camel] of stringFields) {
    if (!isOptionalString(event[snake])) {
      return false;
    }
    if (camel && !isOptionalString(event[camel])) {
      return false;
    }
  }

  if (event.type === "cardPlayed") {
    const mode = event["mode"];
    if (mode !== undefined) {
      const validModeString = typeof mode === "string";
      const validSidewaysObject =
        typeof mode === "object" &&
        mode !== null &&
        typeof (mode as { sideways?: unknown }).sideways === "string";
      if (!validModeString && !validSidewaysObject) {
        return false;
      }
    }
  }

  if (event.type === "combatStarted" || event.type === "attackResolved") {
    if (
      !isValidStringArrayOrUndefined(event["enemy_ids"]) ||
      !isValidStringArrayOrUndefined(event["enemyIds"])
    ) {
      return false;
    }
  }

  return true;
}

/**
 * Validate a parsed replay JSON artifact at the load boundary.
 * Accepts only Rust-engine replay artifacts (with `run`, `messageLog`, and Rust events)
 * and fails explicitly for lightweight eval replays or legacy TS-engine event formats.
 */
export function validateReplayArtifact(data: unknown): ReplayArtifactValidationResult {
  if (typeof data === "object" && data !== null) {
    const obj = data as Record<string, unknown>;
    if (Array.isArray(obj["actions"]) && !Array.isArray(obj["messageLog"])) {
      return {
        ok: false,
        code: REPLAY_ERROR_LIGHTWEIGHT_FORMAT,
        message:
          "Lightweight replay files are not directly playable. Convert first with: mk-cli --replay <file> --to-artifact <output.json>",
      };
    }
  }

  if (!isValidArtifact(data)) {
    return {
      ok: false,
      code: REPLAY_ERROR_INVALID_STRUCTURE,
      message: "Invalid artifact format: missing 'run' or 'messageLog' fields.",
    };
  }

  const rawArtifact = data as unknown as Record<string, unknown>;
  const rawVersion = rawArtifact["artifact_version"];
  if (
    rawVersion !== undefined &&
    rawVersion !== REPLAY_ARTIFACT_VERSION_LEGACY &&
    rawVersion !== REPLAY_ARTIFACT_VERSION_CURRENT
  ) {
    return {
      ok: false,
      code: REPLAY_ERROR_INVALID_STRUCTURE,
      message: `Unsupported artifact_version: ${String(rawVersion)}.`,
    };
  }

  const rawActionFormat = rawArtifact["action_format"];
  if (
    rawActionFormat !== undefined &&
    rawActionFormat !== REPLAY_ACTION_FORMAT_LEGAL_ACTION &&
    rawActionFormat !== REPLAY_ACTION_FORMAT_DEBUG_STRING
  ) {
    return {
      ok: false,
      code: REPLAY_ERROR_INVALID_STRUCTURE,
      message: `Unsupported artifact action_format: ${String(rawActionFormat)}.`,
    };
  }

  if (
    rawVersion === REPLAY_ARTIFACT_VERSION_CURRENT &&
    rawActionFormat !== REPLAY_ACTION_FORMAT_LEGAL_ACTION
  ) {
    return {
      ok: false,
      code: REPLAY_ERROR_INVALID_STRUCTURE,
      message: `artifact_version ${REPLAY_ARTIFACT_VERSION_CURRENT} requires action_format "${REPLAY_ACTION_FORMAT_LEGAL_ACTION}".`,
    };
  }

  if (
    rawVersion === REPLAY_ARTIFACT_VERSION_LEGACY &&
    rawActionFormat === REPLAY_ACTION_FORMAT_LEGAL_ACTION
  ) {
    return {
      ok: false,
      code: REPLAY_ERROR_INVALID_STRUCTURE,
      message: `artifact_version ${REPLAY_ARTIFACT_VERSION_LEGACY} does not support action_format "${REPLAY_ACTION_FORMAT_LEGAL_ACTION}".`,
    };
  }

  const playerIds = getPlayerIds(data);
  if (playerIds.length === 0) {
    return {
      ok: false,
      code: REPLAY_ERROR_NO_FRAMES,
      message: "No state_update frames found in this artifact.",
    };
  }

  for (const entry of data.messageLog) {
    if (entry.message_type !== STATE_UPDATE_MESSAGE_TYPE || !entry.payload?.state) {
      continue;
    }
    const state = entry.payload.state as unknown;
    const players =
      typeof state === "object" && state !== null
        ? (state as { players?: unknown }).players
        : undefined;
    if (!Array.isArray(players) || !players.every(isValidReplayPlayer)) {
      return {
        ok: false,
        code: REPLAY_ERROR_INVALID_STRUCTURE,
        message:
          "Invalid artifact format: state_update entry must include a valid 'players' array.",
      };
    }

    const rawLegalActions: unknown = entry.payload.legal_actions;
    const rawChosenAction: unknown = entry.payload.chosen_action;
    const rawChosenIndex: unknown = entry.payload.chosen_action_index;

    if (
      rawChosenIndex !== undefined &&
      (typeof rawChosenIndex !== "number" ||
        !Number.isSafeInteger(rawChosenIndex) ||
        rawChosenIndex < 0)
    ) {
      return {
        ok: false,
        code: REPLAY_ERROR_INVALID_STRUCTURE,
        message:
          "Invalid artifact format: chosen_action_index must be a non-negative integer.",
      };
    }

    if (rawActionFormat === REPLAY_ACTION_FORMAT_LEGAL_ACTION) {
      if (
        rawLegalActions !== undefined &&
        (!Array.isArray(rawLegalActions) || !rawLegalActions.every(isValidReplayLegalAction))
      ) {
        return {
          ok: false,
          code: REPLAY_ERROR_INVALID_STRUCTURE,
          message:
            "Invalid artifact format: action_format 'legal_action' requires wire LegalAction values in legal_actions.",
        };
      }
      if (rawChosenAction !== undefined && !isValidReplayLegalAction(rawChosenAction)) {
        return {
          ok: false,
          code: REPLAY_ERROR_INVALID_STRUCTURE,
          message:
            "Invalid artifact format: action_format 'legal_action' requires a wire LegalAction value in chosen_action.",
        };
      }
    } else {
      if (
        rawLegalActions !== undefined &&
        (!Array.isArray(rawLegalActions) ||
          !rawLegalActions.every((item) => typeof item === "string"))
      ) {
        return {
          ok: false,
          code: REPLAY_ERROR_INVALID_STRUCTURE,
          message:
            "Invalid artifact format: legacy debug-string replay legal_actions must be an array of strings.",
        };
      }
      if (rawChosenAction !== undefined && typeof rawChosenAction !== "string") {
        return {
          ok: false,
          code: REPLAY_ERROR_INVALID_STRUCTURE,
          message:
            "Invalid artifact format: legacy debug-string replay chosen_action must be a string.",
        };
      }
    }

    const events = entry.payload.events;
    if (events === undefined) {
      continue;
    }
    if (!Array.isArray(events)) {
      return {
        ok: false,
        code: REPLAY_ERROR_LEGACY_EVENTS,
        message:
          "Unsupported legacy TypeScript-engine replay format. Only Rust-engine replay artifacts are supported.",
      };
    }
    for (const event of events) {
      if (!isRustEvent(event)) {
        return {
          ok: false,
          code: REPLAY_ERROR_LEGACY_EVENTS,
          message:
            "Unsupported legacy TypeScript-engine replay format. Only Rust-engine replay artifacts are supported.",
        };
      }
      if (!isValidReplayEventPayload(event)) {
        return {
          ok: false,
          code: REPLAY_ERROR_INVALID_STRUCTURE,
          message:
            "Invalid artifact format: state_update event contains malformed payload fields.",
        };
      }
    }
  }

  return {
    ok: true,
    artifact: data,
    playerIds,
  };
}

// ---------------------------------------------------------------------------
// ReplayProvider
// ---------------------------------------------------------------------------

const SPEED_OPTIONS = [0.5, 1, 2, 4, 8] as const;
const BASE_INTERVAL_MS = 1000;

// No-op functions for the GameContext
const NOOP_SEND_ACTION = () => {};
const NOOP_CLEAR_LOG = () => {};

interface ReplayProviderProps {
  artifact: ArtifactData;
  playerId: string;
  artifactName?: string;
  children: ReactNode;
}

export { SPEED_OPTIONS };

export function ReplayProvider({ artifact, playerId, artifactName, children }: ReplayProviderProps) {
  const actionFormat = useMemo(
    () => resolveArtifactActionFormat(artifact),
    [artifact]
  );

  const frames = useMemo(
    () => extractFrames(artifact, playerId, actionFormat),
    [artifact, playerId, actionFormat]
  );

  const [frameIndex, setFrameIndex] = useState(0);
  const [isPlaying, setIsPlaying] = useState(false);
  const [speed, setSpeed] = useState(1);

  const frameIndexRef = useRef(frameIndex);
  useEffect(() => {
    frameIndexRef.current = frameIndex;
  }, [frameIndex]);

  const speedRef = useRef(speed);
  useEffect(() => {
    speedRef.current = speed;
  }, [speed]);

  const maxIndex = frames.length - 1;

  // Navigation callbacks (always defined, even if frames is empty)
  const goToFrame = useCallback(
    (index: number) => {
      setFrameIndex(Math.max(0, Math.min(index, maxIndex)));
    },
    [maxIndex]
  );

  const stepForward = useCallback(() => {
    setFrameIndex((prev) => Math.min(prev + 1, maxIndex));
  }, [maxIndex]);

  const stepBack = useCallback(() => {
    setFrameIndex((prev) => Math.max(prev - 1, 0));
  }, []);

  const togglePlay = useCallback(() => {
    setIsPlaying((prev) => !prev);
  }, []);

  const handleSetSpeed = useCallback((newSpeed: number) => {
    setSpeed(newSpeed);
  }, []);

  // Auto-advance timer
  useEffect(() => {
    if (!isPlaying || frames.length === 0) return;

    const intervalId = setInterval(() => {
      if (frameIndexRef.current >= maxIndex) {
        setIsPlaying(false);
        return;
      }
      setFrameIndex((prev) => prev + 1);
    }, BASE_INTERVAL_MS / speedRef.current);

    return () => clearInterval(intervalId);
  }, [isPlaying, speed, frames.length, maxIndex]);

  // Build GameContext value from current frame
  const currentFrame = frames.length > 0 ? frames[frameIndex] : undefined;
  const currentState = currentFrame?.state ?? null;
  const frameLegalActions = currentFrame?.legalActions;
  const currentLegalActions = useMemo(
    () => frameLegalActions ?? [],
    [frameLegalActions]
  );

  // Log current frame to console for debugging (inspect in DevTools)
  useEffect(() => {
    if (frames.length === 0 || !frames[frameIndex]) return;
    const frame = frames[frameIndex]!;
    const player = frame.state.players?.[0];
    const eventTypes = frame.events.map((e) => e.type).join(", ");
    const chosenAction = frame.chosenActionDisplay;
    const header = chosenAction
      ? `[Replay] Frame ${frameIndex}/${frames.length - 1} → ${chosenAction}`
      : `[Replay] Frame ${frameIndex}/${frames.length - 1}`;
    console.groupCollapsed(header, eventTypes);
    console.log("State:", frame.state);
    console.log("Events:", frame.events);
    if (player) {
      console.log("Player:", {
        position: player.position,
        fame: player.fame,
        level: player.level,
        reputation: player.reputation,
        hand: player.hand,
        playArea: player.playArea,
        units: player.units,
        crystals: player.crystals,
        manaTokens: player.manaTokens,
        movePoints: player.movePoints,
        influencePoints: player.influencePoints,
        pending: player.pending,
      });
    }
    if (frame.state.combat) {
      console.log("Combat:", frame.state.combat);
    }
    if (frame.legalActions.length > 0) {
      console.log(
        `Legal Actions (${frame.legalActions.length}, chose #${frame.chosenActionIndex}):`,
        frame.legalActions
      );
    } else if (frame.displayLegalActions.length > 0) {
      console.log(
        `Display-only Replay Actions (${frame.displayLegalActions.length}, chose #${frame.chosenActionIndex}):`,
        frame.displayLegalActions
      );
    }
    console.groupEnd();
  }, [frameIndex, frames]);

  // Accumulate all events from frame 0 through current frame for the activity feed
  const accumulatedEvents: readonly RustEvent[] = useMemo(() => {
    if (frames.length === 0) return [];
    const all: RustEvent[] = [];
    for (let i = 0; i <= frameIndex; i++) {
      all.push(...frames[i]!.events);
    }
    return all;
  }, [frames, frameIndex]);

  const replayActionLog: ActionLogEntry[] = useMemo(() => {
    if (frames.length === 0) return [];
    const entries: ActionLogEntry[] = [];
    for (let i = 0; i <= frameIndex; i++) {
      const frame = frames[i]!;
      if (frame.events.length > 0) {
        entries.push({
          id: i + 1,
          timestamp: new Date(0),
          type: ACTION_LOG_TYPE_EVENTS,
          data: frame.events,
        });
      }
    }
    return capActionLogEntries(entries);
  }, [frames, frameIndex]);

  const replaySeed =
    typeof artifact.run.seed === "number" && Number.isFinite(artifact.run.seed)
      ? artifact.run.seed
      : deriveSeedFromEvents(accumulatedEvents, false);

  const gameValue: GameContextValue = useMemo(
    () => ({
      state: currentState,
      events: accumulatedEvents,
      sendAction: NOOP_SEND_ACTION,
      myPlayerId: playerId,
      actionLog: replayActionLog,
      clearActionLog: NOOP_CLEAR_LOG,
      isActionLogEnabled: true,
      setActionLogEnabled: NOOP_CLEAR_LOG,
      legalActions: currentLegalActions,
      epoch: 0,
      sessionMode: SESSION_MODE_REPLAY,
      connectionStatus: null,
      seed: replaySeed,
    }),
    [currentState, accumulatedEvents, playerId, replayActionLog, currentLegalActions, replaySeed]
  );

  // Build ReplayContext value
  const currentPolicyInfo = currentFrame?.policyInfo ?? null;
  const currentDisplayLegalActions = currentFrame?.displayLegalActions;
  const displayLegalActions = useMemo(
    () => currentDisplayLegalActions ?? [],
    [currentDisplayLegalActions]
  );
  const chosenActionDisplay = currentFrame?.chosenActionDisplay ?? null;
  const chosenLegalAction = currentFrame?.chosenLegalAction ?? null;
  const chosenActionIndex = currentFrame?.chosenActionIndex ?? null;

  const replayValue: ReplayContextValue = useMemo(
    () => ({
      frameIndex,
      totalFrames: frames.length,
      isPlaying,
      speed,
      runMetadata: {
        seed: artifact.run.seed,
        outcome: artifact.run.outcome,
        steps: artifact.run.steps,
        reason: artifact.run.reason,
      },
      artifactName,
      actionFormat,
      displayLegalActions,
      chosenActionDisplay,
      chosenLegalAction,
      chosenActionIndex,
      currentPolicyInfo,
      goToFrame,
      stepForward,
      stepBack,
      togglePlay,
      setSpeed: handleSetSpeed,
    }),
    [
      frameIndex,
      frames.length,
      isPlaying,
      speed,
      artifact.run,
      artifactName,
      actionFormat,
      displayLegalActions,
      chosenActionDisplay,
      chosenLegalAction,
      chosenActionIndex,
      currentPolicyInfo,
      goToFrame,
      stepForward,
      stepBack,
      togglePlay,
      handleSetSpeed,
    ]
  );

  // Error: no frames found (after all hooks)
  if (frames.length === 0) {
    return (
      <div className="loading-screen error">
        <p>No replay frames found</p>
        <p className="error-message">
          No state_update messages found for player &ldquo;{playerId}&rdquo; in
          this artifact.
        </p>
      </div>
    );
  }

  return (
    <ReplayContext.Provider value={replayValue}>
      <GameContext.Provider value={gameValue}>{children}</GameContext.Provider>
    </ReplayContext.Provider>
  );
}
