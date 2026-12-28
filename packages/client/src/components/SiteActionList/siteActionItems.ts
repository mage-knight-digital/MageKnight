/**
 * What you can do at the site your hero stands on, worded for the turn plate
 * and for the list that opens beside the hero.
 */

import {
  BURN_MONASTERY_REP_PENALTY,
  MIN_REPUTATION,
} from "../../rust/generated/siteRules";
import type { SiteActionInfo } from "../../rust/legalActionUtils";
import type { LegalAction } from "../../rust/types";

export const SITE_ITEM_HEAL = "heal" as const;

export const BURN_MONASTERY_DETAIL =
  `Immediately −${BURN_MONASTERY_REP_PENALTY} Reputation (clamped at ${MIN_REPUTATION}), even if defeated; failing leaves the monastery unburned; no units allowed (except Bonds of Loyalty).`;

export type SiteAction =
  | { kind: "legalAction"; action: LegalAction }
  | { kind: "openDetails" }
  | { kind: "openHealing" }
  | { kind: "openSpellOffer" }
  | { kind: "openAAOffer" }
  | { kind: "openUnitOffer" };

export interface SiteActionItem {
  readonly id: string;
  readonly label: string;
  readonly shortcut: string;
  readonly detail?: string;
  readonly siteAction: SiteAction;
}

export function buildSiteActionItems(info: SiteActionInfo): SiteActionItem[] {
  const items: SiteActionItem[] = [];
  const addMove = (id: string, label: string, shortcut: string, action: LegalAction | undefined) => {
    if (action) items.push({ id, label, shortcut, siteAction: { kind: "legalAction", action } });
  };

  addMove("interact", "Talk to the locals", "I", info.beginInteractionAction);
  addMove("enter", "Enter and fight", "E", info.enterAction);
  if (info.canHealAtSite) {
    items.push({ id: SITE_ITEM_HEAL, label: "Buy healing", shortcut: "H", siteAction: { kind: "openHealing" } });
  }
  if (info.recruitActions.length > 0) {
    items.push({ id: "recruit", label: "Recruit a Unit", shortcut: "R", siteAction: { kind: "openUnitOffer" } });
  }
  if (info.buySpellActions.length > 0) {
    items.push({ id: "spell", label: "Buy a Spell", shortcut: "S", siteAction: { kind: "openSpellOffer" } });
  }
  if (info.learnAAActions.length > 0) {
    items.push({ id: "train-monastery", label: "Learn an Advanced Action", shortcut: "T", siteAction: { kind: "openUnitOffer" } });
  }
  if (info.buyCityAAActions.length > 0) {
    items.push({
      id: "train",
      label: "Learn an Advanced Action",
      shortcut: info.learnAAActions.length > 0 ? "C" : "T",
      siteAction: { kind: "openAAOffer" },
    });
  }
  addMove("draw", "Learn the top card of the Advanced Action deck", "K", info.buyCityAAFromDeckAction);
  addMove("artifact", "Buy an Artifact for 12 Influence", "A", info.buyArtifactAction);
  addMove("elite", "Add an elite Unit to the offer for 2 Influence", "U", info.addEliteAction);
  addMove("regular-unit", "Add Regular Unit (1 Influence)", "V", info.addRegularUnitAction);
  for (const pursuit of info.pursueStragglersActions) {
    const label =
      pursuit.target === "green"
        ? "Hunt Stragglers: Green"
        : pursuit.target === "red"
          ? "Hunt Stragglers: Red"
          : "Hunt Stragglers: Both";
    const shortcut =
      pursuit.target === "green" ? "1" : pursuit.target === "red" ? "2" : "3";
    items.push({
      id: `pursue-stragglers-${pursuit.target}`,
      label,
      shortcut,
      siteAction: { kind: "legalAction", action: pursuit.action },
    });
  }
  if (info.burnAction) {
    items.push({
      id: "burn",
      label: "Burn the monastery",
      shortcut: "B",
      detail: BURN_MONASTERY_DETAIL,
      siteAction: { kind: "legalAction", action: info.burnAction },
    });
  }
  addMove("plunder", "Plunder the village", "P", info.plunderAction);
  for (const [index, glade] of info.activateGladeActions.entries()) {
    items.push({
      id: glade.replacePlayer ? `activate-glade-replace-${glade.replacePlayer}` : "activate-glade",
      label: glade.replacePlayer
        ? `Mark glade (replace ${glade.replacePlayer})`
        : "Mark magical glade",
      shortcut: index === 0 ? "G" : String(index + 1),
      siteAction: { kind: "legalAction", action: glade.action },
    });
  }
  const dieCountsByColor = new Map<string, number>();
  for (const seal of info.sealGraveyardActions) {
    if (seal.manaSource.type === "die") {
      dieCountsByColor.set(
        seal.manaSource.color,
        (dieCountsByColor.get(seal.manaSource.color) ?? 0) + 1
      );
    }
  }
  const seenDieByColor = new Map<string, number>();
  for (const [index, seal] of info.sealGraveyardActions.entries()) {
    const color =
      seal.manaSource.color.charAt(0).toUpperCase() + seal.manaSource.color.slice(1);
    const sourceType = seal.manaSource.type;
    let labelDetail = `${color} ${sourceType}`;
    if (sourceType === "die" && (dieCountsByColor.get(seal.manaSource.color) ?? 0) > 1) {
      const dieNum = (seenDieByColor.get(seal.manaSource.color) ?? 0) + 1;
      seenDieByColor.set(seal.manaSource.color, dieNum);
      labelDetail = `${color} die #${dieNum}`;
    }
    const dieSuffix = seal.manaSource.dieId ? `-${seal.manaSource.dieId}` : "";
    items.push({
      id: `seal-graveyard-${seal.manaSource.color}-${sourceType}${dieSuffix}`,
      label: `Seal graveyard (${labelDetail})`,
      shortcut: index === 0 ? "L" : index < 9 ? String(index + 1) : "",
      siteAction: { kind: "legalAction", action: seal.action },
    });
  }
  addMove("incantation", "Perform incantation", "N", info.incantationAction);
  return items;
}
