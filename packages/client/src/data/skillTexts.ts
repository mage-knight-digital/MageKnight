/**
 * What each skill does, in the words a player needs.
 *
 * The tokens only carry a picture. The rules come from docs/reference/skills.md;
 * where the engine plays a skill differently, such as how often it can be used,
 * this follows the engine, since that is what happens at the table.
 */

const EVERY_TURN = "Once a turn";
const EVERY_ROUND = "Once a round";
const ALWAYS = "Always";

type SkillText = readonly [when: typeof EVERY_TURN | typeof EVERY_ROUND | typeof ALWAYS, text: string];

const motivation = (reward: string): SkillText => [
  EVERY_ROUND,
  `draw 2 cards. If you have the least Fame, also gain ${reward}.`,
];

const regenerate = (color: string): SkillText => [
  EVERY_TURN,
  `pay 1 mana to throw away a Wound from your hand. If the mana is ${color} or usable gold, or you have strictly the lowest Fame in multiplayer, draw a card.`,
];

const SKILL_TEXTS: Readonly<Record<string, SkillText>> = {
  arythea_dark_paths: [EVERY_TURN, "Move 1, or Move 2 at night."],
  arythea_burning_power: [EVERY_TURN, "Siege Attack 1, physical or fire."],
  arythea_hot_swordsmanship: [EVERY_TURN, "Attack 2, physical or fire."],
  arythea_dark_negotiation: [EVERY_TURN, "Influence 2, or Influence 3 at night."],
  arythea_dark_fire_magic: [EVERY_ROUND, "gain a red crystal, and a red or black mana token."],
  arythea_power_of_pain: [EVERY_TURN, "play one Wound sideways for 2, as if it were any other card."],
  arythea_invocation: [
    EVERY_TURN,
    "discard a Wound for red or black mana, or another card for white or green mana.",
  ],
  arythea_polarization: [
    EVERY_TURN,
    "use 1 mana as the color opposite it. By day black can be any basic color, by night gold can be black.",
  ],
  arythea_motivation: motivation("a red mana token"),
  arythea_ritual_of_pain: [
    EVERY_ROUND,
    "throw away up to 2 Wounds from your hand. Whoever returns the token can play Wounds sideways for 3.",
  ],

  tovak_double_time: [EVERY_TURN, "Move 2, or Move 1 at night."],
  tovak_night_sharpshooting: [EVERY_TURN, "Ranged Attack 1, or Ranged Attack 2 at night."],
  tovak_cold_swordsmanship: [EVERY_TURN, "Attack 2, physical or ice."],
  tovak_shield_mastery: [EVERY_TURN, "Block 3, Fire Block 2 or Ice Block 2."],
  tovak_resistance_break: [EVERY_TURN, "an enemy loses 1 Armor for each of its resistances, down to 1."],
  tovak_i_feel_no_pain: [EVERY_TURN, "outside combat, discard a Wound to draw a card."],
  tovak_i_dont_give_a_damn: [
    EVERY_TURN,
    "a card played sideways counts 2, or 3 if it is an Advanced Action, a Spell or an Artifact.",
  ],
  tovak_who_needs_magic: [
    EVERY_TURN,
    "a card played sideways counts 2, or 3 if you use no die from the Source this turn.",
  ],
  tovak_motivation: motivation("a blue mana token"),
  tovak_mana_overload: [
    EVERY_ROUND,
    "gain a mana token of any color but gold. The next card powered with that color gives 4 more Move, Influence, Attack or Block.",
  ],

  goldyx_freezing_power: [EVERY_TURN, "Siege Attack 1, physical or ice."],
  goldyx_potion_making: [EVERY_ROUND, "outside combat, Heal 2."],
  goldyx_white_crystal_craft: [EVERY_ROUND, "gain a blue crystal and a white mana token."],
  goldyx_green_crystal_craft: [EVERY_ROUND, "gain a blue crystal and a green mana token."],
  goldyx_red_crystal_craft: [EVERY_ROUND, "gain a blue crystal and a red mana token."],
  goldyx_glittering_fortune: [
    EVERY_TURN,
    "while talking to locals, Influence 1 for each different color among your crystals.",
  ],
  goldyx_flight: [
    EVERY_ROUND,
    "fly to the next space for free, or 2 spaces for 2 Move. Rampaging enemies let you pass.",
  ],
  goldyx_universal_power: [
    EVERY_TURN,
    "add 1 mana to a card played sideways: it counts 3, or 4 if the mana matches the card's color.",
  ],
  goldyx_motivation: motivation("a green mana token"),
  goldyx_source_opening: [
    EVERY_ROUND,
    "you may reroll a die in the Source. Whoever returns the token can use one more die.",
  ],

  norowas_forward_march: [EVERY_TURN, "Move 1 for each Unit that is ready and unwounded, up to 3."],
  norowas_day_sharpshooting: [EVERY_TURN, "Ranged Attack 2, or Ranged Attack 1 at night."],
  norowas_inspiration: [EVERY_ROUND, "outside combat, ready or heal a Unit."],
  norowas_bright_negotiation: [EVERY_TURN, "Influence 3, or Influence 2 at night."],
  norowas_leaves_in_the_wind: [EVERY_ROUND, "gain a green crystal and a white mana token."],
  norowas_whispers_in_the_treetops: [EVERY_ROUND, "gain a white crystal and a green mana token."],
  norowas_leadership: [
    EVERY_TURN,
    "a Unit you use should give 3 more Block, 2 more Attack or 1 more Ranged Attack (bonus not yet applied by engine).",
  ],
  norowas_bonds_of_loyalty: [
    ALWAYS,
    "room for one more Unit. It costs 5 less Influence and can't be disbanded (Dungeon/Tomb entry exception not yet enforced by engine).",
  ],
  norowas_motivation: motivation("a white mana token"),
  norowas_prayer_of_weather: [
    EVERY_ROUND,
    "every space costs you 2 less Move this turn, but at least 1. Whoever returns the token pays 1 less.",
  ],

  wolfhawk_refreshing_bath: [EVERY_ROUND, "outside combat, Heal 1 and gain a blue crystal."],
  wolfhawk_refreshing_breeze: [EVERY_ROUND, "outside combat, Heal 1 and gain a white crystal."],
  wolfhawk_hawk_eyes: [
    EVERY_TURN,
    "Move 1. At night exploring costs 1 less, by day you see garrisons from 2 spaces away.",
  ],
  wolfhawk_on_her_own: [EVERY_TURN, "Influence 3, or Influence 1 if you recruited a Unit this turn."],
  wolfhawk_deadly_aim: [EVERY_TURN, "Ranged Attack 1 before the block, or Attack 2 in the attack phase."],
  wolfhawk_know_your_prey: [
    EVERY_ROUND,
    "ignore one of an enemy's abilities or resistances, or weaken the element of its attack.",
  ],
  wolfhawk_taunt: [
    EVERY_TURN,
    "while blocking, an enemy's attack drops by 1, or rises by 2 while its Armor drops by 2, down to 1.",
  ],
  wolfhawk_dueling: [
    EVERY_TURN,
    "Block 1 against an enemy, then Attack 1 against it. Defeat it without Units for 1 more Fame.",
  ],
  wolfhawk_motivation: motivation("1 Fame"),
  wolfhawk_wolfs_howl: [
    EVERY_ROUND,
    "a card played sideways counts 4, and 1 more for each place you have left for a Unit.",
  ],

  krang_spirit_guides: [EVERY_TURN, "Move 1, and 1 more on a Block."],
  krang_battle_hardened: [EVERY_TURN, "take 2 less damage from a physical attack, or 1 less from any other."],
  krang_battle_frenzy: [
    EVERY_TURN,
    "Attack 2. Or turn the token over for Attack 4, and turn it back when you rest.",
  ],
  krang_shamanic_ritual: [EVERY_ROUND, "gain a mana token of any color."],
  krang_regenerate: regenerate("red"),
  krang_arcane_disguise: [
    EVERY_TURN,
    "Influence 2. Or turn the token over so your reputation doesn't count this turn. Green mana turns it back.",
  ],
  krang_puppet_master: [
    EVERY_TURN,
    "keep an enemy you defeat. Give it up later for half its attack as Attack, or half its Armor as Block.",
  ],
  krang_master_of_chaos: [
    EVERY_TURN,
    "turn the wheel one step: Block 3, Move 1, Ranged Cold Fire Attack 1, Influence 2, Attack 2, then any of them.",
  ],
  krang_curse: [EVERY_TURN, "an enemy loses 1 from an attack, or 1 Armor."],
  krang_mana_enhancement: [
    EVERY_ROUND,
    "when you spend mana of a basic color, gain a crystal of it. Whoever returns the token gains that mana.",
  ],

  braevalar_elemental_resistance: [
    EVERY_TURN,
    "take 2 less damage from a fire or ice attack, or 1 less from any other.",
  ],
  braevalar_feral_allies: [EVERY_TURN, "Attack 1, or an enemy's attack drops by 1. Exploring always costs 1 less Move."],
  braevalar_thunderstorm: [EVERY_ROUND, "gain a green or blue mana token, and a green or white one."],
  braevalar_lightning_storm: [EVERY_ROUND, "gain a blue or green mana token, and a blue or red one."],
  braevalar_beguile: [EVERY_TURN, "Influence 3, or 2 at a fortified site, or 4 at a Magical Glade."],
  braevalar_forked_lightning: [EVERY_TURN, "Ranged Cold Fire Attack 1 against each of up to 3 enemies."],
  braevalar_shapeshift: [
    EVERY_TURN,
    "choose a Basic Action and target type (effect conversion is not yet implemented by the engine).",
  ],
  braevalar_secret_ways: [
    EVERY_TURN,
    "Move 1, and for blue mana you can cross lakes for 2 Move. Mountains are always open to you for 5.",
  ],
  braevalar_regenerate: regenerate("green"),
  braevalar_natures_vengeance: [
    EVERY_ROUND,
    "an enemy's attack drops by 1 and it becomes Cumbersome. Whoever returns the token can do the same.",
  ],
};

/** How often a skill can be used and what it does. */
export function getSkillText(skillId: string): string | undefined {
  const entry = SKILL_TEXTS[skillId];
  return entry && `${entry[0]}: ${entry[1]}`;
}
