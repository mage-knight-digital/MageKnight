import type { SitePanelInfo } from "@mage-knight/shared";
import type { ClientHexEnemy, ClientPlayer, ClientSite } from "../../rust";
import { getSiteInteractionIconType } from "../HexTooltip/SiteTooltipContent";
import { GameIcon } from "../Icons";
import { MazePathSummary } from "../MazePathSummary";
import { EnemyDetails } from "./SiteEnemyDetails";

export interface SiteScoutingSectionsProps {
  info: SitePanelInfo;
  site?: Pick<ClientSite, "siteType" | "mazePaths" | "isDestroyed"> | null;
  players?: readonly Pick<ClientPlayer, "id" | "hero">[];
  enemies?: readonly ClientHexEnemy[];
  hasVariantAmbush?: boolean;
  shouldShowSpecial: boolean;
  recruitableUnits: Array<{ id: string; name: string; costLabel?: string }> | null;
  onNavigateToUnitOffer?: () => void;
  canHealNow: boolean;
  onOpenHealing?: () => void;
  onClose: () => void;
}

export function SiteScoutingSections({
  info,
  site,
  players,
  enemies,
  hasVariantAmbush = false,
  shouldShowSpecial,
  recruitableUnits,
  onNavigateToUnitOffer,
  canHealNow,
  onOpenHealing,
  onClose,
}: SiteScoutingSectionsProps) {
  return (
    <>
      {info.fight && (
        <section className="site-panel__section">
          <h3 className="site-panel__section-title">
            <GameIcon type="combat" size={20} className="site-panel__section-icon" />
            Combat
          </h3>
          <div className="site-panel__section-content">
            <p className="site-panel__description">{info.fight}</p>
            {enemies && enemies.length > 0 && (
              <EnemyDetails enemies={enemies} hasVariantAmbush={hasVariantAmbush} />
            )}
          </div>
        </section>
      )}

      {info.reward && (
        <section className="site-panel__section">
          <h3 className="site-panel__section-title">
            <GameIcon type="fame" size={20} className="site-panel__section-icon" />
            Reward
          </h3>
          <div className="site-panel__section-content">
            <p className="site-panel__description">{info.reward}</p>
          </div>
        </section>
      )}

      {info.services && info.services.length > 0 && (
        <section className="site-panel__section">
          <h3 className="site-panel__section-title">
            <GameIcon
              type={site ? getSiteInteractionIconType(site.siteType) : "influence"}
              size={20}
              className="site-panel__section-icon"
            />
            Services
          </h3>
          <div className="site-panel__section-content">
            {info.services.map((service, i) => {
              const isRecruitService = service.toLowerCase().includes("recruit");
              if (isRecruitService && recruitableUnits) {
                return (
                  <div key={i} className="site-panel__service">
                    <GameIcon type="block" size={20} className="site-panel__service-icon" />
                    <div className="site-panel__service-text">
                      <strong>{service.includes("Add Elite") ? service : "Recruit Units"}</strong>
                      {recruitableUnits.length > 0 ? (
                        <>
                          <span>
                            {recruitableUnits.length} unit{recruitableUnits.length !== 1 ? "s" : ""} available
                          </span>
                          <ul className="site-panel__unit-list">
                            {recruitableUnits.map((unit) => (
                              <li key={unit.id}>
                                {unit.costLabel ? `${unit.name} (${unit.costLabel})` : unit.name}
                              </li>
                            ))}
                          </ul>
                          {onNavigateToUnitOffer && (
                            <button
                              type="button"
                              className="site-panel__view-offer-link"
                              onClick={onNavigateToUnitOffer}
                            >
                              View in Offer
                            </button>
                          )}
                        </>
                      ) : (
                        <span className="site-panel__no-units">No matching units in current offer</span>
                      )}
                    </div>
                  </div>
                );
              }
              const isHealService = service.toLowerCase().startsWith("heal");
              if (isHealService) {
                const clickable = canHealNow && Boolean(onOpenHealing);
                return (
                  <div key={i} className="site-panel__service">
                    <GameIcon type="heal" size={20} className="site-panel__service-icon" />
                    <div className="site-panel__service-text">
                      <strong>Healing</strong>
                      <span>{service}</span>
                      {clickable && (
                        <button
                          type="button"
                          className="site-panel__view-offer-link"
                          onClick={() => {
                            onClose();
                            onOpenHealing?.();
                          }}
                        >
                          Allocate Healing
                        </button>
                      )}
                    </div>
                  </div>
                );
              }
              return (
                <p key={i} className="site-panel__description">
                  {service}
                </p>
              );
            })}
          </div>
        </section>
      )}

      {site && (site.siteType === "maze" || site.siteType === "labyrinth") && (
        <section className="site-panel__section">
          <h3 className="site-panel__section-title">
            <GameIcon type="fame" size={20} className="site-panel__section-icon" />
            Paths
          </h3>
          <div className="site-panel__section-content">
            <MazePathSummary site={site} players={players} />
          </div>
        </section>
      )}

      {shouldShowSpecial && info.special && info.special.length > 0 && (
        <section className="site-panel__section">
          <h3 className="site-panel__section-title">
            <GameIcon type={site?.isDestroyed ? "unfortified" : "fortified"} size={20} className="site-panel__section-icon" />
            Rules
          </h3>
          <div className="site-panel__section-content">
            {info.special.map((rule, i) => (
              <p key={i} className="site-panel__description">
                {rule}
              </p>
            ))}
          </div>
        </section>
      )}
    </>
  );
}
