import {
  ELEMENT_COLD_FIRE,
  ELEMENT_FIRE,
  ELEMENT_ICE,
  ELEMENT_PHYSICAL,
  type Element,
} from "@mage-knight/shared";
import type { ElementalValues } from "../rust/types";

/** Canonical display names for combat elements. */
export const ELEMENT_DISPLAY_NAMES: Record<Element, string> = {
  [ELEMENT_PHYSICAL]: "Physical",
  [ELEMENT_FIRE]: "Fire",
  [ELEMENT_ICE]: "Ice",
  [ELEMENT_COLD_FIRE]: "Cold Fire",
};

/** Ordered mapping between wire `ElementalValues` keys, shared `Element` IDs, and display names. */
export const ELEMENT_VALUE_ENTRIES: readonly (readonly [
  keyof ElementalValues,
  Element,
  string,
])[] = [
  ["physical", ELEMENT_PHYSICAL, ELEMENT_DISPLAY_NAMES[ELEMENT_PHYSICAL]],
  ["fire", ELEMENT_FIRE, ELEMENT_DISPLAY_NAMES[ELEMENT_FIRE]],
  ["ice", ELEMENT_ICE, ELEMENT_DISPLAY_NAMES[ELEMENT_ICE]],
  ["coldFire", ELEMENT_COLD_FIRE, ELEMENT_DISPLAY_NAMES[ELEMENT_COLD_FIRE]],
];
