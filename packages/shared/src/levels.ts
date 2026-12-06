/**
 * Level system constants and types
 */

// Fame thresholds for each level
export const LEVEL_THRESHOLDS = [
  0, // Level 1 (start)
  3, // Level 2
  8, // Level 3
  14, // Level 4
  21, // Level 5
  29, // Level 6
  38, // Level 7
  48, // Level 8
  59, // Level 9
  71, // Level 10
] as const;

// Level up rewards
export const LEVEL_UP_TYPE_ODD = "odd" as const; // Levels 3, 5, 7, 9: +command slot, +armor/hand
export const LEVEL_UP_TYPE_EVEN = "even" as const; // Levels 2, 4, 6, 8, 10: +skill, +advanced action

export type LevelUpType = typeof LEVEL_UP_TYPE_ODD | typeof LEVEL_UP_TYPE_EVEN;
