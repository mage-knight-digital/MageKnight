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

export interface LevelStats {
  readonly armor: number;
  readonly handLimit: number;
  readonly commandSlots: number;
}

/**
 * Canonical hero Armor, Hand Limit, and Command Token slots for a given level (1-10).
 * Matches `mk_data::levels::get_level_stats` in Rust.
 */
export function getLevelStats(level: number): LevelStats {
  if (level <= 2) {
    return { armor: 2, handLimit: 5, commandSlots: 1 };
  }
  if (level <= 4) {
    return { armor: 3, handLimit: 5, commandSlots: 2 };
  }
  if (level <= 6) {
    return { armor: 3, handLimit: 6, commandSlots: 3 };
  }
  if (level <= 8) {
    return { armor: 4, handLimit: 6, commandSlots: 4 };
  }
  return { armor: 4, handLimit: 7, commandSlots: 5 };
}
