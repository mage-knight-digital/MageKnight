import { formatEntityName, TACTIC_MANA_SEARCH } from "@mage-knight/shared";
import {
  ACTION_ACTIVATE_TACTIC,
  ACTION_INITIATE_MANA_SEARCH,
  actionData,
  actionType,
  type ClientPlayer,
  type LegalAction,
} from "../../rust/types";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { extractSiteActions, formatUnitDisplayName } from "../../rust/legalActionUtils";
import { playSound } from "../../utils/audioManager";
import { getTacticMetadata } from "../Hand/tacticCatalog";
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

interface FreeMoveDescriptor {
  readonly label: string;
  readonly detail?: string;
}

type Describe = (data: Readonly<Record<string, unknown>>, player: ClientPlayer) => FreeMoveDescriptor;

function nameUnit(player: ClientPlayer, instanceId: unknown): string {
  const unit = player.units.find((entry) => entry.instanceId === instanceId);
  return unit ? formatUnitDisplayName(unit.unitId) : "a Unit";
}

const FREE_MOVES: Readonly<Record<string, Describe>> = {
  AltarTribute: (data) => {
    const sources = data["mana_sources"] as readonly { readonly color: string }[];
    return { label: `Pay ${sources.map(({ color }) => color).join(", ")} mana at the altar` };
  },
  AssignBanner: (data, player) => ({
    label: `Give ${formatEntityName(String(data["card_id"]))} to ${nameUnit(player, data["unit_instance_id"])}`,
  }),
  UseBannerCourage: (data, player) => ({
    label: `Ready ${nameUnit(player, data["unit_instance_id"])} with Banner of Courage`,
  }),
  BeginPeacefulMomentHealing: () => ({ label: "Turn Influence into Healing" }),
  RotateMasterOfChaosFree: () => ({ label: "Master of Chaos (free advance)" }),
  [ACTION_ACTIVATE_TACTIC]: (_data, player) => {
    const meta = getTacticMetadata(player.selectedTactic);
    const name = meta?.name ?? (player.selectedTactic ? formatEntityName(player.selectedTactic) : "Tactic");
    return {
      label: `Use ${name}`,
      detail: meta?.actionDetail ?? meta?.summary,
    };
  },
  [ACTION_INITIATE_MANA_SEARCH]: () => {
    const meta = getTacticMetadata(TACTIC_MANA_SEARCH);
    return {
      label: `Use ${meta?.name ?? "Mana Search"}`,
      detail: meta?.actionDetail ?? "Reroll up to 2 Source dice",
    };
  },
};

export interface FreeMove {
  readonly label: string;
  readonly detail?: string;
  readonly action: LegalAction;
}

export function getFreeMoves(legalActions: readonly LegalAction[], player: ClientPlayer): FreeMove[] {
  return legalActions.flatMap((action) => {
    const describe = FREE_MOVES[actionType(action)];
    if (!describe) return [];
    const described = describe(actionData(action) ?? {}, player);
    return [{ label: described.label, detail: described.detail, action }];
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
      return [
        {
          id,
          label,
          detail,
          onClick: () => {
            playSound("uiClick");
            sendAction(siteAction.action);
          },
        },
      ];
    }
    const pane = SITE_OFFER_PANES[siteAction.kind];
    return pane && onOpenOffer
      ? [
          {
            id,
            label,
            detail,
            onClick: () => {
              playSound("uiClick");
              onOpenOffer(pane);
            },
          },
        ]
      : [];
  });
  const free = player ? getFreeMoves(legalActions, player) : [];
  buttons.push(
    ...free.map(({ label, detail, action }, index) => ({
      id: `free-${index}`,
      label,
      detail,
      onClick: () => {
        playSound("uiClick");
        sendAction(action);
      },
    })),
  );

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
