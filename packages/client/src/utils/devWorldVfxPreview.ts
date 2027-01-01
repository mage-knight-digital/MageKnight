/**
 * Dev-only in-memory preview bus for auditioning World & Milestone VFX from PlaytestTab.
 *
 * Listeners are idle/no-op unless PlaytestTab dispatches an explicit preview click.
 */

export const DEV_WORLD_VFX_DAY_TO_NIGHT = "day_to_night" as const;
export const DEV_WORLD_VFX_NIGHT_TO_DAY = "night_to_day" as const;
export const DEV_WORLD_VFX_CONQUEST_STAMP = "conquest_stamp" as const;
export const DEV_WORLD_VFX_HERO_STEP = "hero_step" as const;
export const DEV_WORLD_VFX_TILE_REVEAL = "tile_reveal" as const;
export const DEV_WORLD_VFX_LEVEL_UP = "level_up" as const;
export const DEV_WORLD_VFX_ROUND_HERALD = "round_herald" as const;

export type DevWorldVfxPreviewKind =
  | typeof DEV_WORLD_VFX_DAY_TO_NIGHT
  | typeof DEV_WORLD_VFX_NIGHT_TO_DAY
  | typeof DEV_WORLD_VFX_CONQUEST_STAMP
  | typeof DEV_WORLD_VFX_HERO_STEP
  | typeof DEV_WORLD_VFX_TILE_REVEAL
  | typeof DEV_WORLD_VFX_LEVEL_UP
  | typeof DEV_WORLD_VFX_ROUND_HERALD;

type DevWorldVfxListener = (kind: DevWorldVfxPreviewKind) => void;

const listeners = new Set<DevWorldVfxListener>();

export function subscribeDevWorldVfxPreview(listener: DevWorldVfxListener): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function dispatchDevWorldVfxPreview(kind: DevWorldVfxPreviewKind): void {
  for (const listener of listeners) {
    listener(kind);
  }
}
