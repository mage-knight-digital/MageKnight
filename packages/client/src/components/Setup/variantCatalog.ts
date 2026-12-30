/**
 * Single canonical source of truth for Setup expansions, scenario-specific options,
 * and optional gameplay variants.
 *
 * Every mechanical claim is verified against `packages/engine-rs/crates/mk-engine`
 * and `mk-data`. Copy adheres to DESIGN.md: sentence case, plain English, and zero
 * arrow/bullet/em-dash label glue.
 */

import type {
  EnvyAndPityVariant,
  ExpansionId,
  FriendlyGameVariantKey,
  MagicalSealsVariant,
  MegapolisConfig,
  RampageVariant,
  VolkareCampVariantMode,
  VolkareCombatLevel,
  VolkareRaceLevel,
} from "@mage-knight/shared";
import {
  DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL,
  ENVY_AND_PITY_INTENSE,
  ENVY_AND_PITY_NORMAL,
  EXPANSION_DISPLAY_NAMES,
  EXPANSION_KRANG,
  EXPANSION_LOST_LEGION,
  EXPANSION_SHADES_OF_TEZLA,
  MAGICAL_SEALS_HEAVY,
  MAGICAL_SEALS_MILD,
  RAMPAGE_VARIANT_DISPLAY_NAMES,
  RAMPAGE_VARIANT_LABEL,
  RAMPAGE_VARIANT_MORE_RAMPAGE,
  RAMPAGE_VARIANT_NONE,
  RAMPAGE_VARIANT_RAMPAGE,
  VARIANT_INTERACTIVE_COMBAT_LABEL,
  VARIANT_LABEL_ACTION_UPGRADES,
  VARIANT_LABEL_AMBUSH,
  VARIANT_LABEL_AUCTION_HEROES,
  VARIANT_LABEL_CONTROL_OVER_OFFERS,
  VARIANT_LABEL_DRAFT_AT_START,
  VARIANT_LABEL_ENVY_AND_PITY,
  VARIANT_LABEL_FRIENDLY_MANA,
  VARIANT_LABEL_GHOSTLY_ATTACKS,
  VARIANT_LABEL_HIGHER_LEVEL_START,
  VARIANT_LABEL_MAGICAL_SEALS,
  VARIANT_LABEL_MEGAPOLIS,
  VARIANT_LABEL_NO_INTERACTIVE_SKILLS,
  VARIANT_LABEL_NO_INTERACTIVE_SPELLS,
  VARIANT_LABEL_NO_PVP_COMBAT,
  VARIANT_LABEL_RANDOM_CITIES,
  VARIANT_LABEL_RANDOM_TILE_ORIENTATION,
  VARIANT_PURSUIT_LABEL,
  VARIANT_VOLKARE_CAMP_LABEL,
  VOLKARE_CAMP_TILE_EXCLUDED,
  VOLKARE_CAMP_TILE_FINAL_CHALLENGE,
  VOLKARE_CAMP_TILE_GUARANTEED,
  VOLKARE_CAMP_TILE_RANDOM,
  formatEnvyAndPityLabel,
  formatMagicalSealsLabel,
} from "@mage-knight/shared";

export const VARIANT_GROUP_EXPANSIONS = "expansions" as const;
export const VARIANT_GROUP_SCENARIO = "scenario" as const;
export const VARIANT_GROUP_COMBAT_THREATS = "combat_threats" as const;
export const VARIANT_GROUP_START_DECKBUILDING = "start_deckbuilding" as const;
export const VARIANT_GROUP_MAP_CITIES = "map_cities" as const;
export const VARIANT_GROUP_PACING_TABLE = "pacing_table" as const;

export type VariantAccordionGroupId =
  | typeof VARIANT_GROUP_COMBAT_THREATS
  | typeof VARIANT_GROUP_START_DECKBUILDING
  | typeof VARIANT_GROUP_MAP_CITIES
  | typeof VARIANT_GROUP_PACING_TABLE;

export type VariantCatalogTier =
  | typeof VARIANT_GROUP_EXPANSIONS
  | typeof VARIANT_GROUP_SCENARIO
  | VariantAccordionGroupId;

export const VARIANT_ACCORDION_GROUP_ORDER: readonly VariantAccordionGroupId[] = [
  VARIANT_GROUP_COMBAT_THREATS,
  VARIANT_GROUP_START_DECKBUILDING,
  VARIANT_GROUP_MAP_CITIES,
  VARIANT_GROUP_PACING_TABLE,
] as const;

export const VARIANT_ACCORDION_GROUP_TITLES: Record<VariantAccordionGroupId, string> = {
  [VARIANT_GROUP_COMBAT_THREATS]: "Combat and threats",
  [VARIANT_GROUP_START_DECKBUILDING]: "Start and deckbuilding",
  [VARIANT_GROUP_MAP_CITIES]: "Map and cities",
  [VARIANT_GROUP_PACING_TABLE]: "Pacing and table rules",
};

// === Scenario-Specific Option Keys ===
export const VARIANT_KEY_VOLKARE_COMBAT_LEVEL = "volkareCombatLevel" as const;
export const VARIANT_KEY_VOLKARE_RACE_LEVEL = "volkareRaceLevel" as const;
export const VARIANT_KEY_BALANCED_DEVELOPMENT = "balancedDevelopment" as const;
export const VARIANT_KEY_REVEALED_MAP = "revealedMap" as const;
export const VARIANT_KEY_COMPETITIVE_GLADES = "competitiveGlades" as const;
export const VARIANT_KEY_EPIC_DRUID_NIGHTS = "epicDruidNights" as const;
export const VARIANT_KEY_JUST_FAME = "justFameVariant" as const;

// === Optional Variant Keys ===
export const VARIANT_KEY_RAMPAGE = "rampageVariant" as const;
export const VARIANT_KEY_AMBUSH = "ambushVariant" as const;
export const VARIANT_KEY_PURSUIT = "pursuitVariant" as const;
export const VARIANT_KEY_INTERACTIVE_COMBAT = "interactiveCombatEnabled" as const;
export const VARIANT_KEY_MAGICAL_SEALS = "magicalSeals" as const;
export const VARIANT_KEY_GHOSTLY_ATTACKS = "ghostlyAttacks" as const;
export const VARIANT_KEY_ENVY_AND_PITY = "envyAndPity" as const;
export const VARIANT_KEY_HIGHER_LEVEL_START = "higherLevelStart" as const;
export const VARIANT_KEY_DRAFT_AT_START = "draftAtStart" as const;
export const VARIANT_KEY_ACTION_UPGRADES = "actionUpgrades" as const;
export const VARIANT_KEY_AUCTION_HEROES = "auctionHeroes" as const;
export const VARIANT_KEY_CONTROL_OVER_OFFERS = "controlOverOffers" as const;
export const VARIANT_KEY_CITY_LEVEL = "cityLevel" as const;
export const VARIANT_KEY_MEGAPOLIS = "megapolis" as const;
export const VARIANT_KEY_VOLKARE_CAMP = "volkareCampTile" as const;
export const VARIANT_KEY_RANDOM_CITIES = "randomCities" as const;
export const VARIANT_KEY_RANDOM_TILE_ORIENTATION = "randomTileOrientation" as const;
export const VARIANT_KEY_CUSTOM_MAP = "customMap" as const;
export const VARIANT_KEY_DAY_NIGHT = "dayNightSequence" as const;
export const VARIANT_KEY_FRIENDLY_MANA = "friendlyMana" as const;
export const VARIANT_KEY_NO_INTERACTIVE_SPELLS = "noInteractiveSpells" as const;
export const VARIANT_KEY_NO_INTERACTIVE_SKILLS = "noInteractiveSkills" as const;
export const VARIANT_KEY_NO_PVP_COMBAT = "noPvpCombat" as const;

export type ScenarioOptionKey =
  | typeof VARIANT_KEY_VOLKARE_COMBAT_LEVEL
  | typeof VARIANT_KEY_VOLKARE_RACE_LEVEL
  | typeof VARIANT_KEY_BALANCED_DEVELOPMENT
  | typeof VARIANT_KEY_REVEALED_MAP
  | typeof VARIANT_KEY_COMPETITIVE_GLADES
  | typeof VARIANT_KEY_EPIC_DRUID_NIGHTS
  | typeof VARIANT_KEY_JUST_FAME;

export type OptionalVariantKey =
  | typeof VARIANT_KEY_RAMPAGE
  | typeof VARIANT_KEY_AMBUSH
  | typeof VARIANT_KEY_PURSUIT
  | typeof VARIANT_KEY_INTERACTIVE_COMBAT
  | typeof VARIANT_KEY_MAGICAL_SEALS
  | typeof VARIANT_KEY_GHOSTLY_ATTACKS
  | typeof VARIANT_KEY_ENVY_AND_PITY
  | typeof VARIANT_KEY_HIGHER_LEVEL_START
  | typeof VARIANT_KEY_DRAFT_AT_START
  | typeof VARIANT_KEY_ACTION_UPGRADES
  | typeof VARIANT_KEY_AUCTION_HEROES
  | typeof VARIANT_KEY_CONTROL_OVER_OFFERS
  | typeof VARIANT_KEY_CITY_LEVEL
  | typeof VARIANT_KEY_MEGAPOLIS
  | typeof VARIANT_KEY_VOLKARE_CAMP
  | typeof VARIANT_KEY_RANDOM_CITIES
  | typeof VARIANT_KEY_RANDOM_TILE_ORIENTATION
  | typeof VARIANT_KEY_CUSTOM_MAP
  | typeof VARIANT_KEY_DAY_NIGHT
  | FriendlyGameVariantKey;

export type VariantCatalogKey = ExpansionId | ScenarioOptionKey | OptionalVariantKey;

export const FRIENDLY_VARIANT_KEY_TO_CATALOG_KEY: Record<
  FriendlyGameVariantKey,
  VariantCatalogKey
> = {
  friendlyMana: VARIANT_KEY_FRIENDLY_MANA,
  noInteractiveSpells: VARIANT_KEY_NO_INTERACTIVE_SPELLS,
  noInteractiveSkills: VARIANT_KEY_NO_INTERACTIVE_SKILLS,
  noPvpCombat: VARIANT_KEY_NO_PVP_COMBAT,
};

export interface VariantComparisonRow {
  readonly optionLabel: string;
  readonly summary: string;
}

export interface VariantComparisonMatrix {
  readonly columns: readonly [string, string, string];
  readonly rows: readonly {
    readonly metric: string;
    readonly values: readonly [string, string];
  }[];
}

export interface VariantCatalogEntry {
  readonly id: VariantCatalogKey;
  readonly group: VariantCatalogTier;
  readonly title: string;
  readonly scopeLabel: string;
  readonly sourceLabel?: string;
  readonly impactTag: string;
  readonly subtitle: string;
  readonly ledgerSummary: string;
  readonly comparisonMatrix?: VariantComparisonMatrix;
  readonly tierComparisonRows?: readonly VariantComparisonRow[];
  readonly conflictNotes?: readonly string[];
  readonly balanceHint?: string;
  readonly marchRecall: string;
}

export const REQUIRED_EXPANSION_REASON =
  "Required by this scenario for its tiles, enemies, or heroes." as const;

export const MEGAPOLIS_BLOCKED_BY_VOLKARE_CAMP_REASON =
  "Unavailable while Volkare's Camp replaces a city." as const;

export const CATCHUP_GROUP_CAPTION =
  "Choose at most one competitive catch-up rule." as const;

export const HIGHER_LEVEL_CONFLICTS_WITH_SEALS_NOTE =
  "Cannot be combined with Magical Seals. Turning this on disables Magical Seals." as const;

export const SEALS_CONFLICTS_WITH_HIGHER_LEVEL_NOTE =
  "Cannot be combined with Higher-Level Start. Selecting a seal turns Higher-Level Start off." as const;

export const VARIANT_CATALOG: Record<VariantCatalogKey, VariantCatalogEntry> = {
  // =========================================================================
  // Tier 1 — Expansions
  // =========================================================================
  [EXPANSION_LOST_LEGION]: {
    id: EXPANSION_LOST_LEGION,
    group: VARIANT_GROUP_EXPANSIONS,
    title: EXPANSION_DISPLAY_NAMES[EXPANSION_LOST_LEGION],
    scopeLabel: "Local setup",
    impactTag: "Content",
    subtitle: "Adds Wolfhawk, hero action upgrades, elite threats, and Volkare scenarios.",
    ledgerSummary:
      "Unlocks hero Wolfhawk and replaces one shared Basic Action per hero with a signature action (such as Arythea's Mana Pull and Tovak's Cold Toughness). Adds Lost Legion Units, Spells, Artifacts, Advanced Actions, Enemies, and Map Tiles.",
    conflictNotes: [
      "Required for 5-player games, 4-player Full Cooperation, 4-player Lost Relic Cooperation, and all Volkare scenarios.",
    ],
    marchRecall: "Wolfhawk, hero signature Basic Actions, and Lost Legion decks and enemies are active.",
  },
  [EXPANSION_KRANG]: {
    id: EXPANSION_KRANG,
    group: VARIANT_GROUP_EXPANSIONS,
    title: EXPANSION_DISPLAY_NAMES[EXPANSION_KRANG],
    scopeLabel: "Local setup",
    impactTag: "Hero",
    subtitle: "Adds the Chaos Shaman hero Krang with his unique cards and skills.",
    ledgerSummary:
      "Unlocks hero Krang for seat selection, adding his signature Basic Actions (Savage Harvesting, Ruthless Coercion, and Battle Rage) and his Chaos Shaman skill set.",
    marchRecall: "Chaos Shaman hero Krang is available for seat selection.",
  },
  [EXPANSION_SHADES_OF_TEZLA]: {
    id: EXPANSION_SHADES_OF_TEZLA,
    group: VARIANT_GROUP_EXPANSIONS,
    title: EXPANSION_DISPLAY_NAMES[EXPANSION_SHADES_OF_TEZLA],
    scopeLabel: "Local setup",
    impactTag: "Content",
    subtitle: "Adds Braevalar, rival factions, faction reward tokens, and Tezla scenarios.",
    ledgerSummary:
      "Unlocks hero Braevalar, Elementalist and Dark Crusaders faction enemies, and Faction Reward tokens earned from defeating faction foes (unless Just Fame is turned on).",
    conflictNotes: [
      "Required by The Lost Relic, Life and Death, Realm of the Dead, and The Hidden Valley.",
    ],
    marchRecall: "Braevalar, Elementalist and Dark Crusaders enemies, and Faction Reward tokens are active.",
  },

  // =========================================================================
  // Tier 2 — Scenario-Specific Options
  // =========================================================================
  [VARIANT_KEY_VOLKARE_COMBAT_LEVEL]: {
    id: VARIANT_KEY_VOLKARE_COMBAT_LEVEL,
    group: VARIANT_GROUP_SCENARIO,
    title: "Volkare Combat Level",
    scopeLabel: "Volkare scenarios",
    sourceLabel: EXPANSION_DISPLAY_NAMES[EXPANSION_LOST_LEGION],
    impactTag: "Difficulty",
    subtitle: "Sets the strength of the City garrison, Volkare's army, and your victory bonus.",
    ledgerSummary:
      "Scales the City level, General Volkare's army level, and your base victory bonus, automatically adjusted for 1 to 4 players.",
    tierComparisonRows: [
      { optionLabel: "Daring", summary: "Lighter City and Volkare garrisons with a +30 base victory bonus." },
      { optionLabel: "Heroic", summary: "Standard City and Volkare garrisons with a +40 base victory bonus." },
      { optionLabel: "Legendary", summary: "Toughest City and Volkare garrisons with a +50 base victory bonus." },
    ],
    marchRecall: "Scales the City garrison, General Volkare's army, and your victory bonus.",
  },
  [VARIANT_KEY_VOLKARE_RACE_LEVEL]: {
    id: VARIANT_KEY_VOLKARE_RACE_LEVEL,
    group: VARIANT_GROUP_SCENARIO,
    title: "Volkare Race Level",
    scopeLabel: "Volkare scenarios",
    sourceLabel: EXPANSION_DISPLAY_NAMES[EXPANSION_LOST_LEGION],
    impactTag: "Pacing",
    subtitle: "Sets how fast Volkare marches, how many units are marked, and the score multiplier.",
    ledgerSummary:
      "Controls the number of Wound cards in Volkare's deck (fewer cards mean a tighter clock), the number of Indecisive or Fearful unit offer marks, and the final score multiplier.",
    tierComparisonRows: [
      { optionLabel: "Fair", summary: "Most Wound cards in Volkare's deck and a 1.0x final score multiplier." },
      { optionLabel: "Tight", summary: "Fewer Wound cards, faster march pressure, and a 1.5x score multiplier." },
      { optionLabel: "Thrilling", summary: "Minimal Wound padding, relentless march clock, and a 2.0x score multiplier." },
    ],
    marchRecall: "Sets Volkare's march speed, unit offer marks, and final score multiplier.",
  },
  [VARIANT_KEY_BALANCED_DEVELOPMENT]: {
    id: VARIANT_KEY_BALANCED_DEVELOPMENT,
    group: VARIANT_GROUP_SCENARIO,
    title: "Balanced Development",
    scopeLabel: "Cooperative scenarios",
    impactTag: "Scoring",
    subtitle: "Scores the team using the lowest player's score in each Achievement category.",
    ledgerSummary:
      "Replaces default cooperative Achievement scoring. For each of the six Achievement categories, the team scores only the lowest individual player's total with no titles or tie bonuses, rewarding balanced development across the whole party.",
    marchRecall: "Team Achievement categories score only the lowest individual player's total.",
  },
  [VARIANT_KEY_REVEALED_MAP]: {
    id: VARIANT_KEY_REVEALED_MAP,
    group: VARIANT_GROUP_SCENARIO,
    title: "Revealed Map",
    scopeLabel: "Conquer and Hold",
    impactTag: "Map",
    subtitle: "Starts the game with all ten map tiles already revealed.",
    ledgerSummary:
      "Reveals all 10 scenario tiles before Round 1 instead of exploring them face down, turning Conquer and Hold into an open-information territorial race from turn one.",
    marchRecall: "All 10 Conquer and Hold map tiles start revealed before Round 1.",
  },
  [VARIANT_KEY_COMPETITIVE_GLADES]: {
    id: VARIANT_KEY_COMPETITIVE_GLADES,
    group: VARIANT_GROUP_SCENARIO,
    title: "Competitive (glade token limit)",
    scopeLabel: "Druid Nights",
    impactTag: "Competitive",
    subtitle: "Caps how many heroes can mark each Magical Glade with a Shield.",
    ledgerSummary:
      "Limits each Magical Glade to 1 Shield token in 2-player games and 2 Shield tokens in 3- or 4-player games. Marking a full Glade replaces an opponent's Shield token.",
    marchRecall: "Caps Shield tokens per Magical Glade (1 in 2P, 2 in 3P to 4P); marking a full Glade replaces a rival's Shield.",
  },
  [VARIANT_KEY_EPIC_DRUID_NIGHTS]: {
    id: VARIANT_KEY_EPIC_DRUID_NIGHTS,
    group: VARIANT_GROUP_SCENARIO,
    title: "Epic (3 days, 3 nights)",
    scopeLabel: "Druid Nights (2P to 3P)",
    impactTag: "Longer",
    subtitle: "Extends Druid Nights to six rounds with tougher third-night Incantations.",
    ledgerSummary:
      "Expands the scenario from 4 rounds (2 Days, 2 Nights) to 6 rounds (3 Days, 3 Nights). On the third Night, each marked Magical Glade summons both a Brown and a Red enemy during an Incantation.",
    marchRecall: "Plays 6 rounds (3 Days, 3 Nights) with Brown and Red summons on the third Night.",
  },
  [VARIANT_KEY_JUST_FAME]: {
    id: VARIANT_KEY_JUST_FAME,
    group: VARIANT_GROUP_SCENARIO,
    title: "Just Fame (no faction tokens)",
    scopeLabel: "Shades of Tezla local",
    sourceLabel: EXPANSION_DISPLAY_NAMES[EXPANSION_SHADES_OF_TEZLA],
    impactTag: "Streamlined",
    subtitle: "Plays without faction tokens and awards 1 extra Fame per faction enemy defeated.",
    ledgerSummary:
      "Removes Shades of Tezla Faction Reward tokens from play. Whenever you defeat a non-summoned Elementalist or Dark Crusaders enemy, you gain 1 bonus Fame instead.",
    marchRecall: "No Faction Reward tokens; defeating a non-summoned faction enemy grants +1 bonus Fame.",
  },

  // =========================================================================
  // Group 1 — Combat and threats
  // =========================================================================
  [VARIANT_KEY_RAMPAGE]: {
    id: VARIANT_KEY_RAMPAGE,
    group: VARIANT_GROUP_COMBAT_THREATS,
    title: RAMPAGE_VARIANT_LABEL,
    scopeLabel: "Solo and multiplayer",
    impactTag: "Harder",
    subtitle: "Lowers starting Reputation and respawns defeated rampaging enemies between rounds.",
    ledgerSummary:
      "At the end of each round, roll 1 mana die for every empty rampaging hex. Both modes override scenario starting Reputation defaults (such as Blitz Conquest's +2).",
    comparisonMatrix: {
      columns: [
        "Rule",
        RAMPAGE_VARIANT_DISPLAY_NAMES[RAMPAGE_VARIANT_RAMPAGE],
        RAMPAGE_VARIANT_DISPLAY_NAMES[RAMPAGE_VARIANT_MORE_RAMPAGE],
      ],
      rows: [
        {
          metric: "Starting Reputation",
          values: ["-2 Reputation", "-4 Reputation"],
        },
        {
          metric: "Respawn trigger",
          values: [
            "50% (Day: Red, Green, Gold; Night: White, Blue, Black)",
            "Always respawns original enemy",
          ],
        },
        {
          metric: "Extra Brown enemy",
          values: [
            "Gold after Day or Black after Night",
            "Any Day trigger (Red, Green, Gold) or Night trigger (White, Blue, Black)",
          ],
        },
      ],
    },
    conflictNotes: ["Overrides scenario starting Reputation defaults such as Blitz Conquest's +2."],
    marchRecall: "Lowers starting Reputation and respawns defeated rampaging enemies at round end.",
  },
  [VARIANT_KEY_AMBUSH]: {
    id: VARIANT_KEY_AMBUSH,
    group: VARIANT_GROUP_COMBAT_THREATS,
    title: VARIANT_LABEL_AMBUSH,
    scopeLabel: "Solo and multiplayer",
    sourceLabel: EXPANSION_DISPLAY_NAMES[EXPANSION_SHADES_OF_TEZLA],
    impactTag: "Harder",
    subtitle: "Rampaging enemies outside the starting tile gain the Ambush ability.",
    ledgerSummary:
      "Every rampaging enemy on non-starting tiles gains Ambush, intercepting heroes who move between adjacent hexes whenever an unobstructed ambush path exists.",
    marchRecall: "Non-starting rampaging enemies gain Ambush and intercept adjacent movement.",
  },
  [VARIANT_KEY_PURSUIT]: {
    id: VARIANT_KEY_PURSUIT,
    group: VARIANT_GROUP_COMBAT_THREATS,
    title: VARIANT_PURSUIT_LABEL,
    scopeLabel: "Solo and multiplayer",
    sourceLabel: EXPANSION_DISPLAY_NAMES[EXPANSION_SHADES_OF_TEZLA],
    impactTag: "Harder",
    subtitle: "Newly revealed rampaging enemies actively pursue whoever revealed their tile.",
    ledgerSummary:
      "Rampaging enemies placed on newly revealed tiles become pursuers targeting the player who revealed that tile. At the end of movement, adjacent pursuers join combat and distant pursuers advance one hex closer, while still counting as rampaging enemies for all players.",
    marchRecall: "Newly revealed rampagers pursue the explorer who uncovered them after movement.",
  },
  [VARIANT_KEY_INTERACTIVE_COMBAT]: {
    id: VARIANT_KEY_INTERACTIVE_COMBAT,
    group: VARIANT_GROUP_COMBAT_THREATS,
    title: VARIANT_INTERACTIVE_COMBAT_LABEL,
    scopeLabel: "Multiplayer (2+ players)",
    impactTag: "Interactive",
    subtitle: "Another player secretly empowers single-enemy fights with a spare mana die.",
    ledgerSummary:
      "In single-enemy, non-cooperative fights (excluding Volkare and Ghostly Attacks), the preceding human player in turn order secretly picks a spare mana die to boost the enemy and raise its Fame by 1.",
    tierComparisonRows: [
      { optionLabel: "White die", summary: "+1 Ranged and Siege Armor, plus +1 Fame." },
      { optionLabel: "Red die", summary: "+1 Attack, plus +1 Fame." },
      { optionLabel: "Blue die", summary: "+1 Attack Armor, plus +1 Fame." },
    ],
    marchRecall: "Preceding human player secretly boosts single-enemy fights with White, Red, or Blue mana for +1 Fame.",
  },
  [VARIANT_KEY_MAGICAL_SEALS]: {
    id: VARIANT_KEY_MAGICAL_SEALS,
    group: VARIANT_GROUP_COMBAT_THREATS,
    title: VARIANT_LABEL_MAGICAL_SEALS,
    scopeLabel: "Competitive multiplayer",
    impactTag: "Catch-up",
    subtitle: "Locks Fame rows behind mana seals until someone pays matching mana to break them.",
    ledgerSummary:
      "Places colored mana seals across the Fame track. No player can gain Fame past the lowest remaining seal (excess Fame is lost) until any player spends matching mana as a free action to discard that seal.",
    tierComparisonRows: [
      {
        optionLabel: formatMagicalSealsLabel(MAGICAL_SEALS_MILD),
        summary: "4 colored seals on Level rows 3, 5, 7, and 9.",
      },
      {
        optionLabel: formatMagicalSealsLabel(MAGICAL_SEALS_HEAVY),
        summary: "1 Gold seal on Level row 2 (any direct mana) plus 8 colored seals on Level rows 3 through 10.",
      },
    ],
    conflictNotes: [
      "Mutually exclusive with Higher-Level Start, Ghostly Attacks, and Envy & Pity.",
    ],
    marchRecall: "Colored mana seals cap Fame progression until broken with matching mana.",
  },
  [VARIANT_KEY_GHOSTLY_ATTACKS]: {
    id: VARIANT_KEY_GHOSTLY_ATTACKS,
    group: VARIANT_GROUP_COMBAT_THREATS,
    title: VARIANT_LABEL_GHOSTLY_ATTACKS,
    scopeLabel: "Competitive multiplayer",
    impactTag: "Catch-up",
    subtitle: "A runaway Fame leader faces spectral ambushes before their next turn.",
    ledgerSummary:
      "Places face-down Brown and Red enemy tokens on the Fame track. When a player levels up far ahead of rivals (2+ levels ahead of all others or 3+ ahead of last place triggers Brown; 3+ or 4+ triggers Red; 4+ or 5+ triggers Both), those tokens reveal at turn end and ambush the leader before their next turn (Ranged and Siege, Block, and Damage phases only).",
    conflictNotes: ["Mutually exclusive with Magical Seals and Envy & Pity."],
    marchRecall: "Runaway Fame leaders trigger spectral Brown and Red ambushes before their next turn.",
  },
  [VARIANT_KEY_ENVY_AND_PITY]: {
    id: VARIANT_KEY_ENVY_AND_PITY,
    group: VARIANT_GROUP_COMBAT_THREATS,
    title: VARIANT_LABEL_ENVY_AND_PITY,
    scopeLabel: "Competitive multiplayer",
    impactTag: "Catch-up",
    subtitle: "Gives the Fame leader a Wound and lets trailing players clear a Wound between rounds.",
    ledgerSummary:
      "At round end, Envy adds 1 Wound to the sole Fame leader's discard pile, and Pity lets the lowest-Fame player(s) remove 1 Wound from their deck before reshuffling.",
    tierComparisonRows: [
      {
        optionLabel: formatEnvyAndPityLabel(ENVY_AND_PITY_NORMAL),
        summary: "Envy applies after Day rounds; Pity applies after Night rounds.",
      },
      {
        optionLabel: formatEnvyAndPityLabel(ENVY_AND_PITY_INTENSE),
        summary: "Both Envy and Pity apply after every round.",
      },
    ],
    conflictNotes: ["Mutually exclusive with Magical Seals and Ghostly Attacks."],
    marchRecall: "Envy gives the sole Fame leader a Wound and Pity lets trailing players clear one between rounds.",
  },

  // =========================================================================
  // Group 2 — Start and deckbuilding
  // =========================================================================
  [VARIANT_KEY_HIGHER_LEVEL_START]: {
    id: VARIANT_KEY_HIGHER_LEVEL_START,
    group: VARIANT_GROUP_START_DECKBUILDING,
    title: VARIANT_LABEL_HIGHER_LEVEL_START,
    scopeLabel: "Solo and multiplayer",
    sourceLabel: EXPANSION_DISPLAY_NAMES[EXPANSION_SHADES_OF_TEZLA],
    impactTag: "Faster start",
    subtitle: "Begin at a higher Level with crystals, Skills, and a personal pre-game draft.",
    ledgerSummary:
      "Start at Level L with 2 hero crystals, all even-level Skill picks, floor((L-1)/2) free Advanced Actions, and L times Influence per level (default 6) to buy from a personal draft of L+2 Advanced Actions (6 Inf), L+1 Units, L Spells (9 Inf, or 7 with a matching crystal), L-1 Artifacts (12 Inf), and Crystals (3 Inf) before Round 1. Leftover Influence converts to bonus Fame.",
    conflictNotes: ["Mutually exclusive with Magical Seals."],
    marchRecall: "Start at a higher Level with hero crystals, Skills, and a pre-game personal draft.",
  },
  [VARIANT_KEY_DRAFT_AT_START]: {
    id: VARIANT_KEY_DRAFT_AT_START,
    group: VARIANT_GROUP_START_DECKBUILDING,
    title: VARIANT_LABEL_DRAFT_AT_START,
    scopeLabel: "Solo and multiplayer",
    impactTag: "Deckbuilding",
    subtitle: "Draft three Advanced Actions before setup and fold one into your deck each Day.",
    ledgerSummary:
      "Before map tiles, Source dice, and offers are revealed, each player draws 4 Advanced Actions and completes a 3-round pick-and-pass draft (setting 3 cards aside secretly). At the end of each Day round, insert 1 drafted card into your deed deck before reshuffling.",
    balanceHint: "Heroes scale faster with Drafting at the Start. Consider raising City level.",
    marchRecall: "Draft 3 Advanced Actions before setup and add 1 to your deck at the end of each Day.",
  },
  [VARIANT_KEY_ACTION_UPGRADES]: {
    id: VARIANT_KEY_ACTION_UPGRADES,
    group: VARIANT_GROUP_START_DECKBUILDING,
    title: VARIANT_LABEL_ACTION_UPGRADES,
    scopeLabel: "Solo and multiplayer",
    impactTag: "Deckbuilding",
    subtitle: "Swap an Action card for a new Advanced Action at the end of each Night.",
    ledgerSummary:
      "At the end of every non-final Night round, reveal players + 1 Advanced Actions. Ranked from weakest to strongest (Knowledge, Loot, and Leader scores plus 3 per level above the lowest player), each player may permanently remove a compatible Basic or Advanced Action from their deck to take a displayed Advanced Action.",
    balanceHint: "Heroes strengthen faster with Action Upgrades. Consider raising City level.",
    marchRecall: "Swap a Basic or Advanced Action for a drafted Advanced Action at the end of each non-final Night.",
  },
  [VARIANT_KEY_AUCTION_HEROES]: {
    id: VARIANT_KEY_AUCTION_HEROES,
    group: VARIANT_GROUP_START_DECKBUILDING,
    title: VARIANT_LABEL_AUCTION_HEROES,
    scopeLabel: "Multiplayer (2+ players)",
    impactTag: "Competitive",
    subtitle: "Skip hero picking and bid starting Fame for heroes after launch.",
    ledgerSummary:
      "Skips the Party hero-picking step. After launch, players take turns nominating available heroes and bidding starting Fame (incurring negative starting Fame to win contested picks). Round 1 Tactics order runs in reverse of hero nomination order.",
    marchRecall: "Players nominate and bid starting Fame for heroes after launch; Round 1 Tactics run in reverse order.",
  },
  [VARIANT_KEY_CONTROL_OVER_OFFERS]: {
    id: VARIANT_KEY_CONTROL_OVER_OFFERS,
    group: VARIANT_GROUP_START_DECKBUILDING,
    title: VARIANT_LABEL_CONTROL_OVER_OFFERS,
    scopeLabel: "Solo only",
    sourceLabel: EXPANSION_DISPLAY_NAMES[EXPANSION_LOST_LEGION],
    impactTag: "Solo",
    subtitle: "Remove the middle Spell or Advanced Action from the offers between rounds.",
    ledgerSummary:
      "At the end of each round in solo play, you may discard the middle card of the Spell offer, the Advanced Action offer, or both before replenishing, keeping the market from stalling.",
    marchRecall: "Discard the middle Spell or Advanced Action from the offers at round end before replenishing.",
  },

  // =========================================================================
  // Group 3 — Map and cities
  // =========================================================================
  [VARIANT_KEY_CITY_LEVEL]: {
    id: VARIANT_KEY_CITY_LEVEL,
    group: VARIANT_GROUP_MAP_CITIES,
    title: "City level",
    scopeLabel: "Assaultable-city scenarios",
    impactTag: "Difficulty",
    subtitle: "Overrides the garrison strength of every city on the map.",
    ledgerSummary:
      "Sets all assaultable cities to a custom level from 1 to 11 instead of the scenario default. Higher city levels add more and tougher defenders to city garrisons; high levels pair well with cooperative assaults or deckbuilding variants.",
    marchRecall: "Overrides every assaultable city garrison to the chosen level.",
  },
  [VARIANT_KEY_MEGAPOLIS]: {
    id: VARIANT_KEY_MEGAPOLIS,
    group: VARIANT_GROUP_MAP_CITIES,
    title: VARIANT_LABEL_MEGAPOLIS,
    scopeLabel: "1 to 3 city assault scenarios",
    impactTag: "Harder",
    subtitle: "Combines two city colors into a towering two-hex Double City.",
    ledgerSummary:
      "Replaces one city (or both cities in eligible 2-city scenarios) with a two-hex Megapolis whose combined level L splits across two city colors (ceil(L/2) and floor(L/2)). Defenders enjoy both cities' combat bonuses, and conquering it unlocks both cities' commerce services.",
    conflictNotes: ["Unavailable while Volkare's Camp replaces a city."],
    marchRecall: "Replaces cities with two-hex Double Cities sharing both colors' combat bonuses and commerce.",
  },
  [VARIANT_KEY_VOLKARE_CAMP]: {
    id: VARIANT_KEY_VOLKARE_CAMP,
    group: VARIANT_GROUP_MAP_CITIES,
    title: VARIANT_VOLKARE_CAMP_LABEL,
    scopeLabel: "Conquest scenarios",
    sourceLabel: EXPANSION_DISPLAY_NAMES[EXPANSION_LOST_LEGION],
    impactTag: "Harder",
    subtitle: "Replaces a city tile with General Volkare's fortified Camp.",
    ledgerSummary:
      "Introduces Volkare's Camp into the city pool. Conquering the camp unlocks Keep and Village unit recruiting, adding Regular Units to the offer for 1 Influence, and hunting stragglers at or adjacent to the camp.",
    tierComparisonRows: [
      {
        optionLabel: "Guaranteed",
        summary: "Always replaces one city tile in the core deck.",
      },
      {
        optionLabel: "Final Challenge",
        summary: "Always placed as the last city tile revealed.",
      },
      {
        optionLabel: "Random",
        summary: "Shuffled into the city pool so it may or may not appear.",
      },
    ],
    conflictNotes: ["Unavailable with Megapolis."],
    marchRecall: "Adds General Volkare's fortified Camp to the city deck, unlocking camp recruitment and straggler hunts.",
  },
  [VARIANT_KEY_RANDOM_CITIES]: {
    id: VARIANT_KEY_RANDOM_CITIES,
    group: VARIANT_GROUP_MAP_CITIES,
    title: VARIANT_LABEL_RANDOM_CITIES,
    scopeLabel: "Standard city scenarios",
    impactTag: "Variety",
    subtitle: "Draws each city's color at random when its tile is revealed.",
    ledgerSummary:
      "Ignores the printed color on city tiles and instead draws each revealed city's color from a shuffled pool of city colors.",
    marchRecall: "Draws each revealed city's color randomly from the shuffled city pool.",
  },
  [VARIANT_KEY_RANDOM_TILE_ORIENTATION]: {
    id: VARIANT_KEY_RANDOM_TILE_ORIENTATION,
    group: VARIANT_GROUP_MAP_CITIES,
    title: VARIANT_LABEL_RANDOM_TILE_ORIENTATION,
    scopeLabel: "Solo and multiplayer",
    impactTag: "Variety",
    subtitle: "Rotates every newly revealed map tile to a random 60 degree facing.",
    ledgerSummary:
      "Rolls a uniform random rotation (0 to 300 degrees in 60 degree steps) whenever a tile is placed during setup or exploration, creating fresh terrain chokepoints and site positions.",
    marchRecall: "Rotates every newly revealed map tile to a random 60 degree orientation.",
  },
  [VARIANT_KEY_CUSTOM_MAP]: {
    id: VARIANT_KEY_CUSTOM_MAP,
    group: VARIANT_GROUP_MAP_CITIES,
    title: "Map & Tiles",
    scopeLabel: "Custom map scenarios",
    impactTag: "Map",
    subtitle: "Customizes the map silhouette and Countryside, Core, and City deck sizes.",
    ledgerSummary:
      "Overrides the scenario's map geometry and tile counts while updating the live map preview. Scenarios that already use all available tiles allow changing map shape only.",
    marchRecall: "Overrides the scenario's map shape or tile deck counts.",
  },

  // =========================================================================
  // Group 4 — Pacing and table rules
  // =========================================================================
  [VARIANT_KEY_DAY_NIGHT]: {
    id: VARIANT_KEY_DAY_NIGHT,
    group: VARIANT_GROUP_PACING_TABLE,
    title: "Day and Night",
    scopeLabel: "All scenarios (non-drill)",
    impactTag: "Pacing",
    subtitle: "Changes the order of Day and Night rounds across the game.",
    ledgerSummary:
      "Controls time-of-day rules, Tactics decks, terrain movement costs, and Gold or Black mana availability across every round.",
    tierComparisonRows: [
      { optionLabel: "Standard", summary: "Alternates Day and Night each round." },
      { optionLabel: "All Day", summary: "Every round uses Day rules and Day Tactics." },
      { optionLabel: "All Night", summary: "Every round uses Night rules and Night Tactics." },
      {
        optionLabel: "Night Arrival",
        summary: "Starts on Night, then alternates Night and Day. Optional toggle rerolls starting Gold and Black dice on Round 1.",
      },
      {
        optionLabel: "Darkness is Coming",
        summary: "Starts on Day; after each Day round, roll 2 mana dice and any Black die triggers Eternal Night.",
      },
      {
        optionLabel: "Custom",
        summary: "Build a repeating Day and Night sequence with live round preview pips.",
      },
    ],
    marchRecall: "Changes the scenario's Day and Night round schedule.",
  },
  [VARIANT_KEY_FRIENDLY_MANA]: {
    id: VARIANT_KEY_FRIENDLY_MANA,
    group: VARIANT_GROUP_PACING_TABLE,
    title: VARIANT_LABEL_FRIENDLY_MANA,
    scopeLabel: "Solo and multiplayer",
    impactTag: "Table feel",
    subtitle: "Protects Gold dice in the Source while matching basic colors remain.",
    ledgerSummary:
      "During Day, you cannot spend a Gold die for a basic color while an unused, undepleted die of that exact basic color sits in the Source, and you cannot reroll or reset a Gold die while any non-gold die remains in the Source.",
    marchRecall: "Gold Source dice cannot substitute for available basic colors or be rerolled while non-gold dice remain.",
  },
  [VARIANT_KEY_NO_INTERACTIVE_SPELLS]: {
    id: VARIANT_KEY_NO_INTERACTIVE_SPELLS,
    group: VARIANT_GROUP_PACING_TABLE,
    title: VARIANT_LABEL_NO_INTERACTIVE_SPELLS,
    scopeLabel: "Multiplayer (2+ players)",
    impactTag: "Friendly",
    subtitle: "Removes take-that competitive spells from the Spell deck.",
    ledgerSummary:
      "Strips directly competitive spells that hinder rival Mage Knights out of the Spell deck during setup.",
    marchRecall: "Removes rival-hindering competitive spells from the Spell deck.",
  },
  [VARIANT_KEY_NO_INTERACTIVE_SKILLS]: {
    id: VARIANT_KEY_NO_INTERACTIVE_SKILLS,
    group: VARIANT_GROUP_PACING_TABLE,
    title: VARIANT_LABEL_NO_INTERACTIVE_SKILLS,
    scopeLabel: "Multiplayer (2+ players)",
    impactTag: "Friendly",
    subtitle: "Removes player-targeting interactive skills from heroes' pools.",
    ledgerSummary:
      "Excludes interactive PvP skills from every hero's skill pool during setup.",
    marchRecall: "Excludes interactive player-targeting skills from hero skill pools.",
  },
  [VARIANT_KEY_NO_PVP_COMBAT]: {
    id: VARIANT_KEY_NO_PVP_COMBAT,
    group: VARIANT_GROUP_PACING_TABLE,
    title: VARIANT_LABEL_NO_PVP_COMBAT,
    scopeLabel: "Multiplayer (2+ players)",
    impactTag: "Friendly",
    subtitle: "Disables hero-versus-hero combat on contested hexes.",
    ledgerSummary:
      "Turns off player-versus-player combat so Mage Knights cannot attack one another on the map.",
    marchRecall: "Disables hero-versus-hero combat on the map.",
  },
};

export function getVariantCatalogEntry(key: VariantCatalogKey): VariantCatalogEntry {
  return VARIANT_CATALOG[key];
}

export function getRampageMarchRecall(variant: RampageVariant): string {
  switch (variant) {
    case RAMPAGE_VARIANT_RAMPAGE:
      return "Start at -2 Reputation; cleared rampagers have a 50% chance to respawn each round, plus a Brown enemy on Gold or Black.";
    case RAMPAGE_VARIANT_MORE_RAMPAGE:
      return "Start at -4 Reputation; cleared rampagers always respawn each round, plus a Brown enemy on Day or Night trigger colors.";
    case RAMPAGE_VARIANT_NONE:
      return VARIANT_CATALOG[VARIANT_KEY_RAMPAGE].marchRecall;
  }
}

export function getMagicalSealsMarchRecall(variant: MagicalSealsVariant): string {
  return variant === MAGICAL_SEALS_HEAVY
    ? "1 Gold seal on Level 2 plus 8 colored seals on Levels 3 through 10 cap Fame until broken with matching mana."
    : "4 colored seals on Level rows 3, 5, 7, and 9 cap Fame until broken with matching mana.";
}

export function getEnvyAndPityMarchRecall(variant: EnvyAndPityVariant): string {
  return variant === ENVY_AND_PITY_INTENSE
    ? "After every round, the sole Fame leader takes 1 Wound and trailing players may remove 1 Wound."
    : "Sole Fame leader takes 1 Wound after Day rounds; trailing players may remove 1 Wound after Night rounds.";
}

export function getVolkareCampMarchRecall(mode: VolkareCampVariantMode): string {
  switch (mode) {
    case VOLKARE_CAMP_TILE_GUARANTEED:
      return "Always replaces one city tile with Volkare's Camp, unlocking camp recruitment and straggler hunts.";
    case VOLKARE_CAMP_TILE_FINAL_CHALLENGE:
      return "Places Volkare's Camp as the final city tile revealed, unlocking camp recruitment and straggler hunts.";
    case VOLKARE_CAMP_TILE_RANDOM:
      return "Shuffles Volkare's Camp into the city pool so it may replace a city tile.";
    case VOLKARE_CAMP_TILE_EXCLUDED:
      return VARIANT_CATALOG[VARIANT_KEY_VOLKARE_CAMP].marchRecall;
  }
}

export function getHigherLevelMarchRecall(
  startingLevel: number,
  influencePerLevel: number = DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL
): string {
  const totalInfluence = startingLevel * influencePerLevel;
  return `Start at Level ${startingLevel} with 2 crystals, even-level Skills, and ${totalInfluence} Influence for a pre-game draft.`;
}

export function getMegapolisMarchRecall(megapolis: MegapolisConfig): string {
  const splitHigh = Math.ceil(megapolis.level / 2);
  const splitLow = Math.floor(megapolis.level / 2);
  const countWord = megapolis.count === 2 ? "Two cities become" : "One city becomes a";
  return `${countWord} two-hex Double City (split ${splitHigh} and ${splitLow}) with both colors' combat bonuses and commerce.`;
}

export function formatVolkareDifficultyLabel(level: VolkareCombatLevel | VolkareRaceLevel): string {
  return level.charAt(0).toUpperCase() + level.slice(1);
}
