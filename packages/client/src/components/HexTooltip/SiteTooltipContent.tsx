/**
 * SiteTooltipContent - Shows site information in the hex tooltip
 *
 * Displays:
 * - Site name
 * - What you'll fight (enemy type/count)
 * - What you'll get (rewards)
 * - Special rules (night mana, no units, etc.)
 */

import type { ClientSite, ClientHexEnemy, ClientPlayer, TimeOfDay } from "@mage-knight/shared";
import { TIME_OF_DAY_NIGHT, getSiteTooltipInfo } from "@mage-knight/shared";
import { summarizeCityShields } from "../../utils/cityShields";
import { CrystalIcon, GameIcon } from "../Icons";
import { getTooltipLineStyle } from "./tooltipAnimation";

// Site type constants (matching core SiteType enum values)
const SITE_DUNGEON = "dungeon";
const SITE_TOMB = "tomb";
const SITE_MONSTER_DEN = "monster_den";
const SITE_SPAWNING_GROUNDS = "spawning_grounds";
const SITE_ANCIENT_RUINS = "ancient_ruins";
const SITE_KEEP = "keep";
const SITE_MAGE_TOWER = "mage_tower";
const SITE_CITY = "city";
const SITE_MINE = "mine";
const SITE_DEEP_MINE = "deep_mine";
const SITE_MAZE = "maze";
const SITE_LABYRINTH = "labyrinth";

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
}

interface SiteInfo {
  name: string;
  fight?: string | React.ReactNode;
  reward?: string | React.ReactNode;
  special?: string[];
  interaction?: string | React.ReactNode;
}

interface GetSiteInfoOptions {
  site: ClientSite;
  timeOfDay?: TimeOfDay;
  enemies?: readonly ClientHexEnemy[];
}

function getSiteInfo({ site, timeOfDay, enemies }: GetSiteInfoOptions): SiteInfo {
  const isNight = timeOfDay === TIME_OF_DAY_NIGHT;
  // Check if any enemies on this hex are unrevealed
  const hasUnrevealedEnemies = enemies?.some(e => !e.isRevealed) ?? false;

  // Get mine color for context (if applicable)
  const mineColor = site.mineColor as "white" | "green" | "red" | "blue" | undefined;

  const sharedInfo = getSiteTooltipInfo({
    siteType: site.siteType,
    isConquered: site.isConquered,
    timeOfDay,
    hasUnrevealedEnemies,
    mineColor,
  });
  if (sharedInfo) {
    return sharedInfo;
  }

  switch (site.siteType) {
    case SITE_DUNGEON:
      return {
        name: "Dungeon",
        fight: "1 Brown Enemy",
        reward: site.isConquered
          ? "Fame only"
          : "Spell (gold/black) or Artifact (color)",
        special: ["Night rules", "No units"],
      };

    case SITE_TOMB:
      return {
        name: "Tomb",
        fight: "1 Red Draconum",
        reward: site.isConquered ? "Fame only" : "Spell + Artifact",
        special: ["Night rules", "No units"],
      };

    case SITE_MONSTER_DEN:
      return {
        name: "Monster Den",
        fight: "1 Brown Enemy",
        reward: (
          <>
            2{" "}
            <CrystalIcon color="white" size={16} />
            <CrystalIcon color="green" size={16} />
            <CrystalIcon color="red" size={16} />
            <CrystalIcon color="blue" size={16} />
            {" "}(roll)
          </>
        ),
        special: ["Undefeated enemy stays"],
      };

    case SITE_SPAWNING_GROUNDS:
      return {
        name: "Spawning Grounds",
        fight: "2 Brown Enemies",
        reward: (
          <>
            Artifact + 3{" "}
            <CrystalIcon color="white" size={16} />
            <CrystalIcon color="green" size={16} />
            <CrystalIcon color="red" size={16} />
            <CrystalIcon color="blue" size={16} />
          </>
        ),
        special: ["Undefeated enemies stay"],
      };

    case SITE_ANCIENT_RUINS:
      return {
        name: "Ancient Ruins",
        fight: "Yellow token: Altar or Enemies",
        reward: "Varies by token",
        special: ["Altar: Pay 3 mana for 7 Fame"],
      };

    case SITE_KEEP:
      if (site.isConquered) {
        return {
          name: "Keep",
          interaction: "Recruit units",
          special: ["+1 Hand limit (end turn here)"],
        };
      }
      // Unconquered keep
      return {
        name: "Keep",
        fight: hasUnrevealedEnemies
          ? isNight
            ? "1 Grey enemy (revealed on assault)"
            : "1 Grey enemy"
          : "1 Grey enemy",
        special: ["Fortified (Siege required)", "Assault: −1 Reputation"],
      };

    case SITE_MAGE_TOWER:
      if (site.isConquered) {
        return {
          name: "Mage Tower",
          interaction: "Buy Spells: 7 Influence + mana matching spell",
        };
      }
      // Unconquered mage tower
      return {
        name: "Mage Tower",
        fight: hasUnrevealedEnemies
          ? isNight
            ? "1 Violet enemy (revealed on assault)"
            : "1 Violet enemy"
          : "1 Violet enemy",
        reward: "1 Spell",
        special: ["Fortified (Siege required)", "Assault: −1 Reputation"],
      };

    case SITE_CITY: {
      const cityColor = site.cityColor || "blue";
      const capitalizedColor = cityColor.charAt(0).toUpperCase() + cityColor.slice(1);
      if (site.isConquered) {
        return {
          name: `${capitalizedColor} City`,
          interaction: "Full city services",
        };
      }
      // Unconquered city
      return {
        name: `${capitalizedColor} City`,
        fight: hasUnrevealedEnemies
          ? isNight
            ? "City garrison (revealed on assault)"
            : "City garrison"
          : "City garrison",
        special: ["Fortified (Siege required)", "Assault: −1 Reputation"],
      };
    }

    case SITE_DEEP_MINE:
      return {
        name: "Deep Mine",
        interaction: (
          <>
            End turn: Gain{" "}
            <CrystalIcon color="white" size={16} />
            <CrystalIcon color="green" size={16} />
            <CrystalIcon color="red" size={16} />
            <CrystalIcon color="blue" size={16} />
          </>
        ),
      };

    case SITE_MAZE:
      return {
        name: "Maze",
        fight: "1 Brown Enemy",
        reward: "Path reward (2/4/6 Move cost)",
        special: ["One unit allowed", "Enemy discarded after"],
      };

    case SITE_LABYRINTH:
      return {
        name: "Labyrinth",
        fight: "1 Red Draconum",
        reward: "Path reward + AA (2/4/6 Move)",
        special: ["One unit allowed", "Enemy discarded after"],
      };

    default:
      return {
        name: site.siteType,
      };
  }
}

export function SiteTooltipContent({
  site,
  isAnimating,
  startIndex = 0,
  timeOfDay,
  enemies,
  shieldTokens,
  players,
}: SiteTooltipContentProps) {
  const info = getSiteInfo({ site, timeOfDay, enemies });
  const cityShields =
    site.siteType === SITE_CITY ? summarizeCityShields(shieldTokens, players) : null;
  const fightIndex = startIndex + 2;
  const rewardIndex = fightIndex + (info.fight ? 1 : 0);
  const interactionIndex = rewardIndex + (info.reward ? 1 : 0);
  const specialBaseIndex = interactionIndex + (info.interaction ? 1 : 0);
  const shieldsIndex = specialBaseIndex + (info.special?.length ?? 0);

  return (
    <div className="site-tooltip">
      <div className="site-tooltip__header" style={getTooltipLineStyle(startIndex, isAnimating)}>
        <span className="site-tooltip__name">{info.name}</span>
        {site.isConquered && (
          <span className="site-tooltip__status site-tooltip__status--conquered">
            Conquered
          </span>
        )}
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
            <GameIcon type={site.siteType === SITE_MINE || site.siteType === SITE_DEEP_MINE ? "end_turn" : "influence"} size={20} />
          </span>
          <span className="site-tooltip__line-text">{info.interaction}</span>
        </div>
      )}

      {info.special && info.special.map((rule, i) => (
        <div
          key={i}
          className="site-tooltip__line site-tooltip__line--special"
          style={getTooltipLineStyle(specialBaseIndex + i, isAnimating)}
        >
          <span className="site-tooltip__line-icon">
            <GameIcon type="fortified" size={20} />
          </span>
          <span className="site-tooltip__line-text">{rule}</span>
        </div>
      ))}

      {cityShields && (
        <div
          className="site-tooltip__shields"
          data-testid="site-tooltip-shields"
          style={getTooltipLineStyle(shieldsIndex, isAnimating)}
        >
          <div className="site-tooltip__shields-title">
            {site.isConquered ? "City Shields" : "Partial Assault Shields"}
          </div>
          <ul className="site-tooltip__shield-list">
            {cityShields.entries.map((entry) => (
              <li
                key={entry.playerId}
                className="site-tooltip__shield-row"
                data-player-id={entry.playerId}
              >
                <span
                  className="site-tooltip__shield-swatch"
                  style={{ backgroundColor: entry.colorHex }}
                />
                <span className="site-tooltip__shield-name">{entry.displayName}</span>
                {site.isConquered && (
                  <span
                    className={`site-tooltip__shield-role ${
                      entry.isLeader
                        ? "site-tooltip__shield-role--leader"
                        : "site-tooltip__shield-role--participant"
                    }`}
                  >
                    {entry.isLeader ? "Leader" : "Participant"}
                  </span>
                )}
                <span className="site-tooltip__shield-count">
                  {entry.count} {entry.count === 1 ? "shield" : "shields"}
                </span>
              </li>
            ))}
          </ul>
          <div className="site-tooltip__shields-note">
            {site.isConquered
              ? "Leader +2 / Participant +1 hand limit • +1 Influence per shield"
              : "Unconquered — shields persist across assault waves"}
          </div>
        </div>
      )}
    </div>
  );
}
