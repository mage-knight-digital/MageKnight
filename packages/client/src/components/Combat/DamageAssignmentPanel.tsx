/**
 * DamageAssignmentPanel - who takes the damage when you could hide behind a unit.
 *
 * Every answer is a legal action. The engine works out what armor absorbs and
 * how many wounds are left, and says how much of the attack is still to be taken.
 */

import { useCallback, useMemo } from "react";
import { createPortal } from "react-dom";
import { HERO_NAMES, getUnit } from "@mage-knight/shared";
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

const HERO_PLATE_ID = "hero";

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
      return {
        id: `unit-${unitInstanceId}`,
        text: [
          nameUnit(unitInstanceId),
          definition && `armor ${definition.armor}`,
          resists && attackDamage && `resists ${getElementInfo(attackDamage.element).name.toLowerCase()}`,
          unit?.wounded && "already wounded",
        ].filter(Boolean).join(", "),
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
    const hero: readonly DamagePlate[] =
      heroAction && player
        ? [{
            id: HERO_PLATE_ID,
            text: `${HERO_NAMES[player.hero] ?? player.hero}, armor ${player.armor}`,
            testId: "damage-take-all-btn",
            onChoose: () => onSendAction(heroAction),
          }]
        : [];
    return [...hero, ...units, ...payments];
  }, [attackDamage, heroAction, onPayThugsInfluence, onSendAction, player, thugsPaymentActions, unitActions]);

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
