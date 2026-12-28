import { getLevelStats, LEVEL_THRESHOLDS } from "@mage-knight/shared";
import { actionData, actionType, type LegalAction } from "../../rust/types";

const USE_SKILL = "UseSkill" as const;
const RETURN_INTERACTIVE_SKILL = "ReturnInteractiveSkill" as const;
const FLIP_SKILL_BACK = "FlipSkillBack" as const;

export interface SkillActions {
  /** Skills that can be used now, by id. */
  readonly usable: ReadonlyMap<string, LegalAction>;
  /** Skills lying in the middle of the table that can be turned down for their effect. */
  readonly returnable: ReadonlyMap<string, LegalAction>;
  /** Flipped skills whose special flip-back trigger can be activated now, by id. */
  readonly flippable: ReadonlyMap<string, LegalAction>;
}

export function extractSkillActions(actions: readonly LegalAction[]): SkillActions {
  const usable = new Map<string, LegalAction>();
  const returnable = new Map<string, LegalAction>();
  const flippable = new Map<string, LegalAction>();
  for (const action of actions) {
    const type = actionType(action);
    if (type !== USE_SKILL && type !== RETURN_INTERACTIVE_SKILL && type !== FLIP_SKILL_BACK) continue;
    const skillId = actionData(action)?.["skill_id"] as string;
    const target = type === USE_SKILL ? usable : type === RETURN_INTERACTIVE_SKILL ? returnable : flippable;
    target.set(skillId, action);
  }
  return { usable, returnable, flippable };
}

/**
 * Usable skills granted temporarily (e.g. a Circlet-borrowed Invocation charge)
 * that are not in the player's owned `skills` list.
 */
export function extractBorrowedUsableSkills(
  usable: ReadonlyMap<string, LegalAction>,
  ownedSkills: readonly string[],
): readonly [string, LegalAction][] {
  return [...usable].filter(([skillId]) => !ownedSkills.includes(skillId));
}

/**
 * Fame needed for the next level, or null at the top of the track. Fame can run
 * ahead of the level while a level-up waits for the end of the turn.
 */
export function getNextLevelFame(level: number, fame: number): number | null {
  return LEVEL_THRESHOLDS.slice(level).find((threshold) => threshold > fame) ?? null;
}

export interface LevelProgressionInfo {
  readonly currentLevel: number;
  readonly currentFame: number;
  readonly currentFloor: number;
  /** The next level the player will advance to (level + 1), or null at max level (10). */
  readonly nextLevel: number | null;
  /** Fame threshold for `nextLevel` (or the next unreached threshold when not pending). */
  readonly nextThreshold: number | null;
  /** Number of levels already earned by Fame waiting for end-of-turn level-up resolution. */
  readonly pendingLevelUps: number;
  /** Progress fraction [0, 1] from current level floor toward `nextThreshold` (1 when pending or maxed). */
  readonly progressFraction: number;
  /** Plain-English summary of what `nextLevel` unlocks (derived from canonical `@mage-knight/shared` stats). */
  readonly nextUnlockLabel: string | null;
}

/** Describe what reaching `targetLevel` (2..10) unlocks using canonical `getLevelStats`. */
export function describeLevelUnlock(targetLevel: number): string | null {
  if (targetLevel < 2 || targetLevel > LEVEL_THRESHOLDS.length) return null;
  if (targetLevel % 2 === 0) {
    return "Skill and Action";
  }
  const prev = getLevelStats(targetLevel - 1);
  const next = getLevelStats(targetLevel);
  const gains: string[] = [];
  if (next.armor > prev.armor) {
    gains.push(`Armor ${next.armor}`);
  }
  if (next.handLimit > prev.handLimit) {
    gains.push(`Hand ${next.handLimit}`);
  }
  if (next.commandSlots > prev.commandSlots) {
    gains.push("Command slot");
  }
  return gains.join(", ");
}

/**
 * Compute Fame progress bar fill, pending level-up count, and next unlock forecast
 * directly from canonical `LEVEL_THRESHOLDS` and `getLevelStats`.
 */
export function getLevelProgressionInfo(level: number, fame: number): LevelProgressionInfo {
  const clampedLevel = Math.max(1, Math.min(level, LEVEL_THRESHOLDS.length));
  const currentFloor = LEVEL_THRESHOLDS[clampedLevel - 1] ?? 0;
  const remainingThresholds = LEVEL_THRESHOLDS.slice(clampedLevel);

  if (remainingThresholds.length === 0) {
    return {
      currentLevel: clampedLevel,
      currentFame: fame,
      currentFloor,
      nextLevel: null,
      nextThreshold: null,
      pendingLevelUps: 0,
      progressFraction: 1,
      nextUnlockLabel: null,
    };
  }

  const pendingLevelUps = remainingThresholds.filter((threshold) => fame >= threshold).length;
  const nextLevel = clampedLevel + 1;
  const nextThreshold = remainingThresholds[0] ?? null;
  const nextUnlockLabel = describeLevelUnlock(nextLevel);

  if (pendingLevelUps > 0 || nextThreshold === null) {
    return {
      currentLevel: clampedLevel,
      currentFame: fame,
      currentFloor,
      nextLevel,
      nextThreshold,
      pendingLevelUps,
      progressFraction: 1,
      nextUnlockLabel,
    };
  }

  const span = Math.max(1, nextThreshold - currentFloor);
  const rawProgress = (fame - currentFloor) / span;
  const progressFraction = Math.max(0, Math.min(1, rawProgress));

  return {
    currentLevel: clampedLevel,
    currentFame: fame,
    currentFloor,
    nextLevel,
    nextThreshold,
    pendingLevelUps: 0,
    progressFraction,
    nextUnlockLabel,
  };
}
