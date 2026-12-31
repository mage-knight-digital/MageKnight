/**
 * Shared pure helpers, clamped arrival constants, and dev preview bus for
 * Pass 7 Wave 2 combat entry / exit transitions.
 */

import { COMBAT_PHASE_RANGED_SIEGE, type HexCoord, type RustEvent } from "@mage-knight/shared";
import { tokenIdToEnemyId } from "../../assets/assetPaths";
import type { ClientCombatState, ClientMapState } from "../../rust/types";

// Sequential 3-beat combat choreography:
//   Beat 1 (0–540ms): Gentle zoom onto engaged hex + battleground vignette sweep
//   Beat 2 (260–960ms): Clash Herald slams onto clean, empty battlefield
//   Beat 3 (940ms+): Enemy tokens slam down with dust/gold rings, then action plates rise
export const COMBAT_BG_FADE_DELAY_MS = 220;
export const COMBAT_BG_FADE_MS = 300;
export const COMBAT_BOARD_HIDE_DELAY_MS = 540;

// Herald & exit timing constants (interactive block is ALWAYS 0ms).
export const CLASH_HERALD_DELAY_MS = 260;
export const CLASH_HERALD_ENTER_MS = 240;
export const CLASH_HERALD_HOLD_MS = 460;
export const CLASH_HERALD_EXIT_MS = 260;
export const CLASH_HERALD_REDUCED_MS = 180;

// Bold war-table slam constants (clamped safely on compact 1280x600 viewports).
// Enemy arrival starts right as the Clash Herald lifts out so the herald always
// commands an uncluttered battlefield with zero overlap against enemy tokens.
export const ENEMY_ARRIVAL_INITIAL_SCALE = 1.42;
export const ENEMY_ARRIVAL_MAX_DROP_PX = 52;
export const ENEMY_ARRIVAL_DROP_RADIUS_RATIO = 0.82;
export const ENEMY_ARRIVAL_DURATION_MS = 320;
export const ENEMY_ARRIVAL_BASE_DELAY_MS = 940;
export const ENEMY_ARRIVAL_MAX_STAGGER_MS = 90;
export const ENEMY_ARRIVAL_STAGGER_BUDGET_MS = 320;

export const ENEMY_CARD_ARRIVAL_DELAY_BASE_MS = 1120;
export const ENEMY_CARD_ARRIVAL_DURATION_MS = 240;
export const ENEMY_CARD_ARRIVAL_LIFT_PX = 18;

export const COMBAT_EXIT_VICTORY_MS = 1150;
export const COMBAT_EXIT_DISSOLVE_MS = 340;
export const COMBAT_EXIT_REDUCED_MS = 100;

export const COMBAT_PHASE_BOTTOM_CSS_VAR = "--combat-phase-bottom" as const;

export const DEV_COMBAT_TRANSITION_CLASH = "clash_herald" as const;
export const DEV_COMBAT_TRANSITION_VICTORY_EXIT = "victory_exit" as const;
export const DEV_COMBAT_TRANSITION_REPLAY_ENTRY = "replay_entry" as const;
export type DevCombatTransitionPreviewKind =
  | typeof DEV_COMBAT_TRANSITION_CLASH
  | typeof DEV_COMBAT_TRANSITION_VICTORY_EXIT
  | typeof DEV_COMBAT_TRANSITION_REPLAY_ENTRY;

const EVENT_TYPE_UNDONE = "undone" as const;

/** Compute clamped vertical drop offset for an enemy token arrival slam. */
export function computeEnemyArrivalDropPx(tokenRadius: number): number {
  return Math.min(ENEMY_ARRIVAL_MAX_DROP_PX, Math.max(0, tokenRadius * ENEMY_ARRIVAL_DROP_RADIUS_RATIO));
}

/** Compute stagger step so even 6 enemies finish arriving within <= 560ms total. */
export function computeEnemyArrivalStaggerMs(enemyCount: number): number {
  const safeCount = Math.max(1, enemyCount);
  return Math.min(ENEMY_ARRIVAL_MAX_STAGGER_MS, Math.floor(ENEMY_ARRIVAL_STAGGER_BUDGET_MS / safeCount));
}

/** Compute when enemy token slams begin relative to herald delay so tokens land as herald clears. */
export function computeEnemyArrivalBaseDelayMs(heraldDelayMs: number): number {
  return Math.max(0, heraldDelayMs + CLASH_HERALD_ENTER_MS + CLASH_HERALD_HOLD_MS - 20);
}

function axialHexDistance(a: HexCoord, b: HexCoord): number {
  return (
    Math.abs(a.q - b.q) +
    Math.abs(a.q + a.r - b.q - b.r) +
    Math.abs(a.r - b.r)
  ) / 2;
}

/**
 * Resolve the map hex being plunged into when combat starts:
 * 1. Player's hex if it contains an enemy matching the combat roster (site assault)
 * 2. Adjacent hex containing an enemy matching the combat roster (rampaging engagement)
 * 3. Adjacent hex containing any enemy
 * 4. Player position fallback
 */
export function resolveCombatFocusHex(
  map: ClientMapState | null | undefined,
  playerPosition: HexCoord | null | undefined,
  combat: ClientCombatState | null | undefined,
): HexCoord | null {
  if (!map || !playerPosition || !combat || combat.enemies.length === 0) {
    return playerPosition ?? null;
  }

  const combatEnemyIds = new Set<string>(combat.enemies.map((enemy) => enemy.enemyId));
  let adjacentMatch: HexCoord | null = null;
  let adjacentAnyEnemy: HexCoord | null = null;

  for (const hex of Object.values(map.hexes)) {
    if (hex.enemies.length === 0) continue;
    const dist = axialHexDistance(playerPosition, hex.coord);
    const hasMatch = hex.enemies.some(
      (hexEnemy) =>
        hexEnemy.tokenId !== null && combatEnemyIds.has(tokenIdToEnemyId(hexEnemy.tokenId)),
    );

    if (dist === 0 && hasMatch) {
      return hex.coord;
    }
    if (dist === 1) {
      if (hasMatch && adjacentMatch === null) {
        adjacentMatch = hex.coord;
      } else if (adjacentAnyEnemy === null) {
        adjacentAnyEnemy = hex.coord;
      }
    }
  }

  return adjacentMatch ?? adjacentAnyEnemy ?? playerPosition;
}

/** True if the most recent Rust event indicates an Undo transition (ignores earlier history). */
export function didArriveViaUndo(events: readonly RustEvent[] | undefined): boolean {
  if (!events || events.length === 0) return false;
  const lastEvent = events[events.length - 1];
  if (typeof lastEvent !== "object" || lastEvent === null) return false;
  return (lastEvent as { readonly type?: unknown }).type === EVENT_TYPE_UNDONE;
}

/** True when a combat snapshot is already mid-progress (e.g., page reload or mid-turn resume). */
export function isMidProgressCombat(combat: ClientCombatState): boolean {
  if (combat.phase !== COMBAT_PHASE_RANGED_SIEGE) return true;
  if (combat.woundsThisCombat > 0) return true;
  return combat.enemies.some((enemy) => enemy.isBlocked || enemy.isDefeated);
}

/** Whether to suppress entry Clash Herald, combatEnter audio, and slam animations. */
export function shouldSuppressCombatEntry(params: {
  readonly combat: ClientCombatState;
  readonly events?: readonly RustEvent[];
  readonly isReplay?: boolean;
}): boolean {
  if (params.isReplay) return true;
  if (didArriveViaUndo(params.events)) return true;
  return isMidProgressCombat(params.combat);
}

export interface ClashHeraldCopy {
  readonly headline: string;
  readonly badge: string | null;
}

/** Derive crisp headline + optional fortification modifier chip for the Clash Herald. */
export function getClashHeraldCopy(combat: ClientCombatState): ClashHeraldCopy {
  const isSiteFort = Boolean(combat.isAtFortifiedSite);
  const isWallFort = Boolean(combat.isWallFortified);
  const isCity = combat.enemies.some((enemy) => enemy.isFactionLeader || enemy.isVolkare);

  let headline = "TO ARMS";
  if (isCity) {
    headline = "CITY SIEGE";
  } else if (isSiteFort || isWallFort) {
    headline = "FORTIFIED ASSAULT";
  } else if (combat.isGhostlyAttack) {
    headline = "PHANTOM CLASH";
  } else if (combat.enemies.some((enemy) => enemy.color === "green" || enemy.color === "brown")) {
    headline = "RAMPAGING CLASH";
  }

  let badge: string | null = null;
  if (isSiteFort && isWallFort) {
    badge = "Fortified site + wall";
  } else if (isWallFort) {
    badge = "Wall fortified";
  } else if (isSiteFort) {
    badge = "Fortified site";
  }

  return { headline, badge };
}

/** Compute stable encounter session key across mid-combat card plays/blocks/resizes. */
export function computeCombatSessionKey(combat: ClientCombatState): string {
  const ids = combat.enemies
    .map((enemy) => enemy.instanceId)
    .sort()
    .join(",");
  return `${ids}|${combat.isGhostlyAttack ? "g" : "n"}`;
}

// Dev-only preview listener bus used by PlaytestTab to trigger Wave 2 transitions live.
const transitionPreviewListeners = new Set<(kind: DevCombatTransitionPreviewKind) => void>();

export function subscribeDevCombatTransitionPreview(
  listener: (kind: DevCombatTransitionPreviewKind) => void,
): () => void {
  transitionPreviewListeners.add(listener);
  return () => {
    transitionPreviewListeners.delete(listener);
  };
}

export function dispatchDevCombatTransitionPreview(kind: DevCombatTransitionPreviewKind): void {
  for (const listener of transitionPreviewListeners) {
    listener(kind);
  }
}
