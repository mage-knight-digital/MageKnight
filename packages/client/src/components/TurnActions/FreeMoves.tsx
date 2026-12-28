import { formatEntityName } from "@mage-knight/shared";
import type { ClientPlayer } from "../../rust/types";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { extractSiteActions, formatUnitDisplayName } from "../../rust/legalActionUtils";
import { actionData, actionType, type LegalAction } from "../../rust/types";
import {
  OFFER_PANE_ADVANCED_ACTIONS,
  OFFER_PANE_SPELLS,
  OFFER_PANE_UNITS,
  type OfferPane,
} from "../OfferView";
import { buildSiteActionItems, type SiteAction } from "../SiteActionList";
import { describeSiteArrivalPreview, PARLEY_HOSTED_SITE_ITEM_IDS } from "../SiteParley";

const SITE_OFFER_PANES: Partial<Record<SiteAction["kind"], OfferPane>> = {
  openUnitOffer: OFFER_PANE_UNITS,
  openSpellOffer: OFFER_PANE_SPELLS,
  openAAOffer: OFFER_PANE_ADVANCED_ACTIONS,
};

type Describe = (data: Readonly<Record<string, unknown>>, player: ClientPlayer) => string;

function nameUnit(player: ClientPlayer, instanceId: unknown): string {
  const unit = player.units.find((entry) => entry.instanceId === instanceId);
  return unit ? formatUnitDisplayName(unit.unitId) : "a Unit";
}

const FREE_MOVES: Readonly<Record<string, Describe>> = {
  AltarTribute: (data) => {
    const sources = data["mana_sources"] as readonly { readonly color: string }[];
    return `Pay ${sources.map(({ color }) => color).join(", ")} mana at the altar`;
  },
  AssignBanner: (data, player) =>
    `Give ${formatEntityName(String(data["card_id"]))} to ${nameUnit(player, data["unit_instance_id"])}`,
  UseBannerCourage: (data, player) => `Ready ${nameUnit(player, data["unit_instance_id"])} with Banner of Courage`,
  BeginPeacefulMomentHealing: () => "Turn Influence into Healing",
  RotateMasterOfChaosFree: () => "Master of Chaos (free advance)",
};

interface FreeMove {
  readonly label: string;
  readonly action: LegalAction;
}

export function getFreeMoves(legalActions: readonly LegalAction[], player: ClientPlayer): FreeMove[] {
  return legalActions.flatMap((action) => {
    const describe = FREE_MOVES[actionType(action)];
    return describe ? [{ label: describe(actionData(action) ?? {}, player), action }] : [];
  });
}

interface FreeMovesProps {
  readonly onOpenOffer?: (pane: OfferPane) => void;
  /** Suppress site-commerce buttons already hosted by the expanded SiteParleyTray. */
  readonly isParleyTrayVisible?: boolean;
}

/**
 * Moves outside a fight: what the site under your hero offers, and what belongs
 * to no card in your hand. Healing has a button of its own on the plate.
 */
export function FreeMoves({ onOpenOffer, isParleyTrayVisible = false }: FreeMovesProps) {
  const { state, legalActions, sendAction } = useGame();
  const player = useMyPlayer();
  // Plundering is asked at the start of the turn, by PlunderDecisionOverlay.
  const rawSiteItems = buildSiteActionItems({
    ...extractSiteActions(legalActions as LegalAction[]),
    plunderAction: undefined,
  });
  const arrivalPreview =
    state && player && rawSiteItems.some((item) => item.id === "interact")
      ? describeSiteArrivalPreview(state, player)
      : null;
  const siteItems = rawSiteItems
    .filter((item) => !(isParleyTrayVisible && PARLEY_HOSTED_SITE_ITEM_IDS.has(item.id)))
    .map((item) =>
      item.id === "interact" && arrivalPreview
        ? { ...item, detail: arrivalPreview }
        : item,
    );

  const buttons = siteItems.flatMap(({ id, label, detail, siteAction }) => {
    if (siteAction.kind === "legalAction") {
      return [{ id, label, detail, onClick: () => sendAction(siteAction.action) }];
    }
    const pane = SITE_OFFER_PANES[siteAction.kind];
    return pane && onOpenOffer ? [{ id, label, detail, onClick: () => onOpenOffer(pane) }] : [];
  });
  const free = player ? getFreeMoves(legalActions, player) : [];
  buttons.push(...free.map(({ label, action }, index) => ({
    id: `free-${index}`,
    label,
    detail: undefined as string | undefined,
    onClick: () => sendAction(action),
  })));

  if (buttons.length === 0) return null;
  return (
    <div className="turn-plate__moves">
      {buttons.map(({ id, label, detail, onClick }) => (
        <div key={id} className="turn-plate__move">
          <button
            className="turn-plate__btn"
            type="button"
            title={detail}
            onClick={onClick}
          >
            {label}
          </button>
          {detail && (
            <p className="turn-plate__move-detail" data-testid={`move-detail-${id}`}>
              {detail}
            </p>
          )}
        </div>
      ))}
    </div>
  );
}
