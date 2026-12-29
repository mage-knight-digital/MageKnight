import type { SiteOptions } from "@mage-knight/shared";
import type { ClientHexEnemy } from "../../rust";
import { getSiteInteractionIconType } from "../HexTooltip/SiteTooltipContent";
import { GameIcon } from "../Icons";
import { EnemyDetails } from "./SiteEnemyDetails";

export interface SiteArrivalSectionsProps {
  siteOptions: SiteOptions;
  siteType?: string;
  enemies?: readonly ClientHexEnemy[];
  hasVariantAmbush?: boolean;
  recruitableUnits: Array<{ id: string; name: string; costLabel?: string }> | null;
  onNavigateToUnitOffer?: () => void;
  canHealNow: boolean;
  onOpenHealing?: () => void;
  onClose: () => void;
}

export function SiteArrivalSections({
  siteOptions,
  siteType,
  enemies,
  hasVariantAmbush = false,
  recruitableUnits,
  onNavigateToUnitOffer,
  canHealNow,
  onOpenHealing,
  onClose,
}: SiteArrivalSectionsProps) {
  return (
    <>
      {siteOptions.canEnter && siteOptions.enterDescription && (
        <section className="site-panel__section">
          <h3 className="site-panel__section-title">
            <GameIcon type="combat" size={20} className="site-panel__section-icon" />
            Combat
          </h3>
          <div className="site-panel__section-content">
            <p className="site-panel__description">{siteOptions.enterDescription}</p>
            {enemies && enemies.length > 0 && (
              <EnemyDetails enemies={enemies} hasVariantAmbush={hasVariantAmbush} />
            )}
          </div>
        </section>
      )}

      {siteOptions.enterRestrictions && (
        <section className="site-panel__section">
          <h3 className="site-panel__section-title">
            <GameIcon type="fortified" size={20} className="site-panel__section-icon" />
            Restrictions
          </h3>
          <div className="site-panel__section-content">
            {siteOptions.enterRestrictions.nightManaRules && (
              <div className="site-panel__restriction">
                <GameIcon type="spell" size={24} className="site-panel__restriction-icon" />
                <div className="site-panel__restriction-text">
                  <strong>Night Rules</strong>
                  <span>No gold mana, black mana available</span>
                </div>
              </div>
            )}
            {siteOptions.enterRestrictions.unitsAllowed === false && (
              <div className="site-panel__restriction">
                <GameIcon type="block" size={24} className="site-panel__restriction-icon" />
                <div className="site-panel__restriction-text">
                  <strong>No Units</strong>
                  <span>You must fight alone</span>
                </div>
              </div>
            )}
          </div>
        </section>
      )}

      {siteOptions.conquestReward && (
        <section className="site-panel__section">
          <h3 className="site-panel__section-title">
            <GameIcon type="fame" size={20} className="site-panel__section-icon" />
            Reward
          </h3>
          <div className="site-panel__section-content">
            <p className="site-panel__description">{siteOptions.conquestReward}</p>
          </div>
        </section>
      )}

      {siteOptions.canInteract && siteOptions.interactOptions && (
        <section className="site-panel__section">
          <h3 className="site-panel__section-title">
            <GameIcon
              type={getSiteInteractionIconType(siteType ?? siteOptions.siteType)}
              size={20}
              className="site-panel__section-icon"
            />
            Services
          </h3>
          <div className="site-panel__section-content">
            {siteOptions.interactOptions.canHeal && (
              <div className="site-panel__service">
                <GameIcon type="heal" size={20} className="site-panel__service-icon" />
                <div className="site-panel__service-text">
                  <strong>Healing</strong>
                  <span>{siteOptions.interactOptions.healCost} Influence = 1 HP</span>
                  {canHealNow && onOpenHealing && (
                    <button
                      type="button"
                      className="site-panel__view-offer-link"
                      onClick={() => {
                        onClose();
                        onOpenHealing();
                      }}
                    >
                      Allocate Healing
                    </button>
                  )}
                </div>
              </div>
            )}
            {siteOptions.interactOptions.canRecruit && (
              <div className="site-panel__service">
                <GameIcon type="block" size={20} className="site-panel__service-icon" />
                <div className="site-panel__service-text">
                  <strong>Recruit Units</strong>
                  {recruitableUnits && recruitableUnits.length > 0 ? (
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
                  ) : recruitableUnits ? (
                    <span className="site-panel__no-units">No matching units in current offer</span>
                  ) : (
                    <span>Units available for hire</span>
                  )}
                </div>
              </div>
            )}
            {siteOptions.interactOptions.canBuySpells && (
              <div className="site-panel__service">
                <GameIcon type="spell" size={20} className="site-panel__service-icon" />
                <div className="site-panel__service-text">
                  <strong>Buy Spells</strong>
                  <span>
                    {siteOptions.interactOptions.spellCost ?? 7} Influence + matching mana
                  </span>
                </div>
              </div>
            )}
            {siteOptions.interactOptions.canBuyAdvancedActions && (
              <div className="site-panel__service">
                <GameIcon type="attack" size={20} className="site-panel__service-icon" />
                <div className="site-panel__service-text">
                  <strong>Buy Advanced Action</strong>
                  <span>{siteOptions.interactOptions.advancedActionCost ?? 6} Influence</span>
                </div>
              </div>
            )}
          </div>
        </section>
      )}
    </>
  );
}
