import { useEffect, useState } from "react";
import type { ClientCombatState } from "../../rust/types";
import { EFFECT_ATTACK, EFFECT_BLOCK, EFFECT_DAMAGE, type CombatEffect } from "./PixiScreenEffects";

const EFFECT_DURATION_MS = 650;

interface FightMarks {
  readonly wounds: number;
  readonly blocked: number;
  readonly defeated: number;
  readonly fameGained: number;
  readonly blockedIds: ReadonlySet<string>;
  readonly defeatedIds: ReadonlySet<string>;
}

function readMarks(combat: ClientCombatState): FightMarks {
  const blockedIds = new Set<string>();
  const defeatedIds = new Set<string>();
  for (const enemy of combat.enemies) {
    if (enemy.isBlocked) blockedIds.add(enemy.instanceId);
    if (enemy.isDefeated) defeatedIds.add(enemy.instanceId);
  }
  return {
    wounds: combat.woundsThisCombat,
    blocked: blockedIds.size,
    defeated: defeatedIds.size,
    fameGained: combat.fameGained,
    blockedIds,
    defeatedIds,
  };
}

/** Which blow just landed, going by what changed on the table. */
export function getNewEffect(
  before: Pick<FightMarks, "wounds" | "blocked" | "defeated">,
  after: Pick<FightMarks, "wounds" | "blocked" | "defeated">,
): CombatEffect | null {
  if (after.wounds > before.wounds) return EFFECT_DAMAGE;
  if (after.defeated > before.defeated) return EFFECT_ATTACK;
  return after.blocked > before.blocked ? EFFECT_BLOCK : null;
}

export interface CombatEffectsState {
  readonly effect: CombatEffect | null;
  readonly count: number;
  readonly justDefeatedIds: readonly string[];
  readonly justBlockedIds: readonly string[];
  readonly fameDelta: number;
}

const EMPTY_IDS: readonly string[] = [];

/** Flash once the engine confirms a hit, a block or a kill. The count restarts a repeated effect. */
export function useCombatEffects(combat: ClientCombatState): CombatEffectsState {
  const [marks, setMarks] = useState(() => readMarks(combat));
  const [seenCombat, setSeenCombat] = useState(combat);
  const [current, setCurrent] = useState<CombatEffectsState>({
    effect: null,
    count: 0,
    justDefeatedIds: EMPTY_IDS,
    justBlockedIds: EMPTY_IDS,
    fameDelta: 0,
  });

  if (seenCombat !== combat) {
    const nextMarks = readMarks(combat);
    const effect = getNewEffect(marks, nextMarks);
    const justDefeatedIds: string[] = [];
    for (const id of nextMarks.defeatedIds) {
      if (!marks.defeatedIds.has(id)) justDefeatedIds.push(id);
    }
    const justBlockedIds: string[] = [];
    for (const id of nextMarks.blockedIds) {
      if (!marks.blockedIds.has(id)) justBlockedIds.push(id);
    }
    const fameDelta = Math.max(0, nextMarks.fameGained - marks.fameGained);
    setSeenCombat(combat);
    setMarks(nextMarks);
    if (effect || justDefeatedIds.length > 0 || justBlockedIds.length > 0) {
      setCurrent({
        effect,
        count: current.count + 1,
        justDefeatedIds,
        justBlockedIds,
        fameDelta,
      });
    }
  }

  useEffect(() => {
    if (current.count === 0) return;
    const timer = setTimeout(
      () =>
        setCurrent((latest) => ({
          ...latest,
          effect: null,
          justDefeatedIds: EMPTY_IDS,
          justBlockedIds: EMPTY_IDS,
          fameDelta: 0,
        })),
      EFFECT_DURATION_MS,
    );
    return () => clearTimeout(timer);
  }, [current.count]);

  return current;
}
