/**
 * HexTooltip - Unified tooltip for hex information (sites, enemies)
 *
 * Disney animation principles:
 * - Page unfold/flip reveal
 * - Staggered line appearance (typewriter feel)
 * - Subtle settle at end
 *
 * Settings-ready: accepts showSite/showEnemies props that can be
 * controlled by user settings later.
 */

import { memo, useLayoutEffect, useRef } from "react";
import type { HexCoord, TimeOfDay } from "@mage-knight/shared";
import {
  SITE_GRAVEYARD,
  SITE_HIDDEN_VALLEY,
  SITE_NECROPOLIS,
  SITE_VOLKARES_CAMP,
  TIME_OF_DAY_NIGHT,
  getSiteTooltipInfo,
  isStartingTile,
} from "@mage-knight/shared";
import type { ClientHexState, ClientPlayer, ClientSite } from "../../rust";
import { getBaseTerrainCosts, type MoveRiskPreview } from "../GameBoard/moveRiskPreview";
import { SiteTooltipContent } from "./SiteTooltipContent";
import { EnemyTooltipContent } from "./EnemyTooltipContent";
import { getTooltipLineStyle } from "./tooltipAnimation";
import { observeElementsResize } from "../../utils/observeResize";
import "./HexTooltip.css";

/**
 * Count how many animated lines the site tooltip will have.
 * Used to chain enemy tooltip animation after site content.
 */
function countSiteLines(site: ClientSite, hex: ClientHexState): number {
  // Header + divider = 2 lines always
  let count = 2;

  // Count based on site type (simplified - matches SiteTooltipContent logic)
  // fight, reward, interaction each add 1 if present
  // special rules add 1 each
  const type = site.siteType;
  if (site.isDestroyed || (site.requiresLiberation && !site.isConquered)) {
    const info = getSiteTooltipInfo({
      siteType: type,
      requiresLiberation: site.requiresLiberation,
      isSealed: site.isSealed,
      isConquered: site.isConquered,
      isDestroyed: site.isDestroyed,
      hasUnrevealedEnemies: hex.enemies.some((enemy) => !enemy.isRevealed),
    });
    return count + [info?.fight, info?.reward].filter(Boolean).length + (info?.special?.length ?? 0);
  }

  // Adventure sites typically have: fight + reward + special rules
  if (["dungeon", "tomb"].includes(type)) {
    count += 4; // fight + reward + 2 special
  } else if (["monster_den", "spawning_grounds"].includes(type)) {
    count += 3; // fight + reward + 1 special
  } else if (type === "ancient_ruins") {
    count += 3; // fight + reward + 1 special
  } else if (type === "village" || type === SITE_VOLKARES_CAMP) {
    count += 2; // interaction + 1 special
  } else if (type === "monastery") {
    count += 2; // interaction + 1 special
  } else if (type === "keep") {
    count += site.isConquered ? 2 : 2; // interaction/fight + special
  } else if (type === "mage_tower") {
    count += site.isConquered ? 1 : 3; // interaction OR fight + reward + special
  } else if (type === "city") {
    count += site.isConquered ? 1 : 2; // interaction OR fight + special
  } else if (["mine", "magical_glade", "deep_mine"].includes(type)) {
    count += 1; // just interaction
  } else if (["maze", "labyrinth"].includes(type)) {
    count += 4; // fight + reward + 2 special
  } else if (type === SITE_HIDDEN_VALLEY || type === SITE_NECROPOLIS) {
    count += 2; // move cost + overlay note
  } else if (type === SITE_GRAVEYARD) {
    count += site.isConquered && site.isSealed === false ? 4 : 3; // interaction + 2 special (+ sealing line)
  } else {
    count += 1; // fallback
  }

  if ((type === "city" || type === SITE_VOLKARES_CAMP) && hex.shieldTokens.length > 0) {
    count += 1;
  }

  return count;
}

export interface HexTooltipProps {
  /** The hex to show info for */
  hex: ClientHexState | null;
  /** Hex coordinate (for key/identity) */
  coord: HexCoord | null;
  /** Screen position for tooltip (hex center in screen coords) */
  position: { x: number; y: number } | null;
  /** Hex radius in screen pixels (accounts for zoom) */
  hexRadius?: number | null;
  /** Whether tooltip should be visible (after hover delay) */
  isVisible: boolean;
  /** Current time of day (affects reveal rules display) */
  timeOfDay?: TimeOfDay;
  /** Players in game (for resolving city shield hero names & colors) */
  players?: readonly Pick<ClientPlayer, "id" | "hero">[];
  /** True in Conquer and Hold scenarios */
  isConquerAndHold?: boolean;
  /** True once the starting Portal has closed (One to Return) */
  portalClosed?: boolean;
  /** True when Shades of Tezla Ambush Variant is active */
  ambushVariant?: boolean;
  /** True when a Lost Legion wall separates the local hero from this adjacent hex */
  isSeparatedByWall?: boolean;
  /** Exact canonical engine move cost when hovering a currently legal Move target */
  legalMoveCost?: number | null;
  /** Pre-move combat/reputation risk preview when hovering a currently legal Move target */
  moveRisk?: MoveRiskPreview | null;
  /** Player ID whose Hunting Stragglers pursuit shield marks this hex (#499) */
  pursuedByPlayerId?: string | null;
  /** Show site information (default true) */
  showSite?: boolean;
  /** Show enemy information (default true) */
  showEnemies?: boolean;
  /** Handler for mouse entering tooltip (keeps it open) */
  onMouseEnter?: () => void;
  /** Handler for mouse leaving tooltip (closes it) */
  onMouseLeave?: () => void;
}

const TOOLTIP_MAX_WIDTH = 320;
const TOOLTIP_VIEWPORT_MARGIN = 8;
const TOOLTIP_HEX_GAP = 4;
const TOOLTIP_DEFAULT_HEX_RADIUS = 73;
const TOOLTIP_ESTIMATED_HEIGHT = 240;

export interface HexTooltipPositionResult {
  readonly left: number;
  readonly top: number;
  readonly flippedLeft: boolean;
}

/**
 * Compute viewport-clamped top-left coordinates for a HexTooltip.
 * Anchors adjacent to the hex's right edge, flips to the left edge on easternmost hexes,
 * and strictly clamps all four edges inside `[margin, W - margin] × [margin, H - margin]`.
 */
export function computeHexTooltipPosition(params: {
  readonly position: { readonly x: number; readonly y: number };
  readonly hexRadius?: number | null;
  readonly tooltipSize: { readonly width: number; readonly height: number };
  readonly viewport: { readonly width: number; readonly height: number };
  readonly margin?: number;
}): HexTooltipPositionResult {
  const { position, hexRadius, tooltipSize, viewport, margin = TOOLTIP_VIEWPORT_MARGIN } = params;
  const offset = (hexRadius ?? TOOLTIP_DEFAULT_HEX_RADIUS) + TOOLTIP_HEX_GAP;
  const width = Math.max(1, Math.min(tooltipSize.width, Math.max(1, viewport.width - margin * 2)));
  const height = Math.max(1, Math.min(tooltipSize.height, Math.max(1, viewport.height - margin * 2)));

  const rightCandidate = position.x + offset;
  const leftCandidate = position.x - offset - width;
  const maxLeft = Math.max(margin, viewport.width - margin - width);

  let left: number;
  let flippedLeft = false;
  if (rightCandidate + width <= viewport.width - margin) {
    left = Math.max(margin, rightCandidate);
  } else if (leftCandidate >= margin) {
    left = leftCandidate;
    flippedLeft = true;
  } else {
    left = Math.max(margin, Math.min(rightCandidate, maxLeft));
    flippedLeft = left + width <= position.x;
  }

  const maxTop = Math.max(margin, viewport.height - margin - height);
  const centeredTop = position.y - height / 2;
  const top = Math.max(margin, Math.min(centeredTop, maxTop));

  return {
    left: Math.round(left),
    top: Math.round(top),
    flippedLeft,
  };
}

export const HexTooltip = memo(function HexTooltip({
  hex,
  coord,
  position,
  hexRadius,
  isVisible,
  timeOfDay,
  players,
  isConquerAndHold,
  portalClosed,
  ambushVariant,
  isSeparatedByWall = false,
  legalMoveCost = null,
  moveRisk = null,
  pursuedByPlayerId = null,
  showSite = true,
  showEnemies = true,
  onMouseEnter,
  onMouseLeave,
}: HexTooltipProps) {
  const tooltipRef = useRef<HTMLDivElement | null>(null);

  const viewportWidth = typeof window !== "undefined" ? window.innerWidth : 1440;
  const viewportHeight = typeof window !== "undefined" ? window.innerHeight : 900;
  const initialPos = computeHexTooltipPosition({
    position: position ?? { x: 0, y: 0 },
    hexRadius,
    tooltipSize: {
      width: TOOLTIP_MAX_WIDTH,
      height: Math.min(TOOLTIP_ESTIMATED_HEIGHT, viewportHeight - TOOLTIP_VIEWPORT_MARGIN * 2),
    },
    viewport: { width: viewportWidth, height: viewportHeight },
  });

  // Measure the true un-transformed layout box (offsetWidth/offsetHeight, immune to CSS unfold
  // scale/rotateX keyframes) and clamp all 4 edges inside [8, W-8] x [8, H-8].
  useLayoutEffect(() => {
    const el = tooltipRef.current;
    if (!el || !isVisible || !position) return;

    const applyPosition = () => {
      const width = el.offsetWidth || Math.ceil(el.getBoundingClientRect().width);
      const height = el.offsetHeight || Math.ceil(el.getBoundingClientRect().height);
      if (width <= 0 || height <= 0) return;
      const next = computeHexTooltipPosition({
        position,
        hexRadius,
        tooltipSize: { width, height },
        viewport: { width: window.innerWidth, height: window.innerHeight },
      });
      el.style.left = `${next.left}px`;
      el.style.top = `${next.top}px`;
      el.dataset["flipped"] = next.flippedLeft ? "left" : "right";
    };

    applyPosition();
    let resizeRafId: number | null = null;
    const handleWindowResize = () => {
      if (resizeRafId !== null) return;
      resizeRafId = window.requestAnimationFrame(() => {
        resizeRafId = null;
        applyPosition();
      });
    };
    window.addEventListener("resize", handleWindowResize, { passive: true });
    const stopObserving = observeElementsResize([el], applyPosition);
    return () => {
      if (resizeRafId !== null) window.cancelAnimationFrame(resizeRafId);
      window.removeEventListener("resize", handleWindowResize);
      stopObserving();
    };
  }, [isVisible, position, hexRadius, coord?.q, coord?.r]);

  // Don't render if no data or not visible
  if (!hex || !position || !isVisible) {
    return null;
  }

  const hasSite = showSite && !!hex.site;
  const hasEnemies = showEnemies && hex.enemies && hex.enemies.length > 0;
  const hasRiskWarning = Boolean(moveRisk?.isTerminal && moveRisk.headline);
  const terrainInfo = getBaseTerrainCosts(hex.terrain);
  const isNight = timeOfDay === TIME_OF_DAY_NIGHT;
  const currentTerrainCost = isNight ? terrainInfo.nightCost : terrainInfo.dayCost;
  const otherTerrainCost = isNight ? terrainInfo.dayCost : terrainInfo.nightCost;

  // Calculate staggered line offsets: risk banner + wall + pursuit + site -> enemies
  // The compact terrain strip appears immediately at index 0 alongside the site header so
  // site-to-enemy stagger timing stays seamless.
  const riskLineOffset = hasRiskWarning ? 1 : 0;
  const wallLineOffset = isSeparatedByWall ? 1 : 0;
  const pursuitLineOffset = pursuedByPlayerId ? 1 : 0;
  const enemyStartIndex =
    riskLineOffset +
    wallLineOffset +
    pursuitLineOffset +
    (hasSite && hex.site ? countSiteLines(hex.site, hex) : 0);

  const tooltipStyle: React.CSSProperties = {
    left: initialPos.left,
    top: initialPos.top,
  };

  return (
    <div
      ref={tooltipRef}
      key={coord ? `${coord.q},${coord.r}` : undefined}
      className="hex-tooltip hex-tooltip--animating"
      data-flipped={initialPos.flippedLeft ? "left" : "right"}
      style={tooltipStyle}
      onMouseEnter={onMouseEnter}
      onMouseLeave={onMouseLeave}
    >
      <div className="hex-tooltip__content">
        {hasRiskWarning && moveRisk?.headline && (
          <div
            className="hex-tooltip__risk-banner"
            data-testid="hex-tooltip-risk-warning"
            role="alert"
            style={getTooltipLineStyle(0)}
          >
            <strong className="hex-tooltip__risk-headline">{moveRisk.headline}</strong>
            {moveRisk.detail && (
              <span className="hex-tooltip__risk-detail">{moveRisk.detail}</span>
            )}
          </div>
        )}
        <div
          className="hex-tooltip__terrain"
          data-testid="hex-tooltip-terrain"
          style={getTooltipLineStyle(riskLineOffset)}
        >
          <span className="hex-tooltip__terrain-name">{terrainInfo.label}</span>
          {legalMoveCost !== null ? (
            <span
              className="hex-tooltip__terrain-cost hex-tooltip__terrain-cost--legal"
              data-testid="hex-tooltip-legal-move-cost"
            >
              Move cost: {legalMoveCost}
            </span>
          ) : terrainInfo.isImpassable ? (
            <span className="hex-tooltip__terrain-cost hex-tooltip__terrain-cost--impassable">
              Impassable
            </span>
          ) : (
            <span className="hex-tooltip__terrain-cost">
              {currentTerrainCost} Move
              {terrainInfo.differsByTimeOfDay && otherTerrainCost !== null && (
                <span className="hex-tooltip__terrain-alt">
                  {isNight ? ` (${otherTerrainCost} Day)` : ` (${otherTerrainCost} Night)`}
                </span>
              )}
            </span>
          )}
        </div>
        {isSeparatedByWall && (
          <div
            className="hex-tooltip__wall-badge"
            data-testid="hex-tooltip-wall-badge"
            style={getTooltipLineStyle(riskLineOffset)}
          >
            Wall: normally +1 Move / Fortified
          </div>
        )}
        {pursuedByPlayerId && (
          <div
            className="hex-tooltip__pursuit-badge"
            data-testid="hex-tooltip-pursuit-badge"
            style={getTooltipLineStyle(riskLineOffset + wallLineOffset)}
          >
            Stragglers Pursued ({players?.find((p) => p.id === pursuedByPlayerId)?.hero ?? pursuedByPlayerId})
          </div>
        )}
        {hasSite && hex.site && (
          <SiteTooltipContent
            site={hex.site}
            isAnimating
            timeOfDay={timeOfDay}
            enemies={hex.enemies}
            shieldTokens={hex.shieldTokens}
            players={players}
            isConquerAndHold={isConquerAndHold}
            portalClosed={portalClosed}
          />
        )}
        {hasEnemies && hex.enemies && hex.enemies.length > 0 && (
          <EnemyTooltipContent
            enemies={hex.enemies}
            isAnimating
            showHeader={hasSite}
            startIndex={enemyStartIndex}
            isRampaging={hex.rampagingEnemies && hex.rampagingEnemies.length > 0}
            hasVariantAmbush={Boolean(
              hex.hasAmbush ||
                (ambushVariant &&
                  hex.rampagingEnemies &&
                  hex.rampagingEnemies.length > 0 &&
                  !isStartingTile(hex.tileId))
            )}
          />
        )}
        {/* Interaction hint - only show when there's a site */}
        {hasSite && (
          <div
            className="hex-tooltip__hint"
            style={getTooltipLineStyle(
              enemyStartIndex + (hasEnemies ? hex.enemies.length + 2 : 0)
            )}
          >
            {!hex.site?.isDestroyed && "Space for actions. "}Right-click for details.
          </div>
        )}
      </div>
    </div>
  );
});
