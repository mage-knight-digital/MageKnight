/**
 * Shared City Shield Stack & Leader summary list used by both HexTooltip and SitePanel.
 */

import type { CityShieldEntry } from "../../utils/cityShields";
import "./CityShieldSummary.css";

export const CITY_SHIELDS_TITLE = "City Shields";
export const PARTIAL_ASSAULT_SHIELDS_TITLE = "Partial Assault Shields";

const CONQUERED_BENEFIT_NOTE =
  "Leader: +2 hand limit • Participant: +1 hand limit • +1 Influence per own shield";
const UNCONQUERED_PERSISTENCE_NOTE =
  "City unconquered — shields persist across assault waves";

const ROLE_LEADER = "leader";
const ROLE_PARTICIPANT = "participant";

export function getCityShieldSectionTitle(isConquered: boolean): string {
  return isConquered ? CITY_SHIELDS_TITLE : PARTIAL_ASSAULT_SHIELDS_TITLE;
}

export interface CityShieldSummaryProps {
  readonly entries: readonly CityShieldEntry[];
  readonly isConquered: boolean;
  readonly variant: "tooltip" | "panel";
}

export function CityShieldSummary({
  entries,
  isConquered,
  variant,
}: CityShieldSummaryProps) {
  if (entries.length === 0) {
    return null;
  }

  return (
    <div className={`city-shield-summary city-shield-summary--${variant}`}>
      <ul className="city-shield-summary__list">
        {entries.map((entry) => {
          const role = entry.isLeader ? ROLE_LEADER : ROLE_PARTICIPANT;
          return (
            <li
              key={entry.playerId}
              className="city-shield-summary__row"
              data-player-id={entry.playerId}
            >
              <span
                className="city-shield-summary__swatch"
                style={{ backgroundColor: entry.colorHex }}
              />
              <span className="city-shield-summary__name">{entry.displayName}</span>
              {isConquered && (
                <span
                  className={`city-shield-summary__role city-shield-summary__role--${role}`}
                  data-role={role}
                >
                  {entry.isLeader ? "Leader" : "Participant"}
                </span>
              )}
              <span className="city-shield-summary__count">
                {entry.count} {entry.count === 1 ? "shield" : "shields"}
              </span>
            </li>
          );
        })}
      </ul>
      <p className="city-shield-summary__note">
        {isConquered ? CONQUERED_BENEFIT_NOTE : UNCONQUERED_PERSISTENCE_NOTE}
      </p>
    </div>
  );
}
