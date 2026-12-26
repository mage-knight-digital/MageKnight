import { formatEntityName } from "@mage-knight/shared";
import { extractMagicalSealActions } from "../../rust/legalActionUtils";
import type { MagicalSeal } from "../../rust/generated";
import type { LegalAction } from "../../rust/types";

export interface MagicalSealControlsProps {
  readonly magicalSeals?: readonly MagicalSeal[];
  readonly legalActions: LegalAction[];
  readonly epoch: number;
  readonly onDispatch: (action: LegalAction, epoch: number) => void;
}

/** Inline free-action controls to permanently break the lowest remaining Magical Seal. */
export function MagicalSealControls({
  magicalSeals,
  legalActions,
  epoch,
  onDispatch,
}: MagicalSealControlsProps) {
  const sealActions = extractMagicalSealActions(legalActions);
  if (sealActions.length === 0) return null;

  const lowestSeal = magicalSeals?.[0];
  const capHint = lowestSeal
    ? ` (unlocks row ${lowestSeal.row}, currently capped at ${Math.max(0, lowestSeal.threshold - 1)} Fame)`
    : "";

  return (
    <div className="turn-plate__moves" data-testid="magical-seal-controls">
      {sealActions.map(({ row, manaColor, action }) => {
        const colorName = formatEntityName(manaColor);
        return (
          <button
            key={`${row}-${manaColor}`}
            className="turn-plate__btn"
            type="button"
            data-testid={`break-seal-${row}-${manaColor}`}
            title={`Pay 1 ${colorName} mana to permanently discard the row ${row} seal${capHint}`}
            onClick={() => onDispatch(action, epoch)}
          >
            Break Row {row} Seal ({colorName})
          </button>
        );
      })}
    </div>
  );
}
