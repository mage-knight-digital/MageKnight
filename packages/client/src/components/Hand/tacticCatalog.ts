/**
 * Canonical engine-verified metadata catalog for all 12 Mage Knight Day & Night Tactics.
 *
 * Verified against `packages/engine-rs/crates/mk-data/src/tactics.rs` and engine handlers.
 */

import {
  TACTIC_EARLY_BIRD,
  TACTIC_FROM_THE_DUSK,
  TACTIC_GREAT_START,
  TACTIC_LONG_NIGHT,
  TACTIC_MANA_SEARCH,
  TACTIC_MANA_STEAL,
  TACTIC_MIDNIGHT_MEDITATION,
  TACTIC_PLANNING,
  TACTIC_PREPARATION,
  TACTIC_RETHINK,
  TACTIC_SPARING_POWER,
  TACTIC_THE_RIGHT_MOMENT,
  TIME_OF_DAY_DAY,
  TIME_OF_DAY_NIGHT,
  type TacticId,
  type TimeOfDay,
} from "@mage-knight/shared";
import type { ClientStolenDie } from "../../rust/types";

export type TacticLifecycleKind =
  | "passive"
  | "on_pick"
  | "hold_die"
  | "activatable"
  | "per_turn"
  | "before_turn"
  | "on_empty_deck";

export interface TacticMetadata {
  readonly id: TacticId;
  readonly name: string;
  readonly order: number;
  readonly timeOfDay: TimeOfDay;
  /** Compact footer label shown under each tactic card in TacticRow. */
  readonly shortTiming: string;
  /** Full timing badge shown inside the Tactic Detail Plate and HeroMat closer. */
  readonly timingLabel: string;
  /** Engine-verified plain-English rules text (zero label glue). */
  readonly summary: string;
  /** Short activation detail shown in TurnPlate FreeMoves when actionable. */
  readonly actionDetail?: string;
  readonly lifecycle: TacticLifecycleKind;
}

export const TACTIC_CATALOG: Readonly<Record<TacticId, TacticMetadata>> = {
  // --- Day Tactics (#1 - #6) ---
  [TACTIC_EARLY_BIRD]: {
    id: TACTIC_EARLY_BIRD,
    name: "Early Bird",
    order: 1,
    timeOfDay: TIME_OF_DAY_DAY,
    shortTiming: "Turn order",
    timingLabel: "Turn order",
    summary: "Go first this round. No special ability.",
    lifecycle: "passive",
  },
  [TACTIC_RETHINK]: {
    id: TACTIC_RETHINK,
    name: "Rethink",
    order: 2,
    timeOfDay: TIME_OF_DAY_DAY,
    shortTiming: "On pick",
    timingLabel: "On pick",
    summary:
      "Discard up to 3 cards (including Wounds) from your hand, draw that many, then shuffle your discard pile into your Deed deck.",
    lifecycle: "on_pick",
  },
  [TACTIC_MANA_STEAL]: {
    id: TACTIC_MANA_STEAL,
    name: "Mana Steal",
    order: 3,
    timeOfDay: TIME_OF_DAY_DAY,
    shortTiming: "Hold die",
    timingLabel: "On pick, use any turn",
    summary:
      "Take one basic-color mana die from the Source onto this tactic. Spend it on any one turn this Day, then reroll and return it.",
    lifecycle: "hold_die",
  },
  [TACTIC_PLANNING]: {
    id: TACTIC_PLANNING,
    name: "Planning",
    order: 4,
    timeOfDay: TIME_OF_DAY_DAY,
    shortTiming: "End of turn",
    timingLabel: "End of each turn",
    summary:
      "If you have at least 2 cards in hand before drawing at end of turn, draw as if your hand limit were 1 higher.",
    lifecycle: "passive",
  },
  [TACTIC_GREAT_START]: {
    id: TACTIC_GREAT_START,
    name: "Great Start",
    order: 5,
    timeOfDay: TIME_OF_DAY_DAY,
    shortTiming: "On pick",
    timingLabel: "On pick",
    summary: "Immediately draw 2 cards from your Deed deck.",
    lifecycle: "on_pick",
  },
  [TACTIC_THE_RIGHT_MOMENT]: {
    id: TACTIC_THE_RIGHT_MOMENT,
    name: "The Right Moment",
    order: 6,
    timeOfDay: TIME_OF_DAY_DAY,
    shortTiming: "Extra turn",
    timingLabel: "Use on your turn",
    summary:
      "Once this Day during your turn, activate to take another turn immediately after this one.",
    actionDetail: "Take another turn immediately after this one",
    lifecycle: "activatable",
  },

  // --- Night Tactics (#1 - #6) ---
  [TACTIC_FROM_THE_DUSK]: {
    id: TACTIC_FROM_THE_DUSK,
    name: "From the Dusk",
    order: 1,
    timeOfDay: TIME_OF_DAY_NIGHT,
    shortTiming: "Turn order",
    timingLabel: "Turn order",
    summary: "Go first this round. No special ability.",
    lifecycle: "passive",
  },
  [TACTIC_LONG_NIGHT]: {
    id: TACTIC_LONG_NIGHT,
    name: "Long Night",
    order: 2,
    timeOfDay: TIME_OF_DAY_NIGHT,
    shortTiming: "Empty deck",
    timingLabel: "When deck empties",
    summary:
      "Once this Night when your Deed deck is empty while drawing, shuffle 3 random cards from your discard pile back into your deck.",
    lifecycle: "on_empty_deck",
  },
  [TACTIC_MANA_SEARCH]: {
    id: TACTIC_MANA_SEARCH,
    name: "Mana Search",
    order: 3,
    timeOfDay: TIME_OF_DAY_NIGHT,
    shortTiming: "Reroll dice",
    timingLabel: "Once per turn",
    summary:
      "Before using mana from the Source, reroll up to 2 Source dice (must include gold depleted dice first).",
    actionDetail: "Reroll up to 2 Source dice",
    lifecycle: "per_turn",
  },
  [TACTIC_MIDNIGHT_MEDITATION]: {
    id: TACTIC_MIDNIGHT_MEDITATION,
    name: "Midnight Meditation",
    order: 4,
    timeOfDay: TIME_OF_DAY_NIGHT,
    shortTiming: "Reshuffle",
    timingLabel: "Before a turn",
    summary:
      "Once this Night before your turn begins, shuffle up to 5 cards (including Wounds) into your deck and draw that many.",
    actionDetail: "Shuffle up to 5 cards into your deck and draw",
    lifecycle: "activatable",
  },
  [TACTIC_PREPARATION]: {
    id: TACTIC_PREPARATION,
    name: "Preparation",
    order: 5,
    timeOfDay: TIME_OF_DAY_NIGHT,
    shortTiming: "On pick",
    timingLabel: "On pick",
    summary: "Search your Deed deck, put any 1 card into your hand, and reshuffle your deck.",
    lifecycle: "on_pick",
  },
  [TACTIC_SPARING_POWER]: {
    id: TACTIC_SPARING_POWER,
    name: "Sparing Power",
    order: 6,
    timeOfDay: TIME_OF_DAY_NIGHT,
    shortTiming: "Stash cards",
    timingLabel: "Before each turn",
    summary:
      "Before each turn, either stash the top card of your Deed deck face down under this tactic, or take all stashed cards into hand and spend this tactic.",
    lifecycle: "before_turn",
  },
};

export function getTacticMetadata(tacticId: string | null | undefined): TacticMetadata | null {
  if (!tacticId) return null;
  return Object.prototype.hasOwnProperty.call(TACTIC_CATALOG, tacticId)
    ? TACTIC_CATALOG[tacticId as TacticId]
    : null;
}

export interface HeldTacticStatus {
  readonly label: string;
  readonly detail: string;
  readonly isSpent: boolean;
  readonly isActionable: boolean;
}

/**
 * Derive crisp held-tactic status for `HeroMat` (distinguishing spent `on_pick` tactics
 * from still-active passive/ready tactics).
 */
export function resolveHeldTacticStatus(params: {
  readonly tacticId: string;
  readonly tacticFlipped: boolean;
  readonly stolenManaDie: ClientStolenDie | null | undefined;
  readonly canActivateNow: boolean;
  readonly isPendingPickEffect?: boolean;
}): HeldTacticStatus {
  const { tacticId, tacticFlipped, stolenManaDie, canActivateNow, isPendingPickEffect = false } =
    params;
  const meta = getTacticMetadata(tacticId);

  if (canActivateNow) {
    return {
      label: "Use now",
      detail: "Click to activate now",
      isSpent: false,
      isActionable: true,
    };
  }

  if (tacticFlipped) {
    return {
      label: "Used",
      detail: "Already used this round",
      isSpent: true,
      isActionable: false,
    };
  }

  if (!meta) {
    return {
      label: "Active",
      detail: "Held for this round",
      isSpent: false,
      isActionable: false,
    };
  }

  switch (meta.lifecycle) {
    case "on_pick":
      if (isPendingPickEffect) {
        return {
          label: "Resolving",
          detail: "Resolving on pick effect",
          isSpent: false,
          isActionable: false,
        };
      }
      return {
        label: "Used",
        detail: "Already resolved when picked",
        isSpent: true,
        isActionable: false,
      };
    case "hold_die":
      if (stolenManaDie && !stolenManaDie.isUsed) {
        return {
          label: "Die held",
          detail: `Holds a ${stolenManaDie.color} mana die for any turn`,
          isSpent: false,
          isActionable: false,
        };
      }
      return {
        label: "Used",
        detail: "Stolen die already spent this Day",
        isSpent: true,
        isActionable: false,
      };
    case "passive":
      return {
        label: "Passive",
        detail:
          meta.id === TACTIC_PLANNING
            ? "Triggers automatically at end of turn"
            : "Sets your turn order for this round",
        isSpent: false,
        isActionable: false,
      };
    case "before_turn":
      return {
        label: "Active",
        detail: "Prompts before each turn this Night",
        isSpent: false,
        isActionable: false,
      };
    case "on_empty_deck":
      return {
        label: "Ready",
        detail: "Triggers automatically when your Deed deck empties",
        isSpent: false,
        isActionable: false,
      };
    case "per_turn":
      return {
        label: "Used this turn",
        detail: "Available once per turn before using Source mana",
        isSpent: false,
        isActionable: false,
      };
    case "activatable":
      return {
        label: "Ready",
        detail:
          meta.id === TACTIC_MIDNIGHT_MEDITATION
            ? "Available before starting a turn this Night"
            : "Available during your turn this Day",
        isSpent: false,
        isActionable: false,
      };
  }
}
