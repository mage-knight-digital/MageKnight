import {
  SITE_HIDDEN_VALLEY,
  SITE_MAGICAL_GLADE,
  SITE_VOLKARES_CAMP,
  formatEntityName,
  hexKey,
  type BasicManaColor,
  type HexCoord,
} from "@mage-knight/shared";
import { SITE_HEALING_COSTS, X_SPACE_REPUTATION } from "../generated/siteRules";
import type {
  ClientGameState,
  ClientPlayer,
  ClientSite,
  LearningDestination,
  LegalAction,
  ManaSourceInfo,
  PursuitTarget,
} from "../types";

export interface RecruitActionInfo {
  readonly unitId: string;
  readonly offerIndex: number;
  readonly influenceCost: number;
  readonly useBondsOfLoyalty: boolean;
  readonly discountReputationPenalty: number;
  readonly manaColor?: BasicManaColor;
  readonly action: LegalAction;
}

/** Format the recruit label for a single legal `RecruitUnit` option. */
export function formatSingleRecruitLabel(opt: RecruitActionInfo): string {
  const tags: string[] = [];
  if (opt.useBondsOfLoyalty) tags.push("Bonds");
  if (opt.discountReputationPenalty !== 0) {
    tags.push(`${opt.discountReputationPenalty} Rep`);
  }
  const manaSuffix = opt.manaColor ? ` + ${formatEntityName(opt.manaColor)} mana` : "";
  const suffix = tags.length > 0 ? ` (${tags.join(", ")})` : "";
  return `Recruit for ${opt.influenceCost} Influence${manaSuffix}${suffix}`;
}

/** Format the recruit label when multiple `RecruitUnit` options share an offer slot. */
export function formatMultiRecruitLabel(
  options: readonly RecruitActionInfo[],
  style: "offer" | "parley",
): string {
  const normalRecruit = options.find(
    (r) => !r.useBondsOfLoyalty && r.discountReputationPenalty === 0 && !r.manaColor,
  );
  const bondsRecruit = options.find(
    (r) => r.useBondsOfLoyalty && r.discountReputationPenalty === 0 && !r.manaColor,
  );
  if (options.length === 2 && normalRecruit && bondsRecruit) {
    return style === "offer"
      ? `Recruit: ${bondsRecruit.influenceCost} (Bonds) / ${normalRecruit.influenceCost} Inf`
      : `Recruit (${bondsRecruit.influenceCost} Bonds or ${normalRecruit.influenceCost} Inf)`;
  }
  const firstCost = options[0]?.influenceCost;
  const uniformSimpleMana = options.every(
    (r) =>
      !r.useBondsOfLoyalty &&
      r.discountReputationPenalty === 0 &&
      r.influenceCost === firstCost &&
      r.manaColor !== undefined,
  );
  if (uniformSimpleMana) {
    return `Recruit for ${firstCost} Influence + mana`;
  }
  const parts = options.map((r) => {
    const tags: string[] = [];
    if (r.useBondsOfLoyalty) tags.push("Bonds");
    if (r.discountReputationPenalty !== 0) {
      tags.push(`${r.discountReputationPenalty} Rep`);
    }
    if (r.manaColor) tags.push(formatEntityName(r.manaColor));
    if (tags.length === 0) return `${r.influenceCost} Inf`;
    return style === "offer"
      ? `${r.influenceCost} (${tags.join(", ")})`
      : `${r.influenceCost} ${tags.join(", ")}`;
  });
  return style === "offer"
    ? `Recruit: ${parts.join(" / ")}`
    : `Recruit (${parts.join(" or ")})`;
}

export interface SiteActionInfo {
  canBeginInteraction: boolean;
  beginInteractionAction?: LegalAction;
  canEnter: boolean;
  enterAction?: LegalAction;
  healOptions: { healing: number; action: LegalAction }[];
  healUnitSiteActions: { unitInstanceId: string; action: LegalAction }[];
  spendHealingHeroAction?: LegalAction;
  spendHealingUnitActions: { unitInstanceId: string; action: LegalAction }[];
  /** True if any free pooled healing action (hero Wound or wounded unit) is available. */
  canSpendHealingFromPool: boolean;
  /** True if any healing action (hero wounds or wounded units) is available at the site. */
  canHealAtSite: boolean;
  buySpellActions: { cardId: string; offerIndex: number; manaColor: string; action: LegalAction }[];
  learnAAActions: { cardId: string; offerIndex: number; action: LegalAction }[];
  buyCityAAActions: { cardId: string; offerIndex: number; action: LegalAction }[];
  learningAAActions: {
    cardId: string;
    offerIndex: number;
    destination: LearningDestination;
    action: LegalAction;
  }[];
  canBurnMonastery: boolean;
  burnAction?: LegalAction;
  activateGladeActions: { replacePlayer: string | null; action: LegalAction }[];
  sealGraveyardActions: { manaSource: ManaSourceInfo; action: LegalAction }[];
  canPerformIncantation: boolean;
  incantationAction?: LegalAction;
  canPlunder: boolean;
  plunderAction?: LegalAction;
  canBuyArtifact: boolean;
  buyArtifactAction?: LegalAction;
  canAddElite: boolean;
  addEliteAction?: LegalAction;
  canAddRegularUnit: boolean;
  addRegularUnitAction?: LegalAction;
  pursueStragglersActions: { target: PursuitTarget; action: LegalAction }[];
  canBuyCityAAFromDeck: boolean;
  buyCityAAFromDeckAction?: LegalAction;
  recruitActions: RecruitActionInfo[];
  /** True if any site-related action is available */
  hasSiteActions: boolean;
}

export function extractSiteActions(actions: LegalAction[]): SiteActionInfo {
  const info: SiteActionInfo = {
    canBeginInteraction: false,
    canEnter: false,
    healOptions: [],
    healUnitSiteActions: [],
    spendHealingUnitActions: [],
    canSpendHealingFromPool: false,
    canHealAtSite: false,
    buySpellActions: [],
    learnAAActions: [],
    buyCityAAActions: [],
    learningAAActions: [],
    canBurnMonastery: false,
    activateGladeActions: [],
    sealGraveyardActions: [],
    canPerformIncantation: false,
    canPlunder: false,
    canBuyArtifact: false,
    canAddElite: false,
    canAddRegularUnit: false,
    pursueStragglersActions: [],
    canBuyCityAAFromDeck: false,
    recruitActions: [],
    hasSiteActions: false,
  };

  for (const action of actions) {
    if (typeof action === "string") {
      switch (action) {
        case "SpendHealingOnHero":
          info.spendHealingHeroAction = action;
          break;
        case "BeginInteraction":
          info.canBeginInteraction = true;
          info.beginInteractionAction = action;
          break;
        case "EnterSite":
          info.canEnter = true;
          info.enterAction = action;
          break;
        case "BurnMonastery":
          info.canBurnMonastery = true;
          info.burnAction = action;
          break;
        case "PerformIncantation":
          info.canPerformIncantation = true;
          info.incantationAction = action;
          break;
        case "PlunderSite":
          info.canPlunder = true;
          info.plunderAction = action;
          break;
        case "BuyArtifact":
          info.canBuyArtifact = true;
          info.buyArtifactAction = action;
          break;
        case "AddEliteToOffer":
          info.canAddElite = true;
          info.addEliteAction = action;
          break;
        case "AddRegularUnitToOffer":
          info.canAddRegularUnit = true;
          info.addRegularUnitAction = action;
          break;
        case "BuyCityAdvancedActionFromDeck":
          info.canBuyCityAAFromDeck = true;
          info.buyCityAAFromDeckAction = action;
          break;
      }
      continue;
    }

    if ("InteractSite" in action) {
      info.healOptions.push({ healing: action.InteractSite.healing, action });
    } else if ("HealUnitAtSite" in action) {
      info.healUnitSiteActions.push({
        unitInstanceId: action.HealUnitAtSite.unit_instance_id,
        action,
      });
    } else if ("SpendHealingOnUnit" in action) {
      info.spendHealingUnitActions.push({
        unitInstanceId: action.SpendHealingOnUnit.unit_instance_id,
        action,
      });
    } else if ("BuySpell" in action) {
      info.buySpellActions.push({
        cardId: action.BuySpell.card_id,
        offerIndex: action.BuySpell.offer_index,
        manaColor: action.BuySpell.mana_color,
        action,
      });
    } else if ("LearnAdvancedAction" in action) {
      info.learnAAActions.push({
        cardId: action.LearnAdvancedAction.card_id,
        offerIndex: action.LearnAdvancedAction.offer_index,
        action,
      });
    } else if ("BuyCityAdvancedAction" in action) {
      info.buyCityAAActions.push({
        cardId: action.BuyCityAdvancedAction.card_id,
        offerIndex: action.BuyCityAdvancedAction.offer_index,
        action,
      });
    } else if ("BuyLearningAdvancedAction" in action) {
      info.learningAAActions.push({
        cardId: action.BuyLearningAdvancedAction.card_id,
        offerIndex: action.BuyLearningAdvancedAction.offer_index,
        destination: action.BuyLearningAdvancedAction.destination,
        action,
      });
    } else if ("RecruitUnit" in action) {
      info.recruitActions.push({
        unitId: action.RecruitUnit.unit_id,
        offerIndex: action.RecruitUnit.offer_index,
        influenceCost: action.RecruitUnit.influence_cost,
        useBondsOfLoyalty: Boolean(action.RecruitUnit.use_bonds_of_loyalty),
        discountReputationPenalty: action.RecruitUnit.discount_reputation_penalty ?? 0,
        ...(action.RecruitUnit.mana_color !== undefined
          ? { manaColor: action.RecruitUnit.mana_color }
          : {}),
        action,
      });
    } else if ("ActivateMagicalGlade" in action) {
      info.activateGladeActions.push({
        replacePlayer: action.ActivateMagicalGlade.replace_player ?? null,
        action,
      });
    } else if ("PursueStragglers" in action) {
      info.pursueStragglersActions.push({
        target: action.PursueStragglers.target,
        action,
      });
    } else if ("SealGraveyard" in action) {
      info.sealGraveyardActions.push({
        manaSource: action.SealGraveyard.mana_source,
        action,
      });
    }
  }

  info.canSpendHealingFromPool =
    Boolean(info.spendHealingHeroAction) || info.spendHealingUnitActions.length > 0;
  info.canHealAtSite = info.healOptions.length > 0 || info.healUnitSiteActions.length > 0;
  info.hasSiteActions =
    info.canBeginInteraction ||
    info.canEnter ||
    info.canHealAtSite ||
    info.buySpellActions.length > 0 ||
    info.learnAAActions.length > 0 ||
    info.buyCityAAActions.length > 0 ||
    info.canBurnMonastery ||
    info.activateGladeActions.length > 0 ||
    info.sealGraveyardActions.length > 0 ||
    info.canPerformIncantation ||
    info.canPlunder ||
    info.canBuyArtifact ||
    info.canAddElite ||
    info.canAddRegularUnit ||
    info.pursueStragglersActions.length > 0 ||
    info.canBuyCityAAFromDeck ||
    info.recruitActions.length > 0;

  return info;
}

export interface MazePathOption {
  readonly path: "short" | "medium" | "long";
  readonly action: LegalAction;
}

export interface MazeEntryActions {
  readonly pathOptions: readonly MazePathOption[];
  readonly abandonAction?: LegalAction;
}

export function extractMazeEntryActions(actions: readonly LegalAction[]): MazeEntryActions {
  const pathOptions: MazePathOption[] = [];
  let abandonAction: LegalAction | undefined;
  for (const action of actions) {
    if (action === "AbandonMazeEntry") {
      abandonAction = action;
    } else if (typeof action === "object" && action !== null && "EnterMazePath" in action) {
      const path = action.EnterMazePath.path;
      if (path === "short" || path === "medium" || path === "long") {
        pathOptions.push({ path, action });
      }
    }
  }
  return { pathOptions, abandonAction };
}

/** Return the site on the player's current hex, if any. */
export function getCurrentSite(
  state: Pick<ClientGameState, "map"> | null | undefined,
  player: Pick<ClientPlayer, "position"> | null | undefined,
): ClientSite | null {
  if (!state || !player?.position) return null;
  return state.map.hexes[hexKey(player.position)]?.site ?? null;
}

/** Scope a blocked-interaction reason to the hex currently occupied by the player. */
export function getSitePanelBlockedReason(
  sitePanelHex: HexCoord | null,
  playerPosition: HexCoord | null | undefined,
  blockedReason: string | null,
): string | null {
  if (!sitePanelHex || !playerPosition || !blockedReason) return null;
  return hexKey(sitePanelHex) === hexKey(playerPosition) ? blockedReason : null;
}

/**
 * Explain why site or conquered-camp interaction is blocked at X-space reputation (`-7`).
 * Returns `null` unless the engine flagged `player.siteInteractionBlockedByReputation`.
 */
export function getBlockedSiteInteractionReason(
  player: Pick<ClientPlayer, "siteInteractionBlockedByReputation"> | null | undefined,
  site: Pick<ClientSite, "siteType" | "isBurned"> | null | undefined,
): string | null {
  if (!player?.siteInteractionBlockedByReputation) return null;
  const recovery = "Defeat rampaging enemies or raise reputation to interact again.";
  const repLabel = `${X_SPACE_REPUTATION} (X)`;
  if (site && !site.isBurned && Object.hasOwn(SITE_HEALING_COSTS, site.siteType)) {
    return `Cannot interact or buy healing here: reputation is at ${repLabel}, so locals refuse to talk to you. Direct card/skill healing still works. ${recovery}`;
  }
  if (site?.siteType === SITE_MAGICAL_GLADE || site?.siteType === SITE_HIDDEN_VALLEY) {
    return `Cannot recruit units here: reputation is at ${repLabel}, so locals refuse to talk to you. Glade mana and end-of-turn Wound removal still work. ${recovery}`;
  }
  if (!site || site.isBurned || site.siteType === SITE_VOLKARES_CAMP) {
    return `Cannot interact with the camp: reputation is at ${repLabel}, so locals refuse to talk to you. ${recovery}`;
  }
  return `Cannot interact: reputation is at ${repLabel}, so locals refuse to talk to you. ${recovery}`;
}
