/**
 * Lightweight O(1) pub/sub channels for Site Parley layout bounds:
 * - `parleyBarBottomY`: bottom viewport Y of `SiteParleyBar` so `SiteParleyTray` docks cleanly below it.
 * - `parleyTrayBottomY`: bottom viewport Y of `SiteParleyTray` so `PixiFloatingHand` hover raises cleanly.
 *
 * Mirrors `combatLayoutSync.ts` with zero `document.body` subtree MutationObservers.
 */

import { useCallback, useSyncExternalStore } from "react";

interface BottomChannel {
  value: number | null;
  readonly listeners: Set<() => void>;
}

const barBottomChannel: BottomChannel = { value: null, listeners: new Set() };
const trayBottomChannel: BottomChannel = { value: null, listeners: new Set() };

function normalizeY(value: number | null): number | null {
  return value !== null && Number.isFinite(value) && value > 0 ? Math.ceil(value) : null;
}

function publishToChannel(channel: BottomChannel, value: number | null): void {
  const normalized = normalizeY(value);
  if (channel.value === normalized) return;
  channel.value = normalized;
  for (const listener of channel.listeners) {
    listener();
  }
}

function subscribeChannel(channel: BottomChannel, listener: () => void): () => void {
  channel.listeners.add(listener);
  return () => {
    channel.listeners.delete(listener);
  };
}

function subscribeDisabled(): () => void {
  return () => {};
}

function getNullSnapshot(): number | null {
  return null;
}

export function publishSiteParleyBarBottom(value: number | null): void {
  publishToChannel(barBottomChannel, value);
}

export function getSiteParleyBarBottom(): number | null {
  return barBottomChannel.value;
}

export function useSiteParleyBarBottom(enabled: boolean): number | null {
  const subscribe = useCallback(
    (onStoreChange: () => void) =>
      enabled ? subscribeChannel(barBottomChannel, onStoreChange) : subscribeDisabled(),
    [enabled],
  );
  return useSyncExternalStore(
    subscribe,
    enabled ? getSiteParleyBarBottom : getNullSnapshot,
    getNullSnapshot,
  );
}

export function publishSiteParleyBottom(value: number | null): void {
  publishToChannel(trayBottomChannel, value);
}

export function getSiteParleyBottom(): number | null {
  return trayBottomChannel.value;
}

export function useSiteParleyBottom(enabled: boolean): number | null {
  const subscribe = useCallback(
    (onStoreChange: () => void) =>
      enabled ? subscribeChannel(trayBottomChannel, onStoreChange) : subscribeDisabled(),
    [enabled],
  );
  return useSyncExternalStore(
    subscribe,
    enabled ? getSiteParleyBottom : getNullSnapshot,
    getNullSnapshot,
  );
}
