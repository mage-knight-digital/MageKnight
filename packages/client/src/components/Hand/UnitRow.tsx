/**
 * UnitRow - your units, side by side in front of you where the hand lies.
 *
 * A unit that can do something now has a light rim: pick it and its abilities
 * stand above it. Spent and wounded units say so. The last place in the row is
 * the next Command token.
 */

import { memo, useCallback, useMemo, type CSSProperties } from "react";
import {
  formatEntityName,
  getUnit,
  RESIST_FIRE,
  RESIST_ICE,
  RESIST_PHYSICAL,
  UNIT_STATE_READY,
  type ResistanceType,
} from "@mage-knight/shared";
import type { BannerAttachment } from "../../rust/generated/BannerAttachment";
import type { ClientPlayerUnit } from "../../rust/types";
import { useViewport } from "../../hooks/useViewport";
import { useWarmedSpriteCanvas } from "../../hooks/useWarmedSpriteCanvas";
import type { UnitActivation } from "../../rust/legalActionUtils";
import { playSound } from "../../utils/audioManager";
import { CARD_FAN_BASE_SCALE, type CardFanViewMode } from "../../utils/cardFanLayout";
import { useCombatEnemyControlsBottom } from "../../utils/combatLayoutSync";
import { useSiteParleyBottom } from "../../utils/parleyLayoutSync";
import { getTableMiddle } from "../../utils/tableLayout";
import { CARD_ASPECT } from "../CardInteraction/cardStageGeometry";
import { getPieceSpriteData, getPieceStyle, PIECE_UNIT } from "../PiecePicker/pieceFace";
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
const ROW_EDGE_MARGIN = 10;
const UNIT_RAISE_SCALE_MAX = 1.75;
const UNIT_RAISE_CEILING_GAP = 6;
/** Minimum readable unit card width in ready mode before gracefully overlapping cards. */
export const MIN_READY_UNIT_WIDTH = 88;
const MIN_EMPTY_SLOT_WIDTH = 110;

/**
 * Clamp unit hover/focus upward scale so the raised unit card never overlaps
 * combat enemy plates, SiteParleyTray, or the top viewport edge.
 */
export function computeUnitRaiseScale(params: {
  readonly viewportHeight: number;
  readonly cardHeight: number;
  readonly isFocus: boolean;
  readonly ceilingY: number | null;
}): number {
  const { viewportHeight, cardHeight, isFocus, ceilingY } = params;
  if (isFocus || cardHeight <= 0) return 1;
  const minTopY =
    ceilingY !== null && ceilingY > 0
      ? Math.max(VIEWPORT_MARGIN, ceilingY + UNIT_RAISE_CEILING_GAP)
      : VIEWPORT_MARGIN;
  const maxAllowedHeight = Math.max(cardHeight, viewportHeight - ROW_PADDING_BOTTOM - minTopY);
  const clamped = Math.max(1, Math.min(UNIT_RAISE_SCALE_MAX, maxAllowedHeight / cardHeight));
  return Math.round(clamped * 1000) / 1000;
}

export interface UnitAbilityMenuLayout {
  readonly placement: "above" | "viewport";
  readonly maxHeight: number;
}

export interface UnitRowLayout {
  readonly width: number;
  readonly height: number;
  /** Positive flex gap when cards fit side-by-side; negative margin overlap when 4-5 units crowd narrow gaps. */
  readonly stepGap: number;
  /** Total rendered row width in px. */
  readonly totalWidth: number;
}

/**
 * Compute legible unit card dimensions and spacing inside the center gap between HeroMat
 * and TurnPlate. Keeps ready-mode unit cards >= 88px wide via graceful overlap when 4-5
 * units exceed middleWidth, ensuring 0px overlap with corner plates.
 */
export function computeUnitRowLayout(
  viewport: { readonly width: number; readonly height: number },
  unitCount: number,
  isFocus: boolean,
): UnitRowLayout {
  const count = Math.max(1, unitCount);
  const middleWidth = getTableMiddle(viewport).width;
  const tallest = viewport.height * (isFocus ? FOCUS_HEIGHT_SHARE : CARD_FAN_BASE_SCALE);
  const preferredWidth = Math.max(1, Math.round(tallest * CARD_ASPECT));

  if (isFocus) {
    const rowBudget = Math.max(MIN_READY_UNIT_WIDTH, viewport.width * 0.94);
    const maxCardWidth = Math.max(1, Math.floor((rowBudget - UNIT_GAP * (count - 1)) / count));
    const width = Math.min(preferredWidth, maxCardWidth);
    const height = Math.max(1, Math.round(width / CARD_ASPECT));
    return {
      width,
      height,
      stepGap: UNIT_GAP,
      totalWidth: width * count + UNIT_GAP * (count - 1),
    };
  }

  const availableWidth =
    middleWidth >= MIN_READY_UNIT_WIDTH * 1.5
      ? Math.max(MIN_READY_UNIT_WIDTH, middleWidth - ROW_EDGE_MARGIN * 2)
      : Math.max(MIN_READY_UNIT_WIDTH, viewport.width * 0.94);

  if (unitCount === 0) {
    const width = Math.min(availableWidth, Math.max(MIN_EMPTY_SLOT_WIDTH, preferredWidth));
    const height = Math.max(1, Math.round(width / CARD_ASPECT));
    return { width, height, stepGap: UNIT_GAP, totalWidth: width };
  }

  const nonOverlappingWidth = Math.floor((availableWidth - UNIT_GAP * (count - 1)) / count);
  if (nonOverlappingWidth >= MIN_READY_UNIT_WIDTH) {
    const width = Math.min(preferredWidth, nonOverlappingWidth);
    const height = Math.max(1, Math.round(width / CARD_ASPECT));
    return {
      width,
      height,
      stepGap: UNIT_GAP,
      totalWidth: width * count + UNIT_GAP * (count - 1),
    };
  }

  // Graceful overlap mode: preserve legible >= 88px cards while fitting strictly inside availableWidth.
  const targetWidth = Math.min(
    preferredWidth,
    availableWidth,
    Math.max(MIN_READY_UNIT_WIDTH, Math.round(preferredWidth * 0.85)),
  );
  const height = Math.max(1, Math.round(targetWidth / CARD_ASPECT));
  const step = count > 1 ? (availableWidth - targetWidth) / (count - 1) : targetWidth;
  const stepGap = Math.floor(step - targetWidth);
  return {
    width: targetWidth,
    height,
    stepGap,
    totalWidth: Math.min(availableWidth, targetWidth + Math.max(0, count - 1) * (targetWidth + stepGap)),
  };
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
  readonly effectiveCommandTokens?: number;
  readonly bondsOfLoyaltyUnitInstanceId?: string;
  readonly viewMode: CardFanViewMode;
  readonly activations: ReadonlyMap<string, readonly UnitActivation[]>;
  /** Unit instance IDs barred from participating in the current combat or Maze/Labyrinth. */
  readonly disallowedUnitIds?: ReadonlySet<string>;
  /** Explanatory tooltip shown on disallowed unit cards. */
  readonly disallowedReason?: string;
  readonly openUnitId: string | null;
  readonly onOpenChange: (unitInstanceId: string | null) => void;
  /** True while combat overlay is active so hover scaling clears enemy action plates. */
  readonly inCombat?: boolean;
  /** True while Site Parley tray is active so hover scaling clears the tray. */
  readonly isParleying?: boolean;
}

const RESISTANCE_BADGE_LABELS: Readonly<Record<ResistanceType, string>> = {
  [RESIST_PHYSICAL]: "Phys",
  [RESIST_FIRE]: "Fire",
  [RESIST_ICE]: "Ice",
};

function describeCondition(unit: ClientPlayerUnit & { readonly woundCount?: number }): string | null {
  const isSpent = unit.state !== UNIT_STATE_READY;
  const wound = !unit.wounded ? null : (unit.woundCount ?? 1) > 1 ? "2 Wounds" : "Wounded";
  if (wound && isSpent) return `${wound}, spent`;
  return wound ?? (isSpent ? "Spent" : null);
}

/** Describe the next Command-slot status for empty-row invite and the Units tab tooltip. */
export function describeNextPlace(
  unitCount: number,
  commandTokens: number,
  effectiveCommandTokens: number,
): string | null {
  if (unitCount < effectiveCommandTokens) {
    return unitCount === 0 ? "Recruit your first Unit at a village" : "Room for another Unit";
  }
  const level = COMMAND_TOKEN_LEVELS[commandTokens];
  return level === undefined ? null : `Room for another Unit at level ${level}`;
}

const EMPTY_BANNERS: readonly BannerAttachment[] = [];
const EMPTY_RESISTANCES: readonly ResistanceType[] = [];
const EMPTY_ACTIVATIONS: readonly UnitActivation[] = [];
const EMPTY_DISALLOWED_UNIT_IDS: ReadonlySet<string> = new Set();

interface UnitCardButtonProps {
  readonly unit: ClientPlayerUnit;
  readonly displayName: string;
  readonly unitArmor?: number;
  readonly width: number;
  readonly height: number;
  readonly raiseScale: number;
  readonly canAct: boolean;
  readonly isOpen: boolean;
  readonly isBondsUnit: boolean;
  readonly isDisallowed: boolean;
  readonly disallowedReason?: string;
  readonly condition: string | null;
  readonly resistances: readonly ResistanceType[];
  readonly ariaLabel: string;
  readonly className: string;
  readonly unitBanners: readonly BannerAttachment[];
  readonly onToggleOpen: (unitInstanceId: string, canAct: boolean, isOpen: boolean) => void;
}

const UnitCardButton = memo(function UnitCardButton({
  unit,
  displayName,
  unitArmor,
  width,
  height,
  raiseScale,
  canAct,
  isOpen,
  isBondsUnit,
  isDisallowed,
  disallowedReason,
  condition,
  resistances,
  ariaLabel,
  className,
  unitBanners,
  onToggleOpen,
}: UnitCardButtonProps) {
  const spriteData = getPieceSpriteData(PIECE_UNIT, unit.unitId);
  const { useWarmedCanvas, isAwaitingSheet, spriteSrc, displayWidth, canvasRef } =
    useWarmedSpriteCanvas(
      spriteData,
      `unit:${unit.unitId}`,
      height,
      CARD_ASPECT,
      false,
      true,
    );
  const fallbackStyle = getPieceStyle(PIECE_UNIT, unit.unitId, height);
  const hasSpriteArt = Boolean(spriteData) && (useWarmedCanvas || isAwaitingSheet || Boolean(fallbackStyle.backgroundImage));
  const artStyle: CSSProperties =
    useWarmedCanvas || isAwaitingSheet || !hasSpriteArt
      ? { width: `${displayWidth || width}px`, height: `${height}px` }
      : fallbackStyle;
  const conditionClassName = unit.wounded
    ? "unit-row__condition unit-row__condition--wounded"
    : isDisallowed
      ? "unit-row__condition unit-row__condition--restricted"
      : "unit-row__condition unit-row__condition--spent";
  const hasHeaderItems = condition !== null || isBondsUnit;
  const hasFooterItems = resistances.length > 0 || unitBanners.length > 0;

  return (
    <button
      type="button"
      className={hasSpriteArt ? className : `${className} unit-row__unit--fallback`}
      style={{ ...artStyle, "--raise-by": raiseScale } as CSSProperties}
      aria-label={ariaLabel}
      aria-expanded={canAct ? isOpen : undefined}
      title={isDisallowed ? (disallowedReason ?? "Units cannot be used in this combat.") : undefined}
      data-unit-instance-id={unit.instanceId}
      data-disallowed={isDisallowed ? "true" : undefined}
      data-raise-scale={raiseScale.toFixed(3)}
      data-sprite-src={spriteSrc}
      onClick={() => onToggleOpen(unit.instanceId, canAct, isOpen)}
    >
      {useWarmedCanvas && <canvas ref={canvasRef} className="unit-row__canvas" />}
      {!hasSpriteArt && (
        <span className="unit-row__fallback" data-testid={`unit-fallback-${unit.instanceId}`}>
          <span className="unit-row__fallback-name">{displayName}</span>
          <span className="unit-row__fallback-meta">
            {unitArmor !== undefined ? `Lv ${unit.level} · Armor ${unitArmor}` : `Level ${unit.level}`}
          </span>
        </span>
      )}
      {hasHeaderItems && (
        <span className="unit-row__header-stack">
          {condition && (
            <span className={conditionClassName} data-testid={`unit-condition-${unit.instanceId}`}>
              {condition}
            </span>
          )}
          {isBondsUnit && (
            <span className="unit-row__bonds" data-testid={`unit-bonds-${unit.instanceId}`}>
              Bonds of Loyalty
            </span>
          )}
        </span>
      )}
      {hasFooterItems && (
        <span className="unit-row__footer-stack">
          {resistances.length > 0 && (
            <span className="unit-row__resistances" data-testid={`unit-resistances-${unit.instanceId}`}>
              {resistances.map((resist) => (
                <span
                  key={resist}
                  className={`unit-row__resist unit-row__resist--${resist}`}
                >
                  {RESISTANCE_BADGE_LABELS[resist]}
                </span>
              ))}
            </span>
          )}
          {unitBanners.length > 0 && (
            <span className="unit-row__banners" data-testid={`unit-banners-${unit.instanceId}`}>
              {unitBanners.map(({ bannerId, isUsedThisRound }, bannerIndex) => (
                <span
                  key={`${bannerId}-${bannerIndex}`}
                  className={isUsedThisRound ? "unit-row__banner unit-row__banner--spent" : "unit-row__banner"}
                >
                  {formatEntityName(bannerId)}
                </span>
              ))}
            </span>
          )}
        </span>
      )}
    </button>
  );
});

export const UnitRow = memo(function UnitRow({
  units,
  attachedBanners = EMPTY_BANNERS,
  commandTokens,
  effectiveCommandTokens = commandTokens,
  bondsOfLoyaltyUnitInstanceId,
  viewMode,
  activations,
  disallowedUnitIds = EMPTY_DISALLOWED_UNIT_IDS,
  disallowedReason,
  openUnitId,
  onOpenChange,
  inCombat = false,
  isParleying = false,
}: UnitRowProps) {
  const viewport = useViewport();
  const combatEnemyBottomY = useCombatEnemyControlsBottom(inCombat && viewMode !== "board");
  const parleyTrayBottomY = useSiteParleyBottom(isParleying && !inCombat && viewMode !== "board");

  const bannersByUnit = useMemo(() => {
    const map = new Map<string, BannerAttachment[]>();
    for (const attachment of attachedBanners) {
      const existing = map.get(attachment.unitInstanceId);
      if (existing) existing.push(attachment);
      else map.set(attachment.unitInstanceId, [attachment]);
    }
    return map;
  }, [attachedBanners]);

  const handleToggleUnit = useCallback(
    (unitInstanceId: string, canAct: boolean, isOpen: boolean) => {
      if (canAct) {
        playSound("uiClick");
        onOpenChange(isOpen ? null : unitInstanceId);
      }
    },
    [onOpenChange],
  );

  const handleCloseMenu = useCallback(() => onOpenChange(null), [onOpenChange]);

  if (viewMode === "board") return null;

  const nextPlace = describeNextPlace(units.length, commandTokens, effectiveCommandTokens);
  const isFocus = viewMode === "focus";
  const layout = computeUnitRowLayout(viewport, units.length, isFocus);
  const { width, height, stepGap } = layout;
  const size = { height, width };
  const isOverlapping = stepGap < 0;
  const menuLayout = getUnitAbilityMenuLayout(viewport, isFocus, height);
  const activeCeilingY = inCombat ? combatEnemyBottomY : isParleying ? parleyTrayBottomY : null;
  const raiseScale = computeUnitRaiseScale({
    viewportHeight: viewport.height,
    cardHeight: height,
    isFocus,
    ceilingY: activeCeilingY,
  });

  return (
    <ul
      className={[
        "unit-row",
        isFocus && "unit-row--focus",
        isOverlapping && "unit-row--overlapping",
      ]
        .filter(Boolean)
        .join(" ")}
      aria-label="Your units"
      data-next-place={nextPlace ?? undefined}
      style={{ gap: isOverlapping ? 0 : stepGap }}
    >
      {units.map((unit, index) => {
        const unitActivations = activations.get(unit.instanceId) ?? EMPTY_ACTIVATIONS;
        const unitBanners = bannersByUnit.get(unit.instanceId) ?? EMPTY_BANNERS;
        const canAct = unitActivations.length > 0;
        const isOpen = openUnitId === unit.instanceId;
        const isDisallowed = disallowedUnitIds.has(unit.instanceId);
        const baseCondition = describeCondition(unit);
        const condition = isDisallowed
          ? baseCondition
            ? `${baseCondition} · Not allowed`
            : "Not allowed"
          : baseCondition;
        const unitDef = getUnit(unit.unitId);
        const name = unitDef?.name ?? formatEntityName(unit.unitId);
        const resistances = unitDef?.resistances ?? EMPTY_RESISTANCES;
        const resistanceSummary =
          resistances.length > 0
            ? `Resists ${resistances.map((r) => RESISTANCE_BADGE_LABELS[r]).join(", ")}`
            : null;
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
          baseCondition,
          isDisallowed ? (disallowedReason ?? "Not allowed in this combat") : null,
          resistanceSummary,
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
          <li
            key={unit.instanceId}
            className={isOpen ? "unit-row__place--raised" : undefined}
            style={isOverlapping && index > 0 ? { marginInlineStart: stepGap } : undefined}
          >
            {isOpen && (
              <UnitAbilityMenu
                unitInstanceId={unit.instanceId}
                unitId={unit.unitId}
                activations={unitActivations}
                placement={menuLayout.placement}
                maxHeight={menuLayout.maxHeight}
                onClose={handleCloseMenu}
              />
            )}
            <UnitCardButton
              unit={unit}
              displayName={name}
              unitArmor={unitDef?.armor}
              width={width}
              height={height}
              raiseScale={raiseScale}
              canAct={canAct}
              isOpen={isOpen}
              isBondsUnit={isBondsUnit}
              isDisallowed={isDisallowed}
              disallowedReason={disallowedReason}
              condition={condition}
              resistances={resistances}
              ariaLabel={ariaLabel}
              className={className}
              unitBanners={unitBanners}
              onToggleOpen={handleToggleUnit}
            />
          </li>
        );
      })}
      {units.length === 0 && nextPlace && <li className="unit-row__empty" style={size}>{nextPlace}</li>}
    </ul>
  );
});
