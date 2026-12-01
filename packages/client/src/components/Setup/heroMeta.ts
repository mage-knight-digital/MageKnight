/**
 * Shared hero presentation metadata and scenario display helpers for Setup,
 * JoinGame, and LobbyScreen components.
 */

import type { HeroId } from "@mage-knight/shared";
import {
  HERO_ARYTHEA,
  HERO_BRAEVALAR,
  HERO_GOLDYX,
  HERO_KRANG,
  HERO_LORE,
  HERO_NAMES,
  HERO_NOROWAS,
  HERO_TOVAK,
  HERO_WOLFHAWK,
  MANA_BLUE,
  MANA_GREEN,
  MANA_RED,
  MANA_WHITE,
  SCENARIO_DISPLAY_NAMES,
  type ScenarioId,
} from "@mage-knight/shared";

export type ManaAffinity =
  | typeof MANA_RED
  | typeof MANA_BLUE
  | typeof MANA_GREEN
  | typeof MANA_WHITE;

/**
 * Short title + mana affinity aren't tracked in @mage-knight/shared today
 * (HERO_LORE.title is a full display line, e.g. "Arythea, the Blood Cultist").
 */
export const HERO_SHORT_TITLE: Record<HeroId, string> = {
  [HERO_ARYTHEA]: "the Blood Cultist",
  [HERO_TOVAK]: "Head of the Ninth Circle",
  [HERO_GOLDYX]: "Mightiest of the Draconum",
  [HERO_NOROWAS]: "Greatest of the Elf-Lords",
  [HERO_WOLFHAWK]: "the Silent Blade",
  [HERO_KRANG]: "the Reforged Shaman",
  [HERO_BRAEVALAR]: "the Storm Druid",
};

export const HERO_MANA: Record<HeroId, ManaAffinity> = {
  [HERO_ARYTHEA]: MANA_RED,
  [HERO_TOVAK]: MANA_BLUE,
  [HERO_GOLDYX]: MANA_GREEN,
  [HERO_NOROWAS]: MANA_WHITE,
  [HERO_WOLFHAWK]: MANA_RED,
  [HERO_KRANG]: MANA_GREEN,
  [HERO_BRAEVALAR]: MANA_BLUE,
};

export const MANA_LABEL: Record<ManaAffinity, string> = {
  [MANA_RED]: "Red affinity",
  [MANA_BLUE]: "Blue affinity",
  [MANA_GREEN]: "Green affinity",
  [MANA_WHITE]: "White affinity",
};

export const MANA_COLOR: Record<ManaAffinity, string> = {
  [MANA_RED]: "var(--mk-mana-red, #d6483b)",
  [MANA_BLUE]: "var(--mk-mana-blue, #4a7fd6)",
  [MANA_GREEN]: "var(--mk-mana-green, #4caf6a)",
  [MANA_WHITE]: "var(--mk-mana-white, #e8e2d0)",
};

export interface HeroMeta {
  readonly name: string;
  readonly title: string;
  readonly mana: ManaAffinity;
  readonly flavor: string;
}

export function metaFor(heroId: HeroId): HeroMeta {
  return {
    name: HERO_NAMES[heroId],
    title: HERO_SHORT_TITLE[heroId],
    mana: HERO_MANA[heroId],
    flavor: HERO_LORE[heroId].flavorText,
  };
}

export function getHeroDisplayName(heroId: string): string {
  if (heroId in HERO_NAMES) {
    return HERO_NAMES[heroId as HeroId];
  }
  return heroId;
}

export function getScenarioDisplayTitle(scenarioId: string): string {
  if (scenarioId in SCENARIO_DISPLAY_NAMES) {
    return SCENARIO_DISPLAY_NAMES[scenarioId as ScenarioId];
  }
  return scenarioId
    .split("_")
    .filter(Boolean)
    .map((part) => part.charAt(0).toUpperCase() + part.slice(1))
    .join(" ");
}
