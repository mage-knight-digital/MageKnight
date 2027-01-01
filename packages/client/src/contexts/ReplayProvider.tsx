import {
  useState,
  useCallback,
  useEffect,
  useRef,
  useMemo,
  type ReactNode,
} from "react";
import { isRustEvent, type RustEvent } from "@mage-knight/shared";
import {
  ACTION_LOG_TYPE_EVENTS,
  GameContext,
  capActionLogEntries,
  deriveSeedFromEvents,
  type ActionLogEntry,
  type GameContextValue,
} from "./GameContext";
import {
  RUST_EVENT_DARKNESS_CHECK,
  SESSION_MODE_REPLAY,
  isWireLegalAction,
  type ClientGameState,
  type LegalAction,
} from "../rust";
import {
  isActionToken,
  isClientMap,
  isClientOffers,
  isCombatCooperativeFields,
  isCooperativeAssaultState,
  isCooperativeProposal,
} from "../rust/decodeServerMessage";
import { formatAction } from "../utils/formatAction";
import { ReplayContext, type ReplayContextValue } from "./ReplayContext";

export const REPLAY_ARTIFACT_VERSION = 2 as const;

const EMPTY_LEGAL_ACTIONS: LegalAction[] = [];
const LEGACY_DEBUG_ACTION_PATTERN = /^[A-Z][A-Za-z0-9]*\s*[{(]/;

// ---------------------------------------------------------------------------
// Artifact types (matches Python SDK reporting.py)
// ---------------------------------------------------------------------------

interface ArtifactRunMetadata {
  seed: number;
  outcome: string;
  steps: number;
  reason?: string;
}

export interface PolicyActionEntry {
  action: LegalAction;
  prob: number;
  logit: number;
}

export interface PolicyInfo {
  chosen_index: number;
  chosen_action: LegalAction;
  entropy: number;
  actions: PolicyActionEntry[];
}

interface ArtifactMessageLogEntry {
  player_id: string;
  message_type: string;
  payload: {
    events?: unknown[];
    state?: ClientGameState;
    legal_actions?: LegalAction[];
    chosen_action?: LegalAction;
    chosen_action_index?: number;
  };
  policy_info?: PolicyInfo;
}

export interface ArtifactData {
  artifact_version: number;
  run: ArtifactRunMetadata;
  actionTrace?: unknown[];
  messageLog: ArtifactMessageLogEntry[];
}

// ---------------------------------------------------------------------------
// Frame extraction
// ---------------------------------------------------------------------------

interface ReplayFrame {
  state: ClientGameState;
  events: readonly RustEvent[];
  legalActions: readonly LegalAction[];
  chosenAction: LegalAction | null;
  chosenActionIndex: number | null;
  policyInfo?: PolicyInfo;
}

function normalizeReplayState(state: ClientGameState): ClientGameState {
  const tiles = state.map?.tiles;
  if (!Array.isArray(tiles)) return state;
  // Pre-#88 Rust replay artifacts omit `rotation` on tiles; normalize at the JSON boundary
  // so downstream renderers and signature checks always see `ClientTilePlacement.rotation: number`.
  const needsNormalization = tiles.some(
    (tile) => typeof tile.rotation !== "number" || !Number.isFinite(tile.rotation)
  );
  if (!needsNormalization) return state;
  return {
    ...state,
    map: {
      ...state.map,
      tiles: tiles.map((tile) => ({
        ...tile,
        rotation:
          typeof tile.rotation === "number" && Number.isFinite(tile.rotation)
            ? tile.rotation
            : 0,
      })),
    },
  };
}

function extractFrames(artifact: ArtifactData, playerId: string): ReplayFrame[] {
  const frames: ReplayFrame[] = [];
  for (const entry of artifact.messageLog) {
    if (
      entry.player_id === playerId &&
      entry.message_type === "state_update" &&
      entry.payload?.state
    ) {
      const rawEvents = Array.isArray(entry.payload.events)
        ? entry.payload.events
        : [];
      frames.push({
        state: normalizeReplayState(entry.payload.state),
        events: rawEvents.filter(
          (event): event is RustEvent =>
            isRustEvent(event) && isValidReplayEventPayload(event)
        ),
        legalActions: entry.payload.legal_actions ?? EMPTY_LEGAL_ACTIONS,
        chosenAction: entry.payload.chosen_action ?? null,
        chosenActionIndex: entry.payload.chosen_action_index ?? null,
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
export const REPLAY_ERROR_UNSUPPORTED_VERSION = "unsupported_version" as const;

export type ReplayArtifactErrorCode =
  | typeof REPLAY_ERROR_INVALID_STRUCTURE
  | typeof REPLAY_ERROR_LIGHTWEIGHT_FORMAT
  | typeof REPLAY_ERROR_NO_FRAMES
  | typeof REPLAY_ERROR_LEGACY_EVENTS
  | typeof REPLAY_ERROR_UNSUPPORTED_VERSION;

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

function isFiniteNumber(value: unknown): value is number {
  return typeof value === "number" && Number.isFinite(value);
}

function isNonNegativeSafeInteger(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
}

function isLegacyDebugActionString(value: unknown): boolean {
  return typeof value === "string" && LEGACY_DEBUG_ACTION_PATTERN.test(value.trim());
}

function hasLegacyDebugActionInEntry(entry: ArtifactMessageLogEntry): boolean {
  const payload = entry.payload as Record<string, unknown>;
  if (isLegacyDebugActionString(payload["chosen_action"])) {
    return true;
  }
  const legalActions = payload["legal_actions"];
  if (Array.isArray(legalActions) && legalActions.some(isLegacyDebugActionString)) {
    return true;
  }
  const policyInfo = entry.policy_info as Record<string, unknown> | null | undefined;
  if (typeof policyInfo === "object" && policyInfo !== null && !Array.isArray(policyInfo)) {
    if (isLegacyDebugActionString(policyInfo["chosen_action"])) {
      return true;
    }
    const actions = policyInfo["actions"];
    if (
      Array.isArray(actions) &&
      actions.some(
        (item) =>
          typeof item === "object" &&
          item !== null &&
          isLegacyDebugActionString((item as Record<string, unknown>)["action"])
      )
    ) {
      return true;
    }
  }
  return false;
}

function isValidReplayAction(value: unknown): value is LegalAction {
  return isWireLegalAction(value) && isActionToken(value);
}

function isValidPolicyInfo(policyInfo: unknown): boolean {
  if (policyInfo === undefined || policyInfo === null) return true;
  if (typeof policyInfo !== "object" || Array.isArray(policyInfo)) return false;
  const rec = policyInfo as Record<string, unknown>;
  if (!isNonNegativeSafeInteger(rec["chosen_index"])) return false;
  if (!isValidReplayAction(rec["chosen_action"])) return false;
  if (!isFiniteNumber(rec["entropy"])) return false;
  const actions = rec["actions"];
  if (!Array.isArray(actions)) return false;
  return actions.every((entry) => {
    if (typeof entry !== "object" || entry === null || Array.isArray(entry)) return false;
    const item = entry as Record<string, unknown>;
    return (
      isValidReplayAction(item["action"]) &&
      isFiniteNumber(item["prob"]) &&
      isFiniteNumber(item["logit"])
    );
  });
}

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
  darknessCheck: [["die_1", "die1"], ["die_2", "die2"]],
  magicalSealRemoved: [["player_id", "playerId"], ["mana_color", "manaColor"]],
  interactiveCombatDieSelected: [
    ["overseer_id", "overseerId"],
    ["fighting_player_id", "fightingPlayerId"],
  ],
  interactiveCombatDieRevealed: [
    ["fighting_player_id", "fightingPlayerId"],
    ["phase"],
    ["revealed_color", "revealedColor"],
  ],
  gameEnded: [["reason"]],
  tacticSelected: [["player_id", "playerId"], ["tactic_id", "tacticId"]],
  cardPlayed: [
    ["player_id", "playerId"],
    ["card_id", "cardId"],
    ["effect_description", "effectDescription"],
    ["mana_color", "manaColor"],
  ],
  cardGained: [["player_id", "playerId"], ["card_id", "cardId"]],
  handRevealed: [["player_id", "playerId"]],
  playerMoved: [["player_id", "playerId"]],
  tileExplored: [["player_id", "playerId"], ["direction"], ["tile_id", "tileId"]],
  combatStarted: [["player_id", "playerId"]],
  combatEnded: [["player_id", "playerId"]],
  pvpCombatStarted: [
    ["aggressor_id", "aggressorId"],
    ["defender_id", "defenderId"],
  ],
  pvpAttendanceChosen: [["player_id", "playerId"], ["attendance"]],
  pvpAttackDeclared: [
    ["attacker_id", "attackerId"],
    ["blocker_id", "blockerId"],
    ["phase"],
  ],
  pvpAttackPassed: [["player_id", "playerId"], ["phase"]],
  pvpBlockResolved: [
    ["blocker_id", "blockerId"],
    ["attacker_id", "attackerId"],
    ["phase"],
  ],
  pvpPhaseChanged: [
    ["phase"],
    ["sub_phase", "subPhase"],
    ["active_player_id", "activePlayerId"],
  ],
  pvpDamageAssigned: [
    ["attacker_id", "attackerId"],
    ["blocker_id", "blockerId"],
    ["target_unit_id", "targetUnitId"],
  ],
  pvpArtifactStolen: [
    ["attacker_id", "attackerId"],
    ["blocker_id", "blockerId"],
    ["card_id", "cardId"],
    ["location"],
  ],
  pvpForcedRetreat: [
    ["attacker_id", "attackerId"],
    ["blocker_id", "blockerId"],
  ],
  pvpAttackCancelled: [
    ["attacker_id", "attackerId"],
    ["blocker_id", "blockerId"],
    ["phase"],
  ],
  pvpCombatEnded: [
    ["aggressor_id", "aggressorId"],
    ["defender_id", "defenderId"],
    ["outcome"],
    ["victor_id", "victorId"],
    ["loser_id", "loserId"],
  ],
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
  factionTokenDrawn: [["player_id", "playerId"], ["token_id", "tokenId"], ["faction"]],
  subsetSelectionStarted: [["player_id", "playerId"], ["kind"]],
  subsetSelectionConfirmed: [["player_id", "playerId"], ["kind"]],
  actionTaken: [["player_id", "playerId"], ["action_type", "actionType"], ["detail"]],
  undone: [["player_id", "playerId"]],
};

function isOptionalString(value: unknown): boolean {
  return value === undefined || typeof value === "string";
}

function isOptionalBoolean(value: unknown): boolean {
  return value === undefined || typeof value === "boolean";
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

  if (event.type === RUST_EVENT_DARKNESS_CHECK) {
    const snakeFallen = event["darkness_fallen"];
    const camelFallen = event["darknessFallen"];
    const hasOutcome = snakeFallen !== undefined || camelFallen !== undefined;
    if (!hasOutcome || !isOptionalBoolean(snakeFallen) || !isOptionalBoolean(camelFallen)) {
      return false;
    }
  }

  return true;
}

const UNSUPPORTED_VERSION_MESSAGE =
  "Unsupported replay artifact format (expected artifact_version: 2 with structured wire LegalAction JSON). Regenerate with: mk-cli --replay <file> --to-artifact <output.json>";

/**
 * Validate a parsed replay JSON artifact at the load boundary.
 * Accepts only `artifact_version: 2` Rust-engine replay artifacts with structured wire
 * `LegalAction` JSON and rejects legacy/lightweight/malformed artifacts explicitly.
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

  const playerIds = getPlayerIds(data);
  if (playerIds.length === 0) {
    return {
      ok: false,
      code: REPLAY_ERROR_NO_FRAMES,
      message: "No state_update frames found in this artifact.",
    };
  }

  // Check for legacy TS-engine events before the artifact_version gate so older TS replays
  // retain their explicit REPLAY_ERROR_LEGACY_EVENTS diagnostic.
  for (const entry of data.messageLog) {
    if (entry.message_type !== "state_update" || !entry.payload?.state) {
      continue;
    }
    const events = entry.payload.events;
    if (events === undefined) {
      continue;
    }
    if (!Array.isArray(events) || events.some((event) => !isRustEvent(event))) {
      return {
        ok: false,
        code: REPLAY_ERROR_LEGACY_EVENTS,
        message:
          "Unsupported legacy TypeScript-engine replay format. Only Rust-engine replay artifacts are supported.",
      };
    }
  }

  if ((data as { artifact_version?: unknown }).artifact_version !== REPLAY_ARTIFACT_VERSION) {
    return {
      ok: false,
      code: REPLAY_ERROR_UNSUPPORTED_VERSION,
      message: UNSUPPORTED_VERSION_MESSAGE,
    };
  }

  for (const entry of data.messageLog) {
    if (entry.message_type !== "state_update" || !entry.payload?.state) {
      continue;
    }
    if (hasLegacyDebugActionInEntry(entry)) {
      return {
        ok: false,
        code: REPLAY_ERROR_UNSUPPORTED_VERSION,
        message: UNSUPPORTED_VERSION_MESSAGE,
      };
    }
    const { players, map, offers, combat, pendingCooperativeAssault, cooperativeAssault } =
      entry.payload.state as {
        players?: unknown;
        map?: unknown;
        offers?: unknown;
        combat?: unknown;
        pendingCooperativeAssault?: unknown;
        cooperativeAssault?: unknown;
      };
    if (!Array.isArray(players) || !players.every(isValidReplayPlayer)) {
      return {
        ok: false,
        code: REPLAY_ERROR_INVALID_STRUCTURE,
        message:
          "Invalid artifact format: state_update entry must include a valid 'players' array.",
      };
    }
    if (!isClientMap(map)) {
      return {
        ok: false,
        code: REPLAY_ERROR_INVALID_STRUCTURE,
        message:
          "Invalid artifact format: state_update entry must include a valid 'map' (including 'ruinsToken' on every hex).",
      };
    }
    if (!isClientOffers(offers)) {
      return {
        ok: false,
        code: REPLAY_ERROR_INVALID_STRUCTURE,
        message:
          "Invalid artifact format: state_update entry must include valid 'offers' (including 'offers.monasteryAdvancedActions').",
      };
    }
    if (
      pendingCooperativeAssault !== undefined &&
      !isCooperativeProposal(pendingCooperativeAssault)
    ) {
      return {
        ok: false,
        code: REPLAY_ERROR_INVALID_STRUCTURE,
        message:
          "Invalid artifact format: state_update entry contains a malformed 'pendingCooperativeAssault'.",
      };
    }
    if (
      cooperativeAssault !== undefined &&
      !isCooperativeAssaultState(cooperativeAssault)
    ) {
      return {
        ok: false,
        code: REPLAY_ERROR_INVALID_STRUCTURE,
        message:
          "Invalid artifact format: state_update entry contains a malformed 'cooperativeAssault'.",
      };
    }
    if (
      combat !== undefined &&
      combat !== null &&
      !(
        typeof combat === "object" &&
        !Array.isArray(combat) &&
        isCombatCooperativeFields(combat as Record<string, unknown>)
      )
    ) {
      return {
        ok: false,
        code: REPLAY_ERROR_INVALID_STRUCTURE,
        message:
          "Invalid artifact format: state_update entry contains malformed cooperative fields on 'combat'.",
      };
    }
    const legalActions: unknown = entry.payload.legal_actions;
    if (
      legalActions !== undefined &&
      !(Array.isArray(legalActions) && legalActions.every(isValidReplayAction))
    ) {
      return {
        ok: false,
        code: REPLAY_ERROR_INVALID_STRUCTURE,
        message:
          "Invalid artifact format: state_update 'legal_actions' contains malformed actions.",
      };
    }
    const chosenAction: unknown = entry.payload.chosen_action;
    if (chosenAction !== undefined && !isValidReplayAction(chosenAction)) {
      return {
        ok: false,
        code: REPLAY_ERROR_INVALID_STRUCTURE,
        message:
          "Invalid artifact format: state_update 'chosen_action' is malformed.",
      };
    }
    const chosenActionIndex: unknown = entry.payload.chosen_action_index;
    if (chosenActionIndex !== undefined && !isNonNegativeSafeInteger(chosenActionIndex)) {
      return {
        ok: false,
        code: REPLAY_ERROR_INVALID_STRUCTURE,
        message:
          "Invalid artifact format: state_update 'chosen_action_index' must be a non-negative integer.",
      };
    }
    if (!isValidPolicyInfo(entry.policy_info)) {
      return {
        ok: false,
        code: REPLAY_ERROR_INVALID_STRUCTURE,
        message:
          "Invalid artifact format: state_update 'policy_info' is malformed.",
      };
    }
    const events = entry.payload.events;
    if (events === undefined) {
      continue;
    }
    for (const event of events) {
      if (!isValidReplayEventPayload(event as RustEvent)) {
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
  const frames = useMemo(
    () => extractFrames(artifact, playerId),
    [artifact, playerId]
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
  const currentLegalActions = currentFrame?.legalActions ?? EMPTY_LEGAL_ACTIONS;
  const currentChosenAction = currentFrame?.chosenAction ?? null;
  const currentChosenActionIndex = currentFrame?.chosenActionIndex ?? null;

  // Log current frame to console for debugging (inspect in DevTools)
  useEffect(() => {
    if (!currentFrame) return;
    const player = currentFrame.state.players?.[0];
    const eventTypes = currentFrame.events.map((e) => e.type).join(", ");
    const header =
      currentFrame.chosenAction !== null
        ? `[Replay] Frame ${frameIndex}/${frames.length - 1} → ${formatAction(currentFrame.chosenAction)}`
        : `[Replay] Frame ${frameIndex}/${frames.length - 1}`;
    console.groupCollapsed(header, eventTypes);
    console.log("State:", currentFrame.state);
    console.log("Events:", currentFrame.events);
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
    if (currentFrame.state.combat) {
      console.log("Combat:", currentFrame.state.combat);
    }
    if (currentFrame.legalActions.length > 0 || currentFrame.chosenActionIndex !== null) {
      console.log(
        `Legal Actions (${currentFrame.legalActions.length}, chose #${currentFrame.chosenActionIndex}):`,
        currentFrame.legalActions
      );
    }
    console.groupEnd();
  }, [frameIndex, frames.length, currentFrame]);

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
      legalActions: EMPTY_LEGAL_ACTIONS,
      epoch: 0,
      sessionMode: SESSION_MODE_REPLAY,
      connectionStatus: null,
      seed: replaySeed,
      lastActionError: null,
    }),
    [currentState, accumulatedEvents, playerId, replayActionLog, replaySeed]
  );

  // Build ReplayContext value
  const currentPolicyInfo = currentFrame?.policyInfo ?? null;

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
      currentLegalActions,
      currentChosenAction,
      currentChosenActionIndex,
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
      currentLegalActions,
      currentChosenAction,
      currentChosenActionIndex,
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
