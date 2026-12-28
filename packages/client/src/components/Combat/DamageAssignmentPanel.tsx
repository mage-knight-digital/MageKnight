/**
 * DamageAssignmentPanel - who takes the damage when you could hide behind a unit.
 *
 * Every answer is a legal action. The engine works out what armor absorbs and
 * how many wounds are left, and says how much of the attack is still to be taken.
 */

import { useCallback, useMemo } from "react";
import { createPortal } from "react-dom";
import { HERO_NAMES, getUnit, type ResistanceType } from "@mage-knight/shared";
import { UI_ART } from "../../assets/ui";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { formatUnitDisplayName } from "../../rust/legalActionUtils";
import type { ClientEnemyAttackDamage, LegalAction } from "../../rust/types";
import { formatDamageAmount, getElementInfo, hasCarryover, resistsElement } from "../../utils/enemyAttacks";
import { ChoicePlates, type ChoicePlate } from "../ChoicePlates";
import { TableQuestion } from "../TableQuestion";

interface UnitAction {
  readonly unitInstanceId: string;
  readonly action: LegalAction;
}

interface DamageAssignmentPanelProps {
  readonly enemyName?: string;
  /** The engine's incoming and remaining damage for this attack; absent in old replays. */
  readonly attackDamage?: ClientEnemyAttackDamage;
  /** Wounds already added to the hero's hand during this combat (for exact Knockout preview). */
  readonly priorWoundsThisCombat?: number;
  readonly heroAction?: LegalAction;
  readonly unitActions: readonly UnitAction[];
  readonly thugsPaymentActions?: readonly UnitAction[];
  readonly onPayThugsInfluence?: (action: LegalAction) => void;
  readonly onSendAction: (action: LegalAction) => void;
  readonly onCancel?: () => void;
}

interface DamagePlate extends ChoicePlate {
  readonly onChoose: () => void;
}

export interface HeroDamageOutcome {
  readonly woundsToHand: number;
  readonly poisonToDiscard: number;
  readonly isKnockout: boolean;
  readonly isParalyze: boolean;
  readonly summary: string;
  readonly knockoutWarning?: string;
}

export interface UnitDamageOutcome {
  readonly damageAbsorbed: number;
  readonly remainingDamage: number;
  readonly unharmed: boolean;
  readonly unitWounded: boolean;
  readonly unitPoisoned: boolean;
  readonly unitDestroyed: boolean;
  readonly summary: string;
}

const HERO_PLATE_ID = "hero";

/** Canonical hero damage preview mirroring mk-engine `resolve_hero_damage` & `is_knockout_triggered`. */
export function computeHeroDamageOutcome(
  attackDamage: ClientEnemyAttackDamage,
  heroArmor: number,
  handLimit: number,
  priorWoundsThisCombat = 0,
): HeroDamageOutcome {
  const woundsToHand =
    attackDamage.remainingDamage <= 0 || heroArmor <= 0
      ? 0
      : Math.ceil(attackDamage.remainingDamage / heroArmor);
  const poisonToDiscard = attackDamage.isPoison ? woundsToHand : 0;
  const isKnockout =
    woundsToHand > 0 && handLimit > 0 && priorWoundsThisCombat + woundsToHand >= handLimit;
  const isParalyze = attackDamage.isParalyze && woundsToHand > 0;

  const woundLabel = woundsToHand === 1 ? "1 Wound to hand" : `${woundsToHand} Wounds to hand`;
  const parts: string[] = [woundsToHand === 0 ? "No Wounds" : woundLabel];
  if (poisonToDiscard > 0) {
    parts.push(`+${poisonToDiscard} Poison to discard`);
  }
  if (isParalyze && !isKnockout) {
    parts.push("Paralyze discards non-wound cards");
  }

  return {
    woundsToHand,
    poisonToDiscard,
    isKnockout,
    isParalyze,
    summary: parts.join(", "),
    knockoutWarning: isKnockout ? "Knocked out: remaining hand discarded" : undefined,
  };
}

/** Canonical unit damage preview mirroring mk-engine `calculate_unit_damage`. */
export function computeUnitDamageOutcome(
  attackDamage: ClientEnemyAttackDamage,
  unitArmor: number,
  unitResistances: readonly ResistanceType[],
  isAlreadyWounded: boolean,
  usedResistanceThisCombat = false,
): UnitDamageOutcome {
  const remaining = Math.max(0, attackDamage.remainingDamage);
  if (remaining === 0) {
    return {
      damageAbsorbed: 0,
      remainingDamage: 0,
      unharmed: true,
      unitWounded: false,
      unitPoisoned: false,
      unitDestroyed: false,
      summary: "No damage left",
    };
  }

  const canResist =
    !isAlreadyWounded &&
    !usedResistanceThisCombat &&
    resistsElement(unitResistances, attackDamage.element);

  let leftover: number;
  if (canResist) {
    const afterResist = Math.max(0, remaining - unitArmor);
    if (afterResist === 0) {
      return {
        damageAbsorbed: remaining,
        remainingDamage: 0,
        unharmed: true,
        unitWounded: false,
        unitPoisoned: false,
        unitDestroyed: false,
        summary: `Absorbs ${remaining}, unharmed`,
      };
    }
    leftover = Math.max(0, afterResist - unitArmor);
  } else {
    leftover = Math.max(0, remaining - unitArmor);
  }

  const damageAbsorbed = remaining - leftover;
  const unitDestroyed = attackDamage.isParalyze || isAlreadyWounded;
  const unitWounded = !unitDestroyed;
  const unitPoisoned = unitWounded && attackDamage.isPoison;

  const statusText = unitDestroyed
    ? attackDamage.isParalyze
      ? "destroyed by Paralyze"
      : "destroyed"
    : unitPoisoned
      ? "wounded (2 Poison wounds)"
      : "wounded";
  const leftoverText = leftover > 0 ? `${leftover} damage left` : "all damage absorbed";

  return {
    damageAbsorbed,
    remainingDamage: leftover,
    unharmed: false,
    unitWounded,
    unitPoisoned,
    unitDestroyed,
    summary: `Absorbs ${damageAbsorbed}, ${statusText}, ${leftoverText}`,
  };
}

/** "5 of 8 Physical damage left, Brutal" or "8 Fire damage, Poison". */
export function describeAttackDamage(attackDamage: ClientEnemyAttackDamage): string {
  const { element, isBrutal, isPoison, isParalyze } = attackDamage;
  const amount = formatDamageAmount(attackDamage, `${getElementInfo(element).name} damage`);
  const left = hasCarryover(attackDamage) ? `${amount} left` : amount;
  return [left, isBrutal && "Brutal", isPoison && "Poison", isParalyze && "Paralyze"]
    .filter(Boolean)
    .join(", ");
}

export function DamageAssignmentPanel({
  enemyName,
  attackDamage,
  priorWoundsThisCombat = 0,
  heroAction,
  unitActions,
  thugsPaymentActions = [],
  onPayThugsInfluence,
  onSendAction,
  onCancel,
}: DamageAssignmentPanelProps) {
  const player = useMyPlayer();

  const plates = useMemo((): readonly DamagePlate[] => {
    const findUnit = (id: string) => player?.units.find((unit) => unit.instanceId === id);
    const nameUnit = (id: string) => formatUnitDisplayName(findUnit(id)?.unitId ?? id);

    const units = unitActions.map(({ unitInstanceId, action }): DamagePlate => {
      const unit = findUnit(unitInstanceId);
      const definition = unit && getUnit(unit.unitId);
      const resists =
        definition && attackDamage && resistsElement(definition.resistances, attackDamage.element);
      const outcome =
        definition && attackDamage
          ? computeUnitDamageOutcome(
              attackDamage,
              definition.armor,
              definition.resistances,
              Boolean(unit?.wounded),
            )
          : null;
      return {
        id: `unit-${unitInstanceId}`,
        text: [
          nameUnit(unitInstanceId),
          definition && `armor ${definition.armor}`,
          resists && attackDamage && `resists ${getElementInfo(attackDamage.element).name.toLowerCase()}`,
          unit?.wounded && "already wounded",
        ].filter(Boolean).join(", "),
        detail: outcome?.summary,
        secondaryDetail: outcome?.unitDestroyed ? "Unit will be destroyed" : undefined,
        secondaryDetailTone: outcome?.unitDestroyed ? "danger" : undefined,
        testId: `assign-unit-${unitInstanceId}`,
        onChoose: () => onSendAction(action),
      };
    });
    const payments = !onPayThugsInfluence
      ? []
      : thugsPaymentActions.map(({ unitInstanceId, action }): DamagePlate => ({
          id: `pay-${unitInstanceId}`,
          text: `Pay 2 Influence so ${nameUnit(unitInstanceId)} can take damage this combat`,
          testId: `pay-thugs-${unitInstanceId}`,
          onChoose: () => onPayThugsInfluence(action),
        }));
    const heroOutcome =
      heroAction && player && attackDamage
        ? computeHeroDamageOutcome(
            attackDamage,
            player.armor,
            player.handLimit,
            priorWoundsThisCombat,
          )
        : null;
    const hero: readonly DamagePlate[] =
      heroAction && player
        ? [{
            id: HERO_PLATE_ID,
            text: `${HERO_NAMES[player.hero] ?? player.hero}, armor ${player.armor}`,
            detail: heroOutcome?.summary,
            secondaryDetail: heroOutcome?.knockoutWarning,
            secondaryDetailTone: heroOutcome?.isKnockout ? "danger" : undefined,
            testId: "damage-take-all-btn",
            onChoose: () => onSendAction(heroAction),
          }]
        : [];
    return [...hero, ...units, ...payments];
  }, [attackDamage, heroAction, onPayThugsInfluence, onSendAction, player, priorWoundsThisCombat, thugsPaymentActions, unitActions]);

  const handleSelect = useCallback((id: string) => plates.find((plate) => plate.id === id)?.onChoose(), [plates]);

  const isHeroOnly = plates.length > 0 && plates.every((plate) => plate.id === HERO_PLATE_ID);
  const isPartlyTaken = attackDamage !== undefined && hasCarryover(attackDamage);
  const note = [
    attackDamage && describeAttackDamage(attackDamage),
    isHeroOnly && isPartlyTaken && "Only your hero can take the rest.",
  ].filter(Boolean).join(". ");

  return createPortal(
    <TableQuestion testId="damage-assignment-panel">
      <ChoicePlates
        question={enemyName ? `Who takes the damage from ${enemyName}?` : "Who takes the damage?"}
        note={note || undefined}
        medallionSrc={UI_ART.woundSealMedallion}
        tone="alert"
        plates={plates}
        onSelect={handleSelect}
        onCancel={onCancel}
      />
    </TableQuestion>,
    document.body
  );
}
