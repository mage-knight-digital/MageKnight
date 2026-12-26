/**
 * UnitRow - your units, side by side in front of you where the hand lies.
 *
 * A unit that can do something now has a light rim: pick it and its abilities
 * stand above it. Spent and wounded units say so. The last place in the row is
 * the next Command token.
 */

import { useState, type CSSProperties } from "react";
import { formatEntityName, UNIT_STATE_READY, getUnit } from "@mage-knight/shared";
import type { BannerAttachment } from "../../rust/generated/BannerAttachment";
import type { ClientPlayerUnit } from "../../rust/types";
import { useViewport } from "../../hooks/useViewport";
import type { UnitActivation } from "../../rust/legalActionUtils";
import { CARD_FAN_BASE_SCALE, type CardFanViewMode } from "../../utils/cardFanLayout";
import { getTableMiddle } from "../../utils/tableLayout";
import { CARD_ASPECT } from "../CardInteraction/cardStageGeometry";
import { getPieceStyle, PIECE_UNIT } from "../PiecePicker/pieceFace";
import { UnitAbilityMenu } from "./UnitAbilityMenu";
import "./UnitRow.css";

/** A Command token is gained at each of these levels. */
const COMMAND_TOKEN_LEVELS = [1, 3, 5, 7, 9];
const FOCUS_HEIGHT_SHARE = 0.46;
const FOCUS_BOTTOM_SHARE = 0.24;
const ROW_PADDING_BOTTOM = 10;
const MENU_GAP = 13;
const VIEWPORT_MARGIN = 12;
const MENU_MIN_ABOVE_HEIGHT = 320;
const UNIT_GAP = 10;

export interface UnitAbilityMenuLayout {
  readonly placement: "above" | "viewport";
  readonly maxHeight: number;
}

/** Keep the ability menu inside the viewport; fall back to viewport centering in focus mode or short screens. */
export function getUnitAbilityMenuLayout(
  viewport: { readonly width: number; readonly height: number },
  isFocus: boolean,
  unitHeight: number,
): UnitAbilityMenuLayout {
  const rowBottom = isFocus ? viewport.height * FOCUS_BOTTOM_SHARE : 0;
  const availableAbove = Math.floor(
    viewport.height - rowBottom - ROW_PADDING_BOTTOM - unitHeight - MENU_GAP - VIEWPORT_MARGIN,
  );
  if (availableAbove >= MENU_MIN_ABOVE_HEIGHT) {
    return { placement: "above", maxHeight: availableAbove };
  }
  return {
    placement: "viewport",
    maxHeight: Math.max(120, Math.floor(viewport.height - VIEWPORT_MARGIN * 2)),
  };
}

interface UnitRowProps {
  readonly units: readonly ClientPlayerUnit[];
  readonly attachedBanners?: readonly BannerAttachment[];
  readonly commandTokens: number;
  readonly hasBondsOfLoyalty?: boolean;
  readonly bondsOfLoyaltyUnitInstanceId?: string;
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

function describeNextPlace(
  unitCount: number,
  commandTokens: number,
  hasBondsOfLoyalty: boolean,
): string | null {
  const totalSlots = commandTokens + (hasBondsOfLoyalty ? 1 : 0);
  if (unitCount < totalSlots) {
    return unitCount === 0 ? "Recruit your first Unit at a village" : "Room for another Unit";
  }
  const level = COMMAND_TOKEN_LEVELS[commandTokens];
  return level === undefined ? null : `Room for another Unit at level ${level}`;
}

export function UnitRow({
  units,
  attachedBanners = [],
  commandTokens,
  hasBondsOfLoyalty = false,
  bondsOfLoyaltyUnitInstanceId,
  viewMode,
  activations,
  openUnitId,
  onOpenChange,
}: UnitRowProps) {
  const viewport = useViewport();
  const [raisedId, setRaisedId] = useState<string | null>(null);
  if (viewMode === "board") return null;

  const bannersByUnit = new Map<string, BannerAttachment[]>();
  for (const attachment of attachedBanners) {
    const existing = bannersByUnit.get(attachment.unitInstanceId);
    if (existing) existing.push(attachment);
    else bannersByUnit.set(attachment.unitInstanceId, [attachment]);
  }

  const nextPlace = describeNextPlace(units.length, commandTokens, hasBondsOfLoyalty);
  const places = units.length + (nextPlace ? 1 : 0);
  const isFocus = viewMode === "focus";
  const middleWidth = getTableMiddle(viewport).width;
  const rowWidth = isFocus || middleWidth <= UNIT_GAP * places ? viewport.width * 0.94 : middleWidth;
  const widest = Math.max(1, rowWidth / Math.max(places, 1) - UNIT_GAP);
  const tallest = viewport.height * (isFocus ? FOCUS_HEIGHT_SHARE : CARD_FAN_BASE_SCALE);
  const height = Math.max(1, Math.round(Math.min(tallest, widest / CARD_ASPECT)));
  const size = { height, width: Math.max(1, Math.round(height * CARD_ASPECT)) };
  const menuLayout = getUnitAbilityMenuLayout(viewport, isFocus, height);

  return (
    <ul className={`unit-row ${isFocus ? "unit-row--focus" : ""}`} aria-label="Your units" style={{ gap: UNIT_GAP }}>
      {units.map((unit) => {
        const unitActivations = activations.get(unit.instanceId) ?? [];
        const unitBanners = bannersByUnit.get(unit.instanceId) ?? [];
        const canAct = unitActivations.length > 0;
        const isOpen = openUnitId === unit.instanceId;
        const condition = describeCondition(unit);
        const name = getUnit(unit.unitId)?.name ?? formatEntityName(unit.unitId);
        const bannerSummary = unitBanners.length > 0
          ? unitBanners
              .map(({ bannerId, isUsedThisRound }) =>
                `${formatEntityName(bannerId)}${isUsedThisRound ? " (spent)" : ""}`
              )
              .join(", ")
          : null;
        const isBondsUnit = bondsOfLoyaltyUnitInstanceId === unit.instanceId;
        const ariaLabel = [
          name,
          isBondsUnit ? "Bonds of Loyalty" : null,
          condition,
          bannerSummary,
        ]
          .filter(Boolean)
          .join(", ");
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
                placement={menuLayout.placement}
                maxHeight={menuLayout.maxHeight}
                onClose={() => onOpenChange(null)}
              />
            )}
            <button
              type="button"
              className={className}
              style={{ ...getPieceStyle(PIECE_UNIT, unit.unitId, height), "--raise-by": isFocus ? 1 : 1.75 } as CSSProperties}
              aria-label={ariaLabel}
              aria-expanded={canAct ? isOpen : undefined}
              data-unit-instance-id={unit.instanceId}
              onPointerEnter={() => setRaisedId(unit.instanceId)}
              onPointerLeave={() => setRaisedId(null)}
              onClick={() => canAct && onOpenChange(isOpen ? null : unit.instanceId)}
            >
              {isBondsUnit && (
                <span className="unit-row__bonds" data-testid={`unit-bonds-${unit.instanceId}`}>
                  Bonds of Loyalty
                </span>
              )}
              {unitBanners.length > 0 && (
                <span className="unit-row__banners" data-testid={`unit-banners-${unit.instanceId}`}>
                  {unitBanners.map(({ bannerId, isUsedThisRound }, index) => (
                    <span
                      key={`${bannerId}-${index}`}
                      className={isUsedThisRound ? "unit-row__banner unit-row__banner--spent" : "unit-row__banner"}
                    >
                      {formatEntityName(bannerId)}
                    </span>
                  ))}
                </span>
              )}
              {condition && <span className="unit-row__condition">{condition}</span>}
            </button>
          </li>
        );
      })}
      {nextPlace && <li className="unit-row__empty" style={size}>{nextPlace}</li>}
    </ul>
  );
}
