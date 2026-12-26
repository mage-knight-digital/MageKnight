/**
 * Shades of Tezla Faction Token catalog (Reference Card 377/377).
 *
 * 12 unique tokens (6 Elementalist + 6 Dark Crusaders), 2 copies each.
 */

import {
  FACTION_DARK_CRUSADERS,
  FACTION_ELEMENTALIST,
  type Faction,
} from "./enemies/types.js";

export const FACTION_TOKEN_HEALING_HERBS = "healing_herbs" as const;
export const FACTION_TOKEN_ICE_SHARD = "ice_shard" as const;
export const FACTION_TOKEN_FIRE_GEM = "fire_gem" as const;
export const FACTION_TOKEN_MYSTICAL_MAP = "mystical_map" as const;
export const FACTION_TOKEN_CLOAK_OF_SHIELDING = "cloak_of_shielding" as const;
export const FACTION_TOKEN_TOME_OF_RELEARNING = "tome_of_relearning" as const;
export const FACTION_TOKEN_VIAL_OF_TOXIN = "vial_of_toxin" as const;
export const FACTION_TOKEN_VAMPIRIC_CHALICE = "vampiric_chalice" as const;
export const FACTION_TOKEN_GHOSTLY_ELIXIR = "ghostly_elixir" as const;
export const FACTION_TOKEN_STAFF_OF_CONCEALMENT = "staff_of_concealment" as const;
export const FACTION_TOKEN_AMULET_OF_REAWAKENING = "amulet_of_reawakening" as const;
export const FACTION_TOKEN_ORB_OF_TWILIGHT = "orb_of_twilight" as const;

export type KnownFactionTokenId =
  | typeof FACTION_TOKEN_HEALING_HERBS
  | typeof FACTION_TOKEN_ICE_SHARD
  | typeof FACTION_TOKEN_FIRE_GEM
  | typeof FACTION_TOKEN_MYSTICAL_MAP
  | typeof FACTION_TOKEN_CLOAK_OF_SHIELDING
  | typeof FACTION_TOKEN_TOME_OF_RELEARNING
  | typeof FACTION_TOKEN_VIAL_OF_TOXIN
  | typeof FACTION_TOKEN_VAMPIRIC_CHALICE
  | typeof FACTION_TOKEN_GHOSTLY_ELIXIR
  | typeof FACTION_TOKEN_STAFF_OF_CONCEALMENT
  | typeof FACTION_TOKEN_AMULET_OF_REAWAKENING
  | typeof FACTION_TOKEN_ORB_OF_TWILIGHT;

export interface FactionTokenInfo {
  readonly id: KnownFactionTokenId;
  readonly name: string;
  readonly faction: Faction;
  readonly description: string;
}

export const FACTION_TOKEN_CATALOG: Readonly<Record<KnownFactionTokenId, FactionTokenInfo>> = {
  [FACTION_TOKEN_HEALING_HERBS]: {
    id: FACTION_TOKEN_HEALING_HERBS,
    name: "Healing Herbs",
    faction: FACTION_ELEMENTALIST,
    description: "Heal 1 or throw away a Wound card from your discard pile.",
  },
  [FACTION_TOKEN_ICE_SHARD]: {
    id: FACTION_TOKEN_ICE_SHARD,
    name: "Ice Shard",
    faction: FACTION_ELEMENTALIST,
    description: "Add the Ice element to an attack or block from a single action card.",
  },
  [FACTION_TOKEN_FIRE_GEM]: {
    id: FACTION_TOKEN_FIRE_GEM,
    name: "Fire Gem",
    faction: FACTION_ELEMENTALIST,
    description: "Add the Fire element to an attack or block from a single action card.",
  },
  [FACTION_TOKEN_MYSTICAL_MAP]: {
    id: FACTION_TOKEN_MYSTICAL_MAP,
    name: "Mystical Map",
    faction: FACTION_ELEMENTALIST,
    description: "During movement, reveal a new tile within 3 spaces at no movement cost.",
  },
  [FACTION_TOKEN_CLOAK_OF_SHIELDING]: {
    id: FACTION_TOKEN_CLOAK_OF_SHIELDING,
    name: "Cloak of Shielding",
    faction: FACTION_ELEMENTALIST,
    description: "Ignore one Wound and any additional effects from it when your Hero is wounded.",
  },
  [FACTION_TOKEN_TOME_OF_RELEARNING]: {
    id: FACTION_TOKEN_TOME_OF_RELEARNING,
    name: "Tome of Relearning",
    faction: FACTION_ELEMENTALIST,
    description: "Outside combat, swap one of your skills for another in the common skills area.",
  },
  [FACTION_TOKEN_VIAL_OF_TOXIN]: {
    id: FACTION_TOKEN_VIAL_OF_TOXIN,
    name: "Vial of Toxin",
    faction: FACTION_DARK_CRUSADERS,
    description: "One source of physical attack gains +3 (+2 ranged, +1 siege).",
  },
  [FACTION_TOKEN_VAMPIRIC_CHALICE]: {
    id: FACTION_TOKEN_VAMPIRIC_CHALICE,
    name: "Vampiric Chalice",
    faction: FACTION_DARK_CRUSADERS,
    description: "After combat this turn, discard 1 Wound from hand per defeated enemy (max 4).",
  },
  [FACTION_TOKEN_GHOSTLY_ELIXIR]: {
    id: FACTION_TOKEN_GHOSTLY_ELIXIR,
    name: "Ghostly Elixir",
    faction: FACTION_DARK_CRUSADERS,
    description: "One attack on a single action card becomes a ranged attack.",
  },
  [FACTION_TOKEN_STAFF_OF_CONCEALMENT]: {
    id: FACTION_TOKEN_STAFF_OF_CONCEALMENT,
    name: "Staff of Concealment",
    faction: FACTION_DARK_CRUSADERS,
    description: "Move 2. Your movement does not provoke rampaging enemies this turn.",
  },
  [FACTION_TOKEN_AMULET_OF_REAWAKENING]: {
    id: FACTION_TOKEN_AMULET_OF_REAWAKENING,
    name: "Amulet of Reawakening",
    faction: FACTION_DARK_CRUSADERS,
    description: "Put a random card from your discard pile on the bottom of your Deed deck; +1 hand limit next draw.",
  },
  [FACTION_TOKEN_ORB_OF_TWILIGHT]: {
    id: FACTION_TOKEN_ORB_OF_TWILIGHT,
    name: "Orb of Twilight",
    faction: FACTION_DARK_CRUSADERS,
    description: "Change one black mana die in the Source to gold, or one gold mana die to black.",
  },
};

export function getFactionTokenInfo(tokenId: string): FactionTokenInfo | undefined {
  if (!Object.hasOwn(FACTION_TOKEN_CATALOG, tokenId)) return undefined;
  return (FACTION_TOKEN_CATALOG as Readonly<Record<string, FactionTokenInfo>>)[tokenId];
}
