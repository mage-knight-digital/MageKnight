import {
  ACHIEVEMENT_GREATEST_ADVENTURER,
  ACHIEVEMENT_GREATEST_BEATING,
  ACHIEVEMENT_GREATEST_CONQUEROR,
  ACHIEVEMENT_GREATEST_KNOWLEDGE,
  ACHIEVEMENT_GREATEST_LEADER,
  ACHIEVEMENT_GREATEST_LOOT,
  ACHIEVEMENT_MODE_COMPETITIVE,
  ACHIEVEMENT_MODE_COOP_BEST_ONLY,
  ACHIEVEMENT_MODE_COOP_LOWEST_ONLY,
  ACHIEVEMENT_MODE_SOLO,
  ALL_ACHIEVEMENT_CATEGORIES,
  ALL_SCORING_MODULE_TYPES,
  BASE_SCORE_INDIVIDUAL_FAME,
  BASE_SCORE_LOWEST_FAME,
  BASE_SCORE_NONE,
  BASE_SCORE_VICTORY_POINTS,
  DAY_NIGHT_MODE_ALL_DAY,
  DAY_NIGHT_MODE_ALL_NIGHT,
  DAY_NIGHT_MODE_CUSTOM,
  DAY_NIGHT_MODE_DARKNESS_IS_COMING,
  DAY_NIGHT_MODE_NIGHT_ARRIVAL,
  DAY_NIGHT_MODE_STANDARD,
  ENEMY_MUMMY,
  GAME_LAUNCH_MODE_HOTSEAT,
  GAME_LAUNCH_MODE_SOLO,
  GAME_SEAT_CONTROLLER_LOCAL,
  HERO_ARYTHEA,
  HERO_TOVAK,
  MANA_SOURCE_CRYSTAL,
  MANA_SOURCE_DIE,
  MANA_SOURCE_TOKEN,
  MAP_SHAPE_OPEN3,
  MAP_SHAPE_OPEN4,
  type ManaSourceType as SharedManaSourceType,
  PLAY_SIDEWAYS_AS_ATTACK,
  PLAY_SIDEWAYS_AS_BLOCK,
  PLAY_SIDEWAYS_AS_INFLUENCE,
  PLAY_SIDEWAYS_AS_MOVE,
  RAMPAGE_VARIANT_MORE_RAMPAGE,
  RAMPAGE_VARIANT_NONE,
  RAMPAGE_VARIANT_RAMPAGE,
  ROUND_PHASE_TACTICS_SELECTION,
  SCENARIO_FIRST_RECONNAISSANCE,
  SCENARIO_FULL_CONQUEST_2P,
  SCENARIO_FULL_COOPERATION_2P,
  SCENARIO_SOLO_CONQUEST,
  SCORING_MODULE_CITY_CONQUEST,
  SCORING_MODULE_FACTION,
  SCORING_MODULE_MINE,
  SCORING_MODULE_OBJECTIVE_COMPLETION,
  SCORING_MODULE_RELIC,
  SCORING_MODULE_TIME_EFFICIENCY,
  SCORING_MODULE_VICTORY_POINTS,
  SCORING_MODULE_VOLKARE,
  type SidewaysAs as SharedSidewaysAs,
  TACTIC_RETHINK,
  TIME_OF_DAY_DAY,
  TIME_OF_DAY_NIGHT,
  expandDayNightSequencePreview,
  type DayNightMode,
} from "@mage-knight/shared";
import { expect, mock, test } from "bun:test";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import type {
  AchievementCategory,
  AchievementMode,
  BaseScoreMode,
  CardId,
  ClientGameState,
  ClientMessage,
  ClientOffers,
  CreateGameRequest,
  DayNightSequence,
  Element,
  FinalScoreResult,
  LobbyState,
  ManaSourceType,
  ScoringModuleType,
  SidewaysAs,
  TimeOfDay,
} from "../generated";
import {
  RustGameConnection,
  type RustGameConnectionOptions,
} from "../RustGameConnection";
import { isActionToken } from "../decodeServerMessage";
import { findAction, hasAction } from "../legalActionUtils";
import {
  ERR_DEBUG_UNAVAILABLE,
  ERR_GAME_NOT_FOUND,
  ERR_INVALID_MAP_CONFIG,
  ERR_INVALID_PAYLOAD,
  ERR_PROTOCOL_MISMATCH,
  LOBBY_STATUS_LOBBY,
  PROTOCOL_MISMATCH_MESSAGE,
  PROTOCOL_VERSION_QUERY_PARAM,
  WS_CLOSE_POLICY_VIOLATION,
  formatOnlineError,
} from "../onlineRoomApi";
import {
  createCityHexState,
  createMinimalState,
  TEST_CARD_CRYSTAL_MASTERY,
  TEST_CARD_REFRESHING_WALK,
  TEST_RUINS_TOKEN_ALTAR_BLUE,
} from "../../../__tests__/helpers/clientStateFixtures";
import {
  MAX_CUSTOM_DAY_NIGHT_PATTERN_LEN,
  PROTOCOL_VERSION,
  RUST_EVENT_DARKNESS_CHECK,
  SERVER_MSG_HELLO,
  SERVER_MSG_LOBBY_UPDATE,
  SERVER_MSG_SESSION_JOINED,
  SERVER_MSG_STATE_UPDATE,
  SESSION_MODE_LOCAL,
  SESSION_MODE_ONLINE,
  actionData,
  actionType,
  type ClientFactionLeaderState,
  type Faction,
  type LegalAction,
  type LiveSessionMode,
} from "../types";
import { installFakeWebSocket } from "../../../__tests__/helpers/fakeWebSocketHarness";
import { formatAction } from "../../utils/formatAction";

const STALE_EPOCH = "stale_epoch";
const SUBSET_CONFIRM = "SubsetConfirm";
const PAY_HEROES_ASSAULT_INFLUENCE = "PayHeroesAssaultInfluence" as const;
const BEGIN_PEACEFUL_MOMENT_HEALING = "BeginPeacefulMomentHealing" as const;
const APPLY_BLOCK_BOOST = "ApplyBlockBoost" as const;
const GENERATED_TYPES_INDEX = path.resolve(import.meta.dir, "../generated/index.ts");
const TYPESCRIPT_PACKAGE_DIR = path.dirname(
  fileURLToPath(import.meta.resolve("typescript/package.json"))
);
const TSC_BIN_PATH = path.join(TYPESCRIPT_PACKAGE_DIR, "bin", "tsc");

/**
 * Typecheck a TypeScript snippet against the generated wire declarations using the
 * client's strict TypeScript settings, without writing temporary files to the repo.
 */
function typecheckAgainstGeneratedWireTypes(sourceText: string): string[] {
  const tempDir = mkdtempSync(path.join(tmpdir(), "mk-wire-contract-"));
  try {
    const checkFile = path.join(tempDir, "check.ts");
    const tsconfigFile = path.join(tempDir, "tsconfig.json");
    writeFileSync(checkFile, sourceText);
    writeFileSync(
      tsconfigFile,
      JSON.stringify({
        compilerOptions: {
          target: "ES2022",
          module: "ESNext",
          moduleResolution: "bundler",
          strict: true,
          noEmit: true,
          skipLibCheck: true,
          allowImportingTsExtensions: true,
          types: [],
        },
        files: [checkFile],
      })
    );

    const result = Bun.spawnSync([process.execPath, TSC_BIN_PATH, "-p", tsconfigFile, "--pretty", "false"], {
      stdout: "pipe",
      stderr: "pipe",
    });

    if (result.exitCode === 0) {
      return [];
    }

    const output = `${result.stdout.toString()}\n${result.stderr.toString()}`.trim();
    const errorLines = output
      .split(/\r?\n/)
      .map((line) => line.trim())
      .filter((line) => /: error TS\d+:/.test(line));
    if (errorLines.length > 0) {
      return errorLines;
    }

    throw new Error(
      `tsc exited with status ${result.exitCode} without diagnostics:\n${output}`
    );
  } finally {
    rmSync(tempDir, { recursive: true, force: true });
  }
}

function openConnection(
  sessionMode?: LiveSessionMode,
  config?: {
    readonly autoHello?: boolean;
    readonly serverUrl?: string;
    readonly protocolHandshakeTimeoutMs?: number;
    readonly onClientMessage?: (msg: ClientMessage) => void;
  }
) {
  const wsHarness = installFakeWebSocket({
    autoHello: config?.autoHello ?? true,
    onClientMessage: config?.onClientMessage ? (msg) => config.onClientMessage?.(msg) : undefined,
  });
  const options = {
    serverUrl: config?.serverUrl ?? "ws://localhost/ws",
    sessionMode,
    protocolHandshakeTimeoutMs: config?.protocolHandshakeTimeoutMs,
    onGameUpdate: mock<RustGameConnectionOptions["onGameUpdate"]>(),
    onError: mock((_message: string, _code?: string) => {}),
    onStatusChange: mock(() => {}),
    onLocalSessionCreated: mock(() => {}),
    onLocalSessionLost: mock(() => {}),
    onSessionJoined: mock<NonNullable<RustGameConnectionOptions["onSessionJoined"]>>(),
    onLobbyUpdate: mock<NonNullable<RustGameConnectionOptions["onLobbyUpdate"]>>(),
    onGameStarted: mock(() => {}),
    onTerminalClose: mock(() => {}),
  };
  const connection = new RustGameConnection(options);
  try {
    connection.connect();
    wsHarness.sockets[0]!.open();
  } finally {
    wsHarness.restore();
  }
  return {
    connection,
    options,
    socket: wsHarness.sockets[0]!,
    sockets: wsHarness.sockets,
    sent: wsHarness.sentRawFrames,
    deliver: (data: unknown) => wsHarness.sockets[0]!.deliverRaw(data),
  };
}

type Assert<T extends true> = T;
type Equal<A, B> =
  (<T>() => T extends A ? 1 : 2) extends <T>() => T extends B ? 1 : 2 ? true : false;

// Compile-time bidirectional contract checks between generated Rust wire types
// and @mage-knight/shared runtime constants/types (via built dist/index.d.ts).
export type WireContractParityChecks = [
  Assert<Equal<Extract<LegalAction, "PayHeroesAssaultInfluence">, "PayHeroesAssaultInfluence">>,
  Assert<Equal<Extract<LegalAction, { PayHeroesAssaultInfluence: unknown }>, never>>,
  Assert<Equal<Extract<LegalAction, "BeginPeacefulMomentHealing">, "BeginPeacefulMomentHealing">>,
  Assert<
    Equal<
      Extract<LegalAction, { ApplyBlockBoost: unknown }>,
      { ApplyBlockBoost: { element: Element } }
    >
  >,
  Assert<Equal<ClientGameState["factionLeaders"], ClientFactionLeaderState[] | undefined>>,
  Assert<Equal<ClientFactionLeaderState["faction"], Faction>>,
  Assert<Equal<ClientGameState["winningPlayerId"], string | null>>,
  Assert<Equal<ClientGameState["finalScoreResult"], FinalScoreResult | undefined>>,
  Assert<Equal<ClientGameState["dayNightSequence"], DayNightSequence | undefined>>,
  Assert<Equal<ClientGameState["roundSchedule"], TimeOfDay[] | undefined>>,
  Assert<Equal<ClientGameState["darknessFallen"], boolean | undefined>>,
  Assert<Equal<ClientOffers["monasteryAdvancedActions"], CardId[]>>,
  Assert<Equal<LobbyState["dayNightSequence"], DayNightSequence | undefined>>,
  Assert<Equal<LobbyState["balancedDevelopment"], boolean | undefined>>,
  Assert<Equal<LobbyState["cityLevel"], number | undefined>>,
  Assert<Equal<CreateGameRequest["dayNightSequence"], DayNightSequence | null | undefined>>,
  Assert<Equal<CreateGameRequest["balancedDevelopment"], boolean | null | undefined>>,
  Assert<Equal<CreateGameRequest["cityLevel"], number | null | undefined>>,
  Assert<Equal<NonNullable<ClientGameState["map"]["hexes"][string]["site"]>["cityLevel"], number | undefined>>,
  Assert<Equal<DayNightMode, DayNightSequence["mode"]>>,
  Assert<
    Equal<
      | typeof BASE_SCORE_INDIVIDUAL_FAME
      | typeof BASE_SCORE_LOWEST_FAME
      | typeof BASE_SCORE_VICTORY_POINTS
      | typeof BASE_SCORE_NONE,
      BaseScoreMode
    >
  >,
  Assert<
    Equal<
      | typeof ACHIEVEMENT_MODE_COMPETITIVE
      | typeof ACHIEVEMENT_MODE_SOLO
      | typeof ACHIEVEMENT_MODE_COOP_BEST_ONLY
      | typeof ACHIEVEMENT_MODE_COOP_LOWEST_ONLY,
      AchievementMode
    >
  >,
  Assert<Equal<(typeof ALL_ACHIEVEMENT_CATEGORIES)[number], AchievementCategory>>,
  Assert<Equal<(typeof ALL_ACHIEVEMENT_CATEGORIES)["length"], 6>>,
  Assert<Equal<(typeof ALL_SCORING_MODULE_TYPES)[number], ScoringModuleType>>,
  Assert<Equal<(typeof ALL_SCORING_MODULE_TYPES)["length"], 8>>,
  Assert<Equal<SharedManaSourceType, ManaSourceType>>,
  Assert<
    Equal<
      | typeof MANA_SOURCE_DIE
      | typeof MANA_SOURCE_CRYSTAL
      | typeof MANA_SOURCE_TOKEN,
      ManaSourceType
    >
  >,
  Assert<Equal<SharedSidewaysAs, SidewaysAs>>,
  Assert<
    Equal<
      | typeof PLAY_SIDEWAYS_AS_MOVE
      | typeof PLAY_SIDEWAYS_AS_INFLUENCE
      | typeof PLAY_SIDEWAYS_AS_ATTACK
      | typeof PLAY_SIDEWAYS_AS_BLOCK,
      SidewaysAs
    >
  >,
];

test("generated wire types enforce drifted variants and optionality at compile time", () => {
  const importPath = GENERATED_TYPES_INDEX.replace(/\\/g, "/");

  const validDiagnostics = typecheckAgainstGeneratedWireTypes(`
    import type {
      ClientMessage,
      ClientOffers,
      CreateGameRequest,
      FinalScoreResult,
      GameEvent,
      JoinGameRequest,
      LegalAction,
      ManaSourceInfo,
      ServerMessage,
    } from "${importPath}";

    export const validActions: LegalAction[] = [
      "PayHeroesAssaultInfluence",
      "BeginPeacefulMomentHealing",
      { ApplyBlockBoost: { element: "fire" } },
    ];
    export const validErrors: ServerMessage[] = [
      { type: "error", message: "plain error" },
      { type: "error", message: "stale", errorCode: "stale_epoch" },
    ];
    export const validManaSources: ManaSourceInfo[] = [
      { type: "crystal", color: "red" },
      { type: "die", color: "blue", dieId: "die_0" },
    ];
    export const validEventWithOmittedOptionals: GameEvent = {
      type: "cardPlayed",
      player_id: "player_0",
      card_id: "march",
      mode: "basic",
    };
    export const validInboundRequests: [
      CreateGameRequest,
      CreateGameRequest,
      CreateGameRequest,
      CreateGameRequest,
      CreateGameRequest,
      CreateGameRequest,
      CreateGameRequest,
      JoinGameRequest,
      JoinGameRequest,
    ] = [
      { playerCount: 2 },
      { playerCount: 2, scenarioId: null, seed: null, heroId: null, dayNightSequence: null },
      { playerCount: 2, dayNightSequence: { mode: "custom", pattern: ["day", "night"] } },
      { playerCount: 2, dayNightSequence: { mode: "night_arrival", rerollInitialMana: true } },
      { playerCount: 2, dayNightSequence: { mode: "darkness_is_coming" } },
      { playerCount: 2, cityLevel: 9 },
      { playerCount: 2, cityLevel: null },
      {},
      { sessionToken: null },
    ];
    export const validInboundMessages: ClientMessage[] = [
      { type: "new_game" },
      { type: "new_game", hero: null, seed: null, dayNightSequence: null },
      { type: "new_game", hero: "arythea", dayNightSequence: { mode: "all_night" } },
      { type: "new_game", hero: "arythea", dayNightSequence: { mode: "night_arrival", rerollInitialMana: false } },
      { type: "new_game", hero: "arythea", dayNightSequence: { mode: "darkness_is_coming" } },
      { type: "dev_launch_fixture" },
      { type: "dev_launch_fixture", hero: "arythea", seed: 42, scenario: "exploration", dayNightSequence: null, balancedDevelopment: null, abandonSessionId: null, abandonSessionToken: null },
      { type: "dev_launch_fixture", launchMode: "hotseat", scenarioId: "full_cooperation_2p", dayNightSequence: { mode: "all_night" }, balancedDevelopment: true },
      { type: "create_room", playerCount: 2, dayNightSequence: { mode: "all_day" } },
      { type: "create_room", playerCount: 2, dayNightSequence: { mode: "darkness_is_coming" } },
      { type: "create_room", playerCount: 2, cityLevel: 11 },
      { type: "new_game", hero: "arythea", cityLevel: 1 },
      { type: "action", action: "PayHeroesAssaultInfluence", epoch: 0 },
      { type: "action", action: "Undo", epoch: 0 },
    ];
    export const validFinalScore: FinalScoreResult = {
      config: {
        baseScoreMode: "individual_fame",
        achievements: { enabled: true, mode: "competitive", overrides: {} },
        modules: [],
      },
      playerResults: [
        {
          playerId: "player_0",
          baseScore: 10,
          moduleResults: [
            {
              moduleType: "city_conquest",
              points: 12,
              breakdown: [{ description: "City leader", points: 7, quantity: 1 }],
              title: { name: "Greatest City Conqueror", bonus: 5, isTied: false },
            },
          ],
          totalScore: 22,
        },
      ],
      rankings: ["player_0"],
      isTied: false,
      objectiveCompleted: true,
    };
    export const validOffers: ClientOffers = ${JSON.stringify(createMinimalState().offers)};
  `);
  expect(validDiagnostics).toEqual([]);

    // Guardrail: prove the virtual tsc checker actually rejects drifted shapes and null violations.
  const badDiagnostics = typecheckAgainstGeneratedWireTypes(`
    import type { ClientGameState, ClientMessage, ClientOffers, FinalScoreResult, LegalAction, LobbyState, ServerMessage } from "${importPath}";
    export const wrongPayHeroes: LegalAction = { PayHeroesAssaultInfluence: {} };
    export const wrongErrorCodeNull: ServerMessage = { type: "error", message: "boom", errorCode: null };
    export const legacyUndoFrame: ClientMessage = { type: "undo" };
    export const epochlessUndo: ClientMessage = { type: "action", action: "Undo" };
    export const wrongObjectiveNull: FinalScoreResult["objectiveCompleted"] = null;
    export const wrongStateDayNightNull: ClientGameState["dayNightSequence"] = null;
    export const wrongStateRoundScheduleNull: ClientGameState["roundSchedule"] = null;
    export const wrongStateDarknessFallenNull: ClientGameState["darknessFallen"] = null;
    export const wrongLobbyDayNightNull: LobbyState["dayNightSequence"] = null;
    export const wrongLobbyCityLevelNull: LobbyState["cityLevel"] = null;
    export const missingMonasteryOffers: ClientOffers = { units: [], advancedActions: [], spells: [] };
    export const nullMonasteryOffers: ClientOffers["monasteryAdvancedActions"] = null;
  `);
  expect(badDiagnostics.length).toBeGreaterThanOrEqual(12);
  expect(badDiagnostics.join("\n")).toContain(
    "Type 'null' is not assignable to type 'number | undefined'."
  );
});

test("sendNewGame forwards cityLevel for solo and hotseat and decodeServerMessage validates lobby cityLevel", () => {
  const conn = openConnection(SESSION_MODE_LOCAL);
  try {
    conn.connection.sendNewGame(
      {
        launchMode: GAME_LAUNCH_MODE_SOLO,
        playerIds: ["player_0"],
        heroIds: [HERO_ARYTHEA],
        seats: [{ playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL }],
        scenarioId: SCENARIO_FIRST_RECONNAISSANCE,
      },
      42
    );
    expect(JSON.parse(conn.sent[0]!)).not.toHaveProperty("cityLevel");

    conn.connection.sendNewGame(
      {
        launchMode: GAME_LAUNCH_MODE_SOLO,
        playerIds: ["player_0"],
        heroIds: [HERO_ARYTHEA],
        seats: [{ playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL }],
        scenarioId: SCENARIO_FIRST_RECONNAISSANCE,
        cityLevel: 9,
      },
      42
    );
    expect(JSON.parse(conn.sent[1]!)).toMatchObject({
      type: "new_game",
      cityLevel: 9,
    });

    conn.connection.sendNewGame(
      {
        launchMode: GAME_LAUNCH_MODE_HOTSEAT,
        playerIds: ["player_0", "player_1"],
        heroIds: [HERO_ARYTHEA, HERO_TOVAK],
        seats: [
          { playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL },
          { playerId: "player_1", heroId: HERO_TOVAK, controller: GAME_SEAT_CONTROLLER_LOCAL },
        ],
        scenarioId: SCENARIO_FULL_CONQUEST_2P,
        cityLevel: 11,
      },
      42
    );
    expect(JSON.parse(conn.sent[2]!)).toMatchObject({
      type: "new_game",
      launchMode: "hotseat",
      cityLevel: 11,
    });

    const validLobbyBase = {
      gameId: "ABCD23",
      scenarioId: SCENARIO_FULL_CONQUEST_2P,
      playerCount: 2,
      status: "lobby",
      slots: [
        { playerId: "player_0", heroId: HERO_ARYTHEA, ready: true },
        { playerId: null, heroId: null, ready: false },
      ],
    };
    conn.deliver(
      JSON.stringify({ type: SERVER_MSG_LOBBY_UPDATE, lobby: { ...validLobbyBase, cityLevel: 1 } })
    );
    conn.deliver(
      JSON.stringify({ type: SERVER_MSG_LOBBY_UPDATE, lobby: { ...validLobbyBase, cityLevel: 11 } })
    );
    expect(conn.options.onLobbyUpdate).toHaveBeenCalledTimes(2);
    for (const invalid of [-1, 0, 12, "8"]) {
      conn.deliver(
        JSON.stringify({ type: SERVER_MSG_LOBBY_UPDATE, lobby: { ...validLobbyBase, cityLevel: invalid } })
      );
    }
    expect(conn.options.onLobbyUpdate).toHaveBeenCalledTimes(2);
    expect(conn.options.onError).toHaveBeenCalledTimes(4);
  } finally {
    conn.connection.disconnect();
  }
});

test("sendNewGame forwards non-standard dayNightSequence and decodeServerMessage validates it", () => {
  const conn = openConnection(SESSION_MODE_LOCAL);
  try {
    // 1. Standard sequence is omitted on the wire.
    conn.connection.sendNewGame(
      {
        launchMode: GAME_LAUNCH_MODE_SOLO,
        playerIds: ["player_0"],
        heroIds: [HERO_ARYTHEA],
        seats: [{ playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL }],
        scenarioId: SCENARIO_FIRST_RECONNAISSANCE,
        dayNightSequence: { mode: DAY_NIGHT_MODE_STANDARD },
      },
      42
    );
    expect(JSON.parse(conn.sent[0]!)).not.toHaveProperty("dayNightSequence");

    // 2. Non-standard solo sequence is forwarded.
    conn.connection.sendNewGame(
      {
        launchMode: GAME_LAUNCH_MODE_SOLO,
        playerIds: ["player_0"],
        heroIds: [HERO_ARYTHEA],
        seats: [{ playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL }],
        scenarioId: SCENARIO_FIRST_RECONNAISSANCE,
        dayNightSequence: { mode: DAY_NIGHT_MODE_ALL_NIGHT },
      },
      42
    );
    expect(JSON.parse(conn.sent[1]!)).toMatchObject({
      type: "new_game",
      dayNightSequence: { mode: DAY_NIGHT_MODE_ALL_NIGHT },
    });

    // 3. Hotseat custom sequence is forwarded.
    conn.connection.sendNewGame(
      {
        launchMode: GAME_LAUNCH_MODE_HOTSEAT,
        playerIds: ["player_0", "player_1"],
        heroIds: [HERO_ARYTHEA, HERO_TOVAK],
        seats: [
          { playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL },
          { playerId: "player_1", heroId: HERO_TOVAK, controller: GAME_SEAT_CONTROLLER_LOCAL },
        ],
        scenarioId: SCENARIO_FULL_CONQUEST_2P,
        dayNightSequence: {
          mode: DAY_NIGHT_MODE_CUSTOM,
          pattern: [TIME_OF_DAY_DAY, TIME_OF_DAY_DAY, TIME_OF_DAY_NIGHT],
        },
      },
      42
    );
    expect(JSON.parse(conn.sent[2]!)).toMatchObject({
      type: "new_game",
      launchMode: GAME_LAUNCH_MODE_HOTSEAT,
      dayNightSequence: {
        mode: DAY_NIGHT_MODE_CUSTOM,
        pattern: [TIME_OF_DAY_DAY, TIME_OF_DAY_DAY, TIME_OF_DAY_NIGHT],
      },
    });

    // 4. Night Arrival (both rerollInitialMana true & false) is forwarded; training drill omits it.
    conn.connection.sendNewGame(
      {
        launchMode: GAME_LAUNCH_MODE_SOLO,
        playerIds: ["player_0"],
        heroIds: [HERO_ARYTHEA],
        seats: [{ playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL }],
        scenarioId: SCENARIO_FIRST_RECONNAISSANCE,
        dayNightSequence: { mode: DAY_NIGHT_MODE_NIGHT_ARRIVAL, rerollInitialMana: true },
      },
      42
    );
    expect(JSON.parse(conn.sent[3]!)).toMatchObject({
      type: "new_game",
      dayNightSequence: { mode: DAY_NIGHT_MODE_NIGHT_ARRIVAL, rerollInitialMana: true },
    });

    conn.connection.sendNewGame(
      {
        launchMode: GAME_LAUNCH_MODE_SOLO,
        playerIds: ["player_0"],
        heroIds: [HERO_ARYTHEA],
        seats: [{ playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL }],
        scenarioId: SCENARIO_FIRST_RECONNAISSANCE,
        dayNightSequence: { mode: DAY_NIGHT_MODE_NIGHT_ARRIVAL, rerollInitialMana: false },
      },
      42
    );
    expect(JSON.parse(conn.sent[4]!)).toMatchObject({
      type: "new_game",
      dayNightSequence: { mode: DAY_NIGHT_MODE_NIGHT_ARRIVAL, rerollInitialMana: false },
    });

    conn.connection.sendNewGame(
      {
        launchMode: GAME_LAUNCH_MODE_SOLO,
        playerIds: ["player_0"],
        heroIds: [HERO_ARYTHEA],
        seats: [{ playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL }],
        scenarioId: SCENARIO_FIRST_RECONNAISSANCE,
        serverScenario: "exploration",
        dayNightSequence: { mode: DAY_NIGHT_MODE_ALL_DAY },
      },
      42
    );
    expect(JSON.parse(conn.sent[5]!)).not.toHaveProperty("dayNightSequence");

    conn.connection.sendNewGame(
      {
        launchMode: GAME_LAUNCH_MODE_SOLO,
        playerIds: ["player_0"],
        heroIds: [HERO_ARYTHEA],
        seats: [{ playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL }],
        scenarioId: SCENARIO_FIRST_RECONNAISSANCE,
        dayNightSequence: { mode: DAY_NIGHT_MODE_DARKNESS_IS_COMING },
      },
      42
    );
    expect(JSON.parse(conn.sent[6]!)).toMatchObject({
      type: "new_game",
      dayNightSequence: { mode: DAY_NIGHT_MODE_DARKNESS_IS_COMING },
    });

    // 5. decodeServerMessage accepts valid custom dayNightSequence + roundSchedule and rejects malformed frames.
    const validState = createMinimalState({
      dayNightSequence: {
        mode: DAY_NIGHT_MODE_CUSTOM,
        pattern: [TIME_OF_DAY_NIGHT, TIME_OF_DAY_DAY],
      },
      roundSchedule: [
        TIME_OF_DAY_NIGHT,
        TIME_OF_DAY_DAY,
        TIME_OF_DAY_NIGHT,
        TIME_OF_DAY_DAY,
      ],
    });
    conn.deliver(
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state: validState,
        legal_actions: [],
        epoch: 1,
        events: [],
      })
    );
    expect(conn.options.onGameUpdate).toHaveBeenCalledTimes(1);
    expect(conn.options.onGameUpdate.mock.calls[0]?.[0].dayNightSequence).toEqual({
      mode: DAY_NIGHT_MODE_CUSTOM,
      pattern: [TIME_OF_DAY_NIGHT, TIME_OF_DAY_DAY],
    });
    expect(conn.options.onGameUpdate.mock.calls[0]?.[0].roundSchedule).toEqual([
      TIME_OF_DAY_NIGHT,
      TIME_OF_DAY_DAY,
      TIME_OF_DAY_NIGHT,
      TIME_OF_DAY_DAY,
    ]);

    conn.deliver(
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state: { ...validState, dayNightSequence: { mode: DAY_NIGHT_MODE_CUSTOM, pattern: [] } },
        legal_actions: [],
        epoch: 2,
        events: [],
      })
    );
    expect(conn.options.onGameUpdate).toHaveBeenCalledTimes(1);
    expect(conn.options.onError).toHaveBeenCalledTimes(1);

    // Overlong custom pattern (> generated MAX_CUSTOM_DAY_NIGHT_PATTERN_LEN) is rejected.
    conn.deliver(
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state: {
          ...validState,
          dayNightSequence: {
            mode: DAY_NIGHT_MODE_CUSTOM,
            pattern: Array.from(
              { length: MAX_CUSTOM_DAY_NIGHT_PATTERN_LEN + 1 },
              () => TIME_OF_DAY_DAY
            ),
          },
        },
        legal_actions: [],
        epoch: 3,
        events: [],
      })
    );
    expect(conn.options.onGameUpdate).toHaveBeenCalledTimes(1);
    expect(conn.options.onError).toHaveBeenCalledTimes(2);

    // Malformed roundSchedule entry is rejected.
    conn.deliver(
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state: { ...validState, roundSchedule: [TIME_OF_DAY_DAY, "dusk"] },
        legal_actions: [],
        epoch: 4,
        events: [],
      })
    );
    expect(conn.options.onGameUpdate).toHaveBeenCalledTimes(1);
    expect(conn.options.onError).toHaveBeenCalledTimes(3);

    // 6. decodeServerMessage validates dayNightSequence inside session_joined and lobby_update frames.
    const customLobbySequence: DayNightSequence = {
      mode: DAY_NIGHT_MODE_CUSTOM,
      pattern: [TIME_OF_DAY_NIGHT, TIME_OF_DAY_DAY],
    };
    const baseLobby = {
      gameId: "LOB123",
      scenarioId: SCENARIO_FULL_CONQUEST_2P,
      playerCount: 2,
      status: LOBBY_STATUS_LOBBY,
      slots: [
        { playerId: "player_0", heroId: HERO_ARYTHEA, ready: true },
        { playerId: null, heroId: null, ready: false },
      ],
    };

    conn.deliver(
      JSON.stringify({
        type: SERVER_MSG_SESSION_JOINED,
        gameId: "LOB123",
        playerId: "player_0",
        sessionToken: "tok_0",
        lobby: { ...baseLobby, dayNightSequence: customLobbySequence },
      })
    );
    expect(conn.options.onSessionJoined).toHaveBeenCalledTimes(1);
    expect(conn.options.onSessionJoined.mock.calls[0]?.[3].dayNightSequence).toEqual(
      customLobbySequence
    );

    conn.deliver(
      JSON.stringify({
        type: SERVER_MSG_LOBBY_UPDATE,
        lobby: { ...baseLobby, dayNightSequence: customLobbySequence },
      })
    );
    expect(conn.options.onLobbyUpdate).toHaveBeenCalledTimes(1);
    expect(conn.options.onLobbyUpdate.mock.calls[0]?.[0].dayNightSequence).toEqual(
      customLobbySequence
    );

    // Malformed lobby dayNightSequence (empty custom pattern) triggers onError without invoking callbacks.
    conn.deliver(
      JSON.stringify({
        type: SERVER_MSG_LOBBY_UPDATE,
        lobby: { ...baseLobby, dayNightSequence: { mode: DAY_NIGHT_MODE_CUSTOM, pattern: [] } },
      })
    );
    expect(conn.options.onLobbyUpdate).toHaveBeenCalledTimes(1);
    expect(conn.options.onError).toHaveBeenCalledTimes(4);

    // Malformed session_joined dayNightSequence (invalid slot value) triggers onError without invoking callbacks.
    conn.deliver(
      JSON.stringify({
        type: SERVER_MSG_SESSION_JOINED,
        gameId: "LOB123",
        playerId: "player_0",
        sessionToken: "tok_0",
        lobby: { ...baseLobby, dayNightSequence: { mode: DAY_NIGHT_MODE_CUSTOM, pattern: ["dusk"] } },
      })
    );
    expect(conn.options.onSessionJoined).toHaveBeenCalledTimes(1);
    expect(conn.options.onError).toHaveBeenCalledTimes(5);

    // 7. decodeServerMessage accepts valid night_arrival (true/false) and rejects missing/non-boolean rerollInitialMana.
    conn.deliver(
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state: {
          ...validState,
          dayNightSequence: { mode: DAY_NIGHT_MODE_NIGHT_ARRIVAL, rerollInitialMana: false },
        },
        legal_actions: [],
        epoch: 5,
        events: [],
      })
    );
    expect(conn.options.onGameUpdate).toHaveBeenCalledTimes(2);
    expect(conn.options.onGameUpdate.mock.calls[1]?.[0].dayNightSequence).toEqual({
      mode: DAY_NIGHT_MODE_NIGHT_ARRIVAL,
      rerollInitialMana: false,
    });

    conn.deliver(
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state: {
          ...validState,
          dayNightSequence: { mode: DAY_NIGHT_MODE_NIGHT_ARRIVAL },
        },
        legal_actions: [],
        epoch: 6,
        events: [],
      })
    );
    expect(conn.options.onGameUpdate).toHaveBeenCalledTimes(2);
    expect(conn.options.onError).toHaveBeenCalledTimes(6);

    conn.deliver(
      JSON.stringify({
        type: SERVER_MSG_LOBBY_UPDATE,
        lobby: {
          ...baseLobby,
          dayNightSequence: { mode: DAY_NIGHT_MODE_NIGHT_ARRIVAL, rerollInitialMana: "yes" },
        },
      })
    );
    expect(conn.options.onLobbyUpdate).toHaveBeenCalledTimes(1);
    expect(conn.options.onError).toHaveBeenCalledTimes(7);

    // 8. decodeServerMessage accepts darkness_is_coming + boolean/omitted darknessFallen and rejects non-boolean.
    conn.deliver(
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state: {
          ...validState,
          dayNightSequence: { mode: DAY_NIGHT_MODE_DARKNESS_IS_COMING },
          roundSchedule: undefined,
          darknessFallen: true,
        },
        legal_actions: [],
        epoch: 7,
        events: [],
      })
    );
    expect(conn.options.onGameUpdate).toHaveBeenCalledTimes(3);
    expect(conn.options.onGameUpdate.mock.calls[2]?.[0].dayNightSequence).toEqual({
      mode: DAY_NIGHT_MODE_DARKNESS_IS_COMING,
    });
    expect(conn.options.onGameUpdate.mock.calls[2]?.[0].darknessFallen).toBe(true);

    conn.deliver(
      JSON.stringify({
        type: SERVER_MSG_LOBBY_UPDATE,
        lobby: {
          ...baseLobby,
          dayNightSequence: { mode: DAY_NIGHT_MODE_DARKNESS_IS_COMING },
        },
      })
    );
    expect(conn.options.onLobbyUpdate).toHaveBeenCalledTimes(2);
    expect(conn.options.onLobbyUpdate.mock.calls[1]?.[0].dayNightSequence).toEqual({
      mode: DAY_NIGHT_MODE_DARKNESS_IS_COMING,
    });

    for (const badDarknessFallen of ["yes", null, 1]) {
      conn.deliver(
        JSON.stringify({
          type: SERVER_MSG_STATE_UPDATE,
          state: {
            ...validState,
            dayNightSequence: { mode: DAY_NIGHT_MODE_DARKNESS_IS_COMING },
            darknessFallen: badDarknessFallen,
          },
          legal_actions: [],
          epoch: 8,
          events: [],
        })
      );
    }
    expect(conn.options.onGameUpdate).toHaveBeenCalledTimes(3);
    expect(conn.options.onError).toHaveBeenCalledTimes(10);

    // 9. decodeServerMessage accepts valid offers.monasteryAdvancedActions and rejects missing/malformed offers.
    conn.deliver(
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state: {
          ...validState,
          offers: {
            ...validState.offers,
            monasteryAdvancedActions: [TEST_CARD_REFRESHING_WALK, TEST_CARD_CRYSTAL_MASTERY],
          },
        },
        legal_actions: [],
        epoch: 9,
        events: [],
      })
    );
    expect(conn.options.onGameUpdate).toHaveBeenCalledTimes(4);
    expect(conn.options.onGameUpdate.mock.calls[3]?.[0].offers.monasteryAdvancedActions).toEqual([
      TEST_CARD_REFRESHING_WALK,
      TEST_CARD_CRYSTAL_MASTERY,
    ]);

    const legacyOffers = {
      units: validState.offers.units,
      advancedActions: validState.offers.advancedActions,
      spells: validState.offers.spells,
    };
    const malformedOffersCases: unknown[] = [
      legacyOffers,
      { ...validState.offers, monasteryAdvancedActions: null },
      { ...validState.offers, monasteryAdvancedActions: [123] },
      { ...validState.offers, monasteryAdvancedActions: [""] },
      { ...validState.offers, units: [123] },
    ];
    for (const badOffers of malformedOffersCases) {
      conn.deliver(
        JSON.stringify({
          type: SERVER_MSG_STATE_UPDATE,
          state: { ...validState, offers: badOffers },
          legal_actions: [],
          epoch: 10,
          events: [],
        })
      );
    }
    expect(conn.options.onGameUpdate).toHaveBeenCalledTimes(4);
    expect(conn.options.onError).toHaveBeenCalledTimes(10 + malformedOffersCases.length);

    // 10. decodeServerMessage accepts valid map.hexes[*].ruinsToken and rejects missing/malformed ruinsToken.
    const sampleHex = createCityHexState({ coord: { q: 0, r: 0 } });
    conn.deliver(
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state: {
          ...validState,
          map: {
            ...validState.map,
            hexes: {
              "0,0": { ...sampleHex, ruinsToken: null },
              "1,0": {
                ...sampleHex,
                coord: { q: 1, r: 0 },
                ruinsToken: { isRevealed: false, tokenId: null },
              },
              "0,1": {
                ...sampleHex,
                coord: { q: 0, r: 1 },
                ruinsToken: { isRevealed: true, tokenId: TEST_RUINS_TOKEN_ALTAR_BLUE },
              },
            },
          },
        },
        legal_actions: [],
        epoch: 11,
        events: [],
      })
    );
    expect(conn.options.onGameUpdate).toHaveBeenCalledTimes(5);
    expect(conn.options.onGameUpdate.mock.calls[4]?.[0].map.hexes["0,1"]?.ruinsToken).toEqual({
      isRevealed: true,
      tokenId: TEST_RUINS_TOKEN_ALTAR_BLUE,
    });

    const legacyHex = Object.fromEntries(
      Object.entries(sampleHex).filter(([key]) => key !== "ruinsToken")
    );
    const malformedRuinsHexCases: unknown[] = [
      legacyHex,
      { ...sampleHex, ruinsToken: { isRevealed: false, tokenId: TEST_RUINS_TOKEN_ALTAR_BLUE } },
      { ...sampleHex, ruinsToken: { isRevealed: true, tokenId: null } },
      { ...sampleHex, ruinsToken: { isRevealed: true, tokenId: "" } },
      { ...sampleHex, ruinsToken: "altar_blue" },
    ];
    for (const badHex of malformedRuinsHexCases) {
      conn.deliver(
        JSON.stringify({
          type: SERVER_MSG_STATE_UPDATE,
          state: {
            ...validState,
            map: { ...validState.map, hexes: { "0,0": badHex } },
          },
          legal_actions: [],
          epoch: 12,
          events: [],
        })
      );
    }
    expect(conn.options.onGameUpdate).toHaveBeenCalledTimes(5);
    expect(conn.options.onError).toHaveBeenCalledTimes(
      10 + malformedOffersCases.length + malformedRuinsHexCases.length
    );
  } finally {
    conn.connection.disconnect();
  }
});

test("shared scoring wire constants match ts-rs generated unions without duplicates or omissions", () => {
  const baseScoreModes = [
    BASE_SCORE_INDIVIDUAL_FAME,
    BASE_SCORE_LOWEST_FAME,
    BASE_SCORE_VICTORY_POINTS,
    BASE_SCORE_NONE,
  ];
  expect(new Set(baseScoreModes).size).toBe(4);

  const achievementModes = [
    ACHIEVEMENT_MODE_COMPETITIVE,
    ACHIEVEMENT_MODE_SOLO,
    ACHIEVEMENT_MODE_COOP_BEST_ONLY,
    ACHIEVEMENT_MODE_COOP_LOWEST_ONLY,
  ];
  expect(new Set(achievementModes).size).toBe(4);

  const expectedAchievementCategories = [
    ACHIEVEMENT_GREATEST_KNOWLEDGE,
    ACHIEVEMENT_GREATEST_LOOT,
    ACHIEVEMENT_GREATEST_LEADER,
    ACHIEVEMENT_GREATEST_CONQUEROR,
    ACHIEVEMENT_GREATEST_ADVENTURER,
    ACHIEVEMENT_GREATEST_BEATING,
  ];
  expect(ALL_ACHIEVEMENT_CATEGORIES).toHaveLength(6);
  expect(new Set(ALL_ACHIEVEMENT_CATEGORIES).size).toBe(expectedAchievementCategories.length);
  expect([...ALL_ACHIEVEMENT_CATEGORIES]).toEqual(expectedAchievementCategories);

  const expectedScoringModuleTypes = [
    SCORING_MODULE_CITY_CONQUEST,
    SCORING_MODULE_TIME_EFFICIENCY,
    SCORING_MODULE_OBJECTIVE_COMPLETION,
    SCORING_MODULE_MINE,
    SCORING_MODULE_RELIC,
    SCORING_MODULE_FACTION,
    SCORING_MODULE_VOLKARE,
    SCORING_MODULE_VICTORY_POINTS,
  ];
  expect(ALL_SCORING_MODULE_TYPES).toHaveLength(8);
  expect(new Set(ALL_SCORING_MODULE_TYPES).size).toBe(expectedScoringModuleTypes.length);
  expect([...ALL_SCORING_MODULE_TYPES]).toEqual(expectedScoringModuleTypes);
});

test("production action utilities and connection dispatch handle corrected LegalAction variants", () => {
  const actions: LegalAction[] = [
    PAY_HEROES_ASSAULT_INFLUENCE,
    BEGIN_PEACEFUL_MOMENT_HEALING,
    { ApplyBlockBoost: { element: "fire" } },
  ];

  const payHeroes = findAction(actions, PAY_HEROES_ASSAULT_INFLUENCE);
  const peacefulHealing = findAction(actions, BEGIN_PEACEFUL_MOMENT_HEALING);
  const blockBoost = findAction(actions, APPLY_BLOCK_BOOST);

  expect(payHeroes).toBe(PAY_HEROES_ASSAULT_INFLUENCE);
  expect(hasAction(actions, PAY_HEROES_ASSAULT_INFLUENCE)).toBe(true);
  expect(actionType(payHeroes!)).toBe(PAY_HEROES_ASSAULT_INFLUENCE);
  expect(actionData(payHeroes!)).toBeUndefined();
  expect(formatAction(payHeroes!)).toBe("Pay Heroes Assault Influence");

  expect(peacefulHealing).toBe(BEGIN_PEACEFUL_MOMENT_HEALING);
  expect(formatAction(peacefulHealing!)).toBe("Begin Peaceful Moment Healing");

  expect(blockBoost).toEqual({ ApplyBlockBoost: { element: "fire" } });
  expect(actionData(blockBoost!)).toEqual({ element: "fire" });

  const { connection, sent } = openConnection();
  try {
    expect(connection.sendAction(payHeroes!, 3)).toBe(true);
    expect(JSON.parse(sent[0]!)).toEqual({
      type: "action",
      action: PAY_HEROES_ASSAULT_INFLUENCE,
      epoch: 3,
    });
    expect(connection.sendAction(blockBoost!, 4)).toBe(true);
    expect(JSON.parse(sent[1]!)).toEqual({
      type: "action",
      action: { ApplyBlockBoost: { element: "fire" } },
      epoch: 4,
    });
  } finally {
    connection.disconnect();
  }
});

test("invalid Rust WebSocket frames are reported before callbacks", () => {
  const { connection, options, deliver } = openConnection();
  try {
    const validProposal = {
      initiatorId: "player_0",
      initiatorIdx: 0,
      hexCoord: { q: 2, r: 0 },
      cityColor: "blue",
      invitedPlayerIds: ["player_1"],
      invitedPlayerIdxs: [1],
      distribution: [
        { playerId: "player_0", playerIdx: 0, enemyCount: 1 },
        { playerId: "player_1", playerIdx: 1, enemyCount: 1 },
      ],
      acceptedPlayerIds: [],
      acceptedPlayerIdxs: [],
    };
    const baseState = createMinimalState({ currentPlayerId: "player_0" });
    const makeStateFrame = (
      state: unknown,
      legalActions: unknown[] = [],
    ): string =>
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state,
        legal_actions: legalActions,
        epoch: 0,
        events: [],
      });

    const invalidCases: Array<{ label: string; frame: unknown }> = [
      { label: "malformed JSON", frame: "{" },
      { label: "binary frame", frame: new Uint8Array() },
      { label: "null frame", frame: "null" },
      { label: "array snapshot", frame: makeStateFrame([]) },
      {
        label: "propose empty payload",
        frame: makeStateFrame(baseState, [{ ProposeCooperativeAssault: {} }]),
      },
      {
        label: "propose missing hex_coord",
        frame: makeStateFrame(baseState, [
          {
            ProposeCooperativeAssault: {
              invited_player_idxs: [1],
              distribution: [
                [0, 1],
                [1, 1],
              ],
            },
          },
        ]),
      },
      {
        label: "propose non-integer hex_coord",
        frame: makeStateFrame(baseState, [
          {
            ProposeCooperativeAssault: {
              hex_coord: { q: "bad", r: 0 },
              invited_player_idxs: [1],
              distribution: [
                [0, 1],
                [1, 1],
              ],
            },
          },
        ]),
      },
      {
        label: "propose missing invited_player_idxs",
        frame: makeStateFrame(baseState, [
          {
            ProposeCooperativeAssault: {
              hex_coord: { q: 2, r: 0 },
              distribution: [
                [0, 1],
                [1, 1],
              ],
            },
          },
        ]),
      },
      {
        label: "propose non-counter invited_player_idxs",
        frame: makeStateFrame(baseState, [
          {
            ProposeCooperativeAssault: {
              hex_coord: { q: 2, r: 0 },
              invited_player_idxs: ["1"],
              distribution: [
                [0, 1],
                [1, 1],
              ],
            },
          },
        ]),
      },
      {
        label: "propose missing distribution",
        frame: makeStateFrame(baseState, [
          {
            ProposeCooperativeAssault: {
              hex_coord: { q: 2, r: 0 },
              invited_player_idxs: [1],
            },
          },
        ]),
      },
      {
        label: "propose distribution tuple wrong length",
        frame: makeStateFrame(baseState, [
          {
            ProposeCooperativeAssault: {
              hex_coord: { q: 2, r: 0 },
              invited_player_idxs: [1],
              distribution: [[0]],
            },
          },
        ]),
      },
      {
        label: "propose negative playerIdx in distribution tuple",
        frame: makeStateFrame(baseState, [
          {
            ProposeCooperativeAssault: {
              hex_coord: { q: 2, r: 0 },
              invited_player_idxs: [1],
              distribution: [[-1, 1]],
            },
          },
        ]),
      },
      {
        label: "propose non-integer enemyCount in distribution tuple",
        frame: makeStateFrame(baseState, [
          {
            ProposeCooperativeAssault: {
              hex_coord: { q: 2, r: 0 },
              invited_player_idxs: [1],
              distribution: [[0, 1.5]],
            },
          },
        ]),
      },
      {
        label: "respond missing accept",
        frame: makeStateFrame(baseState, [{ RespondToCooperativeProposal: {} }]),
      },
      {
        label: "respond non-boolean accept",
        frame: makeStateFrame(baseState, [{ RespondToCooperativeProposal: { accept: "yes" } }]),
      },
      {
        label: "proposal null instead of undefined",
        frame: makeStateFrame({ ...baseState, pendingCooperativeAssault: null }),
      },
      {
        label: "proposal empty initiatorId",
        frame: makeStateFrame({
          ...baseState,
          pendingCooperativeAssault: { ...validProposal, initiatorId: "" },
        }),
      },
      {
        label: "proposal negative initiatorIdx",
        frame: makeStateFrame({
          ...baseState,
          pendingCooperativeAssault: { ...validProposal, initiatorIdx: -1 },
        }),
      },
      {
        label: "proposal fractional hexCoord",
        frame: makeStateFrame({
          ...baseState,
          pendingCooperativeAssault: { ...validProposal, hexCoord: { q: 1.5, r: 0 } },
        }),
      },
      {
        label: "proposal non-string cityColor",
        frame: makeStateFrame({
          ...baseState,
          pendingCooperativeAssault: { ...validProposal, cityColor: 5 },
        }),
      },
      {
        label: "proposal non-array invitedPlayerIds",
        frame: makeStateFrame({
          ...baseState,
          pendingCooperativeAssault: { ...validProposal, invitedPlayerIds: "player_1" },
        }),
      },
      {
        label: "proposal empty string in invitedPlayerIds",
        frame: makeStateFrame({
          ...baseState,
          pendingCooperativeAssault: { ...validProposal, invitedPlayerIds: [""] },
        }),
      },
      {
        label: "proposal non-counter in invitedPlayerIdxs",
        frame: makeStateFrame({
          ...baseState,
          pendingCooperativeAssault: { ...validProposal, invitedPlayerIdxs: ["1"] },
        }),
      },
      {
        label: "proposal null distribution",
        frame: makeStateFrame({
          ...baseState,
          pendingCooperativeAssault: { ...validProposal, distribution: null },
        }),
      },
      {
        label: "proposal non-record distribution entry",
        frame: makeStateFrame({
          ...baseState,
          pendingCooperativeAssault: { ...validProposal, distribution: ["bad"] },
        }),
      },
      {
        label: "proposal empty playerId in distribution entry",
        frame: makeStateFrame({
          ...baseState,
          pendingCooperativeAssault: {
            ...validProposal,
            distribution: [{ playerId: "", playerIdx: 0, enemyCount: 1 }],
          },
        }),
      },
      {
        label: "proposal negative playerIdx in distribution entry",
        frame: makeStateFrame({
          ...baseState,
          pendingCooperativeAssault: {
            ...validProposal,
            distribution: [{ playerId: "player_0", playerIdx: -1, enemyCount: 1 }],
          },
        }),
      },
      {
        label: "proposal fractional enemyCount in distribution entry",
        frame: makeStateFrame({
          ...baseState,
          pendingCooperativeAssault: {
            ...validProposal,
            distribution: [{ playerId: "player_0", playerIdx: 0, enemyCount: 1.5 }],
          },
        }),
      },
      {
        label: "proposal empty string in acceptedPlayerIds",
        frame: makeStateFrame({
          ...baseState,
          pendingCooperativeAssault: { ...validProposal, acceptedPlayerIds: [""] },
        }),
      },
      {
        label: "proposal negative acceptedPlayerIdxs",
        frame: makeStateFrame({
          ...baseState,
          pendingCooperativeAssault: { ...validProposal, acceptedPlayerIdxs: [-1] },
        }),
      },
      {
        label: "sessionJoined null lobby",
        frame: JSON.stringify({ type: SERVER_MSG_SESSION_JOINED, gameId: "FIXTURE", lobby: null }),
      },
      {
        label: "unsupported message type",
        frame: JSON.stringify({ type: "unsupported_message" }),
      },
    ];

    for (const { label, frame } of invalidCases) {
      options.onError.mockClear();
      deliver(frame);
      expect({ label, errorCount: options.onError.mock.calls.length }).toEqual({
        label,
        errorCount: 1,
      });
    }
    expect(options.onGameUpdate).not.toHaveBeenCalled();
    expect(options.onSessionJoined).not.toHaveBeenCalled();

    // Control: valid pendingCooperativeAssault snapshot + cooperative action tokens succeed cleanly
    options.onError.mockClear();
    deliver(
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state: { ...baseState, pendingCooperativeAssault: validProposal },
        legal_actions: [
          {
            ProposeCooperativeAssault: {
              hex_coord: { q: 2, r: 0 },
              invited_player_idxs: [1],
              distribution: [
                [0, 1],
                [1, 1],
              ],
            },
          },
          { RespondToCooperativeProposal: { accept: true } },
        ],
        epoch: 1,
        events: [],
      }),
    );
    expect(options.onError).not.toHaveBeenCalled();
    expect(options.onGameUpdate).toHaveBeenCalledTimes(1);
  } finally {
    connection.disconnect();
  }
});

test("protocol handshake gates connected status, queues outbound messages, and fails closed on mismatch", async () => {
  // 1. Appends protocolVersion via new URL(...) while preserving existing query params
  const onlinePending = openConnection(SESSION_MODE_ONLINE, {
    autoHello: false,
    serverUrl: "ws://localhost:3030/ws?gameId=ROOM1&sessionToken=TOK1",
  });
  try {
    const parsedUrl = new URL(onlinePending.socket.url);
    expect(parsedUrl.searchParams.get("gameId")).toBe("ROOM1");
    expect(parsedUrl.searchParams.get("sessionToken")).toBe("TOK1");
    expect(parsedUrl.searchParams.get(PROTOCOL_VERSION_QUERY_PARAM)).toBe(String(PROTOCOL_VERSION));

    // Not connected yet and actions/hero selection are queued until hello arrives
    expect(onlinePending.options.onStatusChange).toHaveBeenCalledTimes(1);
    expect(onlinePending.options.onStatusChange).toHaveBeenLastCalledWith("connecting");
    expect(onlinePending.connection.sendAction("EndTurn", 0)).toBe(false);
    onlinePending.connection.sendSelectHero("arythea");
    expect(onlinePending.sent).toHaveLength(0);

    // Matching hello flips to connected and flushes queued select_hero
    onlinePending.deliver(
      JSON.stringify({ type: SERVER_MSG_HELLO, protocolVersion: PROTOCOL_VERSION })
    );
    expect(onlinePending.options.onStatusChange).toHaveBeenLastCalledWith("connected");
    expect(onlinePending.sent).toHaveLength(1);
    expect(JSON.parse(onlinePending.sent[0]!)).toEqual({
      type: "select_hero",
      heroId: "arythea",
    });
    expect(onlinePending.connection.sendAction("EndTurn", 0)).toBe(true);
    expect(onlinePending.sent).toHaveLength(2);
  } finally {
    onlinePending.connection.disconnect();
  }

  // 2. Mismatched hello version fails closed in local mode and blocks retryReconnect
  const badHelloLocal = openConnection(SESSION_MODE_LOCAL, { autoHello: false });
  try {
    badHelloLocal.deliver(
      JSON.stringify({ type: SERVER_MSG_HELLO, protocolVersion: PROTOCOL_VERSION + 1 })
    );
    expect(badHelloLocal.options.onStatusChange).toHaveBeenLastCalledWith("error");
    expect(badHelloLocal.options.onLocalSessionLost).toHaveBeenCalledWith(
      PROTOCOL_MISMATCH_MESSAGE,
      ERR_PROTOCOL_MISMATCH
    );
    badHelloLocal.connection.retryReconnect();
    expect(badHelloLocal.sockets).toHaveLength(1);
  } finally {
    badHelloLocal.connection.disconnect();
  }

  // 3. Unversioned server sending session_joined without hello fails closed in online mode
  const unversionedOnline = openConnection(SESSION_MODE_ONLINE, { autoHello: false });
  try {
    unversionedOnline.deliver(
      JSON.stringify({
        type: SERVER_MSG_SESSION_JOINED,
        gameId: "FIXTURE",
        playerId: "player_0",
        sessionToken: "tok",
        lobby: {
          gameId: "FIXTURE",
          scenarioId: "full_conquest_2p",
          playerCount: 2,
          status: LOBBY_STATUS_LOBBY,
          slots: [
            { playerId: "player_0", heroId: null, ready: false },
            { playerId: null, heroId: null, ready: false },
          ],
        },
      })
    );
    expect(unversionedOnline.options.onSessionJoined).not.toHaveBeenCalled();
    expect(unversionedOnline.options.onStatusChange).toHaveBeenLastCalledWith("error");
    expect(unversionedOnline.options.onError).toHaveBeenCalledWith(
      PROTOCOL_MISMATCH_MESSAGE,
      ERR_PROTOCOL_MISMATCH
    );
    expect(unversionedOnline.options.onTerminalClose).toHaveBeenCalledWith(
      WS_CLOSE_POLICY_VIOLATION,
      PROTOCOL_MISMATCH_MESSAGE
    );
  } finally {
    unversionedOnline.connection.disconnect();
  }

  // 4. Handshake timeout fails closed when server never sends hello
  const timedOut = openConnection(SESSION_MODE_ONLINE, {
    autoHello: false,
    protocolHandshakeTimeoutMs: 10,
  });
  try {
    await new Promise((resolve) => setTimeout(resolve, 25));
    expect(timedOut.options.onStatusChange).toHaveBeenLastCalledWith("error");
    expect(timedOut.options.onError).toHaveBeenCalledWith(
      PROTOCOL_MISMATCH_MESSAGE,
      ERR_PROTOCOL_MISMATCH
    );
    expect(timedOut.options.onTerminalClose).toHaveBeenCalledWith(
      WS_CLOSE_POLICY_VIOLATION,
      PROTOCOL_MISMATCH_MESSAGE
    );
  } finally {
    timedOut.connection.disconnect();
  }

  // 5. Non-mismatch errors before hello (e.g. game_not_found) preserve existing terminal close behavior
  const expiredOnline = openConnection(SESSION_MODE_ONLINE, { autoHello: false });
  try {
    expiredOnline.deliver(
      JSON.stringify({
        type: "error",
        message: "Game not found",
        errorCode: ERR_GAME_NOT_FOUND,
      })
    );
    expiredOnline.socket.closeFromServer(WS_CLOSE_POLICY_VIOLATION, "room_attach_failed");
    expect(expiredOnline.options.onError).toHaveBeenCalledWith("Game not found", ERR_GAME_NOT_FOUND);
    expect(expiredOnline.options.onTerminalClose).toHaveBeenCalledWith(
      WS_CLOSE_POLICY_VIOLATION,
      "room_attach_failed"
    );
  } finally {
    expiredOnline.connection.disconnect();
  }

  // 6. Close(1008, ERR_PROTOCOL_MISMATCH) without prior error frame still maps to user refresh message
  const closeReasonLocal = openConnection(SESSION_MODE_LOCAL, { autoHello: false });
  try {
    closeReasonLocal.socket.closeFromServer(WS_CLOSE_POLICY_VIOLATION, ERR_PROTOCOL_MISMATCH);
    expect(closeReasonLocal.options.onStatusChange).toHaveBeenLastCalledWith("error");
    expect(closeReasonLocal.options.onLocalSessionLost).toHaveBeenCalledWith(
      PROTOCOL_MISMATCH_MESSAGE,
      ERR_PROTOCOL_MISMATCH
    );
    closeReasonLocal.connection.retryReconnect();
    expect(closeReasonLocal.sockets).toHaveLength(1);
  } finally {
    closeReasonLocal.connection.disconnect();
  }
});

test("preserves relative WebSocket URLs when appending protocolVersion", () => {
  const originalLocation = globalThis.location;
  try {
    Object.defineProperty(globalThis, "location", {
      value: { href: "http://localhost:5173/" },
      configurable: true,
    });
    const relativePlain = openConnection(SESSION_MODE_LOCAL, {
      autoHello: false,
      serverUrl: "/ws",
    });
    try {
      expect(relativePlain.socket.url).toBe(
        `ws://localhost:5173/ws?${PROTOCOL_VERSION_QUERY_PARAM}=${PROTOCOL_VERSION}`
      );
    } finally {
      relativePlain.connection.disconnect();
    }

    Object.defineProperty(globalThis, "location", {
      value: { href: "https://play.mageknightdigital.app/game/ABC" },
      configurable: true,
    });
    const relativeWithQuery = openConnection(SESSION_MODE_LOCAL, {
      autoHello: false,
      serverUrl: "/ws?foo=bar",
    });
    try {
      expect(relativeWithQuery.socket.url).toBe(
        `wss://play.mageknightdigital.app/ws?foo=bar&${PROTOCOL_VERSION_QUERY_PARAM}=${PROTOCOL_VERSION}`
      );
    } finally {
      relativeWithQuery.connection.disconnect();
    }
  } finally {
    Object.defineProperty(globalThis, "location", {
      value: originalLocation,
      configurable: true,
    });
  }
});

const fixturePath = process.env["MK_WS_CONTRACT_FIXTURE"];

test.skipIf(fixturePath === undefined)("the client consumes live mk-server WebSocket frames", async () => {
  if (!fixturePath) throw new Error("MK_WS_CONTRACT_FIXTURE must point to the Rust fixture");
  const fixture: Record<string, unknown> = await Bun.file(fixturePath).json();
  const solo = openConnection(undefined, { autoHello: false });
  const online = openConnection(SESSION_MODE_ONLINE, { autoHello: false });

  try {
    solo.deliver(JSON.stringify(fixture["hello"]));
    expect(solo.options.onStatusChange).toHaveBeenLastCalledWith("connected");
    online.deliver(JSON.stringify(fixture["hello"]));
    expect(online.options.onStatusChange).toHaveBeenLastCalledWith("connected");

    solo.deliver(JSON.stringify(fixture["localSession"]));
    expect(solo.options.onLocalSessionCreated).toHaveBeenCalledTimes(1);
    expect(solo.connection.hasResumableLocalSession()).toBe(true);

    solo.deliver(JSON.stringify(fixture["initial"]));
    expect(solo.options.onGameUpdate).toHaveBeenCalledTimes(1);
    const [initial, initialActions, initialEpoch, initialEvents] = solo.options.onGameUpdate.mock.calls[0]!;
    expect(initial["roundPhase"]).toBe(ROUND_PHASE_TACTICS_SELECTION);
    expect(initial.offers.monasteryAdvancedActions).toEqual([]);
    expect(initial.roundSchedule).toEqual([
      TIME_OF_DAY_DAY,
      TIME_OF_DAY_NIGHT,
      TIME_OF_DAY_DAY,
      TIME_OF_DAY_NIGHT,
    ]);
    expect(initialEvents).toContainEqual(expect.objectContaining({ type: "gameStarted" }));
    const selectRethink = initialActions.find((action) =>
      typeof action === "object" && "SelectTactic" in action && action.SelectTactic.tactic_id === TACTIC_RETHINK
    );
    if (!selectRethink) throw new Error("Expected the Rethink tactic in the initial snapshot");
    expect(solo.connection.sendAction(selectRethink, initialEpoch)).toBe(true);
    expect(JSON.parse(solo.sent[0]!)).toEqual(fixture["action"]);

    solo.deliver(JSON.stringify(fixture["pending"]));
    expect(solo.options.onGameUpdate).toHaveBeenCalledTimes(2);
    const [pending, pendingActions, pendingEpoch] = solo.options.onGameUpdate.mock.calls[1]!;
    expect(pendingEpoch).toBe(initialEpoch + 1);
    expect(pending["players"]).toEqual([
      expect.objectContaining({ pending: expect.objectContaining({ kind: TACTIC_RETHINK }) }),
    ]);
    const confirm = pendingActions.find((action) => action === SUBSET_CONFIRM);
    if (!confirm) throw new Error("Expected a confirm action during Rethink");
    expect(solo.connection.sendAction(confirm, pendingEpoch)).toBe(true);
    expect(JSON.parse(solo.sent[1]!)).toEqual(fixture["confirm"]);

    solo.deliver(JSON.stringify(fixture["staleError"]));
    expect(solo.options.onError).toHaveBeenLastCalledWith(expect.any(String), STALE_EPOCH);
    solo.deliver(JSON.stringify(fixture["resolved"]));
    expect(solo.options.onGameUpdate).toHaveBeenCalledTimes(3);
    const [resolved, , resolvedEpoch] = solo.options.onGameUpdate.mock.calls[2]!;
    expect(resolved["players"]).toEqual([expect.objectContaining({ pending: null })]);
    expect(resolvedEpoch).toBe(pendingEpoch + 1);

    solo.deliver(JSON.stringify(fixture["pong"]));
    expect(solo.options.onError).toHaveBeenCalledTimes(1);
    expect(solo.options.onGameUpdate).toHaveBeenCalledTimes(3);
    solo.deliver(JSON.stringify(fixture["plainError"]));
    expect(solo.options.onError).toHaveBeenLastCalledWith(expect.any(String), undefined);
    solo.deliver(JSON.stringify(fixture["debugUnavailableError"]));
    expect(solo.options.onError).toHaveBeenLastCalledWith(
      expect.any(String),
      ERR_DEBUG_UNAVAILABLE
    );

    online.deliver(JSON.stringify(fixture["joined"]));
    online.deliver(JSON.stringify(fixture["lobbyUpdate"]));
    online.deliver(JSON.stringify(fixture["gameStarted"]));
    online.deliver(JSON.stringify(fixture["redactedStateUpdate"]));
    const lobby = expect.objectContaining({ status: LOBBY_STATUS_LOBBY, playerCount: 2 });
    expect(online.options.onSessionJoined).toHaveBeenCalledWith(
      "FIXTURE", "player_0", "fixture-token", lobby
    );
    expect(online.options.onLobbyUpdate).toHaveBeenCalledTimes(1);
    expect(online.options.onLobbyUpdate).toHaveBeenCalledWith(lobby);
    expect(online.options.onGameStarted).toHaveBeenCalledWith("FIXTURE");
    expect(online.options.onGameUpdate).toHaveBeenCalledTimes(1);
    const [redactedState] = online.options.onGameUpdate.mock.calls[0]!;
    expect(redactedState.viewerPlayerId).toBe("player_0");
    expect(redactedState.players[0]?.hand.length).toBeGreaterThan(0);
    expect(redactedState.players[1]?.hand).toEqual([]);
    expect(redactedState.players[1]?.handCount).toBeGreaterThan(0);
    expect(online.options.onError).not.toHaveBeenCalled();

    online.deliver(JSON.stringify(fixture["cooperativeResponderPending"]));
    expect(online.options.onGameUpdate).toHaveBeenCalledTimes(2);
    const [coopState, coopActions] = online.options.onGameUpdate.mock.calls[1]!;
    expect(coopState.viewerPlayerId).toBe("player_1");
    expect(coopState.pendingCooperativeAssault).toEqual({
      initiatorId: "player_0",
      initiatorIdx: 0,
      hexCoord: { q: 2, r: 0 },
      cityColor: "blue",
      invitedPlayerIds: ["player_1"],
      invitedPlayerIdxs: [1],
      distribution: [
        { playerId: "player_0", playerIdx: 0, enemyCount: 1 },
        { playerId: "player_1", playerIdx: 1, enemyCount: 1 },
      ],
      acceptedPlayerIds: [],
      acceptedPlayerIdxs: [],
    });
    expect(coopActions).toContainEqual({ RespondToCooperativeProposal: { accept: true } });
    expect(coopActions).toContainEqual({ RespondToCooperativeProposal: { accept: false } });

    const validUpdate = {
      type: SERVER_MSG_STATE_UPDATE,
      state: initial,
      legal_actions: initialActions,
      epoch: initialEpoch,
      events: initialEvents,
    };
    const invalidUpdates = [
      { ...validUpdate, epoch: -1 },
      { ...validUpdate, epoch: Number.MAX_SAFE_INTEGER + 1 },
      { ...validUpdate, legal_actions: [{ SelectTactic: null }] },
      { ...validUpdate, legal_actions: [{ ResolveVolkareAttack: { decision: null } }] },
      { ...validUpdate, events: [null] },
      { ...validUpdate, state: { ...initial, players: [null] } },
    ];
    invalidUpdates.forEach((update) => solo.deliver(JSON.stringify(update)));
    expect(solo.options.onError).toHaveBeenCalledTimes(3 + invalidUpdates.length);
    expect(solo.options.onGameUpdate).toHaveBeenCalledTimes(3);

    // Rust uses an empty current player ID when there is no current selector.
    solo.deliver(JSON.stringify({
      ...validUpdate,
      state: { ...initial, currentPlayerId: "" },
    }));
    expect(solo.options.onGameUpdate).toHaveBeenCalledTimes(4);

    // Compile-time verification: every live Rust frame and exhaustive sample must typecheck
    // directly against the ts-rs generated declarations under strict TypeScript.
    const samples = fixture["contractSamples"] as Record<string, unknown>;
    const legalActions = samples["legalActions"];
    expect(Array.isArray(legalActions) && legalActions.every(isActionToken)).toBe(true);

    // Lock Setup UI's expandDayNightSequencePreview directly to Rust's authoritative roundSchedule.
    solo.deliver(
      JSON.stringify({
        ...validUpdate,
        state: samples["customDayNightState"],
      })
    );
    expect(solo.options.onGameUpdate).toHaveBeenCalledTimes(5);
    const [customDayNightState] = solo.options.onGameUpdate.mock.calls[4]!;
    expect(customDayNightState.dayNightSequence).toEqual({
      mode: DAY_NIGHT_MODE_CUSTOM,
      pattern: [TIME_OF_DAY_DAY, TIME_OF_DAY_DAY, TIME_OF_DAY_NIGHT],
    });
    expect(customDayNightState.roundSchedule).toBeDefined();
    expect(customDayNightState.roundSchedule!.length).toBe(customDayNightState.totalRounds);
    if (customDayNightState.dayNightSequence?.mode !== DAY_NIGHT_MODE_CUSTOM) {
      throw new Error("Expected custom dayNightSequence on customDayNightState fixture");
    }
    expect(
      expandDayNightSequencePreview(
        customDayNightState.dayNightSequence,
        customDayNightState.roundSchedule!.length
      )
    ).toEqual(customDayNightState.roundSchedule!);

    // Lock Setup UI's Night Arrival preview directly to Rust's authoritative roundSchedule.
    solo.deliver(
      JSON.stringify({
        ...validUpdate,
        state: samples["nightArrivalState"],
      })
    );
    expect(solo.options.onGameUpdate).toHaveBeenCalledTimes(6);
    const [nightArrivalState] = solo.options.onGameUpdate.mock.calls[5]!;
    expect(nightArrivalState.timeOfDay).toBe(TIME_OF_DAY_NIGHT);
    expect(nightArrivalState.dayNightSequence).toEqual({
      mode: DAY_NIGHT_MODE_NIGHT_ARRIVAL,
      rerollInitialMana: true,
    });
    expect(nightArrivalState.roundSchedule).toEqual([
      TIME_OF_DAY_NIGHT,
      TIME_OF_DAY_DAY,
      TIME_OF_DAY_NIGHT,
      TIME_OF_DAY_DAY,
      TIME_OF_DAY_NIGHT,
      TIME_OF_DAY_DAY,
    ]);
    expect(
      expandDayNightSequencePreview(
        nightArrivalState.dayNightSequence!,
        nightArrivalState.roundSchedule!.length
      )
    ).toEqual(nightArrivalState.roundSchedule!);

    // Lock Darkness is Coming wire states (before and after nightfall) to Rust's authoritative output.
    solo.deliver(
      JSON.stringify({
        ...validUpdate,
        state: samples["darknessIsComingState"],
      })
    );
    expect(solo.options.onGameUpdate).toHaveBeenCalledTimes(7);
    const [darknessState] = solo.options.onGameUpdate.mock.calls[6]!;
    expect(darknessState.timeOfDay).toBe(TIME_OF_DAY_DAY);
    expect(darknessState.dayNightSequence).toEqual({
      mode: DAY_NIGHT_MODE_DARKNESS_IS_COMING,
    });
    expect(darknessState.roundSchedule).toBeUndefined();
    expect(darknessState.darknessFallen).toBeUndefined();

    solo.deliver(
      JSON.stringify({
        ...validUpdate,
        state: samples["darknessIsComingFallenState"],
      })
    );
    expect(solo.options.onGameUpdate).toHaveBeenCalledTimes(8);
    const [darknessFallenState] = solo.options.onGameUpdate.mock.calls[7]!;
    expect(darknessFallenState.timeOfDay).toBe(TIME_OF_DAY_NIGHT);
    expect(darknessFallenState.dayNightSequence).toEqual({
      mode: DAY_NIGHT_MODE_DARKNESS_IS_COMING,
    });
    expect(darknessFallenState.roundSchedule).toBeUndefined();
    expect(darknessFallenState.darknessFallen).toBe(true);

    const sampleEvents = samples["events"] as Array<{ type: string; darkness_fallen?: boolean }>;
    expect(
      sampleEvents
        .filter((event) => event.type === RUST_EVENT_DARKNESS_CHECK)
        .map((e) => e.darkness_fallen)
    ).toEqual([false, true]);

    const importPath = GENERATED_TYPES_INDEX.replace(/\\/g, "/");
    const contractCheckSource = `
      import type {
        ClientGameState,
        ClientMessage,
        GameEvent,
        HttpErrorResponse,
        LegalAction,
        RoomBootstrapResponse,
        RoomStateResponse,
        ServerMessage,
      } from "${importPath}";

      export const liveServerFrames: ServerMessage[] = [
        ${JSON.stringify(fixture["hello"])},
        ${JSON.stringify(fixture["localSession"])},
        ${JSON.stringify(fixture["initial"])},
        ${JSON.stringify(fixture["staleError"])},
        ${JSON.stringify(fixture["pending"])},
        ${JSON.stringify(fixture["resolved"])},
        ${JSON.stringify(fixture["pong"])},
        ${JSON.stringify(fixture["joined"])},
        ${JSON.stringify(fixture["lobbyUpdate"])},
        ${JSON.stringify(fixture["gameStarted"])},
        ${JSON.stringify(fixture["redactedStateUpdate"])},
        ${JSON.stringify(fixture["cooperativeProposerPending"])},
        ${JSON.stringify(fixture["cooperativeResponderPending"])},
        ${JSON.stringify(fixture["plainError"])},
        ${JSON.stringify(fixture["debugUnavailableError"])},
      ];
      export const liveClientFrames: ClientMessage[] = [
        ${JSON.stringify(fixture["action"])},
        ${JSON.stringify(fixture["confirm"])},
        ${JSON.stringify(fixture["devLaunchFixture"])},
      ];
      export const allLegalActions: LegalAction[] = ${JSON.stringify(samples["legalActions"])};
      export const allEvents: GameEvent[] = ${JSON.stringify(samples["events"])};
      export const httpBootstrap: RoomBootstrapResponse = ${JSON.stringify(samples["httpBootstrap"])};
      export const httpRoomState: RoomStateResponse = ${JSON.stringify(samples["httpRoomState"])};
      export const httpError: HttpErrorResponse = ${JSON.stringify(samples["httpError"])};
      export const endedState: ClientGameState = ${JSON.stringify(samples["endedState"])};
      export const customDayNightState: ClientGameState = ${JSON.stringify(samples["customDayNightState"])};
      export const nightArrivalState: ClientGameState = ${JSON.stringify(samples["nightArrivalState"])};
      export const darknessIsComingState: ClientGameState = ${JSON.stringify(samples["darknessIsComingState"])};
      export const darknessIsComingFallenState: ClientGameState = ${JSON.stringify(samples["darknessIsComingFallenState"])};
    `;
    const diagnostics = typecheckAgainstGeneratedWireTypes(contractCheckSource);
    expect(diagnostics).toEqual([]);
  } finally {
    solo.connection.disconnect();
    online.connection.disconnect();
  }
});

test("sendNewGame forwards balancedDevelopment only on co-op hotseat and decodeServerMessage validates lobby flag", () => {
  const conn = openConnection(SESSION_MODE_LOCAL);
  try {
    // 1. Co-op hotseat forwards balancedDevelopment: true.
    conn.connection.sendNewGame(
      {
        launchMode: GAME_LAUNCH_MODE_HOTSEAT,
        playerIds: ["player_0", "player_1"],
        heroIds: [HERO_ARYTHEA, HERO_TOVAK],
        seats: [
          { playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL },
          { playerId: "player_1", heroId: HERO_TOVAK, controller: GAME_SEAT_CONTROLLER_LOCAL },
        ],
        scenarioId: SCENARIO_FULL_COOPERATION_2P,
        balancedDevelopment: true,
      },
      42
    );
    expect(JSON.parse(conn.sent[0]!)).toMatchObject({
      type: "new_game",
      scenarioId: SCENARIO_FULL_COOPERATION_2P,
      balancedDevelopment: true,
    });

    // 2. Competitive hotseat omits balancedDevelopment even if accidentally set.
    conn.connection.sendNewGame(
      {
        launchMode: GAME_LAUNCH_MODE_HOTSEAT,
        playerIds: ["player_0", "player_1"],
        heroIds: [HERO_ARYTHEA, HERO_TOVAK],
        seats: [
          { playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL },
          { playerId: "player_1", heroId: HERO_TOVAK, controller: GAME_SEAT_CONTROLLER_LOCAL },
        ],
        scenarioId: SCENARIO_FULL_CONQUEST_2P,
        balancedDevelopment: true,
      },
      42
    );
    expect(JSON.parse(conn.sent[1]!)).not.toHaveProperty("balancedDevelopment");

    // 3. decodeServerMessage accepts boolean lobby.balancedDevelopment and rejects non-boolean.
    const baseLobby = {
      gameId: "ROOM42",
      scenarioId: SCENARIO_FULL_COOPERATION_2P,
      playerCount: 2,
      status: "lobby",
      slots: [
        { playerId: "player_0", heroId: HERO_ARYTHEA, ready: true },
        { playerId: null, heroId: null, ready: false },
      ],
    };
    conn.deliver(
      JSON.stringify({
        type: SERVER_MSG_LOBBY_UPDATE,
        lobby: { ...baseLobby, balancedDevelopment: true },
      })
    );
    expect(conn.options.onLobbyUpdate.mock.calls[0]?.[0].balancedDevelopment).toBe(true);

    conn.deliver(
      JSON.stringify({
        type: SERVER_MSG_LOBBY_UPDATE,
        lobby: { ...baseLobby, balancedDevelopment: "yes" },
      })
    );
    expect(conn.options.onLobbyUpdate).toHaveBeenCalledTimes(1);
    expect(conn.options.onError).toHaveBeenCalledTimes(1);
  } finally {
    conn.connection.disconnect();
  }
});

test("rejects protocols predating the Volkare attack decision", () => {
  for (const previousProtocolVersion of [1, 2, 3]) {
    const { connection, deliver, options } = openConnection(SESSION_MODE_ONLINE, {
      autoHello: false,
    });

    try {
      deliver(JSON.stringify({
        type: SERVER_MSG_HELLO,
        protocolVersion: previousProtocolVersion,
      }));
      expect(options.onStatusChange).toHaveBeenLastCalledWith("error");
      expect(options.onError).toHaveBeenCalledWith(
        PROTOCOL_MISMATCH_MESSAGE,
        ERR_PROTOCOL_MISMATCH
      );
    } finally {
      connection.disconnect();
    }
  }
});

test("sendDevFixture guards non-local/unestablished sockets, overrides hotseat for drills, and rolls back on error", () => {
  const onlineConn = openConnection(SESSION_MODE_ONLINE);
  try {
    expect(
      onlineConn.connection.sendDevFixture(
        {
          launchMode: GAME_LAUNCH_MODE_SOLO,
          playerIds: ["player_0"],
          heroIds: [HERO_ARYTHEA],
          seats: [{ playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL }],
          scenarioId: SCENARIO_FIRST_RECONNAISSANCE,
        },
        { seed: 42 }
      )
    ).toBe(false);
    expect(onlineConn.sent).toHaveLength(0);
  } finally {
    onlineConn.connection.disconnect();
  }

  const hotseatConfig = {
    launchMode: GAME_LAUNCH_MODE_HOTSEAT,
    playerIds: ["player_0", "player_1"],
    heroIds: [HERO_ARYTHEA, HERO_TOVAK],
    seats: [
      { playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL },
      { playerId: "player_1", heroId: HERO_TOVAK, controller: GAME_SEAT_CONTROLLER_LOCAL },
    ],
    scenarioId: SCENARIO_FULL_CONQUEST_2P,
  };
  const localConn = openConnection(SESSION_MODE_LOCAL);
  try {
    // Rejected before a local session is established.
    expect(localConn.connection.sendDevFixture(hotseatConfig, { seed: 42 })).toBe(false);

    localConn.deliver(
      JSON.stringify({
        type: "local_session_created",
        sessionId: "sess_prev",
        sessionToken: "tok_prev",
      })
    );
    localConn.deliver(
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state: createMinimalState(),
        legal_actions: ["EndTurn"],
        epoch: 4,
        events: [],
      })
    );

    // Scenario fixture launches as solo (not hotseat) and carries abandon credentials.
    const combatJson = JSON.stringify({
      type: "CombatDrill",
      enemy_tokens: ["diggers_1"],
      is_fortified: false,
    });
    expect(
      localConn.connection.sendDevFixture(hotseatConfig, { seed: 99, scenario: combatJson })
    ).toBe(true);
    // Rejects overlapping fixture launch while awaiting replacement snapshot.
    expect(localConn.connection.sendDevFixture(hotseatConfig, { seed: 100 })).toBe(false);
    expect(localConn.sent).toHaveLength(1);
    const drillFrame = JSON.parse(localConn.sent[0]!);
    expect(drillFrame).toEqual({
      type: "dev_launch_fixture",
      hero: HERO_ARYTHEA,
      seed: 99,
      scenario: combatJson,
      abandonSessionId: "sess_prev",
      abandonSessionToken: "tok_prev",
    });

    // Server error restores previous local session and epoch.
    localConn.deliver(
      JSON.stringify({
        type: "error",
        message: "bad enemy",
        errorCode: ERR_INVALID_PAYLOAD,
      })
    );
    expect(localConn.connection.hasResumableLocalSession()).toBe(true);
    expect(localConn.options.onError).toHaveBeenLastCalledWith("bad enemy", ERR_INVALID_PAYLOAD);

    // Custom-seed restart without scenario preserves hotseat launch mode & seats.
    expect(localConn.connection.sendDevFixture(hotseatConfig, { seed: 1234 })).toBe(true);
    const restartFrame = JSON.parse(localConn.sent[1]!);
    expect(restartFrame).toEqual({
      type: "dev_launch_fixture",
      seed: 1234,
      launchMode: GAME_LAUNCH_MODE_HOTSEAT,
      scenarioId: SCENARIO_FULL_CONQUEST_2P,
      players: [
        { playerId: "player_0", hero: HERO_ARYTHEA },
        { playerId: "player_1", hero: HERO_TOVAK },
      ],
      abandonSessionId: "sess_prev",
      abandonSessionToken: "tok_prev",
    });

    // Debug-unavailable error also restores previous local session.
    localConn.deliver(
      JSON.stringify({
        type: "error",
        message: "unavailable",
        errorCode: ERR_DEBUG_UNAVAILABLE,
      })
    );
    expect(localConn.connection.hasResumableLocalSession()).toBe(true);
    expect(localConn.options.onError).toHaveBeenLastCalledWith(
      "unavailable",
      ERR_DEBUG_UNAVAILABLE
    );

    // Custom-seed restart forwards dayNightSequence & balancedDevelopment on co-op hotseat (F1).
    const coopNightConfig = {
      launchMode: GAME_LAUNCH_MODE_HOTSEAT,
      playerIds: ["player_0", "player_1"],
      heroIds: [HERO_ARYTHEA, HERO_TOVAK],
      seats: [
        { playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL },
        { playerId: "player_1", heroId: HERO_TOVAK, controller: GAME_SEAT_CONTROLLER_LOCAL },
      ],
      scenarioId: SCENARIO_FULL_COOPERATION_2P,
      dayNightSequence: { mode: DAY_NIGHT_MODE_ALL_NIGHT },
      balancedDevelopment: true,
    };
    expect(localConn.connection.sendDevFixture(coopNightConfig, { seed: 2222 })).toBe(true);
    expect(JSON.parse(localConn.sent[2]!)).toEqual({
      type: "dev_launch_fixture",
      seed: 2222,
      launchMode: GAME_LAUNCH_MODE_HOTSEAT,
      scenarioId: SCENARIO_FULL_COOPERATION_2P,
      players: [
        { playerId: "player_0", hero: HERO_ARYTHEA },
        { playerId: "player_1", hero: HERO_TOVAK },
      ],
      dayNightSequence: { mode: DAY_NIGHT_MODE_ALL_NIGHT },
      balancedDevelopment: true,
      abandonSessionId: "sess_prev",
      abandonSessionToken: "tok_prev",
    });

    // Restore session via server error, then verify drill scenario omits dayNightSequence/balancedDevelopment.
    localConn.deliver(
      JSON.stringify({
        type: "error",
        message: "retry",
        errorCode: ERR_INVALID_PAYLOAD,
      })
    );
    expect(
      localConn.connection.sendDevFixture(coopNightConfig, { seed: 2223, scenario: "exploration" })
    ).toBe(true);
    const drillOnly = JSON.parse(localConn.sent[3]!);
    expect(drillOnly).not.toHaveProperty("dayNightSequence");
    expect(drillOnly).not.toHaveProperty("balancedDevelopment");

    // Restore session, then verify throwing ws.send rolls back state and preserves resumability (F2).
    const throwingConn = openConnection(SESSION_MODE_LOCAL, {
      onClientMessage: (msg) => {
        if (msg.type === "dev_launch_fixture" && msg.seed === 2224) {
          throw new Error("socket send boom");
        }
      },
    });
    try {
      throwingConn.deliver(
        JSON.stringify({
          type: "local_session_created",
          sessionId: "sess_throw",
          sessionToken: "tok_throw",
        })
      );
      throwingConn.deliver(
        JSON.stringify({
          type: SERVER_MSG_STATE_UPDATE,
          state: createMinimalState(),
          legal_actions: ["EndTurn"],
          epoch: 1,
          events: [],
        })
      );
      expect(throwingConn.connection.sendDevFixture(coopNightConfig, { seed: 2224 })).toBe(false);
      expect(throwingConn.connection.hasResumableLocalSession()).toBe(true);
      expect(throwingConn.connection.sendDevFixture(coopNightConfig, { seed: 2225 })).toBe(true);
      expect(JSON.parse(throwingConn.sent[1]!)).toMatchObject({ seed: 2225 });
    } finally {
      throwingConn.connection.disconnect();
    }
  } finally {
    localConn.connection.disconnect();
  }
});

test("sendNewGame forwards justFameVariant for solo and hotseat and typechecks against generated ClientMessage", () => {
  const conn = openConnection(SESSION_MODE_LOCAL);
  try {
    // 1. Omitted when false/undefined.
    conn.connection.sendNewGame(
      {
        launchMode: GAME_LAUNCH_MODE_SOLO,
        playerIds: ["player_0"],
        heroIds: [HERO_ARYTHEA],
        seats: [{ playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL }],
        scenarioId: SCENARIO_FIRST_RECONNAISSANCE,
      },
      42
    );
    expect(JSON.parse(conn.sent[0]!)).not.toHaveProperty("justFameVariant");

    // 2. Forwarded for Solo when true.
    conn.connection.sendNewGame(
      {
        launchMode: GAME_LAUNCH_MODE_SOLO,
        playerIds: ["player_0"],
        heroIds: [HERO_ARYTHEA],
        seats: [{ playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL }],
        scenarioId: SCENARIO_FIRST_RECONNAISSANCE,
        justFameVariant: true,
      },
      42
    );
    expect(JSON.parse(conn.sent[1]!)).toMatchObject({
      type: "new_game",
      justFameVariant: true,
    });

    // 3. Forwarded for Hotseat when true.
    conn.connection.sendNewGame(
      {
        launchMode: GAME_LAUNCH_MODE_HOTSEAT,
        playerIds: ["player_0", "player_1"],
        heroIds: [HERO_ARYTHEA, HERO_TOVAK],
        seats: [
          { playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL },
          { playerId: "player_1", heroId: HERO_TOVAK, controller: GAME_SEAT_CONTROLLER_LOCAL },
        ],
        scenarioId: SCENARIO_FULL_CONQUEST_2P,
        justFameVariant: true,
      },
      42
    );
    expect(JSON.parse(conn.sent[2]!)).toMatchObject({
      type: "new_game",
      launchMode: GAME_LAUNCH_MODE_HOTSEAT,
      justFameVariant: true,
    });

    const importPath = GENERATED_TYPES_INDEX.replace(/\\/g, "/");
    const validDiagnostics = typecheckAgainstGeneratedWireTypes(`
      import type { ClientMessage } from "${importPath}";
      export const withTrue: ClientMessage = { type: "new_game", justFameVariant: true };
      export const withNull: ClientMessage = { type: "new_game", justFameVariant: null };
      export const omitted: ClientMessage = { type: "new_game" };
    `);
    expect(validDiagnostics).toEqual([]);

    const badDiagnostics = typecheckAgainstGeneratedWireTypes(`
      import type { ClientMessage } from "${importPath}";
      export const badType: ClientMessage = { type: "new_game", justFameVariant: "yes" };
    `);
    expect(badDiagnostics.length).toBeGreaterThanOrEqual(1);
  } finally {
    conn.connection.disconnect();
  }
});

test("sendNewGame forwards randomCities for solo and hotseat and typechecks against generated wire types", () => {
  const conn = openConnection(SESSION_MODE_LOCAL);
  try {
    // 1. Omitted when false/undefined.
    conn.connection.sendNewGame(
      {
        launchMode: GAME_LAUNCH_MODE_SOLO,
        playerIds: ["player_0"],
        heroIds: [HERO_ARYTHEA],
        seats: [{ playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL }],
        scenarioId: SCENARIO_FIRST_RECONNAISSANCE,
      },
      42
    );
    expect(JSON.parse(conn.sent[0]!)).not.toHaveProperty("randomCities");

    // 2. Forwarded for Solo when true.
    conn.connection.sendNewGame(
      {
        launchMode: GAME_LAUNCH_MODE_SOLO,
        playerIds: ["player_0"],
        heroIds: [HERO_ARYTHEA],
        seats: [{ playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL }],
        scenarioId: SCENARIO_FIRST_RECONNAISSANCE,
        randomCities: true,
      },
      42
    );
    expect(JSON.parse(conn.sent[1]!)).toMatchObject({
      type: "new_game",
      randomCities: true,
    });

    // 3. Forwarded for Hotseat when true.
    conn.connection.sendNewGame(
      {
        launchMode: GAME_LAUNCH_MODE_HOTSEAT,
        playerIds: ["player_0", "player_1"],
        heroIds: [HERO_ARYTHEA, HERO_TOVAK],
        seats: [
          { playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL },
          { playerId: "player_1", heroId: HERO_TOVAK, controller: GAME_SEAT_CONTROLLER_LOCAL },
        ],
        scenarioId: SCENARIO_FULL_CONQUEST_2P,
        randomCities: true,
      },
      42
    );
    expect(JSON.parse(conn.sent[2]!)).toMatchObject({
      type: "new_game",
      launchMode: GAME_LAUNCH_MODE_HOTSEAT,
      randomCities: true,
    });

    const importPath = GENERATED_TYPES_INDEX.replace(/\\/g, "/");
    const validDiagnostics = typecheckAgainstGeneratedWireTypes(`
      import type { ClientMessage, CreateGameRequest, LobbyState } from "${importPath}";
      export const msgTrue: ClientMessage = { type: "new_game", randomCities: true };
      export const msgNull: ClientMessage = { type: "new_game", randomCities: null };
      export const roomTrue: ClientMessage = { type: "create_room", playerCount: 2, randomCities: true };
      export const reqTrue: CreateGameRequest = { playerCount: 2, randomCities: true };
      export const reqNull: CreateGameRequest = { playerCount: 2, randomCities: null };
      export const lobbyFlag: LobbyState["randomCities"] = true;
      export const lobbyOmitted: LobbyState["randomCities"] = undefined;
    `);
    expect(validDiagnostics).toEqual([]);

    const badDiagnostics = typecheckAgainstGeneratedWireTypes(`
      import type { ClientMessage } from "${importPath}";
      export const badType: ClientMessage = { type: "new_game", randomCities: "yes" };
    `);
    expect(badDiagnostics.length).toBeGreaterThanOrEqual(1);

    // F1: decodeServerMessage accepts boolean lobby.randomCities and rejects non-boolean.
    const baseLobby = {
      gameId: "ROOM01",
      scenarioId: SCENARIO_FULL_CONQUEST_2P,
      playerCount: 2,
      status: "lobby" as const,
      slots: [
        { playerId: "player_0", heroId: HERO_ARYTHEA, ready: true },
        { playerId: null, heroId: null, ready: false },
      ],
    };
    const beforeValid = conn.options.onLobbyUpdate.mock.calls.length;
    conn.deliver(
      JSON.stringify({
        type: "lobby_update",
        lobby: { ...baseLobby, randomCities: true },
      })
    );
    expect(conn.options.onLobbyUpdate.mock.calls[beforeValid]?.[0].randomCities).toBe(true);

    const beforeInvalid = conn.options.onLobbyUpdate.mock.calls.length;
    conn.deliver(
      JSON.stringify({
        type: "lobby_update",
        lobby: { ...baseLobby, randomCities: "yes" },
      })
    );
    expect(conn.options.onLobbyUpdate.mock.calls.length).toBe(beforeInvalid);
    expect(conn.options.onError).toHaveBeenCalledTimes(1);
  } finally {
    conn.connection.disconnect();
  }
});

test("sendNewGame forwards randomTileOrientation for solo and hotseat and typechecks against generated wire types", () => {
  const conn = openConnection(SESSION_MODE_LOCAL);
  try {
    // 1. Omitted when false/undefined.
    conn.connection.sendNewGame(
      {
        launchMode: GAME_LAUNCH_MODE_SOLO,
        playerIds: ["player_0"],
        heroIds: [HERO_ARYTHEA],
        seats: [{ playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL }],
        scenarioId: SCENARIO_FIRST_RECONNAISSANCE,
      },
      42
    );
    expect(JSON.parse(conn.sent[0]!)).not.toHaveProperty("randomTileOrientation");

    // 2. Forwarded for Solo when true.
    conn.connection.sendNewGame(
      {
        launchMode: GAME_LAUNCH_MODE_SOLO,
        playerIds: ["player_0"],
        heroIds: [HERO_ARYTHEA],
        seats: [{ playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL }],
        scenarioId: SCENARIO_FIRST_RECONNAISSANCE,
        randomTileOrientation: true,
      },
      42
    );
    expect(JSON.parse(conn.sent[1]!)).toMatchObject({
      type: "new_game",
      randomTileOrientation: true,
    });

    // 3. Forwarded for Hotseat when true.
    conn.connection.sendNewGame(
      {
        launchMode: GAME_LAUNCH_MODE_HOTSEAT,
        playerIds: ["player_0", "player_1"],
        heroIds: [HERO_ARYTHEA, HERO_TOVAK],
        seats: [
          { playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL },
          { playerId: "player_1", heroId: HERO_TOVAK, controller: GAME_SEAT_CONTROLLER_LOCAL },
        ],
        scenarioId: SCENARIO_FULL_CONQUEST_2P,
        randomTileOrientation: true,
      },
      42
    );
    expect(JSON.parse(conn.sent[2]!)).toMatchObject({
      type: "new_game",
      launchMode: GAME_LAUNCH_MODE_HOTSEAT,
      randomTileOrientation: true,
    });

    const importPath = GENERATED_TYPES_INDEX.replace(/\\/g, "/");
    const validDiagnostics = typecheckAgainstGeneratedWireTypes(`
      import type { ClientMessage, CreateGameRequest, LobbyState } from "${importPath}";
      export const msgTrue: ClientMessage = { type: "new_game", randomTileOrientation: true };
      export const msgNull: ClientMessage = { type: "new_game", randomTileOrientation: null };
      export const roomTrue: ClientMessage = { type: "create_room", playerCount: 2, randomTileOrientation: true };
      export const reqTrue: CreateGameRequest = { playerCount: 2, randomTileOrientation: true };
      export const reqNull: CreateGameRequest = { playerCount: 2, randomTileOrientation: null };
      export const lobbyFlag: LobbyState["randomTileOrientation"] = true;
      export const lobbyOmitted: LobbyState["randomTileOrientation"] = undefined;
    `);
    expect(validDiagnostics).toEqual([]);

    const badDiagnostics = typecheckAgainstGeneratedWireTypes(`
      import type { ClientMessage } from "${importPath}";
      export const badType: ClientMessage = { type: "new_game", randomTileOrientation: "yes" };
    `);
    expect(badDiagnostics.length).toBeGreaterThanOrEqual(1);

    // decodeServerMessage accepts boolean lobby.randomTileOrientation and rejects non-boolean.
    const baseLobby = {
      gameId: "ROOM01",
      scenarioId: SCENARIO_FULL_CONQUEST_2P,
      playerCount: 2,
      status: LOBBY_STATUS_LOBBY,
      slots: [
        { playerId: "player_0", heroId: HERO_ARYTHEA, ready: true },
        { playerId: null, heroId: null, ready: false },
      ],
    };
    const beforeValid = conn.options.onLobbyUpdate.mock.calls.length;
    conn.deliver(
      JSON.stringify({
        type: SERVER_MSG_LOBBY_UPDATE,
        lobby: { ...baseLobby, randomTileOrientation: true },
      })
    );
    expect(conn.options.onLobbyUpdate.mock.calls[beforeValid]?.[0].randomTileOrientation).toBe(
      true
    );

    const beforeInvalid = conn.options.onLobbyUpdate.mock.calls.length;
    conn.deliver(
      JSON.stringify({
        type: SERVER_MSG_LOBBY_UPDATE,
        lobby: { ...baseLobby, randomTileOrientation: "yes" },
      })
    );
    expect(conn.options.onLobbyUpdate.mock.calls.length).toBe(beforeInvalid);
    expect(conn.options.onError).toHaveBeenCalledTimes(1);
  } finally {
    conn.connection.disconnect();
  }
});

test("sendNewGame forwards ambushVariant for solo and hotseat and typechecks against generated wire types", () => {
  const conn = openConnection(SESSION_MODE_LOCAL);
  try {
    // 1. Omitted when false/undefined.
    conn.connection.sendNewGame(
      {
        launchMode: GAME_LAUNCH_MODE_SOLO,
        playerIds: ["player_0"],
        heroIds: [HERO_ARYTHEA],
        seats: [{ playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL }],
        scenarioId: SCENARIO_FIRST_RECONNAISSANCE,
      },
      42
    );
    expect(JSON.parse(conn.sent[0]!)).not.toHaveProperty("ambushVariant");

    // 2. Forwarded for Solo when true.
    conn.connection.sendNewGame(
      {
        launchMode: GAME_LAUNCH_MODE_SOLO,
        playerIds: ["player_0"],
        heroIds: [HERO_ARYTHEA],
        seats: [{ playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL }],
        scenarioId: SCENARIO_FIRST_RECONNAISSANCE,
        ambushVariant: true,
      },
      42
    );
    expect(JSON.parse(conn.sent[1]!)).toMatchObject({
      type: "new_game",
      ambushVariant: true,
    });

    // 3. Forwarded for Hotseat when true.
    conn.connection.sendNewGame(
      {
        launchMode: GAME_LAUNCH_MODE_HOTSEAT,
        playerIds: ["player_0", "player_1"],
        heroIds: [HERO_ARYTHEA, HERO_TOVAK],
        seats: [
          { playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL },
          { playerId: "player_1", heroId: HERO_TOVAK, controller: GAME_SEAT_CONTROLLER_LOCAL },
        ],
        scenarioId: SCENARIO_FULL_CONQUEST_2P,
        ambushVariant: true,
      },
      42
    );
    expect(JSON.parse(conn.sent[2]!)).toMatchObject({
      type: "new_game",
      launchMode: GAME_LAUNCH_MODE_HOTSEAT,
      ambushVariant: true,
    });

    const importPath = GENERATED_TYPES_INDEX.replace(/\\/g, "/");
    const validDiagnostics = typecheckAgainstGeneratedWireTypes(`
      import type { ClientGameState, ClientMessage, CreateGameRequest, LobbyState } from "${importPath}";
      export const msgTrue: ClientMessage = { type: "new_game", ambushVariant: true };
      export const msgNull: ClientMessage = { type: "new_game", ambushVariant: null };
      export const roomTrue: ClientMessage = { type: "create_room", playerCount: 2, ambushVariant: true };
      export const roomNull: ClientMessage = { type: "create_room", playerCount: 2, ambushVariant: null };
      export const reqTrue: CreateGameRequest = { playerCount: 2, ambushVariant: true };
      export const reqNull: CreateGameRequest = { playerCount: 2, ambushVariant: null };
      export const lobbyFlag: LobbyState["ambushVariant"] = true;
      export const lobbyOmitted: LobbyState["ambushVariant"] = undefined;
      export const stateFlag: ClientGameState["ambushVariant"] = true;
      export const stateOmitted: ClientGameState["ambushVariant"] = undefined;
    `);
    expect(validDiagnostics).toEqual([]);

    const badDiagnostics = typecheckAgainstGeneratedWireTypes(`
      import type { ClientMessage } from "${importPath}";
      export const badType: ClientMessage = { type: "new_game", ambushVariant: "yes" };
    `);
    expect(badDiagnostics.length).toBeGreaterThanOrEqual(1);

    // decodeServerMessage accepts boolean lobby.ambushVariant and rejects non-boolean.
    const baseLobby = {
      gameId: "ROOM01",
      scenarioId: SCENARIO_FULL_CONQUEST_2P,
      playerCount: 2,
      status: LOBBY_STATUS_LOBBY,
      slots: [
        { playerId: "player_0", heroId: HERO_ARYTHEA, ready: true },
        { playerId: null, heroId: null, ready: false },
      ],
    };
    const beforeValid = conn.options.onLobbyUpdate.mock.calls.length;
    conn.deliver(
      JSON.stringify({
        type: SERVER_MSG_LOBBY_UPDATE,
        lobby: { ...baseLobby, ambushVariant: true },
      })
    );
    expect(conn.options.onLobbyUpdate.mock.calls[beforeValid]?.[0].ambushVariant).toBe(true);

    const beforeInvalid = conn.options.onLobbyUpdate.mock.calls.length;
    conn.deliver(
      JSON.stringify({
        type: SERVER_MSG_LOBBY_UPDATE,
        lobby: { ...baseLobby, ambushVariant: "yes" },
      })
    );
    expect(conn.options.onLobbyUpdate.mock.calls.length).toBe(beforeInvalid);
    expect(conn.options.onError).toHaveBeenCalledTimes(1);

    // decodeServerMessage accepts boolean/omitted state.ambushVariant and rejects non-boolean.
    const beforeStateOmitted = conn.options.onGameUpdate.mock.calls.length;
    conn.deliver(
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state: createMinimalState(),
        events: [],
        legal_actions: [],
        epoch: 0,
      })
    );
    expect(conn.options.onGameUpdate.mock.calls[beforeStateOmitted]?.[0].ambushVariant).toBeUndefined();

    const beforeStateValid = conn.options.onGameUpdate.mock.calls.length;
    conn.deliver(
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state: Object.assign({}, createMinimalState(), { ambushVariant: true }),
        events: [],
        legal_actions: [],
        epoch: 1,
      })
    );
    expect(conn.options.onGameUpdate.mock.calls[beforeStateValid]?.[0].ambushVariant).toBe(true);

    const errorsBeforeStateInvalid = conn.options.onError.mock.calls.length;
    const updatesBeforeStateInvalid = conn.options.onGameUpdate.mock.calls.length;
    conn.deliver(
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state: Object.assign({}, createMinimalState(), { ambushVariant: "false" }),
        events: [],
        legal_actions: [],
        epoch: 2,
      })
    );
    expect(conn.options.onGameUpdate.mock.calls.length).toBe(updatesBeforeStateInvalid);
    expect(conn.options.onError.mock.calls.length).toBe(errorsBeforeStateInvalid + 1);
  } finally {
    conn.connection.disconnect();
  }
});

test("sendConcede sends out-of-band concede message and generated types accept optional fields", () => {
  const conn = openConnection(SESSION_MODE_ONLINE, { autoHello: false });
  try {
    expect(conn.connection.sendConcede()).toBe(false);
    conn.deliver(JSON.stringify({ type: SERVER_MSG_HELLO, protocolVersion: PROTOCOL_VERSION }));
    expect(conn.connection.sendConcede()).toBe(true);
    expect(JSON.parse(conn.sent[conn.sent.length - 1]!)).toEqual({ type: "concede" });

    const importPath = GENERATED_TYPES_INDEX.replace(/\\/g, "/");
    const validDiagnostics = typecheckAgainstGeneratedWireTypes(`
      import type { ClientMessage, ClientGameState, FinalScoreResult } from "${importPath}";
      export const msg: ClientMessage = { type: "concede" };
      export type HasConcedeAllowed = ClientGameState["concedeAllowed"];
      export type HasConcededBy = FinalScoreResult["concededByPlayerId"];
      export const acceptBool: HasConcedeAllowed = true;
      export const acceptUndef: HasConcedeAllowed = undefined;
      export const acceptStr: HasConcededBy = "player_0";
    `);
    expect(validDiagnostics).toEqual([]);

    // Non-boolean concedeAllowed must be rejected by decodeServerMessage
    conn.deliver(
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state: Object.assign({}, createMinimalState(), { concedeAllowed: "yes" }),
        legal_actions: [],
        epoch: 0,
        events: [],
      })
    );
    expect(conn.options.onGameUpdate).toHaveBeenCalledTimes(0);
    expect(conn.options.onError).toHaveBeenCalledTimes(1);
  } finally {
    conn.connection.disconnect();
  }
});

test("sendNewGame forwards pursuitVariant for solo and hotseat and typechecks against generated wire types", () => {
  const conn = openConnection(SESSION_MODE_LOCAL);
  try {
    // 1. Omitted when false/undefined.
    conn.connection.sendNewGame(
      {
        launchMode: GAME_LAUNCH_MODE_SOLO,
        playerIds: ["player_0"],
        heroIds: [HERO_ARYTHEA],
        seats: [{ playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL }],
        scenarioId: SCENARIO_FIRST_RECONNAISSANCE,
      },
      42
    );
    expect(JSON.parse(conn.sent[0]!)).not.toHaveProperty("pursuitVariant");

    // 2. Forwarded for Solo when true.
    conn.connection.sendNewGame(
      {
        launchMode: GAME_LAUNCH_MODE_SOLO,
        playerIds: ["player_0"],
        heroIds: [HERO_ARYTHEA],
        seats: [{ playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL }],
        scenarioId: SCENARIO_FIRST_RECONNAISSANCE,
        pursuitVariant: true,
      },
      42
    );
    expect(JSON.parse(conn.sent[1]!)).toMatchObject({
      type: "new_game",
      pursuitVariant: true,
    });

    // 3. Forwarded for Hotseat when true.
    conn.connection.sendNewGame(
      {
        launchMode: GAME_LAUNCH_MODE_HOTSEAT,
        playerIds: ["player_0", "player_1"],
        heroIds: [HERO_ARYTHEA, HERO_TOVAK],
        seats: [
          { playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL },
          { playerId: "player_1", heroId: HERO_TOVAK, controller: GAME_SEAT_CONTROLLER_LOCAL },
        ],
        scenarioId: SCENARIO_FULL_CONQUEST_2P,
        pursuitVariant: true,
      },
      42
    );
    expect(JSON.parse(conn.sent[2]!)).toMatchObject({
      type: "new_game",
      launchMode: GAME_LAUNCH_MODE_HOTSEAT,
      pursuitVariant: true,
    });

    const importPath = GENERATED_TYPES_INDEX.replace(/\\/g, "/");
    const validDiagnostics = typecheckAgainstGeneratedWireTypes(`
      import type { ClientGameState, ClientMessage, ClientPursuingEnemy, CreateGameRequest, LobbyState } from "${importPath}";
      export const msgTrue: ClientMessage = { type: "new_game", pursuitVariant: true };
      export const msgNull: ClientMessage = { type: "new_game", pursuitVariant: null };
      export const roomTrue: ClientMessage = { type: "create_room", playerCount: 2, pursuitVariant: true };
      export const reqTrue: CreateGameRequest = { playerCount: 2, pursuitVariant: true };
      export const reqNull: CreateGameRequest = { playerCount: 2, pursuitVariant: null };
      export const lobbyFlag: LobbyState["pursuitVariant"] = true;
      export const lobbyOmitted: LobbyState["pursuitVariant"] = undefined;
      export const stateFlag: ClientGameState["pursuitVariant"] = true;
      export const rampType: ClientPursuingEnemy["rampagingType"] = "orc_marauder";
    `);
    expect(validDiagnostics).toEqual([]);

    const badDiagnostics = typecheckAgainstGeneratedWireTypes(`
      import type { ClientMessage } from "${importPath}";
      export const badType: ClientMessage = { type: "new_game", pursuitVariant: "yes" };
    `);
    expect(badDiagnostics.length).toBeGreaterThanOrEqual(1);

    // decodeServerMessage accepts boolean lobby.pursuitVariant and rejects non-boolean.
    const baseLobby = {
      gameId: "ROOM01",
      scenarioId: SCENARIO_FULL_CONQUEST_2P,
      playerCount: 2,
      status: "lobby" as const,
      slots: [
        { playerId: "player_0", heroId: HERO_ARYTHEA, ready: true },
        { playerId: null, heroId: null, ready: false },
      ],
    };
    const beforeValid = conn.options.onLobbyUpdate.mock.calls.length;
    conn.deliver(
      JSON.stringify({
        type: "lobby_update",
        lobby: { ...baseLobby, pursuitVariant: true },
      })
    );
    expect(conn.options.onLobbyUpdate.mock.calls[beforeValid]?.[0].pursuitVariant).toBe(true);

    const beforeInvalid = conn.options.onLobbyUpdate.mock.calls.length;
    conn.deliver(
      JSON.stringify({
        type: "lobby_update",
        lobby: { ...baseLobby, pursuitVariant: "yes" },
      })
    );
    expect(conn.options.onLobbyUpdate.mock.calls.length).toBe(beforeInvalid);
    expect(conn.options.onError).toHaveBeenCalledTimes(1);
  } finally {
    conn.connection.disconnect();
  }
});

test("sendNewGame forwards actionUpgrades for solo and hotseat and typechecks against generated wire types", () => {
  const conn = openConnection(SESSION_MODE_LOCAL);
  try {
    conn.connection.sendNewGame(
      {
        launchMode: GAME_LAUNCH_MODE_SOLO,
        playerIds: ["player_0"],
        heroIds: [HERO_ARYTHEA],
        seats: [{ playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL }],
        scenarioId: SCENARIO_FIRST_RECONNAISSANCE,
      },
      42
    );
    expect(JSON.parse(conn.sent[0]!)).not.toHaveProperty("actionUpgrades");

    conn.connection.sendNewGame(
      {
        launchMode: GAME_LAUNCH_MODE_SOLO,
        playerIds: ["player_0"],
        heroIds: [HERO_ARYTHEA],
        seats: [{ playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL }],
        scenarioId: SCENARIO_FIRST_RECONNAISSANCE,
        actionUpgrades: true,
      },
      42
    );
    expect(JSON.parse(conn.sent[1]!)).toMatchObject({
      type: "new_game",
      actionUpgrades: true,
    });

    conn.connection.sendNewGame(
      {
        launchMode: GAME_LAUNCH_MODE_HOTSEAT,
        playerIds: ["player_0", "player_1"],
        heroIds: [HERO_ARYTHEA, HERO_TOVAK],
        seats: [
          { playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL },
          { playerId: "player_1", heroId: HERO_TOVAK, controller: GAME_SEAT_CONTROLLER_LOCAL },
        ],
        scenarioId: SCENARIO_FULL_CONQUEST_2P,
        actionUpgrades: true,
      },
      42
    );
    expect(JSON.parse(conn.sent[2]!)).toMatchObject({
      type: "new_game",
      launchMode: GAME_LAUNCH_MODE_HOTSEAT,
      actionUpgrades: true,
    });

    // Never forward actionUpgrades for training drills.
    conn.connection.sendNewGame(
      {
        launchMode: GAME_LAUNCH_MODE_SOLO,
        playerIds: ["player_0"],
        heroIds: [HERO_ARYTHEA],
        seats: [{ playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL }],
        scenarioId: SCENARIO_FIRST_RECONNAISSANCE,
        serverScenario: "exploration_tiny",
        actionUpgrades: true,
      },
      42
    );
    expect(JSON.parse(conn.sent[3]!)).not.toHaveProperty("actionUpgrades");

    const importPath = GENERATED_TYPES_INDEX.replace(/\\/g, "/");
    const validDiagnostics = typecheckAgainstGeneratedWireTypes(`
      import type { ClientGameState, ClientMessage, CreateGameRequest, LobbyState } from "${importPath}";
      export const msgTrue: ClientMessage = { type: "new_game", actionUpgrades: true };
      export const msgNull: ClientMessage = { type: "new_game", actionUpgrades: null };
      export const roomTrue: ClientMessage = { type: "create_room", playerCount: 2, actionUpgrades: true };
      export const reqTrue: CreateGameRequest = { playerCount: 2, actionUpgrades: true };
      export const lobbyFlag: LobbyState["actionUpgrades"] = true;
      export const auState: ClientGameState["actionUpgrades"] = {
        displayedAas: ["intimidate"],
        remainingPickOrder: ["player_0"],
        scores: [{ playerId: "player_0", score: 5, fame: 10, level: 1, levelBonus: 0 }],
      };
    `);
    expect(validDiagnostics).toEqual([]);
  } finally {
    conn.connection.disconnect();
  }
});

test("sendNewGame forwards controlOverOffers only for solo launches", () => {
  const conn = openConnection(SESSION_MODE_LOCAL);
  try {
    conn.connection.sendNewGame(
      {
        launchMode: GAME_LAUNCH_MODE_SOLO,
        playerIds: ["player_0"],
        heroIds: [HERO_ARYTHEA],
        seats: [{ playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL }],
        scenarioId: SCENARIO_FIRST_RECONNAISSANCE,
      },
      42
    );
    expect(JSON.parse(conn.sent[0]!)).not.toHaveProperty("controlOverOffers");

    conn.connection.sendNewGame(
      {
        launchMode: GAME_LAUNCH_MODE_SOLO,
        playerIds: ["player_0"],
        heroIds: [HERO_ARYTHEA],
        seats: [{ playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL }],
        scenarioId: SCENARIO_FIRST_RECONNAISSANCE,
        controlOverOffers: true,
      },
      42
    );
    expect(JSON.parse(conn.sent[1]!)).toMatchObject({
      type: "new_game",
      controlOverOffers: true,
    });

    conn.connection.sendNewGame(
      {
        launchMode: GAME_LAUNCH_MODE_HOTSEAT,
        playerIds: ["player_0", "player_1"],
        heroIds: [HERO_ARYTHEA, HERO_TOVAK],
        seats: [
          { playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL },
          { playerId: "player_1", heroId: HERO_TOVAK, controller: GAME_SEAT_CONTROLLER_LOCAL },
        ],
        scenarioId: SCENARIO_FULL_CONQUEST_2P,
        controlOverOffers: true,
      },
      42
    );
    expect(JSON.parse(conn.sent[2]!)).not.toHaveProperty("controlOverOffers");

    const importPath = GENERATED_TYPES_INDEX.replace(/\\/g, "/");
    const validDiagnostics = typecheckAgainstGeneratedWireTypes(`
      import type { ClientMessage } from "${importPath}";
      export const msgTrue: ClientMessage = { type: "new_game", controlOverOffers: true };
      export const msgNull: ClientMessage = { type: "new_game", controlOverOffers: null };
    `);
    expect(validDiagnostics).toEqual([]);
  } finally {
    conn.connection.disconnect();
  }
});

test("decodeServerMessage validates pvpCombat snapshots and PvP action tokens", () => {
  const conn = openConnection(SESSION_MODE_LOCAL);
  try {
    const validPvp = {
      aggressorId: "player_0",
      defenderId: "player_1",
      combatHexCoord: { q: 1, r: 0 },
      isAtFortifiedSite: false,
      phase: "defender_attendance" as const,
      subPhase: "attack" as const,
      swiftnessRemoved: false,
      consecutivePasses: 0,
    };

    const beforeValid = conn.options.onGameUpdate.mock.calls.length;
    conn.deliver(
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state: Object.assign({}, createMinimalState(), { pvpCombat: validPvp }),
        events: [],
        legal_actions: [],
        epoch: 1,
      })
    );
    expect(conn.options.onGameUpdate.mock.calls[beforeValid]?.[0].pvpCombat).toEqual(validPvp);

    const withAttendance = {
      ...validPvp,
      phase: "ranged_siege" as const,
      currentAttackerId: "player_1",
      defenderAttendance: "partial" as const,
      pendingAttack: {
        elements: { physical: 0, fire: 4, ice: 0, coldFire: 0 },
        totalAttack: 4,
        remainingDamage: 4,
        blockApplied: 0,
        isMelee: false,
        attackingUnitIds: ["unit_0"],
        contributions: [
          {
            unitInstanceId: "unit_0",
            elements: { physical: 0, fire: 4, ice: 0, coldFire: 0 },
            prevented: false,
          },
        ],
        heroContributed: false,
        tauntRedirectUnitId: "unit_1",
        manaSpent: 2,
      },
      swiftnessRemoved: false,
      consecutivePasses: 1,
      unitStats: {
        unit_0: {
          effectiveArmor: 3,
          effectiveResistances: ["fire" as const],
          damageCost: 6,
        },
      },
    };
    const beforeAttendance = conn.options.onGameUpdate.mock.calls.length;
    conn.deliver(
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state: Object.assign({}, createMinimalState(), { pvpCombat: withAttendance }),
        events: [],
        legal_actions: [],
        epoch: 2,
      })
    );
    expect(conn.options.onGameUpdate.mock.calls[beforeAttendance]?.[0].pvpCombat).toEqual(withAttendance);

    const invalidPvpStates = [
      { ...validPvp, phase: "bogus" },
      { ...validPvp, subPhase: "bogus" },
      { ...validPvp, defenderAttendance: "half" },
      { ...validPvp, isAtFortifiedSite: "yes" },
      { ...validPvp, combatHexCoord: { q: "1", r: 0 } },
      { ...validPvp, swiftnessRemoved: "no" },
      { ...validPvp, consecutivePasses: -1 },
      {
        ...validPvp,
        unitStats: { unit_0: { effectiveArmor: -1 } },
      },
      {
        ...validPvp,
        unitStats: { unit_0: { effectiveArmor: 3, effectiveResistances: ["arcane"] } },
      },
      {
        ...validPvp,
        pendingAttack: {
          elements: { physical: 0, fire: 4, ice: 0, coldFire: 0 },
          totalAttack: 4,
          remainingDamage: 4,
          blockApplied: 0,
          isMelee: false,
          contributions: [{ unitInstanceId: "", elements: { physical: 1, fire: 0, ice: 0, coldFire: 0 }, prevented: false }],
        },
      },
      {
        ...validPvp,
        pendingAttack: {
          elements: { physical: 0, fire: "4", ice: 0, coldFire: 0 },
          totalAttack: 4,
          remainingDamage: 4,
          blockApplied: 0,
          isMelee: false,
        },
      },
      {
        ...validPvp,
        pendingAttack: {
          elements: { physical: 0, fire: 4, ice: 0, coldFire: 0 },
          totalAttack: 4,
          remainingDamage: 4,
          blockApplied: 0,
          isMelee: "no",
        },
      },
    ];
    const updatesBeforeInvalid = conn.options.onGameUpdate.mock.calls.length;
    const errorsBeforeInvalid = conn.options.onError.mock.calls.length;
    for (const pvpCombat of invalidPvpStates) {
      conn.deliver(
        JSON.stringify({
          type: SERVER_MSG_STATE_UPDATE,
          state: Object.assign({}, createMinimalState(), { pvpCombat }),
          events: [],
          legal_actions: [],
          epoch: 3,
        })
      );
    }
    expect(conn.options.onGameUpdate.mock.calls.length).toBe(updatesBeforeInvalid);
    expect(conn.options.onError.mock.calls.length).toBe(errorsBeforeInvalid + invalidPvpStates.length);

    expect(isActionToken({ InitiatePvp: { target_player_id: "player_1" } })).toBe(true);
    expect(isActionToken({ InitiatePvp: { target_player_id: "" } })).toBe(false);
    expect(isActionToken({ InitiatePvp: {} })).toBe(false);
    expect(isActionToken({ ChoosePvpAttendance: { attendance: "full" } })).toBe(true);
    expect(isActionToken({ ChoosePvpAttendance: { attendance: "partial" } })).toBe(true);
    expect(isActionToken({ ChoosePvpAttendance: { attendance: "none" } })).toBe(false);
    expect(isActionToken("AssignPvpDamageToHero")).toBe(true);
    expect(isActionToken({ AssignPvpDamageToUnit: { unit_instance_id: "u_0" } })).toBe(true);
    expect(isActionToken({ AssignPvpDamageToUnit: { unit_instance_id: "" } })).toBe(false);
    expect(
      isActionToken({
        StealPvpArtifact: { card_id: "ruby_ring", location: "discard" },
      })
    ).toBe(true);
    expect(
      isActionToken({
        StealPvpArtifact: {
          card_id: "banner_of_courage",
          location: "wounded_unit",
          unit_instance_id: "u_0",
        },
      })
    ).toBe(true);
    expect(
      isActionToken({
        StealPvpArtifact: { card_id: "banner_of_courage", location: "wounded_unit" },
      })
    ).toBe(false);
    expect(
      isActionToken({
        StealPvpArtifact: {
          card_id: "ruby_ring",
          location: "play_area",
          unit_instance_id: "u_0",
        },
      })
    ).toBe(false);
    expect(
      isActionToken({
        StealPvpArtifact: { card_id: "ruby_ring", location: "hand" },
      })
    ).toBe(false);
    expect(
      isActionToken({ ForcePvpRetreat: { destination: { q: 1, r: 0 }, cost: 2 } })
    ).toBe(true);
    expect(
      isActionToken({ ForcePvpRetreat: { destination: { q: 1.5, r: 0 }, cost: 2 } })
    ).toBe(false);
    expect(
      isActionToken({ ForcePvpRetreat: { destination: { q: 1, r: 0 }, cost: -1 } })
    ).toBe(false);
  } finally {
    conn.connection.disconnect();
  }
});

test("sendNewGame forwards hotseat teams, sendSelectTeam queues before handshake, and decodeServerMessage validates team fields", () => {
  const local = openConnection(SESSION_MODE_LOCAL);
  try {
    local.connection.sendNewGame({
      launchMode: GAME_LAUNCH_MODE_HOTSEAT,
      playerIds: ["player_0", "player_1", "player_2", "player_3"],
      heroIds: ["arythea", "tovak", "goldyx", "norowas"],
      seats: [
        { playerId: "player_0", heroId: "arythea", controller: "local", team: "team_a" },
        { playerId: "player_1", heroId: "tovak", controller: "local", team: "team_a" },
        { playerId: "player_2", heroId: "goldyx", controller: "local", team: "team_b" },
        { playerId: "player_3", heroId: "norowas", controller: "local", team: "team_b" },
      ],
      scenarioId: "full_conquest_4p_teams",
    });
    const sentNewGame = JSON.parse(local.sent[local.sent.length - 1]!);
    expect(sentNewGame.players.map((p: { team?: string }) => p.team)).toEqual([
      "team_a",
      "team_a",
      "team_b",
      "team_b",
    ]);

    // Valid player.team values pass; invalid team rejected.
    const validState = {
      ...createMinimalState(),
      players: [{ id: "player_0", team: "team_a" }],
    };
    const beforeValid = local.options.onGameUpdate.mock.calls.length;
    local.deliver(
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state: validState,
        events: [],
        legal_actions: [],
        epoch: 1,
      })
    );
    expect(local.options.onGameUpdate.mock.calls[beforeValid]?.[0].players[0]?.team).toBe("team_a");

    const invalidBefore = local.options.onGameUpdate.mock.calls.length;
    const errorsBefore = local.options.onError.mock.calls.length;
    local.deliver(
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state: { ...createMinimalState(), players: [{ id: "player_0", team: "team_z" }] },
        events: [],
        legal_actions: [],
        epoch: 2,
      })
    );
    expect(local.options.onGameUpdate.mock.calls.length).toBe(invalidBefore);
    expect(local.options.onError.mock.calls.length).toBe(errorsBefore + 1);
  } finally {
    local.connection.disconnect();
  }

  // Online: sendSelectTeam flushes BEFORE queued sendSelectHero on hello, and lobby slot.team is validated.
  const onlinePending = openConnection(SESSION_MODE_ONLINE, { autoHello: false });
  try {
    onlinePending.connection.sendSelectHero("arythea");
    onlinePending.connection.sendSelectTeam("team_b");
    expect(onlinePending.sent.length).toBe(0);
    onlinePending.deliver(JSON.stringify({ type: SERVER_MSG_HELLO, protocolVersion: PROTOCOL_VERSION }));
    expect(JSON.parse(onlinePending.sent[0]!)).toEqual({ type: "select_team", team: "team_b" });
    expect(JSON.parse(onlinePending.sent[1]!)).toEqual({ type: "select_hero", heroId: "arythea" });

    onlinePending.connection.sendSelectTeam("team_a");
    expect(JSON.parse(onlinePending.sent[2]!)).toEqual({ type: "select_team", team: "team_a" });

    const lobbyBefore = onlinePending.options.onLobbyUpdate.mock.calls.length;
    const errorsBefore = onlinePending.options.onError.mock.calls.length;
    onlinePending.deliver(
      JSON.stringify({
        type: "lobby_update",
        lobby: {
          gameId: "TEAM01",
          scenarioId: "full_conquest_4p_teams",
          playerCount: 4,
          status: "lobby",
          slots: [
            { playerId: "player_0", heroId: "arythea", team: "team_a", teamConfirmed: true, ready: true },
            { playerId: null, heroId: null, team: "team_b", teamConfirmed: false, ready: false },
            { playerId: null, heroId: null, team: "team_a", teamConfirmed: false, ready: false },
            { playerId: null, heroId: null, team: "team_b", teamConfirmed: false, ready: false },
          ],
        },
      })
    );
    expect(onlinePending.options.onError.mock.calls.length).toBe(errorsBefore);
    expect(onlinePending.options.onLobbyUpdate.mock.calls.length).toBe(lobbyBefore + 1);
    const deliveredLobby = onlinePending.options.onLobbyUpdate.mock.calls[lobbyBefore]?.[0];
    expect(deliveredLobby?.slots.map((s) => s.team)).toEqual([
      "team_a",
      "team_b",
      "team_a",
      "team_b",
    ]);
    expect(deliveredLobby?.slots.map((s) => s.teamConfirmed)).toEqual([true, false, false, false]);

    onlinePending.deliver(
      JSON.stringify({
        type: "lobby_update",
        lobby: {
          gameId: "TEAM01",
          scenarioId: "full_conquest_4p_teams",
          playerCount: 4,
          status: "lobby",
          slots: [
            { playerId: "player_0", heroId: "arythea", team: "team_a", teamConfirmed: "yes", ready: true },
            { playerId: null, heroId: null, team: "team_b", teamConfirmed: false, ready: false },
            { playerId: null, heroId: null, team: "team_a", teamConfirmed: false, ready: false },
            { playerId: null, heroId: null, team: "team_b", teamConfirmed: false, ready: false },
          ],
        },
      })
    );
    expect(onlinePending.options.onError.mock.calls.length).toBe(errorsBefore + 1);

    onlinePending.deliver(
      JSON.stringify({
        type: "lobby_update",
        lobby: {
          gameId: "TEAM01",
          scenarioId: "full_conquest_4p_teams",
          playerCount: 4,
          status: "lobby",
          slots: [
            { playerId: "player_0", heroId: "arythea", team: "invalid_team", ready: true },
            { playerId: null, heroId: null, team: "team_b", ready: false },
            { playerId: null, heroId: null, team: "team_a", ready: false },
            { playerId: null, heroId: null, team: "team_b", ready: false },
          ],
        },
      })
    );
    expect(onlinePending.options.onError.mock.calls.length).toBe(errorsBefore + 2);
  } finally {
    onlinePending.connection.disconnect();
  }
});

test("sendNewGame forwards higherLevelStart and decodeServerMessage validates lobby startingLevel & influence", () => {
  const conn = openConnection(SESSION_MODE_LOCAL);
  try {
    conn.connection.sendNewGame({
      launchMode: "solo",
      playerIds: ["player_0"],
      heroIds: ["arythea"],
      seats: [{ playerId: "player_0", heroId: "arythea", controller: "local" }],
      scenarioId: "solo_conquest",
      higherLevelStart: { startingLevel: 4, influencePerLevel: 8 },
    });
    const sent = JSON.parse(conn.sent[conn.sent.length - 1]!);
    expect(sent.startingLevel).toBe(4);
    expect(sent.higherLevelInfluencePerLevel).toBe(8);
  } finally {
    conn.connection.disconnect();
  }

  const online = openConnection(SESSION_MODE_ONLINE);
  try {
    const baseLobby = {
      gameId: "HLVL01",
      scenarioId: "full_conquest_2p",
      playerCount: 2,
      status: "lobby",
      slots: [
        { playerId: "player_0", heroId: "arythea", ready: true },
        { playerId: null, heroId: null, ready: false },
      ],
    };

    const validBefore = online.options.onLobbyUpdate.mock.calls.length;
    online.deliver(
      JSON.stringify({
        type: SERVER_MSG_LOBBY_UPDATE,
        lobby: { ...baseLobby, startingLevel: 3, higherLevelInfluencePerLevel: 6 },
      })
    );
    expect(online.options.onLobbyUpdate.mock.calls.length).toBe(validBefore + 1);
    expect(online.options.onLobbyUpdate.mock.calls[validBefore]?.[0].startingLevel).toBe(3);
    expect(online.options.onLobbyUpdate.mock.calls[validBefore]?.[0].higherLevelInfluencePerLevel).toBe(6);

    const errBefore = online.options.onError.mock.calls.length;
    // Reject out-of-bounds startingLevel
    online.deliver(
      JSON.stringify({ type: SERVER_MSG_LOBBY_UPDATE, lobby: { ...baseLobby, startingLevel: 1 } })
    );
    online.deliver(
      JSON.stringify({ type: SERVER_MSG_LOBBY_UPDATE, lobby: { ...baseLobby, startingLevel: 11 } })
    );
    // Reject out-of-bounds higherLevelInfluencePerLevel
    online.deliver(
      JSON.stringify({
        type: SERVER_MSG_LOBBY_UPDATE,
        lobby: { ...baseLobby, startingLevel: 3, higherLevelInfluencePerLevel: 21 },
      })
    );
    // Reject higherLevelInfluencePerLevel without startingLevel
    online.deliver(
      JSON.stringify({
        type: SERVER_MSG_LOBBY_UPDATE,
        lobby: { ...baseLobby, higherLevelInfluencePerLevel: 6 },
      })
    );
    expect(online.options.onError.mock.calls.length).toBe(errBefore + 4);
  } finally {
    online.connection.disconnect();
  }
});

test("sendNewGame forwards variants only on hotseat and decodeServerMessage validates lobby variants and magicalSeals", () => {
  const conn = openConnection(SESSION_MODE_LOCAL);
  try {
    conn.connection.sendNewGame({
      launchMode: "solo",
      playerIds: ["player_0"],
      heroIds: ["arythea"],
      seats: [{ playerId: "player_0", heroId: "arythea", controller: "local" }],
      scenarioId: "solo_conquest",
      variants: { magicalSeals: "heavy" },
    });
    const soloMsg = JSON.parse(conn.sent[0]!) as Record<string, unknown>;
    expect(soloMsg["variants"]).toBeUndefined();

    conn.connection.sendNewGame({
      launchMode: "hotseat",
      playerIds: ["player_0", "player_1"],
      heroIds: ["arythea", "tovak"],
      seats: [
        { playerId: "player_0", heroId: "arythea", controller: "local" },
        { playerId: "player_1", heroId: "tovak", controller: "local" },
      ],
      scenarioId: "full_conquest_2p",
      variants: { magicalSeals: "heavy" },
    });
    const hotseatMsg = JSON.parse(conn.sent[1]!) as Record<string, unknown>;
    expect(hotseatMsg["variants"]).toEqual({ magicalSeals: "heavy" });

    // Snapshot magicalSeals validation
    const updateBefore = conn.options.onGameUpdate.mock.calls.length;
    const errBefore = conn.options.onError.mock.calls.length;
    conn.deliver(
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state: {
          ...createMinimalState(),
          magicalSeals: [{ row: 2, threshold: 3, color: "gold" }],
        },
        events: [],
        legal_actions: [],
        epoch: 1,
      })
    );
    expect(conn.options.onGameUpdate.mock.calls.length).toBe(updateBefore + 1);
    expect(conn.options.onGameUpdate.mock.calls[updateBefore]?.[0].magicalSeals).toEqual([
      { row: 2, threshold: 3, color: "gold" },
    ]);

    conn.deliver(
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state: {
          ...createMinimalState(),
          magicalSeals: [{ row: 2.5, threshold: 3, color: "gold" }],
        },
        events: [],
        legal_actions: [],
        epoch: 2,
      })
    );
    expect(conn.options.onError.mock.calls.length).toBe(errBefore + 1);

    // Hotseat forwards envyAndPity and snapshot validates envyAndPity & ResolvePityWound.
    conn.connection.sendNewGame({
      launchMode: "hotseat",
      playerIds: ["player_0", "player_1"],
      heroIds: ["arythea", "tovak"],
      seats: [
        { playerId: "player_0", heroId: "arythea", controller: "local" },
        { playerId: "player_1", heroId: "tovak", controller: "local" },
      ],
      scenarioId: "full_conquest_2p",
      variants: { envyAndPity: "intense" },
    });
    const envyMsg = JSON.parse(conn.sent[2]!) as Record<string, unknown>;
    expect(envyMsg["variants"]).toEqual({ envyAndPity: "intense" });

    conn.deliver(
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state: {
          ...createMinimalState(),
          envyAndPity: "normal",
        },
        events: [],
        legal_actions: [{ ResolvePityWound: { remove_wound: true } }],
        epoch: 3,
      })
    );
    expect(conn.options.onGameUpdate.mock.calls.length).toBe(updateBefore + 2);
    expect(conn.options.onGameUpdate.mock.calls[updateBefore + 1]?.[0].envyAndPity).toBe("normal");

    conn.deliver(
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state: {
          ...createMinimalState(),
          envyAndPity: "bogus",
        },
        events: [],
        legal_actions: [],
        epoch: 4,
      })
    );
    expect(conn.options.onError.mock.calls.length).toBe(errBefore + 2);
  } finally {
    conn.connection.disconnect();
  }

  const online = openConnection(SESSION_MODE_ONLINE);
  try {
    const baseLobby = {
      gameId: "SEAL99",
      scenarioId: "full_conquest_2p",
      playerCount: 2,
      status: "lobby",
      slots: [
        { playerId: "player_0", heroId: "arythea", ready: false },
        { playerId: null, heroId: null, ready: false },
      ],
    };
    const validBefore = online.options.onLobbyUpdate.mock.calls.length;
    online.deliver(
      JSON.stringify({
        type: SERVER_MSG_LOBBY_UPDATE,
        lobby: { ...baseLobby, variants: { magicalSeals: "mild" } },
      })
    );
    expect(online.options.onLobbyUpdate.mock.calls[validBefore]?.[0].variants).toEqual({
      magicalSeals: "mild",
    });

    const errBefore = online.options.onError.mock.calls.length;
    online.deliver(
      JSON.stringify({
        type: SERVER_MSG_LOBBY_UPDATE,
        lobby: { ...baseLobby, variants: { magicalSeals: "extreme" } },
      })
    );
    expect(online.options.onError.mock.calls.length).toBe(errBefore + 1);
  } finally {
    online.connection.disconnect();
  }

  const actionConn = openConnection(SESSION_MODE_LOCAL);
  try {
    const validBefore = actionConn.options.onGameUpdate.mock.calls.length;
    actionConn.deliver(
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state: createMinimalState(),
        events: [],
        legal_actions: [{ RemoveMagicalSeal: { row: 3, mana_color: "blue" } }],
        epoch: 3,
      })
    );
    expect(actionConn.options.onGameUpdate.mock.calls.length).toBe(validBefore + 1);

    const errBefore = actionConn.options.onError.mock.calls.length;
    actionConn.deliver(
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state: createMinimalState(),
        events: [],
        legal_actions: [{ RemoveMagicalSeal: {} }],
        epoch: 4,
      })
    );
    expect(actionConn.options.onError.mock.calls.length).toBe(errBefore + 1);
  } finally {
    actionConn.connection.disconnect();
  }
});

test("sendNewGame forwards auctionHeroes on hotseat and decodeServerMessage validates auction fields", () => {
  const conn = openConnection(SESSION_MODE_LOCAL);
  try {
    conn.connection.sendNewGame({
      launchMode: "hotseat",
      playerIds: ["player_0", "player_1"],
      heroIds: ["arythea", "tovak"],
      seats: [
        { playerId: "player_0", heroId: "arythea", controller: "local" },
        { playerId: "player_1", heroId: "tovak", controller: "local" },
      ],
      scenarioId: "full_conquest_2p",
      auctionHeroes: true,
    });
    const sent = JSON.parse(conn.sent[0]!) as Record<string, unknown>;
    expect(sent["auctionHeroes"]).toBe(true);
    expect(sent["playerCount"]).toBe(2);
    expect(sent["players"]).toBeUndefined();

    const updateBefore = conn.options.onGameUpdate.mock.calls.length;
    conn.deliver(
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state: {
          ...createMinimalState(),
          phase: "setup",
          heroAuction: {
            selectionOrder: ["player_1", "player_0"],
            availableHeroes: ["arythea", "tovak", "goldyx", "norowas"],
            assignments: [],
            subPhase: "bidding",
            pickerId: "player_1",
            nominatedHero: "arythea",
            highestBidder: "player_0",
            highestBid: 2,
            currentActorId: "player_1",
            minBid: 2,
            canMatch: true,
          },
        },
        events: [],
        legal_actions: [{ BidHeroAuction: { fame: 2 } }, "PassHeroAuction"],
        epoch: 1,
      })
    );
    expect(conn.options.onGameUpdate.mock.calls.length).toBe(updateBefore + 1);
    expect(conn.options.onGameUpdate.mock.calls[updateBefore]?.[0].heroAuction?.canMatch).toBe(true);

    const errBefore = conn.options.onError.mock.calls.length;
    conn.deliver(
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state: {
          ...createMinimalState(),
          phase: "setup",
          heroAuction: {
            selectionOrder: ["player_1", "player_0"],
            availableHeroes: ["arythea"],
            assignments: [],
            subPhase: "invalid_phase",
            pickerId: "player_1",
            nominatedHero: null,
            highestBidder: null,
            highestBid: 0,
            currentActorId: "player_1",
            minBid: null,
            canMatch: false,
          },
        },
        events: [],
        legal_actions: [],
        epoch: 2,
      })
    );
    expect(conn.options.onError.mock.calls.length).toBe(errBefore + 1);

    conn.deliver(
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state: createMinimalState(),
        events: [],
        legal_actions: [{ BidHeroAuction: { fame: 0 } }],
        epoch: 3,
      })
    );
    expect(conn.options.onError.mock.calls.length).toBe(errBefore + 2);
  } finally {
    conn.connection.disconnect();
  }

  const online = openConnection(SESSION_MODE_ONLINE);
  try {
    const validBefore = online.options.onLobbyUpdate.mock.calls.length;
    online.deliver(
      JSON.stringify({
        type: SERVER_MSG_LOBBY_UPDATE,
        lobby: {
          gameId: "AUC999",
          scenarioId: "full_conquest_2p",
          playerCount: 2,
          status: "lobby",
          auctionHeroes: true,
          slots: [
            { playerId: "player_0", heroId: null, ready: false },
            { playerId: null, heroId: null, ready: false },
          ],
        },
      })
    );
    expect(online.options.onLobbyUpdate.mock.calls[validBefore]?.[0].auctionHeroes).toBe(true);
  } finally {
    online.connection.disconnect();
  }
});

test("sendNewGame forwards friendlyVariants when active and decodeServerMessage validates lobby.friendlyVariants", () => {
  const conn = openConnection(SESSION_MODE_LOCAL);
  try {
    conn.connection.sendNewGame({
      launchMode: "hotseat",
      playerIds: ["player_0", "player_1"],
      heroIds: ["arythea", "tovak"],
      seats: [
        { playerId: "player_0", heroId: "arythea", controller: "local" },
        { playerId: "player_1", heroId: "tovak", controller: "local" },
      ],
      scenarioId: "full_conquest_2p",
      friendlyVariants: {
        noInteractiveSpells: true,
        noInteractiveSkills: false,
        noPvpCombat: true,
        friendlyMana: true,
      },
    });
    const activeSent = JSON.parse(conn.sent[conn.sent.length - 1]!);
    expect(activeSent.friendlyVariants).toEqual({
      noInteractiveSpells: true,
      noInteractiveSkills: false,
      noPvpCombat: true,
      friendlyMana: true,
    });

    conn.connection.sendNewGame({
      launchMode: "solo",
      playerIds: ["player_0"],
      heroIds: ["arythea"],
      seats: [{ playerId: "player_0", heroId: "arythea", controller: "local" }],
      scenarioId: "solo_conquest",
      friendlyVariants: {
        noInteractiveSpells: false,
        noInteractiveSkills: false,
        noPvpCombat: false,
        friendlyMana: false,
      },
    });
    const emptySent = JSON.parse(conn.sent[conn.sent.length - 1]!);
    expect(emptySent.friendlyVariants).toBeUndefined();
  } finally {
    conn.connection.disconnect();
  }

  const online = openConnection(SESSION_MODE_ONLINE);
  try {
    const baseLobby = {
      gameId: "FRND01",
      scenarioId: "full_conquest_2p",
      playerCount: 2,
      status: "lobby",
      slots: [
        { playerId: "player_0", heroId: "arythea", ready: true },
        { playerId: null, heroId: null, ready: false },
      ],
    };

    const validBefore = online.options.onLobbyUpdate.mock.calls.length;
    online.deliver(
      JSON.stringify({
        type: SERVER_MSG_LOBBY_UPDATE,
        lobby: baseLobby,
      })
    );
    online.deliver(
      JSON.stringify({
        type: SERVER_MSG_LOBBY_UPDATE,
        lobby: {
          ...baseLobby,
          friendlyVariants: {
            noInteractiveSpells: true,
            noInteractiveSkills: true,
            noPvpCombat: false,
            friendlyMana: true,
          },
        },
      })
    );
    expect(online.options.onLobbyUpdate.mock.calls.length).toBe(validBefore + 2);
    expect(online.options.onLobbyUpdate.mock.calls[validBefore]?.[0].friendlyVariants).toBeUndefined();
    expect(online.options.onLobbyUpdate.mock.calls[validBefore + 1]?.[0].friendlyVariants).toEqual({
      noInteractiveSpells: true,
      noInteractiveSkills: true,
      noPvpCombat: false,
      friendlyMana: true,
    });

    const errBefore = online.options.onError.mock.calls.length;
    online.deliver(
      JSON.stringify({
        type: SERVER_MSG_LOBBY_UPDATE,
        lobby: { ...baseLobby, friendlyVariants: "invalid" },
      })
    );
    online.deliver(
      JSON.stringify({
        type: SERVER_MSG_LOBBY_UPDATE,
        lobby: {
          ...baseLobby,
          friendlyVariants: { noInteractiveSpells: true },
        },
      })
    );
    expect(online.options.onError.mock.calls.length).toBe(errBefore + 2);
  } finally {
    online.connection.disconnect();
  }
});

test("sendNewGame forwards customMap for solo/hotseat, omits on drills, and decodes lobby customMap", () => {
  expect(formatOnlineError(ERR_INVALID_MAP_CONFIG, "Bad map counts.")).toBe("Bad map counts.");
  expect(formatOnlineError(ERR_INVALID_MAP_CONFIG)).toContain("invalid");

  const conn = openConnection(SESSION_MODE_LOCAL);
  try {
    conn.connection.sendNewGame({
      launchMode: GAME_LAUNCH_MODE_SOLO,
      playerIds: ["player_0"],
      heroIds: [HERO_ARYTHEA],
      seats: [{ playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL }],
      scenarioId: SCENARIO_SOLO_CONQUEST,
      customMap: {
        mapShape: MAP_SHAPE_OPEN3,
        countrysideTileCount: 6,
        coreTileCount: 2,
        cityTileCount: 1,
      },
    });
    expect(JSON.parse(conn.sent[conn.sent.length - 1]!).customMap).toEqual({
      mapShape: MAP_SHAPE_OPEN3,
      countrysideTileCount: 6,
      coreTileCount: 2,
      cityTileCount: 1,
    });

    conn.connection.sendNewGame({
      launchMode: GAME_LAUNCH_MODE_HOTSEAT,
      playerIds: ["player_0", "player_1"],
      heroIds: [HERO_ARYTHEA, HERO_TOVAK],
      seats: [
        { playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL },
        { playerId: "player_1", heroId: HERO_TOVAK, controller: GAME_SEAT_CONTROLLER_LOCAL },
      ],
      scenarioId: SCENARIO_FULL_CONQUEST_2P,
      customMap: { mapShape: MAP_SHAPE_OPEN4, cityTileCount: 3 },
    });
    expect(JSON.parse(conn.sent[conn.sent.length - 1]!).customMap).toEqual({
      mapShape: MAP_SHAPE_OPEN4,
      cityTileCount: 3,
    });

    conn.connection.sendNewGame({
      launchMode: GAME_LAUNCH_MODE_SOLO,
      playerIds: ["player_0"],
      heroIds: [HERO_ARYTHEA],
      seats: [{ playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL }],
      scenarioId: SCENARIO_FIRST_RECONNAISSANCE,
      serverScenario: "exploration_tiny",
      customMap: { mapShape: MAP_SHAPE_OPEN3 },
    });
    expect(JSON.parse(conn.sent[conn.sent.length - 1]!).customMap).toBeUndefined();
  } finally {
    conn.connection.disconnect();
  }

  const online = openConnection(SESSION_MODE_ONLINE);
  try {
    const baseLobby = {
      gameId: "CMAP01",
      scenarioId: SCENARIO_FULL_CONQUEST_2P,
      playerCount: 2,
      status: LOBBY_STATUS_LOBBY,
      slots: [
        { playerId: "player_0", heroId: HERO_ARYTHEA, ready: true },
        { playerId: null, heroId: null, ready: false },
      ],
    };
    const validBefore = online.options.onLobbyUpdate.mock.calls.length;
    online.deliver(
      JSON.stringify({
        type: SERVER_MSG_LOBBY_UPDATE,
        lobby: { ...baseLobby, customMap: { mapShape: MAP_SHAPE_OPEN3, countrysideTileCount: 5 } },
      })
    );
    expect(online.options.onLobbyUpdate.mock.calls.length).toBe(validBefore + 1);
    expect(online.options.onLobbyUpdate.mock.calls[validBefore]?.[0].customMap).toEqual({
      mapShape: MAP_SHAPE_OPEN3,
      countrysideTileCount: 5,
    });

    const errBefore = online.options.onError.mock.calls.length;
    online.deliver(
      JSON.stringify({
        type: SERVER_MSG_LOBBY_UPDATE,
        lobby: { ...baseLobby, customMap: { mapShape: "diamond" } },
      })
    );
    online.deliver(
      JSON.stringify({
        type: SERVER_MSG_LOBBY_UPDATE,
        lobby: { ...baseLobby, customMap: { countrysideTileCount: -1 } },
      })
    );
    expect(online.options.onError.mock.calls.length).toBe(errBefore + 2);
  } finally {
    online.connection.disconnect();
  }
});

test("sendNewGame forwards rampageVariant, typechecks against wire types, and decodeServerMessage validates lobby & state", () => {
  const conn = openConnection(SESSION_MODE_LOCAL);
  try {
    // Omitted when absent or "none".
    conn.connection.sendNewGame({
      launchMode: GAME_LAUNCH_MODE_SOLO,
      playerIds: ["player_0"],
      heroIds: [HERO_ARYTHEA],
      seats: [{ playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL }],
      scenarioId: SCENARIO_SOLO_CONQUEST,
      rampageVariant: RAMPAGE_VARIANT_NONE,
    });
    expect(JSON.parse(conn.sent[conn.sent.length - 1]!)).not.toHaveProperty("rampageVariant");

    // Forwarded for solo & hotseat when active.
    conn.connection.sendNewGame({
      launchMode: GAME_LAUNCH_MODE_SOLO,
      playerIds: ["player_0"],
      heroIds: [HERO_ARYTHEA],
      seats: [{ playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL }],
      scenarioId: SCENARIO_SOLO_CONQUEST,
      rampageVariant: RAMPAGE_VARIANT_RAMPAGE,
    });
    expect(JSON.parse(conn.sent[conn.sent.length - 1]!).rampageVariant).toBe(
      RAMPAGE_VARIANT_RAMPAGE
    );

    conn.connection.sendNewGame({
      launchMode: GAME_LAUNCH_MODE_HOTSEAT,
      playerIds: ["player_0", "player_1"],
      heroIds: [HERO_ARYTHEA, HERO_TOVAK],
      seats: [
        { playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL },
        { playerId: "player_1", heroId: HERO_TOVAK, controller: GAME_SEAT_CONTROLLER_LOCAL },
      ],
      scenarioId: SCENARIO_FULL_CONQUEST_2P,
      rampageVariant: RAMPAGE_VARIANT_MORE_RAMPAGE,
    });
    expect(JSON.parse(conn.sent[conn.sent.length - 1]!).rampageVariant).toBe(
      RAMPAGE_VARIANT_MORE_RAMPAGE
    );

    const importPath = GENERATED_TYPES_INDEX.replace(/\\/g, "/");
    const validDiagnostics = typecheckAgainstGeneratedWireTypes(`
      import type { ClientGameState, ClientMessage, CreateGameRequest, LobbyState, RampageVariant } from "${importPath}";
      export const v1: RampageVariant = "none";
      export const v2: RampageVariant = "rampage";
      export const v3: RampageVariant = "more_rampage";
      export const msg: ClientMessage = { type: "new_game", rampageVariant: "rampage" };
      export const msgNull: ClientMessage = { type: "new_game", rampageVariant: null };
      export const room: ClientMessage = { type: "create_room", playerCount: 2, rampageVariant: "more_rampage" };
      export const req: CreateGameRequest = { playerCount: 2, rampageVariant: "rampage" };
      export const lobbyVal: LobbyState["rampageVariant"] = "more_rampage";
      export const lobbyOmitted: LobbyState["rampageVariant"] = undefined;
      export const stateVal: ClientGameState["rampageVariant"] = "rampage";
      export const stateOmitted: ClientGameState["rampageVariant"] = undefined;
    `);
    expect(validDiagnostics).toEqual([]);

    const badDiagnostics = typecheckAgainstGeneratedWireTypes(`
      import type { ClientMessage } from "${importPath}";
      export const bad: ClientMessage = { type: "new_game", rampageVariant: "ultra_rampage" };
    `);
    expect(badDiagnostics.length).toBeGreaterThanOrEqual(1);
  } finally {
    conn.connection.disconnect();
  }

  const online = openConnection(SESSION_MODE_ONLINE);
  try {
    const baseLobby = {
      gameId: "RAMP01",
      scenarioId: SCENARIO_FULL_CONQUEST_2P,
      playerCount: 2,
      status: LOBBY_STATUS_LOBBY,
      slots: [
        { playerId: "player_0", heroId: HERO_ARYTHEA, ready: true },
        { playerId: null, heroId: null, ready: false },
      ],
    };

    const lobbyBefore = online.options.onLobbyUpdate.mock.calls.length;
    online.deliver(
      JSON.stringify({
        type: SERVER_MSG_LOBBY_UPDATE,
        lobby: { ...baseLobby, rampageVariant: RAMPAGE_VARIANT_MORE_RAMPAGE },
      })
    );
    expect(online.options.onLobbyUpdate.mock.calls[lobbyBefore]?.[0].rampageVariant).toBe(
      RAMPAGE_VARIANT_MORE_RAMPAGE
    );

    const errBefore = online.options.onError.mock.calls.length;
    online.deliver(
      JSON.stringify({
        type: SERVER_MSG_LOBBY_UPDATE,
        lobby: { ...baseLobby, rampageVariant: "invalid" },
      })
    );
    expect(online.options.onError.mock.calls.length).toBe(errBefore + 1);

    const stateBefore = online.options.onGameUpdate.mock.calls.length;
    online.deliver(
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state: Object.assign({}, createMinimalState(), {
          rampageVariant: RAMPAGE_VARIANT_RAMPAGE,
        }),
        events: [],
        legal_actions: [],
        epoch: 1,
      })
    );
    expect(online.options.onGameUpdate.mock.calls[stateBefore]?.[0].rampageVariant).toBe(
      RAMPAGE_VARIANT_RAMPAGE
    );

    const errBeforeState = online.options.onError.mock.calls.length;
    const stateBeforeInvalid = online.options.onGameUpdate.mock.calls.length;
    online.deliver(
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state: Object.assign({}, createMinimalState(), { rampageVariant: "bad_value" }),
        events: [],
        legal_actions: [],
        epoch: 2,
      })
    );
    expect(online.options.onGameUpdate.mock.calls.length).toBe(stateBeforeInvalid);
    expect(online.options.onError.mock.calls.length).toBe(errBeforeState + 1);
  } finally {
    online.connection.disconnect();
  }
});

test("sendNewGame forwards draftAtStart, typechecks against wire types, and decodeServerMessage validates lobby & state", () => {
  const conn = openConnection(SESSION_MODE_LOCAL);
  try {
    conn.connection.sendNewGame({
      launchMode: GAME_LAUNCH_MODE_SOLO,
      playerIds: ["player_0"],
      heroIds: [HERO_ARYTHEA],
      seats: [{ playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL }],
      scenarioId: SCENARIO_SOLO_CONQUEST,
      draftAtStart: false,
    });
    expect(JSON.parse(conn.sent[conn.sent.length - 1]!)).not.toHaveProperty("draftAtStart");

    conn.connection.sendNewGame({
      launchMode: GAME_LAUNCH_MODE_SOLO,
      playerIds: ["player_0"],
      heroIds: [HERO_ARYTHEA],
      seats: [{ playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL }],
      scenarioId: SCENARIO_SOLO_CONQUEST,
      draftAtStart: true,
    });
    expect(JSON.parse(conn.sent[conn.sent.length - 1]!).draftAtStart).toBe(true);

    const importPath = GENERATED_TYPES_INDEX.replace(/\\/g, "/");
    const validDiagnostics = typecheckAgainstGeneratedWireTypes(`
      import type { ClientGameState, ClientMessage, CreateGameRequest, LobbyState } from "${importPath}";
      export const msg: ClientMessage = { type: "new_game", draftAtStart: true };
      export const room: ClientMessage = { type: "create_room", playerCount: 2, draftAtStart: true };
      export const req: CreateGameRequest = { playerCount: 2, draftAtStart: true };
      export const lobbyVal: LobbyState["draftAtStart"] = true;
      export const stateVal: ClientGameState["draftAtStart"] = true;
    `);
    expect(validDiagnostics).toEqual([]);
  } finally {
    conn.connection.disconnect();
  }

  const online = openConnection(SESSION_MODE_ONLINE);
  try {
    const baseLobby = {
      gameId: "DRFT01",
      scenarioId: SCENARIO_FULL_CONQUEST_2P,
      playerCount: 2,
      status: LOBBY_STATUS_LOBBY,
      slots: [
        { playerId: "player_0", heroId: HERO_ARYTHEA, ready: true },
        { playerId: null, heroId: null, ready: false },
      ],
    };

    const lobbyBefore = online.options.onLobbyUpdate.mock.calls.length;
    online.deliver(
      JSON.stringify({
        type: SERVER_MSG_LOBBY_UPDATE,
        lobby: { ...baseLobby, draftAtStart: true },
      })
    );
    expect(online.options.onLobbyUpdate.mock.calls[lobbyBefore]?.[0].draftAtStart).toBe(true);

    const errBefore = online.options.onError.mock.calls.length;
    online.deliver(
      JSON.stringify({
        type: SERVER_MSG_LOBBY_UPDATE,
        lobby: { ...baseLobby, draftAtStart: "yes" },
      })
    );
    expect(online.options.onError.mock.calls.length).toBe(errBefore + 1);

    const stateBefore = online.options.onGameUpdate.mock.calls.length;
    online.deliver(
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state: Object.assign({}, createMinimalState(), { draftAtStart: true }),
        events: [],
        legal_actions: [],
        epoch: 1,
      })
    );
    expect(online.options.onGameUpdate.mock.calls[stateBefore]?.[0].draftAtStart).toBe(true);

    const errBeforeState = online.options.onError.mock.calls.length;
    const stateBeforeInvalid = online.options.onGameUpdate.mock.calls.length;
    online.deliver(
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state: Object.assign({}, createMinimalState(), { draftAtStart: "bad" }),
        events: [],
        legal_actions: [],
        epoch: 2,
      })
    );
    expect(online.options.onGameUpdate.mock.calls.length).toBe(stateBeforeInvalid);
    expect(online.options.onError.mock.calls.length).toBe(errBeforeState + 1);
  } finally {
    online.connection.disconnect();
  }
});

test("decodeServerMessage validates ghostlyAttacks.pendingAttack", () => {
  const conn = openConnection(SESSION_MODE_LOCAL);
  try {
    const updateBefore = conn.options.onGameUpdate.mock.calls.length;
    const errBefore = conn.options.onError.mock.calls.length;
    const pendingAttack = {
      playerId: "player_0",
      enemyIds: [ENEMY_MUMMY],
      tokenIds: [`${ENEMY_MUMMY}_1`],
    };
    conn.deliver(
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state: Object.assign({}, createMinimalState(), {
          ghostlyAttacks: {
            hasBrownToken: true,
            hasRedToken: true,
            queuedAttacks: [],
            pendingAttack,
          },
        }),
        events: [],
        legal_actions: [],
        epoch: 1,
      })
    );
    expect(conn.options.onGameUpdate.mock.calls.length).toBe(updateBefore + 1);
    expect(conn.options.onError.mock.calls.length).toBe(errBefore);

    const updateBeforeInvalid = conn.options.onGameUpdate.mock.calls.length;
    conn.deliver(
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state: Object.assign({}, createMinimalState(), {
          ghostlyAttacks: {
            hasBrownToken: true,
            hasRedToken: true,
            queuedAttacks: [],
            pendingAttack: { playerId: 123, enemyIds: [ENEMY_MUMMY], tokenIds: [`${ENEMY_MUMMY}_1`] },
          },
        }),
        events: [],
        legal_actions: [],
        epoch: 2,
      })
    );
    expect(conn.options.onGameUpdate.mock.calls.length).toBe(updateBeforeInvalid);
    expect(conn.options.onError.mock.calls.length).toBe(errBefore + 1);
  } finally {
    conn.connection.disconnect();
  }
});

