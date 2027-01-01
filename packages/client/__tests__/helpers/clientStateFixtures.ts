import {
  CARD_MARCH,
  COMBAT_PHASE_ATTACK,
  ELEMENT_PHYSICAL,
  ENEMY_COLOR_GREEN,
  ENEMY_PROWLERS,
  GAME_PHASE_ROUND,
  HERO_ARYTHEA,
  HERO_KRANG,
  MANA_BLUE,
  ROUND_PHASE_PLAYER_TURNS,
  TACTIC_EARLY_BIRD,
  TERRAIN_PLAINS,
  TIME_OF_DAY_DAY,
  UNIT_PEASANTS,
  type HexCoord,
} from "@mage-knight/shared";
import type { GameContextValue } from "../../src/contexts/GameContext";
import {
  SESSION_MODE_LOCAL,
  type CardId,
  type ClientCombatAccumulator,
  type ClientCombatEnemy,
  type ClientCombatState,
  type ClientGameState,
  type ClientHexEnemy,
  type ClientHexState,
  type ClientPlayer,
  type ClientRuinsToken,
  type ClientSite,
  type LegalAction,
  type RuinsTokenId,
  type TileId,
} from "../../src/rust";

const DEFAULT_OFFER_AA: CardId = "ambush";
const DEFAULT_OFFER_SPELL: CardId = "fireball";
const DEFAULT_CITY_TILE_ID: TileId = "core_6_blue_city";

export const TEST_CARD_REFRESHING_WALK: CardId = "refreshing_walk";
export const TEST_CARD_CRYSTAL_MASTERY: CardId = "crystal_mastery";
export const TEST_RUINS_TOKEN_ALTAR_BLUE: RuinsTokenId = "altar_blue";
export const TEST_RUINS_TOKEN_ENEMY_GREEN_BROWN: RuinsTokenId = "enemy_green_brown_artifact";
export const TEST_PLAYER_0 = "player_0";
export const TEST_PLAYER_1 = "player_1";
export const TEST_PLAYER_2 = "player_2";
export const TEST_SITE_TYPE_CITY = "city" as const;

export interface CityHexOverrides {
  readonly coord?: HexCoord;
  readonly tileId?: TileId;
  readonly isConquered?: boolean;
  readonly owner?: string | null;
  readonly shieldTokens?: readonly string[];
  readonly enemies?: readonly ClientHexEnemy[];
  readonly ruinsToken?: ClientRuinsToken | null;
}

export function createCityHexState(overrides: CityHexOverrides = {}): ClientHexState {
  const site: ClientSite = {
    siteType: TEST_SITE_TYPE_CITY,
    owner: overrides.owner ?? null,
    isConquered: overrides.isConquered ?? false,
    isBurned: false,
    cityColor: MANA_BLUE,
    mineColor: null,
  };
  return {
    coord: overrides.coord ?? { q: 5, r: 5 },
    terrain: TERRAIN_PLAINS,
    tileId: overrides.tileId ?? DEFAULT_CITY_TILE_ID,
    site,
    rampagingEnemies: [],
    enemies: overrides.enemies ? [...overrides.enemies] : [],
    ruinsToken: overrides.ruinsToken ?? null,
    shieldTokens: overrides.shieldTokens ? [...overrides.shieldTokens] : [],
  };
}

export function createZeroCombatAccumulator(
  overrides: Partial<ClientCombatAccumulator> = {}
): ClientCombatAccumulator {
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
    ...overrides,
  };
}

export function createCombatEnemy(
  overrides: Partial<ClientCombatEnemy> = {}
): ClientCombatEnemy {
  const armor = overrides.armor ?? 3;
  return {
    instanceId: "enemy_0",
    enemyId: ENEMY_PROWLERS,
    name: "Prowlers",
    attack: 4,
    attackElement: ELEMENT_PHYSICAL,
    armor,
    effectiveArmor: overrides.effectiveArmor ?? armor,
    color: ENEMY_COLOR_GREEN,
    attacks: null,
    fame: 2,
    abilities: [],
    resistances: [],
    isBlocked: false,
    isDefeated: false,
    isVolkare: false,
    isFactionLeader: false,
    ...overrides,
  };
}

export function createCombatState(
  overrides: Partial<ClientCombatState> = {}
): ClientCombatState {
  return {
    phase: COMBAT_PHASE_ATTACK,
    enemies: [createCombatEnemy()],
    woundsThisCombat: 0,
    fameGained: 0,
    isAtFortifiedSite: false,
    isWallFortified: false,
    declaredAttackTargets: null,
    declaredAttackType: null,
    declaredAttackArmorNeeded: null,
    isCombatWon: false,
    isGhostlyAttack: false,
    unitsAllowed: true,
    ...overrides,
  };
}

export function createMinimalPlayer(overrides: Partial<ClientPlayer> = {}): ClientPlayer {
  const hand = overrides.hand ?? [];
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
    hand,
    handCount: overrides.handCount ?? hand.length,
    deckCount: 10,
    discardCount: 0,
    playArea: [],
    draftedAaCount: 0,
    units: [],
    attachedBanners: [],
    skills: [],
    crystals: { red: 0, blue: 0, green: 0, white: 0 },
    manaTokens: [],
    keptEnemyTokens: [],
    factionTokens: [],
    movePoints: 0,
    influencePoints: 0,
    healingPoints: 0,
    combatAccumulator: createZeroCombatAccumulator(),
    selectedTactic: null,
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
    eliminated: false,
    pending: null,
    ...overrides,
  };
}

export function createMinimalState(
  overrides: Partial<ClientGameState> = {}
): ClientGameState {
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
      monasteryAdvancedActions: [],
    },
    deckCounts: {
      spells: 10,
      advancedActions: 10,
      artifacts: 10,
      units: 20,
    },
    combat: null,
    pursuingEnemies: [],
    woundPileCount: 16,
    scenarioEndTriggered: false,
    gameEnded: false,
    winningPlayerId: null,
    totalRounds: 6,
    dummyPlayer: null,
    ...overrides,
  };
}

export function createWirePlayer(overrides: Partial<ClientPlayer> = {}): ClientPlayer {
  return createMinimalPlayer({
    hero: HERO_ARYTHEA,
    hand: [CARD_MARCH],
    selectedTactic: TACTIC_EARLY_BIRD,
    ...overrides,
  });
}

export function createWireState(overrides: Partial<ClientGameState> = {}): ClientGameState {
  return createMinimalState({
    turnOrder: ["player_0"],
    viewerPlayerId: "player_0",
    players: [createWirePlayer()],
    offers: {
      units: [],
      advancedActions: [],
      spells: [],
      monasteryAdvancedActions: [],
    },
    deckCounts: { spells: 10, advancedActions: 10, artifacts: 10, units: 10 },
    ...overrides,
  });
}

export function createMockGameContext(
  state: ClientGameState,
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
      | "lastActionError"
    >
  > = {}
): GameContextValue {
  return {
    state,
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
    lastActionError: null,
    ...overrides,
  };
}
