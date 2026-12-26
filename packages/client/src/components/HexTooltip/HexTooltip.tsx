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

import type { HexCoord, TimeOfDay } from "@mage-knight/shared";
import {
  SITE_GRAVEYARD,
  SITE_HIDDEN_VALLEY,
  SITE_NECROPOLIS,
  SITE_VOLKARES_CAMP,
  getSiteTooltipInfo,
  isStartingTile,
} from "@mage-knight/shared";
import type { ClientHexState, ClientPlayer, ClientSite } from "../../rust";
import { SiteTooltipContent } from "./SiteTooltipContent";
import { EnemyTooltipContent } from "./EnemyTooltipContent";
import { getTooltipLineStyle } from "./tooltipAnimation";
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

export function HexTooltip({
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
  pursuedByPlayerId = null,
  showSite = true,
  showEnemies = true,
  onMouseEnter,
  onMouseLeave,
}: HexTooltipProps) {
  // Don't render if no data or not visible
  if (!hex || !position || !isVisible) {
    return null;
  }

  const hasSite = showSite && !!hex.site;
  const hasEnemies = showEnemies && hex.enemies && hex.enemies.length > 0;

  // Don't show empty tooltip
  if (!hasSite && !hasEnemies && !isSeparatedByWall && !pursuedByPlayerId) {
    return null;
  }

  // Calculate starting index for enemy content (after wall badge and site lines)
  const wallLineOffset = isSeparatedByWall ? 1 : 0;
  const pursuitLineOffset = pursuedByPlayerId ? 1 : 0;
  const enemyStartIndex =
    wallLineOffset + pursuitLineOffset + (hasSite && hex.site ? countSiteLines(hex.site, hex) : 0);

  // Position tooltip directly adjacent to the right edge of the hex
  // Use actual hex radius (accounts for zoom) + tiny gap
  // Vertical centering is handled by CSS animation (translateY(-50%))
  const gap = 4; // Tiny gap between hex edge and tooltip
  const offset = (hexRadius ?? 73) + gap; // Fallback to ~73px if no radius provided
  const tooltipStyle: React.CSSProperties = {
    left: position.x + offset,
    top: position.y,
  };

  return (
    <div
      key={coord ? `${coord.q},${coord.r}` : undefined}
      className="hex-tooltip hex-tooltip--animating"
      style={tooltipStyle}
      onMouseEnter={onMouseEnter}
      onMouseLeave={onMouseLeave}
    >
      <div className="hex-tooltip__content">
        {isSeparatedByWall && (
          <div
            className="hex-tooltip__wall-badge"
            data-testid="hex-tooltip-wall-badge"
            style={getTooltipLineStyle(0)}
          >
            Wall: normally +1 Move / Fortified
          </div>
        )}
        {pursuedByPlayerId && (
          <div
            className="hex-tooltip__pursuit-badge"
            data-testid="hex-tooltip-pursuit-badge"
            style={getTooltipLineStyle(wallLineOffset)}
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
            {!hex.site?.isDestroyed && "Space for actions • "}Right-click for details
          </div>
        )}
      </div>
    </div>
  );
}
