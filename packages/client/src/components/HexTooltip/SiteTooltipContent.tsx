/**
 * SiteTooltipContent - Shows site information in the hex tooltip
 *
 * Sources all site metadata strings from @mage-knight/shared and layers
 * React CrystalIcon elements for crystal reward/interaction rows.
 */

import type { TimeOfDay } from "@mage-knight/shared";
import {
  SITE_GRAVEYARD,
  SITE_HIDDEN_VALLEY,
  SITE_MAGICAL_GLADE,
  SITE_NECROPOLIS,
  getSiteStatus,
  getSiteTooltipInfo,
} from "@mage-knight/shared";
import type { ClientHexEnemy, ClientPlayer, ClientSite } from "../../rust";
import { CityShieldSummary } from "../CityShieldSummary/CityShieldSummary";
import { MazePathSummary } from "../MazePathSummary";
import { CrystalIcon, GameIcon, type GameIconType } from "../Icons";
import { getShieldAppearance } from "../../utils/cityShields";
import { getTooltipLineStyle } from "./tooltipAnimation";

const SITE_MONSTER_DEN = "monster_den";
const SITE_SPAWNING_GROUNDS = "spawning_grounds";
const SITE_MINE = "mine";
const SITE_DEEP_MINE = "deep_mine";

export function getSiteInteractionIconType(siteType: string): GameIconType {
  if (siteType === SITE_MINE || siteType === SITE_DEEP_MINE) {
    return "end_turn";
  }
  if (
    siteType === SITE_MAGICAL_GLADE ||
    siteType === SITE_HIDDEN_VALLEY ||
    siteType === SITE_NECROPOLIS ||
    siteType === SITE_GRAVEYARD
  ) {
    return "mana";
  }
  return "influence";
}

export interface SiteTooltipContentProps {
  site: ClientSite;
  isAnimating: boolean;
  /** Starting index for animation delay (for chaining with other content) */
  startIndex?: number;
  /** Callback to report how many lines were rendered (for chaining) */
  onLineCount?: (count: number) => void;
  /** Current time of day (affects reveal rules display) */
  timeOfDay?: TimeOfDay;
  /** Enemies on this hex (for showing enemy info) */
  enemies?: readonly ClientHexEnemy[];
  /** Chronological shield tokens placed on this hex */
  shieldTokens?: readonly string[];
  /** Players in game (for resolving hero names & shield colors) */
  players?: readonly Pick<ClientPlayer, "id" | "hero">[];
  /** True in Conquer and Hold scenarios */
  isConquerAndHold?: boolean;
  /** True once the starting Portal has closed (One to Return) */
  portalClosed?: boolean;
}

interface SiteInfo {
  name: string;
  fight?: string | React.ReactNode;
  reward?: string | React.ReactNode;
  special?: string[];
  interaction?: string | React.ReactNode;
}

function AllBasicCrystals() {
  return (
    <>
      <CrystalIcon color="white" size={16} />
      <CrystalIcon color="green" size={16} />
      <CrystalIcon color="red" size={16} />
      <CrystalIcon color="blue" size={16} />
    </>
  );
}

interface GetSiteInfoOptions {
  site: ClientSite;
  timeOfDay?: TimeOfDay;
  enemies?: readonly ClientHexEnemy[];
  isConquerAndHold?: boolean;
  portalClosed?: boolean;
}

function getSiteInfo({
  site,
  timeOfDay,
  enemies,
  isConquerAndHold,
  portalClosed,
}: GetSiteInfoOptions): SiteInfo {
  const hasUnrevealedEnemies = enemies?.some((e) => !e.isRevealed) ?? false;
  const hasEnemies = (enemies?.length ?? 0) > 0;

  const sharedInfo = getSiteTooltipInfo({
    siteType: site.siteType,
    isConquered: site.isConquered,
    isDestroyed: site.isDestroyed,
    requiresLiberation: site.requiresLiberation,
    isSealed: site.isSealed,
    isBurned: site.isBurned,
    timeOfDay,
    hasUnrevealedEnemies,
    hasEnemies,
    mineColor: site.mineColor ?? undefined,
    cityColor: site.cityColor ?? undefined,
    partnerCityColor: site.partnerCityColor ?? undefined,
    cityLevel: site.cityLevel ?? undefined,
    isConquerAndHold,
    portalClosed,
  });

  if (!sharedInfo) {
    return { name: site.isSecret ? `Secret ${site.siteType}` : site.siteType };
  }

  const displayInfo =
    site.isSecret && !sharedInfo.name.startsWith("Secret ")
      ? { ...sharedInfo, name: `Secret ${sharedInfo.name}` }
      : sharedInfo;

  if (site.siteType === SITE_MONSTER_DEN) {
    return {
      ...displayInfo,
      reward: (
        <>
          2 <AllBasicCrystals /> (roll)
        </>
      ),
    };
  }

  if (site.siteType === SITE_SPAWNING_GROUNDS) {
    return {
      ...displayInfo,
      reward: (
        <>
          Artifact + 3 <AllBasicCrystals />
        </>
      ),
    };
  }

  if (site.siteType === SITE_DEEP_MINE) {
    return {
      ...displayInfo,
      interaction: (
        <>
          End turn: Gain <AllBasicCrystals />
        </>
      ),
    };
  }

  return displayInfo;
}

export function SiteTooltipContent({
  site,
  isAnimating,
  startIndex = 0,
  timeOfDay,
  enemies,
  shieldTokens,
  players,
  isConquerAndHold,
  portalClosed,
}: SiteTooltipContentProps) {
  const info = getSiteInfo({ site, timeOfDay, enemies, isConquerAndHold, portalClosed });
  const status = getSiteStatus(site);
  const fightIndex = startIndex + 2;
  const rewardIndex = fightIndex + (info.fight ? 1 : 0);
  const interactionIndex = rewardIndex + (info.reward ? 1 : 0);
  const specialBaseIndex = interactionIndex + (info.interaction ? 1 : 0);
  const shieldsIndex = specialBaseIndex + (info.special?.length ?? 0);

  return (
    <div className="site-tooltip">
      <div className="site-tooltip__header" style={getTooltipLineStyle(startIndex, isAnimating)}>
        <span className="site-tooltip__name">{info.name}</span>
        {status && <span className="site-tooltip__status">{status}</span>}
      </div>

      <div className="site-tooltip__divider" style={getTooltipLineStyle(startIndex + 1, isAnimating)} />

      {info.fight && (
        <div className="site-tooltip__line" style={getTooltipLineStyle(fightIndex, isAnimating)}>
          <span className="site-tooltip__line-icon">
            <GameIcon type="combat" size={20} />
          </span>
          <span className="site-tooltip__line-text">{info.fight}</span>
        </div>
      )}

      {info.reward && (
        <div className="site-tooltip__line" style={getTooltipLineStyle(rewardIndex, isAnimating)}>
          <span className="site-tooltip__line-icon">
            <GameIcon type="fame" size={20} />
          </span>
          <span className="site-tooltip__line-text">{info.reward}</span>
        </div>
      )}

      {info.interaction && (
        <div className="site-tooltip__line" style={getTooltipLineStyle(interactionIndex, isAnimating)}>
          <span className="site-tooltip__line-icon">
            <GameIcon
              type={getSiteInteractionIconType(site.siteType)}
              size={18}
            />
          </span>
          <span className="site-tooltip__line-text">{info.interaction}</span>
        </div>
      )}

      {info.special &&
        info.special.map((rule, i) => (
          <div
            key={i}
            className="site-tooltip__line site-tooltip__line--special"
            style={getTooltipLineStyle(specialBaseIndex + i, isAnimating)}
          >
            <span className="site-tooltip__line-icon">
              <GameIcon type={site.isDestroyed ? "unfortified" : "fortified"} size={20} />
            </span>
            <span className="site-tooltip__line-text">{rule}</span>
          </div>
        ))}

      <MazePathSummary site={site} players={players} />

      {site.siteType === SITE_MAGICAL_GLADE && shieldTokens && shieldTokens.length > 0 && (
        <div
          className="site-tooltip__line"
          style={getTooltipLineStyle(shieldsIndex, isAnimating)}
          data-testid="glade-tooltip-shields"
        >
          <span className="site-tooltip__line-icon">
            <GameIcon type="block" size={20} />
          </span>
          <span className="site-tooltip__line-text">
            Marked:{" "}
            {shieldTokens
              .map((playerId) => getShieldAppearance(playerId, players).displayName)
              .join(", ")}
          </span>
        </div>
      )}

      <CityShieldSummary
        site={site}
        shieldTokens={shieldTokens}
        players={players}
        variant="tooltip"
        style={getTooltipLineStyle(shieldsIndex, isAnimating)}
      />
    </div>
  );
}
