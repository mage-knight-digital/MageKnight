import { LEVEL_THRESHOLDS } from "@mage-knight/shared";
import { actionData, actionType, type LegalAction } from "../../rust/types";

const USE_SKILL = "UseSkill" as const;
const RETURN_INTERACTIVE_SKILL = "ReturnInteractiveSkill" as const;

export interface SkillActions {
  /** Skills that can be used now, by id. */
  readonly usable: ReadonlyMap<string, LegalAction>;
  /** Skills lying in the middle of the table that can be turned down for their effect. */
  readonly returnable: ReadonlyMap<string, LegalAction>;
}

export function extractSkillActions(actions: readonly LegalAction[]): SkillActions {
  const usable = new Map<string, LegalAction>();
  const returnable = new Map<string, LegalAction>();
  for (const action of actions) {
    const type = actionType(action);
    if (type !== USE_SKILL && type !== RETURN_INTERACTIVE_SKILL) continue;
    const skillId = actionData(action)?.["skill_id"] as string;
    (type === USE_SKILL ? usable : returnable).set(skillId, action);
  }
  return { usable, returnable };
}

/**
 * Fame needed for the next level, or null at the top of the track. Fame can run
 * ahead of the level while a level-up waits for the end of the turn.
 */
export function getNextLevelFame(level: number, fame: number): number | null {
  return LEVEL_THRESHOLDS.slice(level).find((threshold) => threshold > fame) ?? null;
}
