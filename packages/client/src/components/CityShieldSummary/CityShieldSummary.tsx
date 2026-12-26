/**
 * Shared City Shield Stack & Leader section used by both HexTooltip and SitePanel.
 */

import type { CSSProperties } from "react";
import { SITE_VOLKARES_CAMP } from "@mage-knight/shared";
import type { ClientPlayer } from "../../rust";
import {
  summarizeCityShields,
  type ShieldSiteSummaryInput,
} from "../../utils/cityShields";
import { GameIcon } from "../Icons";
import "./CityShieldSummary.css";

const CITY_SHIELDS_TITLE = "City Shields";
const CAMP_SHIELDS_TITLE = "Camp Shields";
const PARTIAL_ASSAULT_SHIELDS_TITLE = "Partial Assault Shields";

const CONQUERED_CITY_BENEFIT_NOTE =
  "Leader: +2 hand limit • Participant: +1 hand limit • +1 Influence per own shield";
const CONQUERED_CAMP_BENEFIT_NOTE =
  "Leader: +owned Keeps + 1 hand limit • Participant: +owned Keeps hand limit • +1 Influence per own shield";
const UNCONQUERED_CITY_PERSISTENCE_NOTE =
  "City unconquered — shields persist across assault waves";
const UNCONQUERED_CAMP_PERSISTENCE_NOTE =
  "Camp unconquered — shields persist across assault waves";

const ROLE_LEADER = "leader";
const ROLE_PARTICIPANT = "participant";

export interface CityShieldSummaryProps {
  readonly site: ShieldSiteSummaryInput | null | undefined;
  readonly shieldTokens: readonly string[] | undefined;
  readonly players?: readonly Pick<ClientPlayer, "id" | "hero">[];
  readonly variant: "tooltip" | "panel";
  readonly style?: CSSProperties;
}

export function CityShieldSummary({
  site,
  shieldTokens,
  players,
  variant,
  style,
}: CityShieldSummaryProps) {
  const entries = summarizeCityShields(site, shieldTokens, players);
  if (entries.length === 0) {
    return null;
  }

  const isCamp = site?.siteType === SITE_VOLKARES_CAMP;
  const isConquered = site?.isConquered ?? false;
  const title = isConquered
    ? isCamp
      ? CAMP_SHIELDS_TITLE
      : CITY_SHIELDS_TITLE
    : PARTIAL_ASSAULT_SHIELDS_TITLE;
  const note = isConquered
    ? isCamp
      ? CONQUERED_CAMP_BENEFIT_NOTE
      : CONQUERED_CITY_BENEFIT_NOTE
    : isCamp
      ? UNCONQUERED_CAMP_PERSISTENCE_NOTE
      : UNCONQUERED_CITY_PERSISTENCE_NOTE;

  const body = (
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
      <p className="city-shield-summary__note">{note}</p>
    </div>
  );

  if (variant === "panel") {
    return (
      <section className="site-panel__section site-panel__shields" data-testid="site-panel-shields">
        <h3 className="site-panel__section-title">
          <GameIcon type="block" size={20} className="site-panel__section-icon" />
          {title}
        </h3>
        <div className="site-panel__section-content">{body}</div>
      </section>
    );
  }

  return (
    <div
      className="site-tooltip__shields"
      data-testid="site-tooltip-shields"
      style={style}
    >
      <div className="site-tooltip__shields-title">{title}</div>
      {body}
    </div>
  );
}
