/**
 * Client-visible game state
 *
 * This is what gets sent to clients over the wire.
 * It mirrors GameState but:
 * - Hides secret info (other players' hands, deck contents)
 * - Only contains serializable data
 * - Can be imported by both client and server
 */

import type { CardId, SkillId, ManaColor, BasicManaColor } from "../ids.js";
import type { UnitId } from "../units/index.js";
import type { HexCoord } from "../hex.js";
import type { Terrain } from "../terrain.js";
import type { GamePhase, TimeOfDay, RoundPhase } from "../stateConstants.js";
import type { ManaTokenSource } from "../valueConstants.js";
import type { UnitState } from "../unitState.js";
import type { TacticId } from "../tactics.js";
import type { ValidActions } from "./validActions.js";
import type { EnemyId, EnemyAttack, EnemyAbilityType, EnemyResistances, Element, EnemyColor } from "../enemies/index.js";
import type { CombatPhase } from "../combatPhases.js";
import type { SiteReward } from "../siteRewards.js";
import type { RuinsTokenId } from "../ruinsTokens.js";
import type { HeroId } from "../hero.js";

// Dummy player state visible to the client (solo mode)
export interface ClientDummyPlayer {
  readonly hero: HeroId;
  readonly turnsRemainingMin: number;
  readonly turnsRemainingMax: number;
}

// Pending level up reward - drawn skills for even level reward selection
export interface ClientPendingLevelUpReward {
  /** The level this reward is for (2, 4, 6, 8, 10) */
  readonly level: number;
  /** 2 skills drawn from hero's remaining pool */
  readonly drawnSkills: readonly SkillId[];
}

// Kept enemy token from Puppet Master skill
export interface ClientKeptEnemyToken {
  readonly enemyId: EnemyId;
  readonly name: string;
  readonly attack: number;
  readonly attackElement: Element;
  readonly attacks?: readonly EnemyAttack[];
  readonly armor: number;
  readonly resistances: EnemyResistances;
}

/**
 * Rust engine pending info — the shape sent by mk-server.
 * Contains a label and string option descriptions.
 */
export interface ClientPendingInfo {
  readonly kind: string;
  readonly label: string;
  readonly options: readonly string[];
  /** For subset-selection pendings, the currently selected indices. */
  readonly selected?: readonly number[];
  /** Extra data for level-up reward selection. */
  readonly levelUpData?: ClientLevelUpData;
  /** Card IDs for pendings that need to show cards (meditation, crystal joy, preparation). */
  readonly cardIds?: readonly CardId[];
}

/** Level-up reward data for the selection UI. */
export interface ClientLevelUpData {
  readonly level: number;
  readonly drawnSkills: readonly SkillId[];
  readonly commonPoolSkills: readonly SkillId[];
}

// Pending choice - when a card or skill requires player selection
export interface ClientPendingChoice {
  readonly cardId: CardId | null;
  readonly skillId: SkillId | null;
  readonly options: readonly {
    readonly type: string;
    readonly description: string;
  }[];
}

/**
 * Pending discard as cost (e.g., Improvisation requires discarding before gaining benefit).
 * Client-visible version omits thenEffect (internal state).
 */
export interface ClientPendingDiscard {
  readonly sourceCardId: CardId;
  readonly count: number;
  readonly optional: boolean;
  readonly filterWounds: boolean;
}

// Crystals (same as core, but defined here for independence)
export interface ClientCrystals {
  readonly red: number;
  readonly blue: number;
  readonly green: number;
  readonly white: number;
}

// Client-visible unit state
export interface ClientPlayerUnit {
  readonly instanceId: string;
  readonly unitId: UnitId;
  readonly state: UnitState;
  readonly wounded: boolean;
  readonly attachedBannerId?: CardId;
  readonly isBondsUnit?: boolean;
  /** Mana token placed on unit (Magic Familiars) */
  readonly manaToken?: BasicManaColor;
}

// Client-visible banner attachment
export interface ClientBannerAttachment {
  readonly bannerId: CardId;
  readonly unitInstanceId: string;
  readonly isUsedThisRound: boolean;
}

// Mana token in play area
export interface ClientManaToken {
  readonly color: ManaColor;
  readonly source: ManaTokenSource;
}

// Stolen mana die from Mana Steal tactic
export interface ClientStolenManaDie {
  readonly dieId: string;
  readonly color: ManaColor;
}

// Elemental attack/block values
export interface ClientElementalValues {
  readonly physical: number;
  readonly fire: number;
  readonly ice: number;
  readonly coldFire: number;
}

// Accumulated attack values by type
export interface ClientAccumulatedAttack {
  readonly normal: number;
  readonly ranged: number;
  readonly siege: number;
  readonly normalElements: ClientElementalValues;
  readonly rangedElements: ClientElementalValues;
  readonly siegeElements: ClientElementalValues;
}

// Combat accumulator - tracks attack/block values from played cards
export interface ClientCombatAccumulator {
  readonly attack: ClientAccumulatedAttack;
  readonly block: number;
  readonly blockElements: ClientElementalValues;
}

// Client-visible player state
export interface ClientPlayer {
  readonly id: string;
  readonly hero: HeroId;
  readonly position: HexCoord | null;

  // Progression
  readonly fame: number;
  readonly level: number;
  readonly reputation: number; // -7 to +7

  // Combat stats
  readonly armor: number;
  readonly handLimit: number;
  readonly commandTokens: number;

  // Cards - your own hand = full info, other players = just count
  readonly hand: readonly CardId[] | number;
  readonly deckCount: number; // never reveal deck contents
  readonly discardCount: number;
  readonly playArea: readonly CardId[];

  // Units (public)
  readonly units: readonly ClientPlayerUnit[];

  // Banner artifacts attached to units (public)
  readonly attachedBanners: readonly ClientBannerAttachment[];

  // Crystals (public)
  readonly crystals: ClientCrystals;

  // Skills (public - which skills you have)
  readonly skills: readonly SkillId[];

  // Puppet Master: kept enemy tokens (public)
  readonly keptEnemyTokens: readonly ClientKeptEnemyToken[];

  // Turn state
  readonly movePoints: number;
  readonly influencePoints: number;
  readonly manaTokens: readonly ClientManaToken[];
  readonly hasMovedThisTurn: boolean;
  readonly hasTakenActionThisTurn: boolean;
  readonly hasCombattedThisTurn: boolean;
  readonly usedManaFromSource: boolean;
  readonly playedCardFromHandThisTurn: boolean; // Minimum turn requirement tracking
  readonly isResting: boolean; // True when player has declared rest but not completed it

  // Round state
  readonly knockedOut: boolean;
  readonly selectedTactic: TacticId | null;
  readonly tacticFlipped: boolean;

  // Pending state from Rust engine (label + option descriptions)
  readonly pending: ClientPendingInfo | null;

  // Pending choice (if card requires player selection) — TS engine legacy
  readonly pendingChoice: ClientPendingChoice | null;

  // Combat accumulator (accumulated attack/block from played cards)
  readonly combatAccumulator: ClientCombatAccumulator;

  // Pending rewards from site conquest (spell, artifact, etc.)
  readonly pendingRewards: readonly SiteReward[];

  // Magical Glade wound discard choice pending
  readonly pendingGladeWoundChoice: boolean;

  // Discard as cost pending (e.g., Improvisation)
  readonly pendingDiscard: ClientPendingDiscard | null;

  // Deep Mine crystal color choice pending (available colors to choose from)
  readonly pendingDeepMineChoice: readonly BasicManaColor[] | null;

  // Pending unit maintenance at round start (Magic Familiars: pay crystal or disband)
  readonly pendingUnitMaintenance: readonly {
    readonly unitInstanceId: string;
    readonly unitId: UnitId;
  }[] | null;

  // Healing points accumulated this turn (cleared on combat entry)
  readonly healingPoints: number;

  // Stolen mana die from Mana Steal tactic (if any)
  readonly stolenManaDie: ClientStolenManaDie | null;

  // Pending level up rewards (skill + AA selection at even levels)
  readonly pendingLevelUpRewards: readonly ClientPendingLevelUpReward[];

  // Pending level ups that will be processed at end of turn (levels crossed this turn)
  readonly pendingLevelUps: readonly number[];
}

// Mana die in the source
export interface ClientSourceDie {
  readonly id: string;
  readonly color: ManaColor;
  readonly isDepleted: boolean;
  readonly takenByPlayerId: string | null; // which player used this die this turn
  readonly isStolenByTactic: boolean; // true if stolen via Mana Steal tactic (vs normal use)
}

// Mana source (public)
export interface ClientManaSource {
  readonly dice: readonly ClientSourceDie[];
}

// Site on a hex (public)
export interface ClientSite {
  readonly siteType: string;
  readonly owner: string | null;
  readonly isConquered: boolean;
  readonly isBurned: boolean;
  readonly cityColor?: string;
  readonly mineColor?: string;
}

/**
 * Enemy token on a hex as seen by the client.
 * When revealed, full token info is available.
 * When unrevealed, only the color (token back) is visible.
 */
export interface ClientHexEnemy {
  /** The token back color - always visible */
  readonly color: EnemyColor;
  /** Whether the enemy has been revealed */
  readonly isRevealed: boolean;
  /** The enemy token ID - only present when revealed */
  readonly tokenId?: string;
}

/**
 * Ruins token on an Ancient Ruins hex as seen by the client.
 * - Day: token is revealed (face-up, showing contents)
 * - Night: token is unrevealed (face-down, showing yellow back)
 *
 * When unrevealed, tokenId is hidden to prevent cheating (player shouldn't
 * know what's on the token until it's flipped). All unrevealed tokens show
 * the same yellow back.
 */
export interface ClientRuinsToken {
  /** Whether the token has been revealed (face-up) */
  readonly isRevealed: boolean;
  /** The ruins token ID - only present when revealed */
  readonly tokenId?: RuinsTokenId;
}

// Hex state (public)
export interface ClientHexState {
  readonly coord: HexCoord;
  readonly terrain: Terrain;
  readonly tileId: string;
  readonly site: ClientSite | null;
  readonly rampagingEnemies: readonly string[]; // "orc_marauder" | "draconum"
  readonly enemies: readonly ClientHexEnemy[]; // enemy tokens with visibility
  readonly ruinsToken: ClientRuinsToken | null; // Ancient Ruins yellow token
  readonly shieldTokens: readonly string[]; // player IDs
}

// Tile slot for constrained map shapes (wedge, etc.)
export interface ClientTileSlot {
  readonly coord: HexCoord;
  readonly row: number;
  readonly filled: boolean;
}

// Tile placement as seen by the client
// tileId is only present for revealed tiles to prevent "map hacking"
export interface ClientTilePlacement {
  readonly centerCoord: HexCoord;
  readonly revealed: boolean;
  /** Only present when tile is revealed */
  readonly tileId?: string;
}

// Map state (public)
export interface ClientMapState {
  readonly hexes: Record<string, ClientHexState>;
  readonly tiles: readonly ClientTilePlacement[];
  /** Tile slots defining the board shape. Key is hexKey(coord). */
  readonly tileSlots: Record<string, ClientTileSlot>;
}

// Game offers (public)
export interface ClientGameOffers {
  readonly units: readonly UnitId[];
  readonly advancedActions: readonly CardId[];
  readonly spells: readonly CardId[];
  readonly commonSkills: readonly SkillId[];
  readonly monasteryAdvancedActions: readonly CardId[];
}

// Single participant's enemy count in a cooperative assault proposal
export interface ClientCooperativeDistributionEntry {
  readonly playerId: string;
  readonly playerIdx: number;
  readonly enemyCount: number;
}

// Pending cooperative city assault proposal visible to all players
export interface ClientCooperativeAssaultProposal {
  readonly initiatorId: string;
  readonly initiatorIdx: number;
  readonly hexCoord: HexCoord;
  readonly cityColor?: BasicManaColor;
  readonly invitedPlayerIds: readonly string[];
  readonly invitedPlayerIdxs: readonly number[];
  readonly distribution: readonly ClientCooperativeDistributionEntry[];
  readonly acceptedPlayerIds: readonly string[];
  readonly acceptedPlayerIdxs: readonly number[];
}

// The full client-visible game state
export interface ClientGameState {
  readonly phase: GamePhase;
  readonly roundPhase: RoundPhase;
  readonly timeOfDay: TimeOfDay;
  readonly round: number;

  // Turn order
  readonly turnOrder: readonly string[];
  readonly currentPlayerId: string;
  /** The player whose private view this filtered snapshot was built for. */
  readonly viewerPlayerId?: string;
  readonly endOfRoundAnnouncedBy: string | null;

  // Players
  readonly players: readonly ClientPlayer[];

  // Map (public)
  readonly map: ClientMapState;

  // Mana source (public)
  readonly source: ClientManaSource;

  // Offers (public)
  readonly offers: ClientGameOffers;

  // Combat (if active)
  readonly combat: ClientCombatState | null;

  // Scenario
  readonly scenarioEndTriggered: boolean;

  // Deck counts (never reveal contents)
  readonly deckCounts: {
    readonly spells: number;
    readonly advancedActions: number;
    readonly artifacts: number;
    readonly regularUnits: number;
    readonly eliteUnits: number;
  };

  /**
   * Wound pile size remaining.
   * `null` means effectively unlimited (rulebook/expansions treat wounds as an unlimited resource).
   */
  readonly woundPileCount: number | null;

  /** Dummy player info for solo mode (null in multiplayer) */
  readonly dummyPlayer: ClientDummyPlayer | null;

  /** Pending cooperative city assault proposal (omitted when none is pending). */
  readonly pendingCooperativeAssault?: ClientCooperativeAssaultProposal;

  /** Valid actions for the player receiving this state */
  readonly validActions: ValidActions;
}

// ============================================================================
// Combat state (sent to clients when in combat)
// ============================================================================

/**
 * Enemy information visible to the client during combat.
 */
export interface ClientCombatEnemy {
  readonly instanceId: string;
  readonly enemyId: EnemyId;
  readonly name: string;
  readonly attack: number;
  readonly attackElement: Element;
  readonly armor: number;
  readonly fame: number;
  readonly abilities: readonly EnemyAbilityType[];
  readonly resistances: EnemyResistances;
  readonly isBlocked: boolean;
  readonly isDefeated: boolean;
  readonly damageAssigned: boolean;
}

/**
 * Combat state visible to clients.
 */
export interface ClientCombatState {
  readonly phase: CombatPhase;
  readonly enemies: readonly ClientCombatEnemy[];
  readonly woundsThisCombat: number;
  readonly fameGained: number;
  readonly isAtFortifiedSite: boolean;
  /** Instance IDs of enemies targeted by the current attack declaration. */
  readonly declaredAttackTargets: readonly string[] | null;
  /** The attack type (Melee/Ranged/Siege) of the current declaration. */
  readonly declaredAttackType: string | null;
  /** Total armor the player needs to overcome for the declared targets. */
  readonly declaredAttackArmorNeeded: number | null;
}
