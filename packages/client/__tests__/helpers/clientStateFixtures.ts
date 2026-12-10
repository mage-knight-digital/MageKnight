import {
  GAME_PHASE_ROUND,
  HERO_ARYTHEA,
  HERO_KRANG,
  ROUND_PHASE_PLAYER_TURNS,
  TIME_OF_DAY_DAY,
  UNIT_PEASANTS,
  type CardId,
  type ClientGameState,
  type ClientPlayer,
} from "@mage-knight/shared";
import type { GameContextValue } from "../../src/context/GameContext";
import type { LegalAction } from "../../src/rust/types";

const DEFAULT_OFFER_AA: CardId = "ambush" as CardId;
const DEFAULT_OFFER_SPELL: CardId = "fireball" as CardId;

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
    combatAccumulator: {
      attack: {
        normal: 0,
        ranged: 6,
        siege: 0,
        normalElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
        rangedElements: { physical: 0, fire: 2, ice: 2, coldFire: 2 },
        siegeElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
      },
      block: 0,
      blockElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
    },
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

export function createMinimalState(overrides: Partial<ClientGameState> = {}): ClientGameState {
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

export function createMockGameContext(
  state: ClientGameState,
  legalActions: LegalAction[],
  sendAction: (action: LegalAction) => void = () => {}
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
  };
}
