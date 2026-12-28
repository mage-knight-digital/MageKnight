/**
 * Shared subscription for CombatOverlay's enemy controls bottom Y coordinate
 * (`data-enemy-controls-bottom`).
 *
 * Replaces multiple `document.body` `subtree: true, childList: true` MutationObservers
 * across `PixiFloatingHand`, `ActivityFeed`, and `UnifiedCardMenu` with an O(1) pub/sub
 * channel plus a targeted single-element attribute observer fallback (so direct DOM
 * attribute mutations in unit tests or live resizes also propagate immediately).
 */

import { useCallback, useSyncExternalStore } from "react";

const COMBAT_OVERLAY_SELECTOR = '[data-testid="combat-overlay"]';
const ENEMY_CONTROLS_BOTTOM_ATTR = "data-enemy-controls-bottom";

let publishedBottomY: number | null = null;
const listeners = new Set<() => void>();

function parseBottomAttr(raw: string | null | undefined): number | null {
  if (!raw) return null;
  const parsed = Number(raw);
  return Number.isFinite(parsed) && parsed > 0 ? parsed : null;
}

export function readDomCombatEnemyControlsBottom(): number | null {
  if (typeof document === "undefined") return null;
  const combatEl = document.querySelector(COMBAT_OVERLAY_SELECTOR);
  return parseBottomAttr(combatEl?.getAttribute(ENEMY_CONTROLS_BOTTOM_ATTR));
}

export function getCombatEnemyControlsBottom(): number | null {
  return readDomCombatEnemyControlsBottom() ?? publishedBottomY;
}

export function publishCombatEnemyControlsBottom(value: number | null): void {
  const normalized = value !== null && Number.isFinite(value) && value > 0 ? value : null;
  if (publishedBottomY === normalized) return;
  publishedBottomY = normalized;
  for (const listener of listeners) {
    listener();
  }
}

export function subscribeCombatEnemyControlsBottom(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

function subscribeDisabled(): () => void {
  return () => {};
}

function getDisabledSnapshot(): number | null {
  return null;
}

/**
 * Subscribe to `CombatOverlay`'s enemy controls bottom Y without watching every DOM
 * mutation under `document.body`. When `enabled` is true, reacts immediately to
 * `publishCombatEnemyControlsBottom` updates AND observes `data-enemy-controls-bottom`
 * attribute mutations on `[data-testid="combat-overlay"]` directly.
 */
export function useCombatEnemyControlsBottom(enabled: boolean): number | null {
  const subscribe = useCallback(
    (onStoreChange: () => void) => {
      if (!enabled) return subscribeDisabled();

      const unsubStore = subscribeCombatEnemyControlsBottom(onStoreChange);

      let attrObserver: MutationObserver | null = null;
      let rafId: number | null = null;

      const attachTargetedObserver = () => {
        if (typeof document === "undefined") {
          return false;
        }
        const ObserverCtor =
          typeof MutationObserver !== "undefined"
            ? MutationObserver
            : typeof window !== "undefined"
              ? window.MutationObserver
              : undefined;
        if (!ObserverCtor) {
          return false;
        }
        const combatEl = document.querySelector(COMBAT_OVERLAY_SELECTOR);
        if (!combatEl) return false;
        attrObserver = new ObserverCtor(() => {
          onStoreChange();
        });
        attrObserver.observe(combatEl, {
          attributes: true,
          attributeFilter: [ENEMY_CONTROLS_BOTTOM_ATTR],
        });
        return true;
      };

      if (!attachTargetedObserver() && typeof window !== "undefined") {
        rafId = window.requestAnimationFrame(() => {
          rafId = null;
          if (attachTargetedObserver()) {
            onStoreChange();
          }
        });
      }

      return () => {
        unsubStore();
        if (rafId !== null && typeof window !== "undefined") {
          window.cancelAnimationFrame(rafId);
        }
        attrObserver?.disconnect();
      };
    },
    [enabled],
  );

  return useSyncExternalStore(
    subscribe,
    enabled ? getCombatEnemyControlsBottom : getDisabledSnapshot,
    getDisabledSnapshot,
  );
}
