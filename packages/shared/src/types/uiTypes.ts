/**
 * UI-facing types extracted from legacy validActions/actions modules.
 *
 * These types describe client UI structures (movement targets, playable cards,
 * mana dice, site options) used by the React/PixiJS frontend.
 */

import type { HexCoord } from "../hex.js";
import type { CardId, ManaColor } from "../ids.js";
import type { ManaSourceInfo } from "../actions.js";
import type {
  PLAY_SIDEWAYS_AS_ATTACK,
  PLAY_SIDEWAYS_AS_BLOCK,
  PLAY_SIDEWAYS_AS_INFLUENCE,
  PLAY_SIDEWAYS_AS_MOVE,
} from "../valueConstants.js";

// Re-export ManaSourceInfo here for UI consumers; its canonical definition moves
// into this module once #1220 retires actions.ts and the legacy protocol guard.
export type { ManaSourceInfo };

// ============================================================================
// Movement
// ============================================================================

export interface MoveTarget {
  readonly hex: HexCoord;
  readonly cost: number;
  /** Whether entering this hex triggers combat (fortified site, provokes rampaging, etc.) */
  readonly isTerminal?: boolean;
  /** Whether this move would reveal unrevealed enemies at adjacent fortified sites (Day only) */
  readonly wouldRevealEnemies?: boolean;
}

/**
 * A hex that can be reached with current move points.
 * Used for movement range visualization (flood-fill reachability).
 */
export interface ReachableHex {
  /** The reachable hex coordinate */
  readonly hex: HexCoord;
  /** Total movement cost to reach this hex via optimal path */
  readonly totalCost: number;
  /** Whether entering this hex ends movement (triggers combat, fortified site, etc.) */
  readonly isTerminal: boolean;
  /** Whether moving to this hex would reveal unrevealed enemies at adjacent fortified sites (Day only) */
  readonly wouldRevealEnemies?: boolean;
  /** The hex we came from to reach this hex (for path reconstruction) */
  readonly cameFrom?: HexCoord;
}

// ============================================================================
// Card play
// ============================================================================

export interface PlayableCard {
  readonly cardId: CardId;
  readonly name: string;
  readonly canPlayBasic: boolean;
  readonly canPlayPowered: boolean;
  readonly requiredMana?: ManaColor; // For powered effect (spell's color, not black)
  readonly isSpell?: boolean; // If true, powered effect needs black + requiredMana
  /** Pre-computed mana source(s) for powered play. Action cards: [source], Spells: [blackSource, colorSource]. */
  readonly poweredManaOptions?: readonly ManaSourceInfo[];
  readonly canPlaySideways: boolean;
  readonly sidewaysOptions?: readonly SidewaysOption[];
  readonly basicEffectDescription: string;
  readonly poweredEffectDescription: string;
}

/** What a card can be played sideways as */
export type SidewaysAs =
  | typeof PLAY_SIDEWAYS_AS_MOVE
  | typeof PLAY_SIDEWAYS_AS_INFLUENCE
  | typeof PLAY_SIDEWAYS_AS_ATTACK
  | typeof PLAY_SIDEWAYS_AS_BLOCK;

export interface SidewaysOption {
  readonly as: SidewaysAs;
  readonly value: number; // How much move/influence/attack/block it provides
}

// ============================================================================
// Mana
// ============================================================================

export interface AvailableDie {
  readonly dieId: string;
  readonly color: ManaColor;
}

// ============================================================================
// Sites
// ============================================================================

/**
 * Site options for the hex the player is currently on.
 * Provides rich info for UI display and actions.
 */
export interface SiteOptions {
  /** The site type (e.g., "dungeon", "tomb", "village") */
  readonly siteType: string;

  /** Human-readable display name (e.g., "Dungeon", "Mage Tower") */
  readonly siteName: string;

  /** Whether this site has been conquered */
  readonly isConquered: boolean;

  /** Player ID of owner (if conquered fortified site) */
  readonly owner: string | null;

  // --- Adventure Site Entry ---

  /** Can enter this site as an action (adventure sites) */
  readonly canEnter: boolean;

  /** Description of what entering does (e.g., "Fight 1 brown enemy") */
  readonly enterDescription?: string;

  /** Combat restrictions when entering */
  readonly enterRestrictions?: SiteEnterRestrictions;

  /** Reward description for conquering (e.g., "Spell or Artifact") */
  readonly conquestReward?: string;

  // --- Inhabited Site Interaction ---

  /** Can interact with this site (inhabited sites) */
  readonly canInteract: boolean;

  /** Interaction options (healing, recruiting, buying) */
  readonly interactOptions?: InteractOptions;

  // --- Ancient Ruins Altar ---

  /** Can pay tribute at this altar (Ancient Ruins with altar token) */
  readonly canTribute?: boolean;

  /** Altar mana color required (e.g., "blue", "all_basic") */
  readonly altarManaColor?: string;

  /** Altar mana cost */
  readonly altarManaCost?: number;

  /** Altar fame reward */
  readonly altarFameReward?: number;

  // --- Passive Effects ---

  /** Passive effect that triggers at end of turn (e.g., "+1 Blue Crystal") */
  readonly endOfTurnEffect?: string;

  /** Passive effect that triggers at start of turn (e.g., "+1 Gold Mana") */
  readonly startOfTurnEffect?: string;
}

/**
 * Combat restrictions for entering certain sites (dungeons, tombs).
 */
export interface SiteEnterRestrictions {
  /** Night mana rules apply (gold mana unavailable) */
  readonly nightManaRules: boolean;
  /** Units cannot participate in combat */
  readonly unitsAllowed: boolean;
}

/**
 * Interaction options for inhabited sites.
 */
export interface InteractOptions {
  /** Can buy healing here */
  readonly canHeal: boolean;
  /** Influence cost per healing point */
  readonly healCost?: number;
  /** Can recruit units here */
  readonly canRecruit: boolean;
  /** Can buy spells here (conquered Mage Tower) */
  readonly canBuySpells: boolean;
  /** Spell purchase cost */
  readonly spellCost?: number;
  /** Can buy advanced actions here (Monastery) */
  readonly canBuyAdvancedActions: boolean;
  /** Advanced action purchase cost */
  readonly advancedActionCost?: number;
  /** Can burn this monastery */
  readonly canBurnMonastery?: boolean;
  /** Can plunder this village */
  readonly canPlunderVillage?: boolean;
}
