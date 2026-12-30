/**
 * Lightweight setup mode & scenario filter constants decoupled from `SetupScreen.tsx`
 * so `App.tsx` can lazy-load `SetupScreen` (and `SCENARIO_MAPS` / `AdventureStep`)
 * without pulling them into the landing/online-game entry bundle.
 */

export const SETUP_MODE_LOCAL = "local" as const;
export const SETUP_MODE_CREATE_ONLINE = "create-online" as const;
export type SetupMode = typeof SETUP_MODE_LOCAL | typeof SETUP_MODE_CREATE_ONLINE;

export const SETUP_FILTER_ALL = "all" as const;
export const SETUP_FILTER_SOLO = "solo" as const;
export const SETUP_FILTER_HOTSEAT = "hotseat" as const;
export type SetupScenarioFilter =
  | typeof SETUP_FILTER_ALL
  | typeof SETUP_FILTER_SOLO
  | typeof SETUP_FILTER_HOTSEAT;
