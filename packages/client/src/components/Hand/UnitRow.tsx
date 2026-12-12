/**
 * UnitRow - your units, side by side in front of you where the hand lies.
 *
 * A unit that can do something now has a light rim: pick it and its abilities
 * stand above it. Spent and wounded units say so. The last place in the row is
 * the next Command token.
 */

import { useState, type CSSProperties } from "react";
import { UNIT_STATE_READY, getUnit } from "@mage-knight/shared";
import type { ClientPlayerUnit } from "../../rust/types";
import { useViewport } from "../../hooks/useViewport";
import type { UnitActivation } from "../../rust/legalActionUtils";
import { CARD_FAN_BASE_SCALE, type CardFanViewMode } from "../../utils/cardFanLayout";
import { formatCardName } from "../../utils/formatCardName";
import { getTableMiddle } from "../../utils/tableLayout";
import { CARD_ASPECT } from "../CardInteraction/cardStageGeometry";
import { getPieceStyle, PIECE_UNIT } from "../PiecePicker/pieceFace";
import { UnitAbilityMenu } from "./UnitAbilityMenu";
import "./UnitRow.css";

/** A Command token is gained at each of these levels. */
const COMMAND_TOKEN_LEVELS = [1, 3, 5, 7, 9];
const FOCUS_HEIGHT_SHARE = 0.46;
const UNIT_GAP = 10;

interface UnitRowProps {
  readonly units: readonly ClientPlayerUnit[];
  readonly commandTokens: number;
  readonly viewMode: CardFanViewMode;
  readonly activations: ReadonlyMap<string, readonly UnitActivation[]>;
  readonly openUnitId: string | null;
  readonly onOpenChange: (unitInstanceId: string | null) => void;
}

function describeCondition(unit: ClientPlayerUnit & { readonly woundCount?: number }): string | null {
  const isSpent = unit.state !== UNIT_STATE_READY;
  const wound = !unit.wounded ? null : (unit.woundCount ?? 1) > 1 ? "2 Wounds" : "Wounded";
  if (wound && isSpent) return `${wound}, spent`;
  return wound ?? (isSpent ? "Spent" : null);
}

function describeNextPlace(unitCount: number, commandTokens: number): string | null {
  if (unitCount < commandTokens) return unitCount === 0 ? "Recruit your first Unit at a village" : "Room for another Unit";
  const level = COMMAND_TOKEN_LEVELS[commandTokens];
  return level === undefined ? null : `Room for another Unit at level ${level}`;
}

export function UnitRow({ units, commandTokens, viewMode, activations, openUnitId, onOpenChange }: UnitRowProps) {
  const viewport = useViewport();
  const [raisedId, setRaisedId] = useState<string | null>(null);
  if (viewMode === "board") return null;

  const nextPlace = describeNextPlace(units.length, commandTokens);
  const places = units.length + (nextPlace ? 1 : 0);
  const isFocus = viewMode === "focus";
  const middleWidth = getTableMiddle(viewport).width;
  const rowWidth = isFocus || middleWidth <= UNIT_GAP * places ? viewport.width * 0.94 : middleWidth;
  const widest = Math.max(1, rowWidth / Math.max(places, 1) - UNIT_GAP);
  const tallest = viewport.height * (isFocus ? FOCUS_HEIGHT_SHARE : CARD_FAN_BASE_SCALE);
  const height = Math.max(1, Math.round(Math.min(tallest, widest / CARD_ASPECT)));
  const size = { height, width: Math.max(1, Math.round(height * CARD_ASPECT)) };

  return (
    <ul className={`unit-row ${isFocus ? "unit-row--focus" : ""}`} aria-label="Your units" style={{ gap: UNIT_GAP }}>
      {units.map((unit) => {
        const unitActivations = activations.get(unit.instanceId) ?? [];
        const canAct = unitActivations.length > 0;
        const isOpen = openUnitId === unit.instanceId;
        const condition = describeCondition(unit);
        const name = getUnit(unit.unitId)?.name ?? formatCardName(unit.unitId);
        const className = [
          "unit-row__unit",
          canAct && "unit-row__unit--ready",
          condition && "unit-row__unit--out",
          isOpen && "unit-row__unit--open",
        ].filter(Boolean).join(" ");
        return (
          <li key={unit.instanceId} className={raisedId === unit.instanceId ? "unit-row__place--raised" : undefined}>
            {isOpen && (
              <UnitAbilityMenu
                unitInstanceId={unit.instanceId}
                unitId={unit.unitId}
                activations={unitActivations}
                onClose={() => onOpenChange(null)}
              />
            )}
            <button
              type="button"
              className={className}
              style={{ ...getPieceStyle(PIECE_UNIT, unit.unitId, height), "--raise-by": isFocus ? 1 : 1.75 } as CSSProperties}
              aria-label={condition ? `${name}, ${condition}` : name}
              aria-expanded={canAct ? isOpen : undefined}
              data-unit-instance-id={unit.instanceId}
              onPointerEnter={() => setRaisedId(unit.instanceId)}
              onPointerLeave={() => setRaisedId(null)}
              onClick={() => canAct && onOpenChange(isOpen ? null : unit.instanceId)}
            >
              {condition && <span className="unit-row__condition">{condition}</span>}
            </button>
          </li>
        );
      })}
      {nextPlace && <li className="unit-row__empty" style={size}>{nextPlace}</li>}
    </ul>
  );
}
