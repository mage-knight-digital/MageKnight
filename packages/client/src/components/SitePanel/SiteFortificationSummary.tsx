import { ENEMIES } from "@mage-knight/shared";
import type { ClientHexEnemy } from "../../rust";
import { GameIcon } from "../Icons";
import { getEnemyIdFromToken } from "./SiteEnemyDetails";

export interface FortificationInfo {
  siteIsFortified: boolean;
  hasDoubleFortifiedEnemy: boolean;
  hasFortifiedEnemy: boolean;
  summary: string;
  details: string[];
}

const FORTIFIED_SITE_TYPES = ["keep", "mage_tower", "city"];

export function computeFortificationInfo(
  siteType: string,
  enemies: readonly ClientHexEnemy[] | undefined,
  isConquered: boolean,
  isDestroyed = false,
): FortificationInfo | null {
  const siteIsFortified = !isDestroyed && !isConquered && FORTIFIED_SITE_TYPES.includes(siteType);

  let hasFortifiedEnemy = false;
  if (enemies) {
    for (const enemy of enemies) {
      if (enemy.isRevealed && enemy.tokenId) {
        const enemyId = getEnemyIdFromToken(enemy.tokenId);
        const definition = ENEMIES[enemyId as keyof typeof ENEMIES];
        if (definition?.abilities.includes("fortified")) {
          hasFortifiedEnemy = true;
          break;
        }
      }
    }
  }

  if (!siteIsFortified && !hasFortifiedEnemy) {
    return null;
  }

  const hasDoubleFortifiedEnemy = siteIsFortified && hasFortifiedEnemy;
  const details: string[] = [];
  let summary: string;

  if (hasDoubleFortifiedEnemy) {
    summary = "Double Fortified";
    details.push("Site is fortified: Ranged attacks require Siege");
    details.push("Enemy is also fortified: Cannot be targeted in Ranged phase at all");
    details.push("You must defeat this enemy in Block/Attack phase only");
  } else if (siteIsFortified) {
    summary = "Fortified Site";
    details.push("Only Siege attacks can target enemies in Ranged phase");
    details.push("Regular Ranged attacks have no effect");
  } else {
    summary = "Fortified Enemy";
    details.push("Only Siege attacks can target this enemy in Ranged phase");
    details.push("At a non-fortified site, Siege attacks still work");
  }

  return {
    siteIsFortified,
    hasDoubleFortifiedEnemy,
    hasFortifiedEnemy,
    summary,
    details,
  };
}

export interface FortificationSummaryProps {
  info: FortificationInfo;
}

export function FortificationSummary({ info }: FortificationSummaryProps) {
  const alertClass = info.hasDoubleFortifiedEnemy
    ? "site-panel__fortification--double"
    : "site-panel__fortification--single";

  return (
    <div className={`site-panel__fortification ${alertClass}`}>
      <div className="site-panel__fortification-header">
        <GameIcon type="fortified" size={24} />
        <span className="site-panel__fortification-title">{info.summary}</span>
      </div>
      <ul className="site-panel__fortification-details">
        {info.details.map((detail, idx) => (
          <li key={idx}>{detail}</li>
        ))}
      </ul>
    </div>
  );
}
