/**
 * Heroes unit definition
 */

import { ELEMENT_PHYSICAL } from "../../elements.js";
import type { UnitDefinition } from "../types.js";
import {
  UNIT_TYPE_ELITE,
  RECRUIT_SITE_VILLAGE,
  RECRUIT_SITE_KEEP,
  RECRUIT_SITE_CITY,
  UNIT_ABILITY_ATTACK,
  UNIT_ABILITY_BLOCK,
  UNIT_ABILITY_INFLUENCE,
} from "../constants.js";
import { UNIT_HEROES } from "../ids.js";

export const HEROES: UnitDefinition = {
  id: UNIT_HEROES,
  name: "Heroes",
  type: UNIT_TYPE_ELITE,
  level: 3,
  influence: 9,
  armor: 5,
  resistances: [],
  recruitSites: [RECRUIT_SITE_VILLAGE, RECRUIT_SITE_KEEP, RECRUIT_SITE_CITY],
  abilities: [
    { type: UNIT_ABILITY_ATTACK, value: 5, element: ELEMENT_PHYSICAL },
    { type: UNIT_ABILITY_BLOCK, value: 5, element: ELEMENT_PHYSICAL },
    { type: UNIT_ABILITY_INFLUENCE, value: 5 },
  ],
  copies: 1,
};
