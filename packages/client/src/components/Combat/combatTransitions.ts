/**
 * Shared pure helpers, clamped arrival constants, and dev preview bus for
 * Pass 7 Wave 2 combat entry / exit transitions.
 */

import { COMBAT_PHASE_RANGED_SIEGE, type RustEvent } from "@mage-knight/shared";
import type { ClientCombatState } from "../../rust/types";

// Clamped enemy arrival constants (prevents y < 0 / PhaseTrack clipping at 1280x600).
export const ENEMY_ARRIVAL_INITIAL_SCALE = 1.18;
export const ENEMY_ARRIVAL_MAX_DROP_PX = 32;
export const ENEMY_ARRIVAL_DROP_RADIUS_RATIO = 0.6;
export const ENEMY_ARRIVAL_DURATION_MS = 280;
export const ENEMY_ARRIVAL_BASE_DELAY_MS = 40;
export const ENEMY_ARRIVAL_MAX_STAGGER_MS = 70;
export const ENEMY_ARRIVAL_STAGGER_BUDGET_MS = 280;

export const ENEMY_CARD_ARRIVAL_DELAY_BASE_MS = 80;
export const ENEMY_CARD_ARRIVAL_DURATION_MS = 220;
export const ENEMY_CARD_ARRIVAL_LIFT_PX = 10;

// Herald & exit timing constants (interactive block is ALWAYS 0ms).
export const CLASH_HERALD_ENTER_MS = 190;
export const CLASH_HERALD_HOLD_MS = 380;
export const CLASH_HERALD_EXIT_MS = 200;
export const CLASH_HERALD_REDUCED_MS = 180;

export const COMBAT_EXIT_VICTORY_MS = 420;
export const COMBAT_EXIT_DISSOLVE_MS = 200;
export const COMBAT_EXIT_REDUCED_MS = 100;

export const COMBAT_PHASE_BOTTOM_CSS_VAR = "--combat-phase-bottom" as const;

export const DEV_COMBAT_TRANSITION_CLASH = "clash_herald" as const;
export const DEV_COMBAT_TRANSITION_VICTORY_EXIT = "victory_exit" as const;
export type DevCombatTransitionPreviewKind =
  | typeof DEV_COMBAT_TRANSITION_CLASH
  | typeof DEV_COMBAT_TRANSITION_VICTORY_EXIT;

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

/** True if the most recent Rust event batch contains an Undo event. */
export function didArriveViaUndo(events: readonly RustEvent[] | undefined): boolean {
  if (!events || events.length === 0) return false;
  return events.some((event) => {
    if (typeof event !== "object" || event === null) return false;
    return (event as { readonly type?: unknown }).type === EVENT_TYPE_UNDONE;
  });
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
