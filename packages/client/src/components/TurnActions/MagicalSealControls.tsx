import { formatEntityName } from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { extractMagicalSealActions } from "../../rust/legalActionUtils";

/**
 * Free action controls for breaking the lowest active Magical Seal on the Fame track.
 * Mounted inside the turn plate so it works seamlessly during normal turns and combat.
 */
export function MagicalSealControls() {
  const { legalActions, sendAction, epoch } = useGame();
  const sealActions = extractMagicalSealActions(legalActions);

  if (sealActions.length === 0) return null;

  return (
    <div className="turn-plate__moves" data-testid="magical-seal-controls">
      {sealActions.map(({ row, manaColor, action }) => (
        <button
          key={`${row}-${manaColor}`}
          className="turn-plate__btn"
          type="button"
          data-testid={`remove-magical-seal-${row}-${manaColor}`}
          title={`Pay 1 ${formatEntityName(manaColor)} mana to permanently remove the Magical Seal on row ${row}`}
          onClick={() => sendAction(action, epoch)}
        >
          Break Row {row} Seal ({formatEntityName(manaColor)} mana)
        </button>
      ))}
    </div>
  );
}
