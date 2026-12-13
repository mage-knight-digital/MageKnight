/**
 * DamageAssignmentPanel - who takes the damage when you could hide behind a unit.
 *
 * Every answer is a legal action. The engine works out what armor absorbs and
 * how many wounds are left.
 */

import { useCallback, useMemo } from "react";
import { createPortal } from "react-dom";
import { HERO_NAMES, getUnit } from "@mage-knight/shared";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { formatUnitDisplayName } from "../../rust/legalActionUtils";
import type { LegalAction } from "../../rust/types";
import { ChoicePlates, type ChoicePlate } from "../ChoicePlates";
import { TableQuestion } from "../TableQuestion";

interface UnitAction {
  readonly unitInstanceId: string;
  readonly action: LegalAction;
}

interface DamageAssignmentPanelProps {
  readonly enemyName?: string;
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

export function DamageAssignmentPanel({
  enemyName,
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
      const armor = unit && getUnit(unit.unitId)?.armor;
      return {
        id: `unit-${unitInstanceId}`,
        text: [
          nameUnit(unitInstanceId),
          armor !== undefined && `armor ${armor}`,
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
            id: "hero",
            text: `${HERO_NAMES[player.hero] ?? player.hero}, armor ${player.armor}`,
            testId: "damage-take-all-btn",
            onChoose: () => onSendAction(heroAction),
          }]
        : [];
    return [...hero, ...units, ...payments];
  }, [heroAction, onPayThugsInfluence, onSendAction, player, thugsPaymentActions, unitActions]);

  const handleSelect = useCallback((id: string) => plates.find((plate) => plate.id === id)?.onChoose(), [plates]);

  return createPortal(
    <TableQuestion testId="damage-assignment-panel">
      <ChoicePlates
        question={enemyName ? `Who takes the damage from ${enemyName}?` : "Who takes the damage?"}
        plates={plates}
        onSelect={handleSelect}
        onCancel={onCancel}
      />
    </TableQuestion>,
    document.body
  );
}
