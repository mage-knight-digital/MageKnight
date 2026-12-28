/**
 * Shared site UI metadata for tooltips and panels.
 *
 * This keeps site text consistent across client components and avoids
 * duplicating hardcoded strings in multiple places.
 */

import type { TimeOfDay } from "./stateConstants.js";
import { TIME_OF_DAY_NIGHT } from "./stateConstants.js";

export interface SiteInfoContext {
  siteType: string;
  isConquered: boolean;
  readonly requiresLiberation?: boolean;
  readonly isSealed?: boolean;
  readonly isDestroyed?: boolean;
  isBurned?: boolean;
  timeOfDay?: TimeOfDay;
  hasUnrevealedEnemies?: boolean;
  /** Whether enemy tokens are currently guarding this hex */
  hasEnemies?: boolean;
  /** For mines: the color of crystal this mine produces */
  mineColor?: "white" | "green" | "red" | "blue";
  /** For cities: the color of this city */
  cityColor?: "white" | "green" | "red" | "blue";
  /** For Megapolis cities: the partner city's color */
  partnerCityColor?: "white" | "green" | "red" | "blue";
  /** For cities: the effective level (1-24 combined for Megapolis) of this city */
  cityLevel?: number;
  /** True in Conquer and Hold scenarios (ownable Mage Towers, cross-recruit, 0 rep loss, VP) */
  isConquerAndHold?: boolean;
  /** True once the starting Portal has closed at the end of Day 1 (One to Return) */
  portalClosed?: boolean;
}

export interface SiteTooltipInfo {
  name: string;
  fight?: string;
  reward?: string;
  interaction?: string;
  special?: string[];
}

export interface SitePanelInfo {
  fight?: string;
  reward?: string;
  services?: string[];
  special?: string[];
  isFortified?: boolean;
  sections?: SitePanelSection[];
}

export interface SitePanelSection {
  title: string;
  body: string[];
}

interface SiteUiDefinition {
  /** Static name or function for dynamic names (e.g., "Blue Mine") */
  name: string | ((context: SiteInfoContext) => string);
  tooltip: (context: SiteInfoContext) => Omit<SiteTooltipInfo, "name">;
  panel: (context: SiteInfoContext) => SitePanelInfo;
}

function getEnemyRevealNote(context: SiteInfoContext): string {
  return context.hasUnrevealedEnemies && context.timeOfDay === TIME_OF_DAY_NIGHT
    ? " (revealed on assault)"
    : "";
}

const CITY_COMBAT_BONUS: Record<"white" | "green" | "red" | "blue", string> = {
  blue: "Blue: +2 Fire/Ice, +1 ColdFire Attack",
  green: "Green: Physical attacks gain Poison",
  red: "Red: Physical attacks gain Brutal",
  white: "White: +1 Armor",
};

const CITY_SERVICE_LABEL: Record<"white" | "green" | "red" | "blue", string> = {
  blue: "Blue: Buy Spells (7 Inf + mana)",
  green: "Green: Buy Advanced Actions (6 Inf)",
  red: "Red: Buy Artifacts (12 Inf)",
  white: "White: Recruit any unit / Add Elite (2 Inf)",
};

function getCityGarrisonFightLabel(context: SiteInfoContext): string {
  const prefix = context.cityLevel != null ? `Level ${context.cityLevel} ` : "";
  const label = context.partnerCityColor ? "Megapolis garrison" : "City garrison";
  return `${prefix}${label}${getEnemyRevealNote(context)}`;
}

function getCityDualBonuses(context: SiteInfoContext): string[] {
  if (!context.partnerCityColor) return [];
  const primary = context.cityColor ?? "blue";
  return [CITY_COMBAT_BONUS[primary], CITY_COMBAT_BONUS[context.partnerCityColor]];
}

function getCityDualServices(context: SiteInfoContext): string[] {
  if (!context.partnerCityColor) return [];
  const primary = context.cityColor ?? "blue";
  return [CITY_SERVICE_LABEL[primary], CITY_SERVICE_LABEL[context.partnerCityColor]];
}

function getDestroyedCityInfo({ isConquered, hasUnrevealedEnemies }: SiteInfoContext) {
  const special = ["2 Move to enter · One hero per space"];
  if (isConquered) return { special };
  if (hasUnrevealedEnemies) special.push("Reveal the guard when adjacent, day or night");
  return {
    fight: "Fight one red Draconum on entry. The city provides no fortification.",
    reward: "1 relic piece",
    special,
  };
}

function capitalize(s: string): string {
  return s.charAt(0).toUpperCase() + s.slice(1);
}

function getFortifiedRevealBody(context: SiteInfoContext): string[] | null {
  if (!context.hasUnrevealedEnemies) return null;
  if (context.timeOfDay === TIME_OF_DAY_NIGHT) {
    return [
      "Defenders are unrevealed at night and will be revealed on assault.",
    ];
  }
  return [
    "Defenders are revealed during the day if a hero is adjacent.",
  ];
}

export const SITE_VOLKARES_CAMP = "volkares_camp" as const;
export const SITE_PORTAL = "portal" as const;
export const SITE_MAGICAL_GLADE = "magical_glade" as const;
export const SITE_HIDDEN_VALLEY = "hidden_valley" as const;
export const SITE_NECROPOLIS = "necropolis" as const;
export const SITE_GRAVEYARD = "graveyard" as const;

export function getSiteStatus(
  site: Pick<SiteInfoContext, "isConquered" | "requiresLiberation" | "isSealed" | "isDestroyed">
): string | null {
  if (site.isDestroyed) return site.isConquered ? "Relic claimed" : "Guarded";
  if (site.requiresLiberation) {
    if (!site.isConquered) return "Unliberated";
    if (site.isSealed === false) return "Liberated (Unsealed)";
    if (site.isSealed === true) return "Sealed";
    return "Liberated";
  }
  return site.isConquered ? "Conquered" : null;
}

function getLockedLocationInfo({ siteType, requiresLiberation, isConquered, isSealed }: SiteInfoContext) {
  if (!requiresLiberation || isConquered) return null;
  const darkMagic = siteType === SITE_GRAVEYARD || siteType === SITE_NECROPOLIS;
  if (!darkMagic && siteType !== SITE_MAGICAL_GLADE && siteType !== SITE_HIDDEN_VALLEY) return null;

  const isSealableGraveyard = siteType === SITE_GRAVEYARD && isSealed !== undefined;
  const special = ["Location effects locked until liberated"];
  if (darkMagic) special.push("Night rules apply");
  if (siteType === SITE_HIDDEN_VALLEY || siteType === SITE_NECROPOLIS) special.push("Move cost: 2");
  if (siteType === SITE_GRAVEYARD) special.push("Move cost: Underlying terrain");
  if (isSealableGraveyard) special.push("Seal after liberating: pay 1 mana (non-action)");
  return {
    fight: "Guarding faction enemies",
    reward: isSealableGraveyard
      ? "Progressive scenario reward (0 Rep, no immediate Shield)"
      : darkMagic
        ? "Spell + 1 Reputation"
        : "Artifact + 1 Reputation",
    special,
  };
}

const SITE_UI: Record<string, SiteUiDefinition> = {
  [SITE_PORTAL]: {
    name: (context) => (context.portalClosed ? "Closed Portal" : "Portal"),
    tooltip: (context) =>
      context.portalClosed
        ? {
            special: [
              "Closed — acts as an empty Plains space",
              "Only one hero may occupy this space",
              "Stand here at final round end to win",
            ],
          }
        : {
            special: [
              "Open starting Portal — heroes may share this space",
              "In One to Return, closes at Round 1 end (occupants eliminated)",
            ],
          },
    panel: (context) =>
      context.portalClosed
        ? {
            sections: [
              {
                title: "Closed Portal",
                body: [
                  "The Portal closed at the end of Round 1 and now behaves as an empty Plains space.",
                  "Only one hero may stand here at a time.",
                  "In One to Return, the hero standing on the Portal when the final round ends wins.",
                ],
              },
            ],
          }
        : {
            sections: [
              {
                title: "Open Portal",
                body: [
                  "Heroes begin the adventure on this space and may share it while the Portal is open.",
                  "In One to Return, the Portal closes at the end of Round 1 and eliminates any hero still standing on it.",
                ],
              },
            ],
          },
  },
  [SITE_VOLKARES_CAMP]: {
    name: "Volkare's Camp",
    tooltip: (context) => {
      if (context?.isDestroyed) return getDestroyedCityInfo(context);
      return context.isConquered
        ? { interaction: "Recruit Keep/Village units (camp & adjacent)", special: ["Camp benefits apply at camp and adjacent spaces"] }
        : { special: ["Volkare's base camp (Plains)", "Scenario rules govern camp & assault mechanics"] };
    },
    panel: (context) => {
      if (context?.isDestroyed) return { ...getDestroyedCityInfo(context), isFortified: false };
      return context.isConquered
        ? { isFortified: false, services: ["Recruit Keep/Village units (camp & adjacent)"], special: ["Camp benefits apply at camp and adjacent spaces"] }
        : { isFortified: false, special: ["Volkare's base camp (Plains)", "Scenario rules govern camp & assault mechanics"] };
    },
  },
  [SITE_HIDDEN_VALLEY]: {
    name: "Hidden Valley",
    tooltip: () => ({
      interaction: "Start: Gold/black mana. End: Discard wound",
      special: ["Move cost: 2"],
    }),
    panel: () => ({
      isFortified: false,
      services: [
        "Start of turn: Gain gold mana (day) or black mana (night)",
        "End of turn: Discard 1 Wound from hand or discard pile",
      ],
      special: ["Move cost: 2 (fixed, ignores underlying terrain)"],
      sections: [
        {
          title: "Imbued With Magic",
          body: [
            "Start your turn here: gain gold mana by day or black mana by night.",
          ],
        },
        {
          title: "Healing Essence",
          body: [
            "End your turn here to discard one Wound from hand or discard pile.",
            "This is not healing and cannot be combined with healing effects.",
          ],
        },
        {
          title: "Movement",
          body: [
            "The move cost of the Hidden Valley space is 2, regardless of the underlying terrain.",
          ],
        },
      ],
    }),
  },
  [SITE_NECROPOLIS]: {
    name: "Necropolis",
    tooltip: () => ({
      interaction: "Night rules by day; Black mana by night",
      special: ["Move cost: 2"],
    }),
    panel: () => ({
      isFortified: false,
      services: [
        "Day: Night rules apply while here",
        "Night: Start turn here to gain 1 Black mana token",
      ],
      special: ["Move cost: 2 (overrides underlying terrain)"],
      sections: [
        {
          title: "Imbued With Dark Magic",
          body: [
            "During the day, night rules apply while in a Necropolis.",
            "At night, if you start your turn there, gain a Black mana token.",
          ],
        },
        {
          title: "Movement",
          body: ["The move cost of the Necropolis space is 2."],
        },
      ],
    }),
  },
  [SITE_GRAVEYARD]: {
    name: "Graveyard",
    tooltip: (context) => {
      const special = ["Night turn start: +1 Black mana token", "Move cost: Underlying terrain"];
      if (context.isConquered && context.isSealed === false) {
        special.push("Seal: Pay 1 mana (non-action, alone on space) for +1 Rep & Shield");
      }
      return {
        interaction: "Day: Night rules apply here",
        special,
      };
    },
    panel: (context) => {
      const special = [
        "Day: Night mana rules apply here",
        "Night turn start: +1 Black mana token",
        "Move cost: Underlying terrain",
      ];
      const sections = [
        {
          title: "Imbued With Dark Magic",
          body: [
            "During the Day, night rules apply while on this space.",
            "At Night, if you start your turn here, gain 1 Black mana token.",
          ],
        },
        {
          title: "Movement",
          body: [
            "Move cost equals the underlying terrain, unaffected by night-rules-during-day.",
          ],
        },
      ];
      if (context.isConquered && context.isSealed === false) {
        special.push("Unsealed: Pay 1 mana (non-action, alone on space) to seal");
        sections.push({
          title: "Sealing",
          body: [
            "While alone on a liberated Graveyard, pay 1 mana (not an action) to seal it, place your Shield token, and gain +1 Reputation.",
          ],
        });
      }
      return {
        isFortified: false,
        special,
        sections,
      };
    },
  },
  keep: {
    name: "Keep",
    tooltip: (context) => {
      if (context.isConquered) {
        return context.isConquerAndHold
          ? {
              interaction: "Recruit Keep & Village units",
              special: ["3 VP", "+1 Hand limit (end turn here)"],
            }
          : {
              interaction: "Recruit units",
              special: ["+1 Hand limit (end turn here)"],
            };
      }
      const revealNote = getEnemyRevealNote(context);
      return context.isConquerAndHold
        ? {
            fight: `1 Grey enemy${revealNote}`,
            special: ["Fortified (Siege required)", "3 VP · No Reputation loss"],
          }
        : {
            fight: `1 Grey enemy${revealNote}`,
            special: ["Fortified (Siege required)", "Assault: −1 Reputation"],
          };
    },
    panel: (context) => {
      if (context.isConquered) {
        return context.isConquerAndHold
          ? {
              services: ["Recruit Keep & Village units"],
              special: ["3 Victory Points", "+1 Hand limit when ending turn here"],
              sections: [
                {
                  title: "Services",
                  body: [
                    "Recruit units with the keep or village icon.",
                    "End your turn on or adjacent to a keep you own to increase hand limit by 1.",
                    "Worth 3 Victory Points at the end of the game.",
                  ],
                },
              ],
            }
          : {
              services: ["Recruit units"],
              special: ["+1 Hand limit when ending turn here"],
              sections: [
                {
                  title: "Services",
                  body: [
                    "Recruit units with the keep icon.",
                    "End your turn on or adjacent to a keep you own to increase hand limit by 1.",
                  ],
                },
              ],
            };
      }
      const revealNote = getEnemyRevealNote(context);
      return {
        fight: `1 Grey enemy${revealNote}`,
        isFortified: true,
        sections: (() => {
          const revealBody = getFortifiedRevealBody(context);
          return [
            ...(revealBody
              ? [{
                  title: "Reveal",
                  body: revealBody,
                }]
              : []),
            {
              title: "Assault",
              body: context.isConquerAndHold
                ? [
                    "No Reputation loss for assaulting keeps in Conquer and Hold.",
                    "If you defeat the defenders, mark the keep with your Shield (worth 3 VP).",
                  ]
                : [
                    "Assaulting costs −1 Reputation.",
                    "If you defeat the defenders, mark the keep with your Shield.",
                  ],
            },
          ];
        })(),
      };
    },
  },
  mage_tower: {
    name: "Mage Tower",
    tooltip: (context) => {
      if (context.isConquered) {
        return context.isConquerAndHold
          ? {
              interaction: "Buy Spells (7 Inf + mana) · Recruit Tower & Monastery units",
              special: ["2 VP", "Start turn near: +1 Gold/Black per owned tower"],
            }
          : {
              interaction: "Buy Spells: 7 Influence + mana matching spell",
            };
      }
      const revealNote = getEnemyRevealNote(context);
      return context.isConquerAndHold
        ? {
            fight: `1 Violet enemy${revealNote}`,
            special: ["Fortified (Siege required)", "2 VP · No Spell reward · No Reputation loss"],
          }
        : {
            fight: `1 Violet enemy${revealNote}`,
            reward: "1 Spell",
            special: ["Fortified (Siege required)", "Assault: −1 Reputation"],
          };
    },
    panel: (context) => {
      if (context.isConquered) {
        return context.isConquerAndHold
          ? {
              services: [
                "Buy Spells: 7 Influence + mana matching spell color",
                "Recruit Mage Tower & Monastery units",
              ],
              special: [
                "2 Victory Points",
                "Start turn on/adjacent: +1 Gold (Day) / Black (Night) per owned Mage Tower",
              ],
              sections: [
                {
                  title: "Services",
                  body: [
                    "Buy spells for 7 Influence + mana matching the spell color.",
                    "Recruit units with the mage tower or monastery icon.",
                    "Start your turn on or adjacent to your mage tower to gain 1 Gold (Day) or Black (Night) mana per mage tower you own.",
                    "Worth 2 Victory Points at the end of the game.",
                  ],
                },
              ],
            }
          : {
              services: ["Buy Spells: 7 Influence + mana matching spell color"],
              sections: [
                {
                  title: "Services",
                  body: [
                    "Buy spells for 7 Influence + mana matching the spell color.",
                    "Recruit units with the mage tower icon.",
                  ],
                },
              ],
            };
      }
      const revealNote = getEnemyRevealNote(context);
      return {
        fight: `1 Violet enemy${revealNote}`,
        ...(context.isConquerAndHold ? {} : { reward: "1 Spell" }),
        isFortified: true,
        sections: (() => {
          const revealBody = getFortifiedRevealBody(context);
          return [
            ...(revealBody
              ? [{
                  title: "Reveal",
                  body: revealBody,
                }]
              : []),
            {
              title: "Assault",
              body: context.isConquerAndHold
                ? [
                    "No Reputation loss and no Spell reward on conquest in Conquer and Hold.",
                    "If you defeat it, mark the tower with your Shield (worth 2 VP).",
                  ]
                : [
                    "Assaulting costs −1 Reputation.",
                    "If you defeat it, mark the tower with your Shield and claim the reward.",
                  ],
            },
          ];
        })(),
      };
    },
  },
  tomb: {
    name: "Tomb",
    tooltip: (context) => ({
      fight: "1 Red Draconum",
      reward: context.isConquered ? "Fame only" : "Spell + Artifact",
      special: ["Night rules", "No units"],
    }),
    panel: (context) => ({
      fight: "1 Red Draconum",
      reward: context.isConquered ? "Fame only" : "Spell + Artifact",
      sections: [
        {
          title: context.isConquered ? "Re-enter" : "Enter",
          body: [
            "Enter as your action to draw and fight a red Draconum.",
            ...(context.isConquered
              ? ["You may enter again, but rewards are Fame only."]
              : ["If you defeat it, mark the tomb with your Shield."]),
          ],
        },
        {
          title: "Restrictions",
          body: [
            "Night rules apply for this combat.",
            "Units cannot be used.",
          ],
        },
        {
          title: "After Combat",
          body: [
            "The enemy token is discarded after combat.",
          ],
        },
      ],
    }),
  },
  ancient_ruins: {
    name: "Ancient Ruins",
    tooltip: () => ({
      fight: "Yellow token: Altar or Enemies",
      reward: "Varies by token",
      special: ["Altar: Pay 3 mana for 7 Fame"],
    }),
    panel: (context) => {
      const revealSection = !context.isConquered
        ? {
            title: "Reveal",
            body: context.timeOfDay === TIME_OF_DAY_NIGHT
              ? [
                  "The ruins token is face down at night and reveals on entry or at the start of the next day.",
                ]
              : [
                  "The ruins token is face up during the day.",
                ],
          }
        : null;
      return {
        fight: "Draw yellow token: Altar or Enemies",
        reward: "Varies by token",
        sections: [
          ...(revealSection ? [revealSection] : []),
          {
            title: "Ancient Altar",
            body: [
              "If the token shows three mana of one color, you may pay 3 mana of that color.",
              "If you do, gain 7 Fame, discard the token, and mark the site with a Shield.",
              "If you cannot or do not pay, nothing happens.",
            ],
          },
          {
            title: "Enemies With Treasure",
            body: [
              "If the token shows enemies, draw and fight the depicted enemies.",
              "Undefeated enemies remain on the space; defeated enemies are not replaced.",
              "Whoever defeats the last enemy discards the token, marks the site with a Shield, and claims the depicted reward at end of turn.",
            ],
          },
          {
            title: "Rewards",
            body: [
              "Artifact, Spell, Advanced Action, four crystals (one of each basic color), or a free Unit from the offer.",
            ],
          },
          {
            title: "Notes",
            body: [
              "Orcs and Draconum defeated in ruins do not grant Reputation.",
            ],
          },
        ],
      };
    },
  },
  [SITE_MAGICAL_GLADE]: {
    name: "Magical Glade",
    tooltip: () => ({
      interaction: "Start: Gold/black mana. End: Discard wound",
    }),
    panel: () => ({
      services: [
        "Start of turn: Gain gold mana (day) or black mana (night)",
        "End of turn: Discard 1 Wound from hand or discard pile",
      ],
      sections: [
        {
          title: "Imbued With Magic",
          body: [
            "Start your turn here: gain gold mana by day or black mana by night.",
          ],
        },
        {
          title: "Healing Essence",
          body: [
            "End your turn here to discard one Wound from hand or discard pile.",
            "This is not healing and cannot be combined with healing effects.",
          ],
        },
      ],
    }),
  },
  mine: {
    name: (context) => `${capitalize(context.mineColor || "white")} Mine`,
    tooltip: (context) => {
      const color = context.mineColor || "white";
      if (!context.isConquered && context.hasEnemies) {
        return {
          fight: `Mine guardians${context.hasUnrevealedEnemies ? " (one hidden)" : ""}`,
          reward: "+1/+2 Rep & Crystal production",
          interaction: "Enter to liberate (Night rules, Units allowed)",
        };
      }
      if (context.isConquered) {
        return {
          interaction: `End turn: Gain ${color} crystal`,
          special: ["Start of Day/Night: Owner gains crystal"],
        };
      }
      return {
        interaction: `End turn: Gain ${color} crystal`,
      };
    },
    panel: (context) => {
      const color = context.mineColor || "white";
      if (!context.isConquered && context.hasEnemies) {
        return {
          fight: `Mine guardians${context.hasUnrevealedEnemies ? " (one hidden)" : ""}`,
          reward: "+1 Reputation (+2 Core) & Crystal production",
          services: ["Enter to liberate (Night rules, Units allowed)"],
          special: [
            "Night mana rules (no gold, black available)",
            "Units allowed",
            "Undefeated enemies stay",
          ],
          sections: [
            {
              title: "Occupied Mine",
              body: [
                "Enter as your action to fight the guardians using Night mana rules (Units allowed).",
                "Surviving guardians stay on the space if you do not defeat them all.",
              ],
            },
            {
              title: "Crystal Production",
              body: [
                `Once liberated, end your turn here to gain one ${color} mana crystal, plus one at the start of each Day and Night.`,
              ],
            },
          ],
        };
      }
      if (context.isConquered) {
        return {
          services: [`End turn here to gain a ${color} crystal`],
          sections: [
            {
              title: "Liberated Mine",
              body: [
                `End your turn on this mine to gain one ${color} mana crystal to your inventory.`,
                `At the start of each Day and Night, the liberator gains one ${color} crystal from anywhere on the map.`,
              ],
            },
          ],
        };
      }
      return {
        services: [`End turn here to gain a ${color} crystal`],
        sections: [
          {
            title: "Crystal Production",
            body: [
              `End your turn on this mine to gain one ${color} mana crystal to your inventory.`,
              "Crystals are permanent mana storage (max 3 per color).",
            ],
          },
        ],
      };
    },
  },
  village: {
    name: "Village",
    tooltip: () => ({
      interaction: "Recruit units, Heal (3 Inf = 1 HP)",
      special: ["Plunder: Draw 2 cards, −1 Rep"],
    }),
    panel: () => ({
      services: [
        "Recruit units with village icon",
        "Heal: 3 Influence = 1 Healing",
      ],
      sections: [
        {
          title: "Recruiting",
          body: [
            "Units with the village icon can be recruited here.",
            "Pay the unit's cost in Influence to add it to your Units area.",
          ],
        },
        {
          title: "Healing",
          body: [
            "Pay 3 Influence to gain 1 point of Healing.",
            "You may buy multiple points of Healing.",
          ],
        },
        {
          title: "Plundering",
          body: [
            "You may plunder this village during another player's turn.",
            "Draw 2 cards and lose 1 Reputation.",
            "You can only plunder a village once between each of your turns.",
          ],
        },
      ],
    }),
  },
  dungeon: {
    name: "Dungeon",
    tooltip: (context) => ({
      fight: "1 Brown Enemy",
      reward: context.isConquered
        ? "Fame only"
        : "Spell (gold/black) or Artifact (color)",
      special: ["Night rules", "No units"],
    }),
    panel: (context) => ({
      fight: `1 Brown enemy${getEnemyRevealNote(context)}`,
      reward: context.isConquered
        ? "Fame only"
        : "Spell (gold/black die) or Artifact (color die)",
      special: ["Night mana rules (no gold, black available)", "No units allowed"],
    }),
  },
  monster_den: {
    name: "Monster Den",
    tooltip: () => ({
      fight: "1 Brown Enemy",
      reward: "2 crystals (roll)",
      special: ["Undefeated enemy stays"],
    }),
    panel: (context) => ({
      fight: `1 Brown enemy${getEnemyRevealNote(context)}`,
      reward: "2 Crystal rolls",
      special: ["Undefeated enemy remains"],
    }),
  },
  spawning_grounds: {
    name: "Spawning Grounds",
    tooltip: () => ({
      fight: "2 Brown Enemies",
      reward: "Artifact + 3 crystals",
      special: ["Undefeated enemies stay"],
    }),
    panel: (context) => ({
      fight: `2 Brown enemies${getEnemyRevealNote(context)}`,
      reward: "1 Artifact + 3 Crystal rolls",
      special: ["Undefeated enemies remain"],
    }),
  },
  city: {
    name: (context) => {
      if (context.isDestroyed) return "Destroyed City";
      const primary = capitalize(context.cityColor || "blue");
      if (context.partnerCityColor) {
        return `Megapolis (${primary} / ${capitalize(context.partnerCityColor)})`;
      }
      return `${primary} City`;
    },
    tooltip: (context) => {
      if (context.isDestroyed) return getDestroyedCityInfo(context);
      if (context.isConquered) {
        if (context.partnerCityColor) {
          return {
            interaction: "Both city services from either space",
            special: getCityDualServices(context),
          };
        }
        return {
          interaction: "Full city services",
        };
      }
      return {
        fight: getCityGarrisonFightLabel(context),
        special: [
          "Fortified (Siege required)",
          "Assault: −1 Reputation",
          ...getCityDualBonuses(context),
        ],
      };
    },
    panel: (context) => {
      if (context.isDestroyed) return { ...getDestroyedCityInfo(context), isFortified: false };
      if (context.isConquered) {
        return {
          services: context.partnerCityColor
            ? getCityDualServices(context)
            : ["Full city services available"],
        };
      }
      return {
        fight: getCityGarrisonFightLabel(context),
        isFortified: true,
        special: ["Assault: −1 Reputation", ...getCityDualBonuses(context)],
      };
    },
  },
  deep_mine: {
    name: "Deep Mine",
    tooltip: () => ({
      interaction: "End turn: Gain crystal (choose color)",
    }),
    panel: () => ({
      services: ["End turn here: Gain 1 crystal (choose color)"],
    }),
  },
  maze: {
    name: "Maze",
    tooltip: () => ({
      fight: "1 Brown Enemy",
      reward: "Path reward (2/4/6 Move cost)",
      special: ["One unit allowed", "Enemy discarded after"],
    }),
    panel: (context) => ({
      fight: `1 Brown enemy${getEnemyRevealNote(context)}`,
      reward: "Varies by path (2/4/6 Move cost)",
      special: ["One unit allowed", "Enemy discarded after combat"],
    }),
  },
  labyrinth: {
    name: "Labyrinth",
    tooltip: () => ({
      fight: "1 Red Draconum",
      reward: "Path reward + AA (2/4/6 Move)",
      special: ["One unit allowed", "Enemy discarded after"],
    }),
    panel: (context) => ({
      fight: `1 Red Draconum${getEnemyRevealNote(context)}`,
      reward: "Varies by path + Advanced Action",
      special: ["One unit allowed", "Enemy discarded after combat"],
    }),
  },
  monastery: {
    name: (context) => (context.isBurned || context.isConquered ? "Burned Monastery" : "Monastery"),
    tooltip: (context) => {
      if (context.isBurned || context.isConquered) {
        return {
          interaction: "Destroyed - no services available",
        };
      }
      return {
        interaction: "Recruit, Heal (2 Inf), Buy AA (6 Inf)",
        special: ["Burn: −3 Rep, fight violet, no units"],
      };
    },
    panel: (context) => {
      if (context.isBurned || context.isConquered) {
        return {
          sections: [
            {
              title: "Destroyed",
              body: [
                "This monastery has been burned and no longer provides services.",
              ],
            },
          ],
        };
      }
      return {
        services: [
          "Recruit units with monastery icon",
          "Heal: 2 Influence = 1 Healing",
          "Buy Advanced Actions: 6 Influence",
        ],
        sections: [
          {
            title: "Recruiting",
            body: [
              "Units with the monastery icon can be recruited here.",
              "Pay the unit's cost in Influence to add it to your Units area.",
            ],
          },
          {
            title: "Healing",
            body: [
              "Pay 2 Influence to gain 1 point of Healing.",
              "You may buy multiple points of Healing.",
            ],
          },
          {
            title: "Training",
            body: [
              "When a monastery is revealed, put the top card of the Advanced Action deck face up in the unit offer.",
              "Advanced Actions in the unit offer can be bought at any monastery for 6 Influence.",
            ],
          },
          {
            title: "Burning a Monastery",
            body: [
              "You can try to burn a monastery as your action for the turn.",
              "If you do, you immediately lose 3 Reputation (clamped at −7), even if you fail to defeat the enemy. Draw a random violet enemy token to fight.",
              "Your units cannot be used in this combat (except a unit bound to Bonds of Loyalty).",
              "If you defeat the enemy, mark the space with your Shield and gain an Artifact as reward. The monastery is now destroyed.",
              "If you fail, the monastery remains unburned. Whether you defeat the enemy or not, discard it afterwards. Next time, a new token will be drawn.",
            ],
          },
        ],
      };
    },
  },
};

export function getSiteTooltipInfo(
  context: SiteInfoContext
): SiteTooltipInfo | null {
  const definition = SITE_UI[context.siteType];
  if (!definition) return null;
  const name = typeof definition.name === "function"
    ? definition.name(context)
    : definition.name;
  return { name, ...(getLockedLocationInfo(context) ?? definition.tooltip(context)) };
}

export function getSitePanelInfo(
  context: SiteInfoContext
): SitePanelInfo | null {
  const definition = SITE_UI[context.siteType];
  if (!definition) return null;
  const locked = getLockedLocationInfo(context);
  if (!locked) return definition.panel(context);
  return {
    ...locked,
    isFortified: false,
    special: [
      ...locked.special,
      "Enter from this space as your action to fight the guards. Survivors stay until defeated.",
    ],
  };
}
