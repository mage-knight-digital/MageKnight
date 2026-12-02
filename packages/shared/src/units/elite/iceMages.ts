/**
 * Ice Mages unit definition
 *
 * Abilities:
 * 1. Ice Attack 4 OR Ice Block 4 - choice ability (free)
 * 2. (Blue Mana) Siege Ice Attack 4 - mana-powered siege
 * 3. Gain blue mana token + blue crystal - resource generation (free)
 */

import { ELEMENT_ICE } from "../../elements.js";
import { RESIST_ICE } from "../../enemies/index.js";
import type { UnitDefinition } from "../types.js";
import {
  UNIT_TYPE_ELITE,
  RECRUIT_SITE_MAGE_TOWER,
  RECRUIT_SITE_MONASTERY,
  UNIT_ABILITY_ATTACK,
  UNIT_ABILITY_BLOCK,
  UNIT_ABILITY_SIEGE_ATTACK,
  UNIT_ABILITY_EFFECT,
} from "../constants.js";
import { UNIT_ICE_MAGES } from "../ids.js";
import { MANA_BLUE } from "../../ids.js";

const ICE_MAGES_GAIN_MANA_CRYSTAL = "ice_mages_gain_mana_crystal";

export const ICE_MAGES: UnitDefinition = {
  id: UNIT_ICE_MAGES,
  name: "Ice Mages",
  type: UNIT_TYPE_ELITE,
  level: 3,
  influence: 9,
  armor: 4,
  resistances: [RESIST_ICE],
  recruitSites: [RECRUIT_SITE_MAGE_TOWER, RECRUIT_SITE_MONASTERY],
  abilities: [
    { type: UNIT_ABILITY_ATTACK, value: 4, element: ELEMENT_ICE },
    { type: UNIT_ABILITY_BLOCK, value: 4, element: ELEMENT_ICE },
    { type: UNIT_ABILITY_SIEGE_ATTACK, value: 4, element: ELEMENT_ICE, manaCost: MANA_BLUE },
    // Resource generation: Gain blue mana + blue crystal (no mana cost, no combat required)
    {
      type: UNIT_ABILITY_EFFECT,
      effectId: ICE_MAGES_GAIN_MANA_CRYSTAL,
      displayName: "Gain Blue Mana + Crystal",
      requiresCombat: false,
    },
  ],
  copies: 2,
};
