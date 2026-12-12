import {
  CARD_MARCH,
  GAME_PHASE_ROUND,
  HERO_ARYTHEA,
  HERO_KRANG,
  MANA_BLUE,
  ROUND_PHASE_PLAYER_TURNS,
  TACTIC_EARLY_BIRD,
  TERRAIN_PLAINS,
  TIME_OF_DAY_DAY,
  UNIT_PEASANTS,
  type CardId,
  type ClientGameState,
  type ClientHexEnemy,
  type ClientHexState,
  type ClientPlayer,
  type ClientSite,
  type HexCoord,
} from "@mage-knight/shared";
import type { GameContextValue } from "../../src/context/GameContext";
import {
  SESSION_MODE_LOCAL,
  type ClientGameState as WireClientGameState,
  type ClientPlayer as WireClientPlayer,
  type LegalAction,
  type RustClientGameState,
} from "../../src/rust";

const DEFAULT_OFFER_AA: CardId = "ambush" as CardId;
const DEFAULT_OFFER_SPELL: CardId = "fireball" as CardId;
const DEFAULT_CITY_TILE_ID = "core_city_blue";

export const TEST_PLAYER_0 = "player_0";
export const TEST_PLAYER_1 = "player_1";
export const TEST_PLAYER_2 = "player_2";
export const TEST_SITE_TYPE_CITY = "city";

export interface CityHexOverrides {
  readonly coord?: HexCoord;
  readonly tileId?: string;
  readonly isConquered?: boolean;
  readonly owner?: string | null;
  readonly shieldTokens?: readonly string[];
  readonly enemies?: readonly ClientHexEnemy[];
}

export function createCityHexState(overrides: CityHexOverrides = {}): ClientHexState {
  const site: ClientSite = {
    siteType: TEST_SITE_TYPE_CITY,
    owner: overrides.owner ?? null,
    isConquered: overrides.isConquered ?? false,
    isBurned: false,
    cityColor: MANA_BLUE,
  };
  return {
    coord: overrides.coord ?? { q: 5, r: 5 },
    terrain: TERRAIN_PLAINS,
    tileId: overrides.tileId ?? DEFAULT_CITY_TILE_ID,
    site,
    rampagingEnemies: [],
    enemies: overrides.enemies ?? [],
    ruinsToken: null,
    shieldTokens: overrides.shieldTokens ?? [],
  };
}

function createZeroCombatAccumulator(): ClientPlayer["combatAccumulator"] {
  return {
    attack: {
      normal: 0,
      ranged: 0,
      siege: 0,
      normalElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
      rangedElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
      siegeElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
    },
    block: 0,
    blockElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
  };
}

export function createMinimalPlayer(overrides: Partial<ClientPlayer> = {}): ClientPlayer {
  return {
    id: "player_0",
    hero: HERO_KRANG,
    position: { q: 0, r: 0 },
    fame: 0,
    level: 1,
    reputation: 0,
    armor: 2,
    handLimit: 5,
    commandTokens: 1,
    hand: [],
    deckCount: 10,
    discardCount: 0,
    playArea: [],
    units: [],
    attachedBanners: [],
    skills: [],
    crystals: { red: 0, blue: 0, green: 0, white: 0 },
    manaTokens: [],
    keptEnemyTokens: [],
    movePoints: 0,
    influencePoints: 0,
    healingPoints: 0,
    combatAccumulator: createZeroCombatAccumulator(),
    selectedTactic: null,
    tacticFlipped: false,
    roundOrderTokenFlipped: false,
    stolenManaDie: null,
    hasMovedThisTurn: false,
    hasTakenActionThisTurn: false,
    hasCombattedThisTurn: false,
    usedManaFromSource: false,
    playedCardFromHandThisTurn: false,
    isResting: false,
    knockedOut: false,
    pending: null,
    pendingChoice: null,
    pendingRewards: [],
    pendingGladeWoundChoice: false,
    pendingDiscard: null,
    pendingDeepMineChoice: null,
    pendingUnitMaintenance: null,
    pendingLevelUpRewards: [],
    pendingLevelUps: [],
    ...overrides,
  };
}

export function createMinimalState(
  overrides: Partial<RustClientGameState> = {}
): RustClientGameState {
  return {
    phase: GAME_PHASE_ROUND,
    roundPhase: ROUND_PHASE_PLAYER_TURNS,
    timeOfDay: TIME_OF_DAY_DAY,
    round: 1,
    turnOrder: ["player_0", "player_1"],
    currentPlayerId: "player_0",
    endOfRoundAnnouncedBy: null,
    players: [
      createMinimalPlayer({ id: "player_0", hero: HERO_KRANG }),
      createMinimalPlayer({ id: "player_1", hero: HERO_ARYTHEA }),
    ],
    map: { hexes: {}, tiles: [], tileSlots: {} },
    source: { dice: [] },
    offers: {
      units: [UNIT_PEASANTS],
      advancedActions: [DEFAULT_OFFER_AA],
      spells: [DEFAULT_OFFER_SPELL],
      commonSkills: [],
      monasteryAdvancedActions: [],
    },
    deckCounts: {
      spells: 10,
      advancedActions: 10,
      artifacts: 10,
      regularUnits: 10,
      eliteUnits: 10,
    },
    combat: null,
    woundPileCount: 16,
    scenarioEndTriggered: false,
    dummyPlayer: null,
    validActions: { mode: "cannot_act", reason: "test fixture" },
    ...overrides,
  };
}

export function createWirePlayer(overrides: Partial<WireClientPlayer> = {}): WireClientPlayer {
  return {
    id: "player_0",
    hero: HERO_ARYTHEA,
    position: { q: 0, r: 0 },
    fame: 0,
    level: 1,
    reputation: 0,
    armor: 2,
    handLimit: 5,
    commandTokens: 1,
    hand: [CARD_MARCH],
    handCount: 1,
    deckCount: 10,
    discardCount: 0,
    playArea: [],
    units: [],
    attachedBanners: [],
    skills: [],
    crystals: { red: 0, blue: 0, green: 0, white: 0 },
    manaTokens: [],
    keptEnemyTokens: [],
    movePoints: 0,
    influencePoints: 0,
    healingPoints: 0,
    combatAccumulator: createZeroCombatAccumulator(),
    selectedTactic: TACTIC_EARLY_BIRD,
    tacticFlipped: false,
    stolenManaDie: null,
    hasMovedThisTurn: false,
    hasTakenActionThisTurn: false,
    hasCombattedThisTurn: false,
    usedManaFromSource: false,
    playedCardFromHandThisTurn: false,
    isResting: false,
    knockedOut: false,
    isInteracting: false,
    reputationBonusAppliedThisTurn: false,
    roundOrderTokenFlipped: false,
    pending: null,
    ...overrides,
  };
}

export function createWireState(overrides: Partial<WireClientGameState> = {}): WireClientGameState {
  return {
    phase: GAME_PHASE_ROUND,
    roundPhase: ROUND_PHASE_PLAYER_TURNS,
    timeOfDay: TIME_OF_DAY_DAY,
    round: 1,
    turnOrder: ["player_0"],
    currentPlayerId: "player_0",
    viewerPlayerId: "player_0",
    endOfRoundAnnouncedBy: null,
    players: [createWirePlayer()],
    map: { hexes: {}, tiles: [], tileSlots: {} },
    source: { dice: [] },
    offers: {
      units: [],
      advancedActions: [],
      spells: [],
    },
    deckCounts: { spells: 10, advancedActions: 10, artifacts: 10, units: 10 },
    combat: null,
    woundPileCount: 16,
    scenarioEndTriggered: false,
    gameEnded: false,
    winningPlayerId: null,
    totalRounds: 6,
    dummyPlayer: null,
    ...overrides,
  };
}

export function createMockGameContext(
  state: ClientGameState | WireClientGameState,
  legalActions: LegalAction[],
  sendAction: GameContextValue["sendAction"] = () => {},
  overrides: Partial<
    Pick<
      GameContextValue,
      | "myPlayerId"
      | "epoch"
      | "events"
      | "actionLog"
      | "sessionMode"
      | "connectionStatus"
      | "scenarioId"
      | "launchMode"
      | "seed"
    >
  > = {}
): GameContextValue {
  return {
    // Legacy GameContextValue still uses @mage-knight/shared ClientGameState until #1326.
    state: state as unknown as ClientGameState,
    events: [],
    sendAction,
    myPlayerId: "player_0",
    actionLog: [],
    clearActionLog: () => {},
    isActionLogEnabled: false,
    setActionLogEnabled: () => {},
    legalActions,
    epoch: 1,
    sessionMode: SESSION_MODE_LOCAL,
    connectionStatus: "connected",
    seed: null,
    ...overrides,
  };
}
