/**
 * Scenario types and constants for Mage Knight
 *
 * Scenarios define the rules, map shape, and win conditions for a game.
 */

// === Scenario IDs ===
export const SCENARIO_FIRST_RECONNAISSANCE = "first_reconnaissance" as const;
export const SCENARIO_FIRST_RECONNAISSANCE_2P = "first_reconnaissance_2p" as const;
export const SCENARIO_FIRST_RECONNAISSANCE_3P = "first_reconnaissance_3p" as const;
export const SCENARIO_FIRST_RECONNAISSANCE_4P = "first_reconnaissance_4p" as const;
export const SCENARIO_FIRST_RECONNAISSANCE_5P = "first_reconnaissance_5p" as const;
export const SCENARIO_SOLO_CONQUEST = "solo_conquest" as const;
export const SCENARIO_FULL_CONQUEST = "full_conquest" as const;
export const SCENARIO_FULL_CONQUEST_2P = "full_conquest_2p" as const;
export const SCENARIO_FULL_CONQUEST_3P = "full_conquest_3p" as const;
export const SCENARIO_FULL_CONQUEST_4P = "full_conquest_4p" as const;
export const SCENARIO_FULL_CONQUEST_5P = "full_conquest_5p" as const;
export const SCENARIO_FULL_CONQUEST_4P_TEAMS = "full_conquest_4p_teams" as const;
export const SCENARIO_FULL_CONQUEST_4P_TEAMS_2CITIES = "full_conquest_4p_teams_2cities" as const;
export const SCENARIO_BLITZ_CONQUEST = "blitz_conquest" as const;
export const SCENARIO_BLITZ_CONQUEST_2P = "blitz_conquest_2p" as const;
export const SCENARIO_BLITZ_CONQUEST_3P = "blitz_conquest_3p" as const;
export const SCENARIO_BLITZ_CONQUEST_4P = "blitz_conquest_4p" as const;
export const SCENARIO_BLITZ_CONQUEST_5P = "blitz_conquest_5p" as const;
export const SCENARIO_LOST_RELIC_COMPETITIVE = "lost_relic_competitive" as const;
export const SCENARIO_LOST_RELIC_COMPETITIVE_2P = "lost_relic_competitive_2p" as const;
export const SCENARIO_LOST_RELIC_COMPETITIVE_3P = "lost_relic_competitive_3p" as const;
export const SCENARIO_LOST_RELIC_COMPETITIVE_4P = "lost_relic_competitive_4p" as const;
export const SCENARIO_LOST_RELIC_COOP = "lost_relic_coop" as const;
export const SCENARIO_LOST_RELIC_COOP_2P = "lost_relic_coop_2p" as const;
export const SCENARIO_LOST_RELIC_COOP_3P = "lost_relic_coop_3p" as const;
export const SCENARIO_LOST_RELIC_COOP_4P = "lost_relic_coop_4p" as const;
export const SCENARIO_LOST_RELIC_SOLO = "lost_relic_solo" as const;
export const SCENARIO_LIFE_AND_DEATH_COMPETITIVE = "life_and_death_competitive" as const;
export const SCENARIO_LIFE_AND_DEATH_COMPETITIVE_2P = "life_and_death_competitive_2p" as const;
export const SCENARIO_LIFE_AND_DEATH_COMPETITIVE_3P = "life_and_death_competitive_3p" as const;
export const SCENARIO_LIFE_AND_DEATH_COMPETITIVE_4P = "life_and_death_competitive_4p" as const;
export const SCENARIO_LIFE_AND_DEATH_COOP = "life_and_death_coop" as const;
export const SCENARIO_LIFE_AND_DEATH_COOP_2P = "life_and_death_coop_2p" as const;
export const SCENARIO_LIFE_AND_DEATH_COOP_3P = "life_and_death_coop_3p" as const;
export const SCENARIO_LIFE_AND_DEATH_COOP_4P = "life_and_death_coop_4p" as const;
export const SCENARIO_LIFE_AND_DEATH_SOLO = "life_and_death_solo" as const;
export const SCENARIO_REALM_OF_THE_DEAD_COMP = "realm_of_the_dead_comp" as const;
export const SCENARIO_REALM_OF_THE_DEAD_COMP_2P = "realm_of_the_dead_comp_2p" as const;
export const SCENARIO_REALM_OF_THE_DEAD_COMP_3P = "realm_of_the_dead_comp_3p" as const;
export const SCENARIO_REALM_OF_THE_DEAD_COMP_4P = "realm_of_the_dead_comp_4p" as const;
export const SCENARIO_REALM_OF_THE_DEAD_COOP = "realm_of_the_dead_coop" as const;
export const SCENARIO_REALM_OF_THE_DEAD_COOP_2P = "realm_of_the_dead_coop_2p" as const;
export const SCENARIO_REALM_OF_THE_DEAD_COOP_3P = "realm_of_the_dead_coop_3p" as const;
export const SCENARIO_REALM_OF_THE_DEAD_COOP_4P = "realm_of_the_dead_coop_4p" as const;
export const SCENARIO_REALM_OF_THE_DEAD_SOLO = "realm_of_the_dead_solo" as const;
export const SCENARIO_HIDDEN_VALLEY_COMP = "hidden_valley_comp" as const;
export const SCENARIO_HIDDEN_VALLEY_COMP_2P = "hidden_valley_comp_2p" as const;
export const SCENARIO_HIDDEN_VALLEY_COMP_3P = "hidden_valley_comp_3p" as const;
export const SCENARIO_HIDDEN_VALLEY_COMP_4P = "hidden_valley_comp_4p" as const;
export const SCENARIO_HIDDEN_VALLEY_COOP = "hidden_valley_coop" as const;
export const SCENARIO_HIDDEN_VALLEY_COOP_2P = "hidden_valley_coop_2p" as const;
export const SCENARIO_HIDDEN_VALLEY_COOP_3P = "hidden_valley_coop_3p" as const;
export const SCENARIO_HIDDEN_VALLEY_COOP_4P = "hidden_valley_coop_4p" as const;
export const SCENARIO_HIDDEN_VALLEY_SOLO = "hidden_valley_solo" as const;
export const SCENARIO_MINE_LIBERATION = "mine_liberation" as const;
export const SCENARIO_MINE_LIBERATION_2P = "mine_liberation_2p" as const;
export const SCENARIO_MINE_LIBERATION_3P = "mine_liberation_3p" as const;
export const SCENARIO_MINE_LIBERATION_4P = "mine_liberation_4p" as const;
export const SCENARIO_FULL_COOPERATION = "full_cooperation" as const;
export const SCENARIO_FULL_COOPERATION_2P = "full_cooperation_2p" as const;
export const SCENARIO_FULL_COOPERATION_3P = "full_cooperation_3p" as const;
export const SCENARIO_FULL_COOPERATION_4P = "full_cooperation_4p" as const;
export const SCENARIO_CONQUER_AND_HOLD = "conquer_and_hold" as const;
export const SCENARIO_CONQUER_AND_HOLD_2P = "conquer_and_hold_2p" as const;
export const SCENARIO_CONQUER_AND_HOLD_3P = "conquer_and_hold_3p" as const;
export const SCENARIO_CONQUER_AND_HOLD_4P = "conquer_and_hold_4p" as const;
export const SCENARIO_CONQUER_AND_HOLD_2P_REVEALED = "conquer_and_hold_2p_revealed" as const;
export const SCENARIO_CONQUER_AND_HOLD_3P_REVEALED = "conquer_and_hold_3p_revealed" as const;
export const SCENARIO_CONQUER_AND_HOLD_4P_REVEALED = "conquer_and_hold_4p_revealed" as const;
export const SCENARIO_DRUID_NIGHTS_2P = "druid_nights_2p" as const;
export const SCENARIO_DRUID_NIGHTS_3P = "druid_nights_3p" as const;
export const SCENARIO_DRUID_NIGHTS_4P = "druid_nights_4p" as const;
export const SCENARIO_DRUID_NIGHTS_COMPETITIVE_2P = "druid_nights_competitive_2p" as const;
export const SCENARIO_DRUID_NIGHTS_COMPETITIVE_3P = "druid_nights_competitive_3p" as const;
export const SCENARIO_DRUID_NIGHTS_COMPETITIVE_4P = "druid_nights_competitive_4p" as const;
export const SCENARIO_DRUID_NIGHTS_EPIC_2P = "druid_nights_epic_2p" as const;
export const SCENARIO_DRUID_NIGHTS_EPIC_3P = "druid_nights_epic_3p" as const;
export const SCENARIO_DRUID_NIGHTS_EPIC_COMPETITIVE_2P = "druid_nights_epic_competitive_2p" as const;
export const SCENARIO_DRUID_NIGHTS_EPIC_COMPETITIVE_3P = "druid_nights_epic_competitive_3p" as const;
export const SCENARIO_ONE_TO_RETURN_2P = "one_to_return_2p" as const;
export const SCENARIO_ONE_TO_RETURN_3P = "one_to_return_3p" as const;
export const SCENARIO_ONE_TO_RETURN_4P = "one_to_return_4p" as const;
export const SCENARIO_ONE_TO_RETURN_EPIC_2P = "one_to_return_epic_2p" as const;
export const SCENARIO_ONE_TO_RETURN_EPIC_3P = "one_to_return_epic_3p" as const;
export const SCENARIO_ONE_TO_RETURN_EPIC_4P = "one_to_return_epic_4p" as const;
export const SCENARIO_DUNGEON_LORDS = "dungeon_lords" as const;
export const SCENARIO_DUNGEON_LORDS_2P = "dungeon_lords_2p" as const;
export const SCENARIO_DUNGEON_LORDS_3P = "dungeon_lords_3p" as const;
export const SCENARIO_DUNGEON_LORDS_4P = "dungeon_lords_4p" as const;
export const SCENARIO_VOLKARES_RETURN = "volkares_return" as const;
export const SCENARIO_VOLKARES_RETURN_1P = "volkares_return_1p" as const;
export const SCENARIO_VOLKARES_RETURN_2P = "volkares_return_2p" as const;
export const SCENARIO_VOLKARES_RETURN_3P = "volkares_return_3p" as const;
export const SCENARIO_VOLKARES_RETURN_4P = "volkares_return_4p" as const;
export const SCENARIO_VOLKARES_RETURN_BLITZ = "volkares_return_blitz" as const;
export const SCENARIO_VOLKARES_RETURN_BLITZ_1P = "volkares_return_blitz_1p" as const;
export const SCENARIO_VOLKARES_RETURN_BLITZ_2P = "volkares_return_blitz_2p" as const;
export const SCENARIO_VOLKARES_RETURN_BLITZ_3P = "volkares_return_blitz_3p" as const;
export const SCENARIO_VOLKARES_RETURN_BLITZ_4P = "volkares_return_blitz_4p" as const;
export const SCENARIO_VOLKARES_QUEST = "volkares_quest" as const;
export const SCENARIO_VOLKARES_QUEST_1P = "volkares_quest_1p" as const;
export const SCENARIO_VOLKARES_QUEST_2P = "volkares_quest_2p" as const;
export const SCENARIO_VOLKARES_QUEST_3P = "volkares_quest_3p" as const;
export const SCENARIO_VOLKARES_QUEST_4P = "volkares_quest_4p" as const;

export const VOLKARE_COMBAT_LEVELS = ["daring", "heroic", "legendary"] as const;
export type VolkareCombatLevel = (typeof VOLKARE_COMBAT_LEVELS)[number];

export const VOLKARE_RACE_LEVELS = ["fair", "tight", "thrilling"] as const;
export type VolkareRaceLevel = (typeof VOLKARE_RACE_LEVELS)[number];

export const TEAM_A = "team_a" as const;
export const TEAM_B = "team_b" as const;

export type TeamId = typeof TEAM_A | typeof TEAM_B;

export const TEAM_LABELS: Record<TeamId, string> = {
  [TEAM_A]: "Team A",
  [TEAM_B]: "Team B",
};

export const VARIANT_PURSUIT_LABEL = "Pursuit Variant" as const;
export const VARIANT_PURSUIT_DESCRIPTION =
  "Rampaging enemies on newly revealed tiles pursue the player who revealed them (while remaining rampaging for all players)." as const;

export const VARIANT_INTERACTIVE_COMBAT_LABEL = "Interactive Combat" as const;
export const VARIANT_INTERACTIVE_COMBAT_DESCRIPTION =
  "In single-enemy non-cooperative fights, the preceding player secretly chooses a spare mana die to empower the enemy (White: +1 Ranged/Siege Armor & +1 Fame; Red: +1 Attack & +1 Fame; Blue: +1 Attack Armor & +1 Fame)." as const;

export const VOLKARE_CAMP_TILE_EXCLUDED = "excluded" as const;
export const VOLKARE_CAMP_TILE_GUARANTEED = "city_replacement_guaranteed" as const;
export const VOLKARE_CAMP_TILE_FINAL_CHALLENGE = "city_replacement_final_challenge" as const;
export const VOLKARE_CAMP_TILE_RANDOM = "city_replacement_random" as const;

export type VolkareCampVariantMode =
  | typeof VOLKARE_CAMP_TILE_EXCLUDED
  | typeof VOLKARE_CAMP_TILE_GUARANTEED
  | typeof VOLKARE_CAMP_TILE_FINAL_CHALLENGE
  | typeof VOLKARE_CAMP_TILE_RANDOM;

export const VARIANT_VOLKARE_CAMP_LABEL = "Volkare's Camp" as const;
export const VARIANT_VOLKARE_CAMP_OPTIONS: readonly {
  readonly value: VolkareCampVariantMode;
  readonly label: string;
}[] = [
  { value: VOLKARE_CAMP_TILE_EXCLUDED, label: "Off" },
  { value: VOLKARE_CAMP_TILE_GUARANTEED, label: "Guaranteed" },
  { value: VOLKARE_CAMP_TILE_FINAL_CHALLENGE, label: "Final Challenge" },
  { value: VOLKARE_CAMP_TILE_RANDOM, label: "Random" },
];

/** True for conquest scenarios that support replacing a city tile with Volkare's Camp. */
export function supportsVolkareCampVariant(scenarioId: string | undefined): boolean {
  if (!scenarioId) return false;
  return (
    scenarioId === SCENARIO_SOLO_CONQUEST ||
    scenarioId === SCENARIO_FULL_CONQUEST ||
    scenarioId === SCENARIO_FULL_CONQUEST_2P ||
    scenarioId === SCENARIO_FULL_CONQUEST_3P ||
    scenarioId === SCENARIO_FULL_CONQUEST_4P ||
    scenarioId === SCENARIO_FULL_CONQUEST_4P_TEAMS ||
    scenarioId === SCENARIO_FULL_CONQUEST_4P_TEAMS_2CITIES ||
    scenarioId === SCENARIO_FULL_COOPERATION ||
    scenarioId === SCENARIO_FULL_COOPERATION_2P ||
    scenarioId === SCENARIO_FULL_COOPERATION_3P ||
    scenarioId === SCENARIO_BLITZ_CONQUEST ||
    scenarioId === SCENARIO_BLITZ_CONQUEST_2P ||
    scenarioId === SCENARIO_BLITZ_CONQUEST_3P ||
    scenarioId === SCENARIO_BLITZ_CONQUEST_4P
  );
}

// === Rampage! Side-Quest Variant ===
export const RAMPAGE_VARIANT_NONE = "none" as const;
export const RAMPAGE_VARIANT_RAMPAGE = "rampage" as const;
export const RAMPAGE_VARIANT_MORE_RAMPAGE = "more_rampage" as const;

export type RampageVariant =
  | typeof RAMPAGE_VARIANT_NONE
  | typeof RAMPAGE_VARIANT_RAMPAGE
  | typeof RAMPAGE_VARIANT_MORE_RAMPAGE;

export const ALL_RAMPAGE_VARIANTS: readonly RampageVariant[] = [
  RAMPAGE_VARIANT_NONE,
  RAMPAGE_VARIANT_RAMPAGE,
  RAMPAGE_VARIANT_MORE_RAMPAGE,
] as const;

export const RAMPAGE_VARIANT_DISPLAY_NAMES: Record<RampageVariant, string> = {
  [RAMPAGE_VARIANT_NONE]: "Off",
  [RAMPAGE_VARIANT_RAMPAGE]: "Rampage!",
  [RAMPAGE_VARIANT_MORE_RAMPAGE]: "More Rampage!",
};

export const RAMPAGE_VARIANT_LABEL = "Rampage!" as const;
export const RAMPAGE_VARIANT_DESCRIPTION =
  "Rampage! starts at -2 Reputation with a 50% round-end respawn chance (Day: Red, Green, or Gold; Night: White, Blue, or Black) and adds an extra Brown enemy on Gold or Black. More Rampage! starts at -4 Reputation, always respawns cleared rampagers, and adds an extra Brown enemy on any Day or Night trigger color." as const;

export type ScenarioId =
  | typeof SCENARIO_FIRST_RECONNAISSANCE
  | typeof SCENARIO_FIRST_RECONNAISSANCE_2P
  | typeof SCENARIO_FIRST_RECONNAISSANCE_3P
  | typeof SCENARIO_FIRST_RECONNAISSANCE_4P
  | typeof SCENARIO_FIRST_RECONNAISSANCE_5P
  | typeof SCENARIO_SOLO_CONQUEST
  | typeof SCENARIO_FULL_CONQUEST
  | typeof SCENARIO_FULL_CONQUEST_2P
  | typeof SCENARIO_FULL_CONQUEST_3P
  | typeof SCENARIO_FULL_CONQUEST_4P
  | typeof SCENARIO_FULL_CONQUEST_5P
  | typeof SCENARIO_FULL_CONQUEST_4P_TEAMS
  | typeof SCENARIO_FULL_CONQUEST_4P_TEAMS_2CITIES
  | typeof SCENARIO_BLITZ_CONQUEST
  | typeof SCENARIO_BLITZ_CONQUEST_2P
  | typeof SCENARIO_BLITZ_CONQUEST_3P
  | typeof SCENARIO_BLITZ_CONQUEST_4P
  | typeof SCENARIO_BLITZ_CONQUEST_5P
  | typeof SCENARIO_LOST_RELIC_COMPETITIVE
  | typeof SCENARIO_LOST_RELIC_COMPETITIVE_2P
  | typeof SCENARIO_LOST_RELIC_COMPETITIVE_3P
  | typeof SCENARIO_LOST_RELIC_COMPETITIVE_4P
  | typeof SCENARIO_LOST_RELIC_COOP
  | typeof SCENARIO_LOST_RELIC_COOP_2P
  | typeof SCENARIO_LOST_RELIC_COOP_3P
  | typeof SCENARIO_LOST_RELIC_COOP_4P
  | typeof SCENARIO_LOST_RELIC_SOLO
  | typeof SCENARIO_LIFE_AND_DEATH_COMPETITIVE
  | typeof SCENARIO_LIFE_AND_DEATH_COMPETITIVE_2P
  | typeof SCENARIO_LIFE_AND_DEATH_COMPETITIVE_3P
  | typeof SCENARIO_LIFE_AND_DEATH_COMPETITIVE_4P
  | typeof SCENARIO_LIFE_AND_DEATH_COOP
  | typeof SCENARIO_LIFE_AND_DEATH_COOP_2P
  | typeof SCENARIO_LIFE_AND_DEATH_COOP_3P
  | typeof SCENARIO_LIFE_AND_DEATH_COOP_4P
  | typeof SCENARIO_LIFE_AND_DEATH_SOLO
  | typeof SCENARIO_REALM_OF_THE_DEAD_COMP
  | typeof SCENARIO_REALM_OF_THE_DEAD_COMP_2P
  | typeof SCENARIO_REALM_OF_THE_DEAD_COMP_3P
  | typeof SCENARIO_REALM_OF_THE_DEAD_COMP_4P
  | typeof SCENARIO_REALM_OF_THE_DEAD_COOP
  | typeof SCENARIO_REALM_OF_THE_DEAD_COOP_2P
  | typeof SCENARIO_REALM_OF_THE_DEAD_COOP_3P
  | typeof SCENARIO_REALM_OF_THE_DEAD_COOP_4P
  | typeof SCENARIO_REALM_OF_THE_DEAD_SOLO
  | typeof SCENARIO_HIDDEN_VALLEY_COMP
  | typeof SCENARIO_HIDDEN_VALLEY_COMP_2P
  | typeof SCENARIO_HIDDEN_VALLEY_COMP_3P
  | typeof SCENARIO_HIDDEN_VALLEY_COMP_4P
  | typeof SCENARIO_HIDDEN_VALLEY_COOP
  | typeof SCENARIO_HIDDEN_VALLEY_COOP_2P
  | typeof SCENARIO_HIDDEN_VALLEY_COOP_3P
  | typeof SCENARIO_HIDDEN_VALLEY_COOP_4P
  | typeof SCENARIO_HIDDEN_VALLEY_SOLO
  | typeof SCENARIO_MINE_LIBERATION
  | typeof SCENARIO_MINE_LIBERATION_2P
  | typeof SCENARIO_MINE_LIBERATION_3P
  | typeof SCENARIO_MINE_LIBERATION_4P
  | typeof SCENARIO_FULL_COOPERATION
  | typeof SCENARIO_FULL_COOPERATION_2P
  | typeof SCENARIO_FULL_COOPERATION_3P
  | typeof SCENARIO_FULL_COOPERATION_4P
  | typeof SCENARIO_CONQUER_AND_HOLD
  | typeof SCENARIO_CONQUER_AND_HOLD_2P
  | typeof SCENARIO_CONQUER_AND_HOLD_3P
  | typeof SCENARIO_CONQUER_AND_HOLD_4P
  | typeof SCENARIO_CONQUER_AND_HOLD_2P_REVEALED
  | typeof SCENARIO_CONQUER_AND_HOLD_3P_REVEALED
  | typeof SCENARIO_CONQUER_AND_HOLD_4P_REVEALED
  | typeof SCENARIO_DRUID_NIGHTS_2P
  | typeof SCENARIO_DRUID_NIGHTS_3P
  | typeof SCENARIO_DRUID_NIGHTS_4P
  | typeof SCENARIO_DRUID_NIGHTS_COMPETITIVE_2P
  | typeof SCENARIO_DRUID_NIGHTS_COMPETITIVE_3P
  | typeof SCENARIO_DRUID_NIGHTS_COMPETITIVE_4P
  | typeof SCENARIO_DRUID_NIGHTS_EPIC_2P
  | typeof SCENARIO_DRUID_NIGHTS_EPIC_3P
  | typeof SCENARIO_DRUID_NIGHTS_EPIC_COMPETITIVE_2P
  | typeof SCENARIO_DRUID_NIGHTS_EPIC_COMPETITIVE_3P
  | typeof SCENARIO_ONE_TO_RETURN_2P
  | typeof SCENARIO_ONE_TO_RETURN_3P
  | typeof SCENARIO_ONE_TO_RETURN_4P
  | typeof SCENARIO_ONE_TO_RETURN_EPIC_2P
  | typeof SCENARIO_ONE_TO_RETURN_EPIC_3P
  | typeof SCENARIO_ONE_TO_RETURN_EPIC_4P
  | typeof SCENARIO_DUNGEON_LORDS
  | typeof SCENARIO_DUNGEON_LORDS_2P
  | typeof SCENARIO_DUNGEON_LORDS_3P
  | typeof SCENARIO_DUNGEON_LORDS_4P
  | typeof SCENARIO_VOLKARES_RETURN
  | typeof SCENARIO_VOLKARES_RETURN_1P
  | typeof SCENARIO_VOLKARES_RETURN_2P
  | typeof SCENARIO_VOLKARES_RETURN_3P
  | typeof SCENARIO_VOLKARES_RETURN_4P
  | typeof SCENARIO_VOLKARES_RETURN_BLITZ
  | typeof SCENARIO_VOLKARES_RETURN_BLITZ_1P
  | typeof SCENARIO_VOLKARES_RETURN_BLITZ_2P
  | typeof SCENARIO_VOLKARES_RETURN_BLITZ_3P
  | typeof SCENARIO_VOLKARES_RETURN_BLITZ_4P
  | typeof SCENARIO_VOLKARES_QUEST
  | typeof SCENARIO_VOLKARES_QUEST_1P
  | typeof SCENARIO_VOLKARES_QUEST_2P
  | typeof SCENARIO_VOLKARES_QUEST_3P
  | typeof SCENARIO_VOLKARES_QUEST_4P;

/** Human-readable scenario titles for UI copy */
export const SCENARIO_DISPLAY_NAMES: Record<ScenarioId, string> = {
  [SCENARIO_FIRST_RECONNAISSANCE]: "First Reconnaissance",
  [SCENARIO_FIRST_RECONNAISSANCE_2P]: "First Reconnaissance",
  [SCENARIO_FIRST_RECONNAISSANCE_3P]: "First Reconnaissance",
  [SCENARIO_FIRST_RECONNAISSANCE_4P]: "First Reconnaissance",
  [SCENARIO_FIRST_RECONNAISSANCE_5P]: "First Reconnaissance",
  [SCENARIO_SOLO_CONQUEST]: "Solo Conquest",
  [SCENARIO_FULL_CONQUEST]: "Full Conquest",
  [SCENARIO_FULL_CONQUEST_2P]: "Full Conquest",
  [SCENARIO_FULL_CONQUEST_3P]: "Full Conquest",
  [SCENARIO_FULL_CONQUEST_4P]: "Full Conquest",
  [SCENARIO_FULL_CONQUEST_5P]: "Full Conquest",
  [SCENARIO_FULL_CONQUEST_4P_TEAMS]: "Full Conquest (2v2 Teams)",
  [SCENARIO_FULL_CONQUEST_4P_TEAMS_2CITIES]: "Full Conquest — 2 Cities (2v2 Teams)",
  [SCENARIO_BLITZ_CONQUEST]: "Blitz Conquest",
  [SCENARIO_BLITZ_CONQUEST_2P]: "Blitz Conquest",
  [SCENARIO_BLITZ_CONQUEST_3P]: "Blitz Conquest",
  [SCENARIO_BLITZ_CONQUEST_4P]: "Blitz Conquest",
  [SCENARIO_BLITZ_CONQUEST_5P]: "Blitz Conquest",
  [SCENARIO_LOST_RELIC_COMPETITIVE]: "The Lost Relic (Competitive)",
  [SCENARIO_LOST_RELIC_COMPETITIVE_2P]: "The Lost Relic (Competitive)",
  [SCENARIO_LOST_RELIC_COMPETITIVE_3P]: "The Lost Relic (Competitive)",
  [SCENARIO_LOST_RELIC_COMPETITIVE_4P]: "The Lost Relic (Competitive)",
  [SCENARIO_LOST_RELIC_COOP]: "The Lost Relic (Cooperative)",
  [SCENARIO_LOST_RELIC_COOP_2P]: "The Lost Relic (Cooperative)",
  [SCENARIO_LOST_RELIC_COOP_3P]: "The Lost Relic (Cooperative)",
  [SCENARIO_LOST_RELIC_COOP_4P]: "The Lost Relic (Cooperative)",
  [SCENARIO_LOST_RELIC_SOLO]: "The Lost Relic (Solo)",
  [SCENARIO_LIFE_AND_DEATH_COMPETITIVE]: "Life and Death (Competitive)",
  [SCENARIO_LIFE_AND_DEATH_COMPETITIVE_2P]: "Life and Death (Competitive)",
  [SCENARIO_LIFE_AND_DEATH_COMPETITIVE_3P]: "Life and Death (Competitive)",
  [SCENARIO_LIFE_AND_DEATH_COMPETITIVE_4P]: "Life and Death (Competitive)",
  [SCENARIO_LIFE_AND_DEATH_COOP]: "Life and Death (Cooperative)",
  [SCENARIO_LIFE_AND_DEATH_COOP_2P]: "Life and Death (Cooperative)",
  [SCENARIO_LIFE_AND_DEATH_COOP_3P]: "Life and Death (Cooperative)",
  [SCENARIO_LIFE_AND_DEATH_COOP_4P]: "Life and Death (Cooperative)",
  [SCENARIO_LIFE_AND_DEATH_SOLO]: "Life and Death (Solo)",
  [SCENARIO_REALM_OF_THE_DEAD_COMP]: "Realm of the Dead (Competitive)",
  [SCENARIO_REALM_OF_THE_DEAD_COMP_2P]: "Realm of the Dead (Competitive)",
  [SCENARIO_REALM_OF_THE_DEAD_COMP_3P]: "Realm of the Dead (Competitive)",
  [SCENARIO_REALM_OF_THE_DEAD_COMP_4P]: "Realm of the Dead (Competitive)",
  [SCENARIO_REALM_OF_THE_DEAD_COOP]: "Realm of the Dead (Cooperative)",
  [SCENARIO_REALM_OF_THE_DEAD_COOP_2P]: "Realm of the Dead (Cooperative)",
  [SCENARIO_REALM_OF_THE_DEAD_COOP_3P]: "Realm of the Dead (Cooperative)",
  [SCENARIO_REALM_OF_THE_DEAD_COOP_4P]: "Realm of the Dead (Cooperative)",
  [SCENARIO_REALM_OF_THE_DEAD_SOLO]: "Realm of the Dead (Solo)",
  [SCENARIO_HIDDEN_VALLEY_COMP]: "The Hidden Valley (Competitive)",
  [SCENARIO_HIDDEN_VALLEY_COMP_2P]: "The Hidden Valley (Competitive)",
  [SCENARIO_HIDDEN_VALLEY_COMP_3P]: "The Hidden Valley (Competitive)",
  [SCENARIO_HIDDEN_VALLEY_COMP_4P]: "The Hidden Valley (Competitive)",
  [SCENARIO_HIDDEN_VALLEY_COOP]: "The Hidden Valley (Cooperative)",
  [SCENARIO_HIDDEN_VALLEY_COOP_2P]: "The Hidden Valley (Cooperative)",
  [SCENARIO_HIDDEN_VALLEY_COOP_3P]: "The Hidden Valley (Cooperative)",
  [SCENARIO_HIDDEN_VALLEY_COOP_4P]: "The Hidden Valley (Cooperative)",
  [SCENARIO_HIDDEN_VALLEY_SOLO]: "The Hidden Valley (Solo)",
  [SCENARIO_MINE_LIBERATION]: "Mine Liberation",
  [SCENARIO_MINE_LIBERATION_2P]: "Mine Liberation",
  [SCENARIO_MINE_LIBERATION_3P]: "Mine Liberation",
  [SCENARIO_MINE_LIBERATION_4P]: "Mine Liberation",
  [SCENARIO_FULL_COOPERATION]: "Full Cooperation",
  [SCENARIO_FULL_COOPERATION_2P]: "Full Cooperation",
  [SCENARIO_FULL_COOPERATION_3P]: "Full Cooperation",
  [SCENARIO_FULL_COOPERATION_4P]: "Full Cooperation",
  [SCENARIO_CONQUER_AND_HOLD]: "Conquer and Hold",
  [SCENARIO_CONQUER_AND_HOLD_2P]: "Conquer and Hold",
  [SCENARIO_CONQUER_AND_HOLD_3P]: "Conquer and Hold",
  [SCENARIO_CONQUER_AND_HOLD_4P]: "Conquer and Hold",
  [SCENARIO_CONQUER_AND_HOLD_2P_REVEALED]: "Conquer and Hold (Revealed Map)",
  [SCENARIO_CONQUER_AND_HOLD_3P_REVEALED]: "Conquer and Hold (Revealed Map)",
  [SCENARIO_CONQUER_AND_HOLD_4P_REVEALED]: "Conquer and Hold (Revealed Map)",
  [SCENARIO_DRUID_NIGHTS_2P]: "Druid Nights",
  [SCENARIO_DRUID_NIGHTS_3P]: "Druid Nights",
  [SCENARIO_DRUID_NIGHTS_4P]: "Druid Nights",
  [SCENARIO_DRUID_NIGHTS_COMPETITIVE_2P]: "Druid Nights (Competitive)",
  [SCENARIO_DRUID_NIGHTS_COMPETITIVE_3P]: "Druid Nights (Competitive)",
  [SCENARIO_DRUID_NIGHTS_COMPETITIVE_4P]: "Druid Nights (Competitive)",
  [SCENARIO_DRUID_NIGHTS_EPIC_2P]: "Druid Nights (Epic)",
  [SCENARIO_DRUID_NIGHTS_EPIC_3P]: "Druid Nights (Epic)",
  [SCENARIO_DRUID_NIGHTS_EPIC_COMPETITIVE_2P]: "Druid Nights (Epic, Competitive)",
  [SCENARIO_DRUID_NIGHTS_EPIC_COMPETITIVE_3P]: "Druid Nights (Epic, Competitive)",
  [SCENARIO_ONE_TO_RETURN_2P]: "One to Return",
  [SCENARIO_ONE_TO_RETURN_3P]: "One to Return",
  [SCENARIO_ONE_TO_RETURN_4P]: "One to Return",
  [SCENARIO_ONE_TO_RETURN_EPIC_2P]: "One to Return (Epic)",
  [SCENARIO_ONE_TO_RETURN_EPIC_3P]: "One to Return (Epic)",
  [SCENARIO_ONE_TO_RETURN_EPIC_4P]: "One to Return (Epic)",
  [SCENARIO_DUNGEON_LORDS]: "Dungeon Lords",
  [SCENARIO_DUNGEON_LORDS_2P]: "Dungeon Lords",
  [SCENARIO_DUNGEON_LORDS_3P]: "Dungeon Lords",
  [SCENARIO_DUNGEON_LORDS_4P]: "Dungeon Lords",
  [SCENARIO_VOLKARES_RETURN]: "Volkare's Return",
  [SCENARIO_VOLKARES_RETURN_1P]: "Volkare's Return",
  [SCENARIO_VOLKARES_RETURN_2P]: "Volkare's Return",
  [SCENARIO_VOLKARES_RETURN_3P]: "Volkare's Return",
  [SCENARIO_VOLKARES_RETURN_4P]: "Volkare's Return",
  [SCENARIO_VOLKARES_RETURN_BLITZ]: "Volkare's Return (Blitz)",
  [SCENARIO_VOLKARES_RETURN_BLITZ_1P]: "Volkare's Return (Blitz)",
  [SCENARIO_VOLKARES_RETURN_BLITZ_2P]: "Volkare's Return (Blitz)",
  [SCENARIO_VOLKARES_RETURN_BLITZ_3P]: "Volkare's Return (Blitz)",
  [SCENARIO_VOLKARES_RETURN_BLITZ_4P]: "Volkare's Return (Blitz)",
  [SCENARIO_VOLKARES_QUEST]: "Volkare's Quest",
  [SCENARIO_VOLKARES_QUEST_1P]: "Volkare's Quest",
  [SCENARIO_VOLKARES_QUEST_2P]: "Volkare's Quest",
  [SCENARIO_VOLKARES_QUEST_3P]: "Volkare's Quest",
  [SCENARIO_VOLKARES_QUEST_4P]: "Volkare's Quest",
};

/** Returns `true` for Volkare's Return scenario IDs (Epic and Blitz, 1p-4p). */
export function isVolkareReturnScenario(scenarioId: string | undefined): boolean {
  return (
    scenarioId === SCENARIO_VOLKARES_RETURN ||
    scenarioId === SCENARIO_VOLKARES_RETURN_1P ||
    scenarioId === SCENARIO_VOLKARES_RETURN_2P ||
    scenarioId === SCENARIO_VOLKARES_RETURN_3P ||
    scenarioId === SCENARIO_VOLKARES_RETURN_4P ||
    scenarioId === SCENARIO_VOLKARES_RETURN_BLITZ ||
    scenarioId === SCENARIO_VOLKARES_RETURN_BLITZ_1P ||
    scenarioId === SCENARIO_VOLKARES_RETURN_BLITZ_2P ||
    scenarioId === SCENARIO_VOLKARES_RETURN_BLITZ_3P ||
    scenarioId === SCENARIO_VOLKARES_RETURN_BLITZ_4P
  );
}

/** Returns `true` for Volkare's Quest scenario IDs (1p-4p). */
export function isVolkareQuestScenario(scenarioId: string | undefined): boolean {
  return (
    scenarioId === SCENARIO_VOLKARES_QUEST ||
    scenarioId === SCENARIO_VOLKARES_QUEST_1P ||
    scenarioId === SCENARIO_VOLKARES_QUEST_2P ||
    scenarioId === SCENARIO_VOLKARES_QUEST_3P ||
    scenarioId === SCENARIO_VOLKARES_QUEST_4P
  );
}

/** Returns `true` for any Volkare scenario supporting Combat/Race difficulty selectors. */
export function isVolkareScenario(scenarioId: string | undefined): boolean {
  return isVolkareReturnScenario(scenarioId) || isVolkareQuestScenario(scenarioId);
}

/** Returns `true` for One to Return scenario IDs (Standard and Epic). */
export function isOneToReturnScenario(scenarioId: string | undefined): boolean {
  return (
    scenarioId === SCENARIO_ONE_TO_RETURN_2P ||
    scenarioId === SCENARIO_ONE_TO_RETURN_3P ||
    scenarioId === SCENARIO_ONE_TO_RETURN_4P ||
    scenarioId === SCENARIO_ONE_TO_RETURN_EPIC_2P ||
    scenarioId === SCENARIO_ONE_TO_RETURN_EPIC_3P ||
    scenarioId === SCENARIO_ONE_TO_RETURN_EPIC_4P
  );
}

/** Returns `true` for Conquer and Hold scenario IDs (including Revealed Map variants). */
export function isConquerAndHoldScenario(scenarioId: string | undefined): boolean {
  return (
    scenarioId === SCENARIO_CONQUER_AND_HOLD ||
    scenarioId === SCENARIO_CONQUER_AND_HOLD_2P ||
    scenarioId === SCENARIO_CONQUER_AND_HOLD_3P ||
    scenarioId === SCENARIO_CONQUER_AND_HOLD_4P ||
    scenarioId === SCENARIO_CONQUER_AND_HOLD_2P_REVEALED ||
    scenarioId === SCENARIO_CONQUER_AND_HOLD_3P_REVEALED ||
    scenarioId === SCENARIO_CONQUER_AND_HOLD_4P_REVEALED
  );
}

/** Returns `true` for 4-player 2v2 Team Game scenario IDs. */
export function isTeamScenario(scenarioId: string | undefined): boolean {
  return (
    scenarioId === SCENARIO_FULL_CONQUEST_4P_TEAMS ||
    scenarioId === SCENARIO_FULL_CONQUEST_4P_TEAMS_2CITIES ||
    scenarioId === SCENARIO_CONQUER_AND_HOLD_4P ||
    scenarioId === SCENARIO_CONQUER_AND_HOLD_4P_REVEALED
  );
}

/** Returns `true` for any Lost Relic scenario ID (Competitive, Cooperative, or Solo). */
export function isLostRelicScenario(scenarioId: string | undefined): boolean {
  return (
    scenarioId === SCENARIO_LOST_RELIC_COMPETITIVE ||
    scenarioId === SCENARIO_LOST_RELIC_COMPETITIVE_2P ||
    scenarioId === SCENARIO_LOST_RELIC_COMPETITIVE_3P ||
    scenarioId === SCENARIO_LOST_RELIC_COMPETITIVE_4P ||
    scenarioId === SCENARIO_LOST_RELIC_COOP ||
    scenarioId === SCENARIO_LOST_RELIC_COOP_2P ||
    scenarioId === SCENARIO_LOST_RELIC_COOP_3P ||
    scenarioId === SCENARIO_LOST_RELIC_COOP_4P ||
    scenarioId === SCENARIO_LOST_RELIC_SOLO
  );
}

/** Returns `true` for any Life and Death scenario ID (Competitive, Cooperative, or Solo). */
export function isLifeAndDeathScenario(scenarioId: string | undefined): boolean {
  return (
    scenarioId === SCENARIO_LIFE_AND_DEATH_COMPETITIVE ||
    scenarioId === SCENARIO_LIFE_AND_DEATH_COMPETITIVE_2P ||
    scenarioId === SCENARIO_LIFE_AND_DEATH_COMPETITIVE_3P ||
    scenarioId === SCENARIO_LIFE_AND_DEATH_COMPETITIVE_4P ||
    scenarioId === SCENARIO_LIFE_AND_DEATH_COOP ||
    scenarioId === SCENARIO_LIFE_AND_DEATH_COOP_2P ||
    scenarioId === SCENARIO_LIFE_AND_DEATH_COOP_3P ||
    scenarioId === SCENARIO_LIFE_AND_DEATH_COOP_4P ||
    scenarioId === SCENARIO_LIFE_AND_DEATH_SOLO
  );
}

/** Returns `true` for any Realm of the Dead scenario ID (Competitive, Cooperative, or Solo). */
export function isRealmOfTheDeadScenario(scenarioId: string | undefined): boolean {
  return (
    scenarioId === SCENARIO_REALM_OF_THE_DEAD_COMP ||
    scenarioId === SCENARIO_REALM_OF_THE_DEAD_COMP_2P ||
    scenarioId === SCENARIO_REALM_OF_THE_DEAD_COMP_3P ||
    scenarioId === SCENARIO_REALM_OF_THE_DEAD_COMP_4P ||
    scenarioId === SCENARIO_REALM_OF_THE_DEAD_COOP ||
    scenarioId === SCENARIO_REALM_OF_THE_DEAD_COOP_2P ||
    scenarioId === SCENARIO_REALM_OF_THE_DEAD_COOP_3P ||
    scenarioId === SCENARIO_REALM_OF_THE_DEAD_COOP_4P ||
    scenarioId === SCENARIO_REALM_OF_THE_DEAD_SOLO
  );
}

/** Returns `true` for any Hidden Valley scenario ID (Competitive, Cooperative, or Solo). */
export function isHiddenValleyScenario(scenarioId: string | undefined): boolean {
  return (
    scenarioId === SCENARIO_HIDDEN_VALLEY_COMP ||
    scenarioId === SCENARIO_HIDDEN_VALLEY_COMP_2P ||
    scenarioId === SCENARIO_HIDDEN_VALLEY_COMP_3P ||
    scenarioId === SCENARIO_HIDDEN_VALLEY_COMP_4P ||
    scenarioId === SCENARIO_HIDDEN_VALLEY_COOP ||
    scenarioId === SCENARIO_HIDDEN_VALLEY_COOP_2P ||
    scenarioId === SCENARIO_HIDDEN_VALLEY_COOP_3P ||
    scenarioId === SCENARIO_HIDDEN_VALLEY_COOP_4P ||
    scenarioId === SCENARIO_HIDDEN_VALLEY_SOLO
  );
}

/** Returns `true` for scenarios that support the Balanced Development scoring variant. */
export function supportsBalancedDevelopment(scenarioId: ScenarioId): boolean {
  return (
    scenarioId === SCENARIO_FULL_COOPERATION_2P ||
    scenarioId === SCENARIO_FULL_COOPERATION_3P ||
    scenarioId === SCENARIO_FULL_COOPERATION_4P ||
    scenarioId === SCENARIO_LOST_RELIC_COOP_2P ||
    scenarioId === SCENARIO_LOST_RELIC_COOP_3P ||
    scenarioId === SCENARIO_LOST_RELIC_COOP_4P ||
    scenarioId === SCENARIO_LIFE_AND_DEATH_COOP_2P ||
    scenarioId === SCENARIO_LIFE_AND_DEATH_COOP_3P ||
    scenarioId === SCENARIO_LIFE_AND_DEATH_COOP_4P ||
    scenarioId === SCENARIO_REALM_OF_THE_DEAD_COOP_2P ||
    scenarioId === SCENARIO_REALM_OF_THE_DEAD_COOP_3P ||
    scenarioId === SCENARIO_REALM_OF_THE_DEAD_COOP_4P ||
    scenarioId === SCENARIO_HIDDEN_VALLEY_COOP_2P ||
    scenarioId === SCENARIO_HIDDEN_VALLEY_COOP_3P ||
    scenarioId === SCENARIO_HIDDEN_VALLEY_COOP_4P
  );
}

/**
 * Returns the city tile count (`1`, `2`, or `3`) for scenarios eligible for the
 * Megapolis variant, or `null` when Megapolis is disallowed (non-enterable, destroyed,
 * friendly safe-haven, 4+ cities, or Volkare scenarios).
 */
export function getMegapolisCityCount(scenarioId: string | undefined): 1 | 2 | 3 | null {
  switch (scenarioId) {
    case SCENARIO_ONE_TO_RETURN_2P:
      return 1;
    case SCENARIO_SOLO_CONQUEST:
    case SCENARIO_FULL_CONQUEST_2P:
    case SCENARIO_FULL_CONQUEST_4P_TEAMS_2CITIES:
    case SCENARIO_BLITZ_CONQUEST_2P:
    case SCENARIO_ONE_TO_RETURN_3P:
    case SCENARIO_ONE_TO_RETURN_EPIC_2P:
      return 2;
    case SCENARIO_FULL_CONQUEST_3P:
    case SCENARIO_BLITZ_CONQUEST_3P:
    case SCENARIO_FULL_COOPERATION_2P:
    case SCENARIO_ONE_TO_RETURN_4P:
    case SCENARIO_ONE_TO_RETURN_EPIC_3P:
      return 3;
    default:
      return null;
  }
}

// === Expansion IDs ===
export const EXPANSION_LOST_LEGION = "lost_legion" as const;
export const EXPANSION_KRANG = "krang" as const;
export const EXPANSION_SHADES_OF_TEZLA = "shades_of_tezla" as const;

export type ExpansionId =
  | typeof EXPANSION_LOST_LEGION
  | typeof EXPANSION_KRANG
  | typeof EXPANSION_SHADES_OF_TEZLA;

export const ALL_EXPANSIONS: readonly ExpansionId[] = [
  EXPANSION_LOST_LEGION,
  EXPANSION_KRANG,
  EXPANSION_SHADES_OF_TEZLA,
] as const;

/** Add the preset's required expansions without changing manual setup preferences. */
export function getScenarioExpansions(
  scenarioId: string | undefined,
  selected: readonly ExpansionId[] = [],
): readonly ExpansionId[] {
  const withTezla =
    (isLostRelicScenario(scenarioId) ||
      isLifeAndDeathScenario(scenarioId) ||
      isRealmOfTheDeadScenario(scenarioId) ||
      isHiddenValleyScenario(scenarioId)) &&
    !selected.includes(EXPANSION_SHADES_OF_TEZLA)
      ? [...selected, EXPANSION_SHADES_OF_TEZLA]
      : selected;
  const needsLostLegion =
    scenarioId === SCENARIO_FIRST_RECONNAISSANCE_5P ||
    scenarioId === SCENARIO_FULL_CONQUEST_5P ||
    scenarioId === SCENARIO_BLITZ_CONQUEST_5P ||
    scenarioId === SCENARIO_FULL_COOPERATION_4P ||
    scenarioId === SCENARIO_LOST_RELIC_COOP_4P ||
    isVolkareScenario(scenarioId);
  return needsLostLegion && !withTezla.includes(EXPANSION_LOST_LEGION)
    ? [...withTezla, EXPANSION_LOST_LEGION]
    : withTezla;
}

export const EXPANSION_DISPLAY_NAMES: Record<ExpansionId, string> = {
  [EXPANSION_LOST_LEGION]: "The Lost Legion",
  [EXPANSION_KRANG]: "Krang",
  [EXPANSION_SHADES_OF_TEZLA]: "Shades of Tezla",
};
