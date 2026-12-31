import { useEffect, useRef, useState } from "react";
import {
  COMBAT_PHASE_ASSIGN_DAMAGE,
  ELEMENT_COLD_FIRE,
  ELEMENT_FIRE,
  ELEMENT_ICE,
  ELEMENT_PHYSICAL,
} from "@mage-knight/shared";
import type { ClientCombatAccumulator, ClientCombatState } from "../../rust/types";
import { playSound, type SoundEvent } from "../../utils/audioManager";
import { IMPACT_ELEMENT_SIEGE, type CombatImpactElement } from "./combatVfx";
import {
  EFFECT_ATTACK,
  EFFECT_BLOCK,
  EFFECT_DAMAGE,
  type CombatEffect,
} from "./PixiScreenEffects";

const EFFECT_DURATION_MS = 650;
const DEFEAT_SFX_STAGGER_MS = 55;
const VICTORY_SFX_STAGGER_MS = 140;

export const DEV_VFX_PREVIEW_BLOCK = "block" as const;
export const DEV_VFX_PREVIEW_WOUND = "wound" as const;
export const DEV_VFX_PREVIEW_DEFEAT = "defeat" as const;
export const DEV_VFX_PREVIEW_VICTORY = "victory" as const;

export type DevCombatVfxPreviewKind =
  | CombatImpactElement
  | typeof DEV_VFX_PREVIEW_BLOCK
  | typeof DEV_VFX_PREVIEW_WOUND
  | typeof DEV_VFX_PREVIEW_DEFEAT
  | typeof DEV_VFX_PREVIEW_VICTORY;

const previewListeners = new Set<(kind: DevCombatVfxPreviewKind) => void>();

/** Dispatch a dev-only combat VFX preview onto the currently mounted CombatOverlay (called from PlaytestTab). */
export function dispatchDevCombatVfxPreview(kind: DevCombatVfxPreviewKind): void {
  for (const listener of previewListeners) {
    listener(kind);
  }
}

const ELEMENT_HIT_SOUNDS: Readonly<Record<CombatImpactElement, SoundEvent>> = {
  [ELEMENT_PHYSICAL]: "combatHitPhysical",
  [ELEMENT_FIRE]: "combatHitFire",
  [ELEMENT_ICE]: "combatHitIce",
  [ELEMENT_COLD_FIRE]: "combatHitColdFire",
  [IMPACT_ELEMENT_SIEGE]: "combatHitSiege",
};

interface FightMarks {
  readonly wounds: number;
  readonly blocked: number;
  readonly defeated: number;
  readonly fameGained: number;
  readonly isCombatWon: boolean;
  readonly blockedIds: ReadonlySet<string>;
  readonly defeatedIds: ReadonlySet<string>;
  readonly remainingDamageById: ReadonlyMap<string, number>;
}

function readMarks(combat: ClientCombatState): FightMarks {
  const blockedIds = new Set<string>();
  const defeatedIds = new Set<string>();
  const remainingDamageById = new Map<string, number>();
  for (const enemy of combat.enemies) {
    if (enemy.isBlocked) blockedIds.add(enemy.instanceId);
    if (enemy.isDefeated) defeatedIds.add(enemy.instanceId);
    const rem = (enemy.attacksDamageRemaining ?? []).reduce(
      (sum, atk) => sum + atk.remainingDamage,
      0,
    );
    remainingDamageById.set(enemy.instanceId, rem);
  }
  return {
    wounds: combat.woundsThisCombat,
    blocked: blockedIds.size,
    defeated: defeatedIds.size,
    fameGained: combat.fameGained,
    isCombatWon: combat.isCombatWon,
    blockedIds,
    defeatedIds,
    remainingDamageById,
  };
}

/** Pick the highest positive elemental delta (tie-break: cold_fire > fire > ice > physical). */
function pickDominantElementDelta(deltas: {
  readonly coldFire: number;
  readonly fire: number;
  readonly ice: number;
  readonly physical: number;
}): CombatImpactElement {
  const candidates: readonly (readonly [CombatImpactElement, number])[] = [
    [ELEMENT_COLD_FIRE, deltas.coldFire],
    [ELEMENT_FIRE, deltas.fire],
    [ELEMENT_ICE, deltas.ice],
    [ELEMENT_PHYSICAL, deltas.physical],
  ];
  let bestElement: CombatImpactElement = ELEMENT_PHYSICAL;
  let bestDelta = 0;
  for (const [element, delta] of candidates) {
    if (delta > bestDelta) {
      bestDelta = delta;
      bestElement = element;
    }
  }
  return bestElement;
}

/** Determine dominant attack element consumed between previous and current accumulator snapshots. */
export function resolveAttackImpactElement(
  prevAcc: ClientCombatAccumulator | undefined,
  currAcc: ClientCombatAccumulator | undefined,
): CombatImpactElement {
  if (!prevAcc || !currAcc) return ELEMENT_PHYSICAL;
  if (prevAcc.attack.siege > currAcc.attack.siege) {
    return IMPACT_ELEMENT_SIEGE;
  }
  const prevNormal = prevAcc.attack.normalElements;
  const prevRanged = prevAcc.attack.rangedElements;
  const prevSiege = prevAcc.attack.siegeElements;
  const currNormal = currAcc.attack.normalElements;
  const currRanged = currAcc.attack.rangedElements;
  const currSiege = currAcc.attack.siegeElements;

  return pickDominantElementDelta({
    coldFire: Math.max(
      0,
      prevNormal.coldFire +
        prevRanged.coldFire +
        prevSiege.coldFire -
        (currNormal.coldFire + currRanged.coldFire + currSiege.coldFire),
    ),
    fire: Math.max(
      0,
      prevNormal.fire +
        prevRanged.fire +
        prevSiege.fire -
        (currNormal.fire + currRanged.fire + currSiege.fire),
    ),
    ice: Math.max(
      0,
      prevNormal.ice +
        prevRanged.ice +
        prevSiege.ice -
        (currNormal.ice + currRanged.ice + currSiege.ice),
    ),
    physical: Math.max(
      0,
      prevNormal.physical +
        prevRanged.physical +
        prevSiege.physical -
        (currNormal.physical + currRanged.physical + currSiege.physical),
    ),
  });
}

/** Determine dominant block element consumed between previous and current accumulator snapshots. */
export function resolveBlockImpactElement(
  prevAcc: ClientCombatAccumulator | undefined,
  currAcc: ClientCombatAccumulator | undefined,
): CombatImpactElement {
  if (!prevAcc || !currAcc) return ELEMENT_PHYSICAL;
  return pickDominantElementDelta({
    coldFire: Math.max(0, prevAcc.blockElements.coldFire - currAcc.blockElements.coldFire),
    fire: Math.max(0, prevAcc.blockElements.fire - currAcc.blockElements.fire),
    ice: Math.max(0, prevAcc.blockElements.ice - currAcc.blockElements.ice),
    physical: Math.max(0, prevAcc.blockElements.physical - currAcc.blockElements.physical),
  });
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
  readonly justDamagedByIds: readonly string[];
  readonly fameDelta: number;
  readonly woundDelta: number;
  readonly justWonCombat: boolean;
  readonly impactElement: CombatImpactElement;
  readonly defeatedFameById: Readonly<Record<string, number>>;
}

const EMPTY_IDS: readonly string[] = [];
const EMPTY_FAME_MAP: Readonly<Record<string, number>> = {};

/**
 * Diff combat state & accumulator snapshots to drive elemental combat VFX,
 * multi-kill +N Fame popups, recoil/lunge, stage shake, and procedural combat audio.
 */
export function useCombatEffects(
  combat: ClientCombatState,
  accumulator?: ClientCombatAccumulator,
): CombatEffectsState {
  const [marks, setMarks] = useState(() => readMarks(combat));
  const [seenCombat, setSeenCombat] = useState(combat);
  const [prevAccumulator, setPrevAccumulator] = useState<ClientCombatAccumulator | undefined>(
    accumulator,
  );
  const [current, setCurrent] = useState<CombatEffectsState>({
    effect: null,
    count: 0,
    justDefeatedIds: EMPTY_IDS,
    justBlockedIds: EMPTY_IDS,
    justDamagedByIds: EMPTY_IDS,
    fameDelta: 0,
    woundDelta: 0,
    justWonCombat: false,
    impactElement: ELEMENT_PHYSICAL,
    defeatedFameById: EMPTY_FAME_MAP,
  });

  if (seenCombat !== combat) {
    const nextMarks = readMarks(combat);
    const effect = getNewEffect(marks, nextMarks);

    const justDefeatedIds: string[] = [];
    const defeatedFameById: Record<string, number> = {};
    for (const enemy of combat.enemies) {
      if (enemy.isDefeated && !marks.defeatedIds.has(enemy.instanceId)) {
        justDefeatedIds.push(enemy.instanceId);
        defeatedFameById[enemy.instanceId] = enemy.fame;
      }
    }

    const justBlockedIds: string[] = [];
    for (const id of nextMarks.blockedIds) {
      if (!marks.blockedIds.has(id)) justBlockedIds.push(id);
    }

    const woundDelta = Math.max(0, nextMarks.wounds - marks.wounds);
    const fameDelta = Math.max(0, nextMarks.fameGained - marks.fameGained);
    const justWonCombat = !marks.isCombatWon && nextMarks.isCombatWon;

    const justDamagedByIds: string[] = [];
    for (const [id, nextRem] of nextMarks.remainingDamageById) {
      const prevRem = marks.remainingDamageById.get(id) ?? 0;
      if (nextRem < prevRem) {
        justDamagedByIds.push(id);
      }
    }
    if (woundDelta > 0 && justDamagedByIds.length === 0 && combat.phase === COMBAT_PHASE_ASSIGN_DAMAGE) {
      const striker = combat.enemies.find((e) => !e.isDefeated && !e.isBlocked);
      if (striker) {
        justDamagedByIds.push(striker.instanceId);
      }
    }

    const impactElement =
      justDefeatedIds.length > 0
        ? resolveAttackImpactElement(prevAccumulator, accumulator)
        : justBlockedIds.length > 0
          ? resolveBlockImpactElement(prevAccumulator, accumulator)
          : ELEMENT_PHYSICAL;

    setSeenCombat(combat);
    setMarks(nextMarks);
    setPrevAccumulator(accumulator);

    if (
      effect ||
      justDefeatedIds.length > 0 ||
      justBlockedIds.length > 0 ||
      justDamagedByIds.length > 0 ||
      justWonCombat
    ) {
      setCurrent({
        effect,
        count: current.count + 1,
        justDefeatedIds,
        justBlockedIds,
        justDamagedByIds,
        fameDelta,
        woundDelta,
        justWonCombat,
        impactElement,
        defeatedFameById,
      });
    }
  } else if (prevAccumulator !== accumulator) {
    setPrevAccumulator(accumulator);
  }

  const combatRef = useRef(combat);
  useEffect(() => {
    combatRef.current = combat;
  }, [combat]);

  // Listener for PlaytestTab's dev-only Combat VFX Preview buttons (idle/no-op unless PlaytestTab dispatches).
  useEffect(() => {
    const onPreview = (kind: DevCombatVfxPreviewKind) => {
      const activeCombat = combatRef.current;
      const targetEnemy =
        activeCombat.enemies.find((enemy) => !enemy.isDefeated) ?? activeCombat.enemies[0];
      const allEnemies = activeCombat.enemies;

      setCurrent((prev) => {
        const nextCount = prev.count + 1;
        if (kind === DEV_VFX_PREVIEW_BLOCK) {
          return {
            effect: EFFECT_BLOCK,
            count: nextCount,
            justDefeatedIds: EMPTY_IDS,
            justBlockedIds: targetEnemy ? [targetEnemy.instanceId] : EMPTY_IDS,
            justDamagedByIds: EMPTY_IDS,
            fameDelta: 0,
            woundDelta: 0,
            justWonCombat: false,
            impactElement: ELEMENT_PHYSICAL,
            defeatedFameById: EMPTY_FAME_MAP,
          };
        }
        if (kind === DEV_VFX_PREVIEW_WOUND) {
          return {
            effect: EFFECT_DAMAGE,
            count: nextCount,
            justDefeatedIds: EMPTY_IDS,
            justBlockedIds: EMPTY_IDS,
            justDamagedByIds: targetEnemy ? [targetEnemy.instanceId] : EMPTY_IDS,
            fameDelta: 0,
            woundDelta: 2,
            justWonCombat: false,
            impactElement: ELEMENT_PHYSICAL,
            defeatedFameById: EMPTY_FAME_MAP,
          };
        }
        if (kind === DEV_VFX_PREVIEW_VICTORY) {
          return {
            effect: EFFECT_ATTACK,
            count: nextCount,
            justDefeatedIds: EMPTY_IDS,
            justBlockedIds: EMPTY_IDS,
            justDamagedByIds: EMPTY_IDS,
            fameDelta: 0,
            woundDelta: 0,
            justWonCombat: true,
            impactElement: ELEMENT_PHYSICAL,
            defeatedFameById: EMPTY_FAME_MAP,
          };
        }
        if (kind === DEV_VFX_PREVIEW_DEFEAT) {
          const ids = allEnemies.map((enemy) => enemy.instanceId);
          const fameMap: Record<string, number> = {};
          let totalFame = 0;
          for (const enemy of allEnemies) {
            fameMap[enemy.instanceId] = enemy.fame;
            totalFame += enemy.fame;
          }
          return {
            effect: EFFECT_ATTACK,
            count: nextCount,
            justDefeatedIds: ids,
            justBlockedIds: EMPTY_IDS,
            justDamagedByIds: EMPTY_IDS,
            fameDelta: totalFame,
            woundDelta: 0,
            justWonCombat: false,
            impactElement: ELEMENT_PHYSICAL,
            defeatedFameById: fameMap,
          };
        }
        // Elemental attack preview (Physical / Fire / Ice / Cold Fire / Siege)
        const targetId = targetEnemy?.instanceId;
        const fame = targetEnemy?.fame ?? 0;
        return {
          effect: EFFECT_ATTACK,
          count: nextCount,
          justDefeatedIds: targetId ? [targetId] : EMPTY_IDS,
          justBlockedIds: EMPTY_IDS,
          justDamagedByIds: EMPTY_IDS,
          fameDelta: fame,
          woundDelta: 0,
          justWonCombat: false,
          impactElement: kind,
          defeatedFameById: targetId ? { [targetId]: fame } : EMPTY_FAME_MAP,
        };
      });
    };
    previewListeners.add(onPreview);
    return () => {
      previewListeners.delete(onPreview);
    };
  }, []);

  // Trigger procedural combat SFX cleanly once per diff count
  useEffect(() => {
    if (current.count === 0) return;
    const timers: ReturnType<typeof setTimeout>[] = [];

    if (current.woundDelta > 0) {
      playSound("combatWound");
    }
    if (current.justBlockedIds.length > 0) {
      playSound("combatBlock");
    }
    if (current.justDefeatedIds.length > 0) {
      playSound(ELEMENT_HIT_SOUNDS[current.impactElement]);
      timers.push(setTimeout(() => playSound("combatDefeat"), DEFEAT_SFX_STAGGER_MS));
    }
    if (current.justWonCombat) {
      timers.push(setTimeout(() => playSound("combatVictory"), VICTORY_SFX_STAGGER_MS));
    }

    return () => {
      for (const id of timers) clearTimeout(id);
    };
  }, [
    current.count,
    current.woundDelta,
    current.justBlockedIds.length,
    current.justDefeatedIds.length,
    current.impactElement,
    current.justWonCombat,
  ]);

  useEffect(() => {
    if (current.count === 0) return;
    const timer = setTimeout(
      () =>
        setCurrent((latest) => ({
          ...latest,
          effect: null,
          justDefeatedIds: EMPTY_IDS,
          justBlockedIds: EMPTY_IDS,
          justDamagedByIds: EMPTY_IDS,
          fameDelta: 0,
          woundDelta: 0,
          justWonCombat: false,
          defeatedFameById: EMPTY_FAME_MAP,
        })),
      EFFECT_DURATION_MS,
    );
    return () => clearTimeout(timer);
  }, [current.count]);

  return current;
}
