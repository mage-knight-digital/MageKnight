import { useEffect, useState } from "react";
import type { ClientCombatState } from "@mage-knight/shared";
import { EFFECT_ATTACK, EFFECT_BLOCK, EFFECT_DAMAGE, type CombatEffect } from "./PixiScreenEffects";

const EFFECT_DURATION_MS = 550;

interface FightMarks {
  readonly wounds: number;
  readonly blocked: number;
  readonly defeated: number;
}

function readMarks(combat: ClientCombatState): FightMarks {
  return {
    wounds: combat.woundsThisCombat,
    blocked: combat.enemies.filter((enemy) => enemy.isBlocked).length,
    defeated: combat.enemies.filter((enemy) => enemy.isDefeated).length,
  };
}

/** Which blow just landed, going by what changed on the table. */
export function getNewEffect(before: FightMarks, after: FightMarks): CombatEffect | null {
  if (after.wounds > before.wounds) return EFFECT_DAMAGE;
  if (after.defeated > before.defeated) return EFFECT_ATTACK;
  return after.blocked > before.blocked ? EFFECT_BLOCK : null;
}

/** Flash once the engine confirms a hit, a block or a kill. The count restarts a repeated effect. */
export function useCombatEffects(combat: ClientCombatState): { readonly effect: CombatEffect | null; readonly count: number } {
  const [marks, setMarks] = useState(() => readMarks(combat));
  const [seenCombat, setSeenCombat] = useState(combat);
  const [current, setCurrent] = useState<{ effect: CombatEffect | null; count: number }>({ effect: null, count: 0 });

  if (seenCombat !== combat) {
    const nextMarks = readMarks(combat);
    const effect = getNewEffect(marks, nextMarks);
    setSeenCombat(combat);
    setMarks(nextMarks);
    if (effect) setCurrent({ effect, count: current.count + 1 });
  }

  useEffect(() => {
    if (current.count === 0) return;
    const timer = setTimeout(() => setCurrent((latest) => ({ ...latest, effect: null })), EFFECT_DURATION_MS);
    return () => clearTimeout(timer);
  }, [current.count]);

  return current;
}
