/**
 * Pure Rust-mirroring view-model for Site Parley Mode.
 *
 * Mirrors `packages/engine-rs/crates/mk-engine/src/commerce.rs` for:
 * - Effective Influence (played Influence + pending Reputation + City/Camp shield bonuses,
 *   never double-counting once `reputationBonusAppliedThisTurn` is set).
 * - Reversed-reputation unit costing (Thugs) and Heroes 2x Reputation modifier.
 * - Refugee Camp tiered modifiers (+0 Village, +1 Keep/Tower/Monastery, +3 City-only).
 * - Site-specific offer eligibility (including White City any-unit, Megapolis dual-color,
 *   Conquer & Hold cross-recruiting, Magical Glade / Hidden Valley, and conquered Volkare's Camp).
 * - Direct site services (Healing, Buy Artifact, Draw blind AA, Add Elite Unit, Add Regular Unit)
 *   with exact shortfall and empty-deck explanations.
 */

import {
  CARD_WOUND,
  CITY_COLOR_BLUE,
  CITY_COLOR_GREEN,
  CITY_COLOR_RED,
  CITY_COLOR_WHITE,
  PLAY_SIDEWAYS_AS_INFLUENCE,
  RECRUIT_SITE_CAMP,
  RECRUIT_SITE_CITY,
  RECRUIT_SITE_KEEP,
  MANA_BLUE,
  MANA_GOLD,
  MANA_GREEN,
  MANA_RED,
  MANA_WHITE,
  RECRUIT_SITE_MAGE_TOWER,
  RECRUIT_SITE_MAGICAL_GLADE,
  RECRUIT_SITE_MONASTERY,
  RECRUIT_SITE_VILLAGE,
  SITE_HIDDEN_VALLEY,
  SITE_MAGICAL_GLADE,
  SITE_VOLKARES_CAMP,
  UNIT_THUGS,
  UNIT_TYPE_ELITE,
  canRecruitAt,
  formatEntityName,
  getUnit,
  hexKey,
  isConquerAndHoldScenario,
  isHeroUnitId,
  type BasicManaColor,
  type RecruitSite,
  type UnitDefinition,
} from "@mage-knight/shared";
import {
  X_SPACE_REPUTATION,
} from "../../rust/generated/siteRules";
import {
  getConqueredVolkareCampShieldBonus,
  getSiteHealingCost,
  reputationInfluenceBonus,
} from "../../rust/healingAllocation";
import {
  extractSiteActions,
  getCurrentSite,
  type CardActionGroup,
  type RecruitActionInfo,
  type SiteActionInfo,
} from "../../rust/legalActionUtils";
import {
  SITE_TYPE_KEEP,
  SITE_TYPE_MAGE_TOWER,
  SKILL_NOROWAS_BONDS_OF_LOYALTY,
  getEffectiveCommandSlots,
  type ClientGameState,
  type ClientHexState,
  type ClientPlayer,
  type ClientSite,
  type LegalAction,
  type SiteType,
} from "../../rust/types";
import { getCardManaColor } from "../../utils/cardAtlas";
import type { SiteIconType } from "../Icons";
import { formatSiteName, getSiteIconType, resolveMegapolisAnchorHex } from "../SitePanel/sitePresentation";

// Canonical SiteType wire constants (matching mk_types::enums::SiteType)
const SITE_TYPE_VILLAGE: SiteType = "village";
const SITE_TYPE_MONASTERY: SiteType = "monastery";
const SITE_TYPE_CITY: SiteType = "city";
const SITE_TYPE_REFUGEE_CAMP: SiteType = "refugee_camp";

// Canonical site commerce costs (matching mk_data::sites)
export const SPELL_PURCHASE_COST = 7;
export const MONASTERY_AA_PURCHASE_COST = 6;
export const CITY_AA_PURCHASE_COST = 6;
export const CITY_ARTIFACT_PURCHASE_COST = 12;
export const CITY_ELITE_UNIT_COST = 2;
export const VOLKARE_CAMP_REGULAR_UNIT_COST = 1;
const BONDS_OF_LOYALTY_DISCOUNT = 5;

const INHABITED_SITE_TYPES: ReadonlySet<SiteType> = new Set<SiteType>([
  SITE_TYPE_VILLAGE,
  SITE_TYPE_MONASTERY,
  SITE_TYPE_KEEP,
  SITE_TYPE_MAGE_TOWER,
  SITE_TYPE_CITY,
  SITE_TYPE_REFUGEE_CAMP,
]);

export const PARLEY_OFFER_TAB_UNITS = "units" as const;
export const PARLEY_OFFER_TAB_SPELLS = "spells" as const;
export const PARLEY_OFFER_TAB_MONASTERY_AA = "monastery_aa" as const;
export const PARLEY_OFFER_TAB_CITY_AA = "city_aa" as const;

export type ParleyOfferTabId =
  | typeof PARLEY_OFFER_TAB_UNITS
  | typeof PARLEY_OFFER_TAB_SPELLS
  | typeof PARLEY_OFFER_TAB_MONASTERY_AA
  | typeof PARLEY_OFFER_TAB_CITY_AA;

export const PARLEY_SERVICE_HEAL = "heal" as const;
export const PARLEY_SERVICE_ARTIFACT = "artifact" as const;
export const PARLEY_SERVICE_BLIND_AA = "blind_aa" as const;
export const PARLEY_SERVICE_ADD_ELITE = "add_elite" as const;
export const PARLEY_SERVICE_ADD_REGULAR = "add_regular" as const;

export type ParleyServiceKind =
  | typeof PARLEY_SERVICE_HEAL
  | typeof PARLEY_SERVICE_ARTIFACT
  | typeof PARLEY_SERVICE_BLIND_AA
  | typeof PARLEY_SERVICE_ADD_ELITE
  | typeof PARLEY_SERVICE_ADD_REGULAR;

export type ParleyCardMode = "direct" | "sideways-influence";

export interface ParleyInfluenceSummary {
  readonly playedInfluence: number;
  readonly effectiveInfluence: number;
  readonly pendingReputationBonus: number;
  readonly pendingCityShieldBonus: number;
  readonly pendingCampShieldBonus: number;
  readonly reputationApplied: boolean;
  readonly hasInhabitedOrCampBonus: boolean;
  /** Compact inline breakdown shown beside Effective Influence in SiteParleyBar. */
  readonly breakdownText: string | null;
}

export interface ParleyServiceItem {
  readonly kind: ParleyServiceKind;
  readonly title: string;
  readonly costText: string;
  readonly statusText: string;
  readonly isAvailable: boolean;
  readonly action?: LegalAction;
}

export interface ParleyOfferCard {
  readonly key: string;
  readonly id: string;
  readonly offerIndex: number;
  readonly kind: "unit" | "card";
  readonly name: string;
  readonly isElite?: boolean;
  readonly isMonasteryAction?: boolean;
  readonly canAcquire: boolean;
  readonly caption: string;
  readonly detail?: string;
  readonly action?: LegalAction;
  /** Present when both Normal and Bonds of Loyalty recruitment slots are legal. */
  readonly recruitSlotOptions?: readonly RecruitActionInfo[];
}

export interface ParleyOfferCategory {
  readonly id: ParleyOfferTabId;
  readonly label: string;
  readonly cards: readonly ParleyOfferCard[];
  readonly affordableCount: number;
}

export interface SiteParleyModel {
  readonly siteName: string;
  readonly title: string;
  readonly siteIconType: SiteIconType | null;
  readonly influence: ParleyInfluenceSummary;
  readonly services: readonly ParleyServiceItem[];
  readonly categories: readonly ParleyOfferCategory[];
  readonly totalOfferCount: number;
  readonly affordableCount: number;
  readonly instruction: string;
  readonly emptyOfferNote: string | null;
}

function capitalize(value: string): string {
  return value.length > 0 ? value.charAt(0).toUpperCase() + value.slice(1) : value;
}

function actsAsMagicalGlade(siteType: SiteType): boolean {
  return siteType === SITE_MAGICAL_GLADE || siteType === SITE_HIDDEN_VALLEY;
}

function isInhabitedSiteType(siteType: SiteType): boolean {
  return INHABITED_SITE_TYPES.has(siteType);
}

/** True when `player` stands on or adjacent to a conquered Volkare's Camp. */
export function isAtOrAdjacentConqueredCamp(
  state: ClientGameState | null | undefined,
  player: ClientPlayer | null | undefined,
): boolean {
  const camp = state?.volkareCamp;
  if (!camp?.isConquered || !player?.position) return false;
  const dq = player.position.q - camp.coord.q;
  const dr = player.position.r - camp.coord.r;
  return Math.max(Math.abs(dq), Math.abs(dr), Math.abs(dq + dr)) <= 1;
}

/** Map a ClientSite's type to its RecruitSite constant (matching commerce.rs). */
export function siteTypeToRecruitSite(siteType: SiteType): RecruitSite | null {
  switch (siteType) {
    case SITE_TYPE_VILLAGE:
      return RECRUIT_SITE_VILLAGE;
    case SITE_TYPE_KEEP:
      return RECRUIT_SITE_KEEP;
    case SITE_TYPE_MAGE_TOWER:
      return RECRUIT_SITE_MAGE_TOWER;
    case SITE_TYPE_MONASTERY:
      return RECRUIT_SITE_MONASTERY;
    case SITE_TYPE_CITY:
      return RECRUIT_SITE_CITY;
    case SITE_TYPE_REFUGEE_CAMP:
      return RECRUIT_SITE_CAMP;
    case SITE_MAGICAL_GLADE:
    case SITE_HIDDEN_VALLEY:
      return RECRUIT_SITE_MAGICAL_GLADE;
    default:
      return null;
  }
}

/** Tiered cost modifier for Refugee Camp recruitment (commerce.rs:899-913). */
export function refugeeCampCostModifier(unit: UnitDefinition): number {
  if (canRecruitAt(unit, RECRUIT_SITE_VILLAGE)) return 0;
  if (
    canRecruitAt(unit, RECRUIT_SITE_KEEP) ||
    canRecruitAt(unit, RECRUIT_SITE_MAGE_TOWER) ||
    canRecruitAt(unit, RECRUIT_SITE_MONASTERY)
  ) {
    return 1;
  }
  if (canRecruitAt(unit, RECRUIT_SITE_CITY)) return 3;
  return 0;
}

function getCityColors(site: ClientSite | null | undefined): BasicManaColor[] {
  if (!site || site.siteType !== SITE_TYPE_CITY || !site.isConquered || site.isBurned || site.isDestroyed) {
    return [];
  }
  const colors: BasicManaColor[] = [];
  if (site.cityColor) colors.push(site.cityColor);
  if (site.partnerCityColor && !colors.includes(site.partnerCityColor)) {
    colors.push(site.partnerCityColor);
  }
  return colors;
}

function getCurrentHex(
  state: ClientGameState | null | undefined,
  player: ClientPlayer | null | undefined,
): ClientHexState | null {
  if (!state || !player?.position) return null;
  return state.map.hexes[hexKey(player.position)] ?? null;
}

function isSiteAccessibleForRecruitment(
  state: ClientGameState,
  player: ClientPlayer,
  site: ClientSite | null,
): boolean {
  if (!site || site.isBurned || site.isDestroyed) return false;
  if (site.requiresLiberation && !site.isConquered) return false;
  switch (site.siteType) {
    case SITE_TYPE_VILLAGE:
    case SITE_TYPE_REFUGEE_CAMP:
    case SITE_MAGICAL_GLADE:
    case SITE_HIDDEN_VALLEY:
    case SITE_TYPE_MONASTERY:
      return true;
    case SITE_TYPE_KEEP:
      return site.isConquered && isFriendlyOwnedSite(state, player, site);
    case SITE_TYPE_MAGE_TOWER:
      return site.isConquered && (
        !isConquerAndHoldScenario(state.scenarioId) || isFriendlyOwnedSite(state, player, site)
      );
    case SITE_TYPE_CITY:
      return site.isConquered;
    default:
      return false;
  }
}

function isFriendlyOwnedSite(
  state: ClientGameState,
  player: ClientPlayer,
  site: ClientSite,
): boolean {
  if (!site.owner) return false;
  if (site.owner === player.id) return true;
  if (!player.team) return false;
  const owner = state.players.find((p) => p.id === site.owner);
  return owner?.team === player.team;
}

function getCityShieldBonus(
  state: ClientGameState,
  player: ClientPlayer,
  hex: ClientHexState | null,
): number {
  const site = hex?.site;
  if (!hex || !site || site.siteType !== SITE_TYPE_CITY || !site.isConquered || site.isDestroyed) {
    return 0;
  }
  const anchorHex = resolveMegapolisAnchorHex(hex, state.map.hexes);
  return anchorHex.shieldTokens.filter((id) => id === player.id).length;
}

/**
 * Derive a lower bound on effective Influence proven by authoritative Rust legalActions.
 * Protects UI accuracy when `RuleOverride::IgnoreReputation` (Arcane Disguise) is active
 * without exposing internal engine modifiers on the wire.
 */
function inferMinEffectiveInfluenceFromActions(
  player: ClientPlayer,
  site: ClientSite | null,
  siteActions: SiteActionInfo,
): number {
  let minInfluence = 0;

  const healCost = site && !site.isBurned ? getSiteHealingCost(site.siteType) : null;
  if (healCost !== null) {
    for (const opt of siteActions.healOptions) {
      minInfluence = Math.max(minInfluence, opt.healing * healCost);
    }
    const unitsById = new Map(player.units.map((u) => [u.instanceId, u]));
    for (const unitHeal of siteActions.healUnitSiteActions) {
      const unit = unitsById.get(unitHeal.unitInstanceId);
      if (!unit) continue;
      const neededHp = Math.max(0, unit.level - player.healingPoints);
      minInfluence = Math.max(minInfluence, neededHp * healCost);
    }
  }

  for (const r of siteActions.recruitActions) {
    minInfluence = Math.max(minInfluence, r.influenceCost);
  }
  if (siteActions.buySpellActions.length > 0) {
    minInfluence = Math.max(minInfluence, SPELL_PURCHASE_COST);
  }
  if (siteActions.learnAAActions.length > 0) {
    minInfluence = Math.max(minInfluence, MONASTERY_AA_PURCHASE_COST);
  }
  if (siteActions.buyCityAAActions.length > 0 || siteActions.canBuyCityAAFromDeck) {
    minInfluence = Math.max(minInfluence, CITY_AA_PURCHASE_COST);
  }
  if (siteActions.canBuyArtifact) {
    minInfluence = Math.max(minInfluence, CITY_ARTIFACT_PURCHASE_COST);
  }
  if (siteActions.canAddElite) {
    minInfluence = Math.max(minInfluence, CITY_ELITE_UNIT_COST);
  }
  if (siteActions.canAddRegularUnit) {
    minInfluence = Math.max(minInfluence, VOLKARE_CAMP_REGULAR_UNIT_COST);
  }

  return minInfluence;
}

/**
 * Compute effective Influence during Site Parley matching `commerce.rs::compute_effective_influence`.
 * Never double-counts Reputation or shield bonuses after `reputationBonusAppliedThisTurn` flips true.
 */
export function computeEffectiveParleyInfluence(
  state: ClientGameState,
  player: ClientPlayer,
  legalActions: readonly LegalAction[] = [],
): ParleyInfluenceSummary {
  const hex = getCurrentHex(state, player);
  const site = hex?.site ?? null;
  const campAdjacent = isAtOrAdjacentConqueredCamp(state, player);
  const hasInhabitedSite =
    site !== null && !site.isDestroyed && !site.isBurned && isInhabitedSiteType(site.siteType);
  const hasInhabitedOrCampBonus = hasInhabitedSite || campAdjacent;
  const playedInfluence = Math.max(0, player.influencePoints);

  if (player.reputationBonusAppliedThisTurn) {
    return {
      playedInfluence,
      effectiveInfluence: playedInfluence,
      pendingReputationBonus: 0,
      pendingCityShieldBonus: 0,
      pendingCampShieldBonus: 0,
      reputationApplied: true,
      hasInhabitedOrCampBonus,
      breakdownText: playedInfluence > 0 ? "(reputation applied)" : null,
    };
  }

  if (!hasInhabitedOrCampBonus) {
    return {
      playedInfluence,
      effectiveInfluence: playedInfluence,
      pendingReputationBonus: 0,
      pendingCityShieldBonus: 0,
      pendingCampShieldBonus: 0,
      reputationApplied: false,
      hasInhabitedOrCampBonus: false,
      breakdownText: null,
    };
  }

  const siteActions = extractSiteActions([...legalActions]);
  const ignoreReputationInferred =
    player.reputation === X_SPACE_REPUTATION &&
    !player.siteInteractionBlockedByReputation &&
    (player.isInteracting || siteActions.hasSiteActions);

  const rawRepBonus = ignoreReputationInferred ? 0 : reputationInfluenceBonus(player.reputation);
  const cityShieldBonus = getCityShieldBonus(state, player, hex);
  const campShieldBonus = getConqueredVolkareCampShieldBonus(state, player);
  const rawEffective = Math.max(0, playedInfluence + rawRepBonus + cityShieldBonus + campShieldBonus);
  const legalFloor = inferMinEffectiveInfluenceFromActions(player, site, siteActions);

  // If legalActions prove more effective Influence than a negative Reputation penalty permits
  // (e.g., RuleOverride::IgnoreReputation from Arcane Disguise), suppress the negative rep penalty.
  const suppressNegativeRep = rawRepBonus < 0 && legalFloor > rawEffective;
  const pendingReputationBonus = suppressNegativeRep ? 0 : rawRepBonus;
  const effectiveInfluence = Math.max(
    Math.max(0, playedInfluence + pendingReputationBonus + cityShieldBonus + campShieldBonus),
    legalFloor,
  );

  const totalShields = cityShieldBonus + campShieldBonus;
  const hasAnyModifier = pendingReputationBonus !== 0 || totalShields > 0;
  let breakdownText: string | null = null;
  if (hasAnyModifier) {
    const parts: string[] = [`${playedInfluence} played`];
    if (pendingReputationBonus > 0) {
      parts.push(
        totalShields > 0
          ? `+${pendingReputationBonus} rep`
          : `+${pendingReputationBonus} reputation`,
      );
    } else if (pendingReputationBonus < 0) {
      parts.push(
        totalShields > 0
          ? `−${-pendingReputationBonus} rep`
          : `−${-pendingReputationBonus} reputation`,
      );
    }
    if (totalShields > 0) {
      parts.push(`+${totalShields} ${totalShields === 1 ? "shield" : "shields"}`);
    }
    breakdownText = `(${parts.join(", ")})`;
  }

  return {
    playedInfluence,
    effectiveInfluence,
    pendingReputationBonus,
    pendingCityShieldBonus: cityShieldBonus,
    pendingCampShieldBonus: campShieldBonus,
    reputationApplied: false,
    hasInhabitedOrCampBonus: true,
    breakdownText,
  };
}

/** Check if a unit in the offer can be recruited at the player's current site or adjacent camp. */
export function isUnitEligibleAtParleySite(
  unit: UnitDefinition,
  recruitSite: RecruitSite | null,
  cityColors: readonly BasicManaColor[],
  isConquerAndHold: boolean,
  campAdjacent: boolean,
): boolean {
  if (
    campAdjacent &&
    (canRecruitAt(unit, RECRUIT_SITE_KEEP) || canRecruitAt(unit, RECRUIT_SITE_VILLAGE))
  ) {
    return true;
  }
  if (!recruitSite) return false;
  if (recruitSite === RECRUIT_SITE_CAMP) return true;
  if (recruitSite === RECRUIT_SITE_MAGICAL_GLADE) {
    return canRecruitAt(unit, RECRUIT_SITE_MAGICAL_GLADE);
  }
  if (recruitSite === RECRUIT_SITE_CITY) {
    if (cityColors.includes(CITY_COLOR_WHITE)) return true;
    return canRecruitAt(unit, RECRUIT_SITE_CITY);
  }
  if (recruitSite === RECRUIT_SITE_KEEP && isConquerAndHold) {
    return canRecruitAt(unit, RECRUIT_SITE_KEEP) || canRecruitAt(unit, RECRUIT_SITE_VILLAGE);
  }
  if (recruitSite === RECRUIT_SITE_MAGE_TOWER && isConquerAndHold) {
    return canRecruitAt(unit, RECRUIT_SITE_MAGE_TOWER) || canRecruitAt(unit, RECRUIT_SITE_MONASTERY);
  }
  return canRecruitAt(unit, recruitSite);
}

interface UnaffordableUnitPricing {
  readonly shortfall: number;
  readonly displayCost: number;
  readonly baseCost: number;
  readonly usesReversedRep: boolean;
  readonly discountReputationPenalty: number;
}

/**
 * Apply active `RecruitDiscount` modifiers (`commerce.rs::compute_camp_or_site_recruit_cost_options`)
 * to a pre-discount cost and display cost. When `preDiscountCost === 0`, no discount is applied.
 * Selects the non-penalizing discount first, switching to the penalizing discount only when it
 * strictly reduces both cost and remaining Influence shortfall.
 */
function applyRecruitDiscounts(
  player: ClientPlayer,
  preDiscountCost: number,
  preDiscountDisplayCost: number,
  availableInfluence: number,
): {
  shortfall: number;
  displayCost: number;
  discountReputationPenalty: number;
} {
  if (preDiscountCost === 0) {
    return {
      shortfall: 0,
      displayCost: preDiscountDisplayCost,
      discountReputationPenalty: 0,
    };
  }

  const discounts = player.recruitDiscounts ?? [];
  const autoDiscount = discounts.find((d) => d.discount > 0 && d.reputationChange >= 0);
  const penalizingDiscount = discounts.find((d) => d.discount > 0 && d.reputationChange < 0);

  const autoApplied = autoDiscount?.discount ?? 0;
  const autoCost = Math.max(0, preDiscountCost - autoApplied);
  const autoShortfall = Math.max(0, autoCost - availableInfluence);

  if (penalizingDiscount) {
    const penalizedCost = Math.max(0, preDiscountCost - penalizingDiscount.discount);
    const penalizedShortfall = Math.max(0, penalizedCost - availableInfluence);
    if (penalizedCost < autoCost && penalizedShortfall < autoShortfall) {
      return {
        shortfall: penalizedShortfall,
        displayCost: Math.max(0, preDiscountDisplayCost - penalizingDiscount.discount),
        discountReputationPenalty: penalizingDiscount.reputationChange,
      };
    }
  }

  return {
    shortfall: autoShortfall,
    displayCost: Math.max(0, preDiscountDisplayCost - autoApplied),
    discountReputationPenalty: 0,
  };
}

/**
 * Compute exact remaining Influence needed to recruit `unit` when no legal `RecruitUnit`
 * action is currently emitted, mirroring `commerce.rs::compute_camp_or_site_recruit_cost_options`.
 */
function computeUnaffordableUnitPricing(
  player: ClientPlayer,
  unit: UnitDefinition,
  recruitSite: RecruitSite | null,
  isGlade: boolean,
  influence: ParleyInfluenceSummary,
): UnaffordableUnitPricing {
  const baseCost = unit.influence;
  const campMod = recruitSite === RECRUIT_SITE_CAMP ? refugeeCampCostModifier(unit) : 0;
  const hasOpenBondsSlot =
    player.skills.includes(SKILL_NOROWAS_BONDS_OF_LOYALTY) &&
    !player.bondsOfLoyaltyUnitInstanceId;
  const bondsDiscount = hasOpenBondsSlot ? BONDS_OF_LOYALTY_DISCOUNT : 0;

  if (isGlade) {
    const preDiscountCost = Math.max(0, baseCost + campMod - bondsDiscount);
    const discounted = applyRecruitDiscounts(
      player,
      preDiscountCost,
      preDiscountCost,
      influence.effectiveInfluence,
    );
    return {
      shortfall: discounted.shortfall,
      displayCost: discounted.displayCost,
      baseCost,
      usesReversedRep: false,
      discountReputationPenalty: discounted.discountReputationPenalty,
    };
  }

  const effectiveRepBonus = player.reputationBonusAppliedThisTurn
    ? reputationInfluenceBonus(player.reputation)
    : influence.pendingReputationBonus;

  if (unit.reversedReputation && effectiveRepBonus !== 0) {
    if (!player.reputationBonusAppliedThisTurn) {
      // Unapplied blanket bonus: player needs played + shields - repBonus >= baseCost + campMod - bondsDiscount.
      const netPrice = Math.max(0, baseCost + campMod + effectiveRepBonus - bondsDiscount);
      const shields = influence.pendingCityShieldBonus + influence.pendingCampShieldBonus;
      const discounted = applyRecruitDiscounts(
        player,
        netPrice,
        netPrice,
        influence.playedInfluence + shields,
      );
      return {
        shortfall: discounted.shortfall,
        displayCost: discounted.displayCost,
        baseCost,
        usesReversedRep: true,
        discountReputationPenalty: discounted.discountReputationPenalty,
      };
    }
    // Blanket bonus already baked into influencePoints: Thugs apply +2 * repBonus to cost.
    const totalCost = Math.max(0, baseCost + campMod + 2 * effectiveRepBonus - bondsDiscount);
    const discounted = applyRecruitDiscounts(
      player,
      totalCost,
      totalCost,
      influence.effectiveInfluence,
    );
    return {
      shortfall: discounted.shortfall,
      displayCost: discounted.displayCost,
      baseCost,
      usesReversedRep: true,
      discountReputationPenalty: discounted.discountReputationPenalty,
    };
  }

  const heroExtraDelta =
    isHeroUnitId(unit.id) && !player.reputationBonusAppliedThisTurn ? -effectiveRepBonus : 0;
  const totalCost = Math.max(0, baseCost + campMod + heroExtraDelta - bondsDiscount);
  // Display price reflects net cost after reputation modifier for clarity when non-zero.
  const preDiscountDisplayCost =
    !player.reputationBonusAppliedThisTurn
      ? Math.max(0, baseCost + campMod - effectiveRepBonus + heroExtraDelta - bondsDiscount)
      : totalCost;
  const discounted = applyRecruitDiscounts(
    player,
    totalCost,
    preDiscountDisplayCost,
    influence.effectiveInfluence,
  );

  return {
    shortfall: discounted.shortfall,
    displayCost: discounted.displayCost,
    baseCost,
    usesReversedRep: false,
    discountReputationPenalty: discounted.discountReputationPenalty,
  };
}

function formatParleySiteTitle(site: ClientSite | null, campAdjacent: boolean): {
  readonly siteName: string;
  readonly title: string;
  readonly siteIconType: SiteIconType | null;
} {
  if (!site || site.isBurned || site.isDestroyed) {
    if (campAdjacent) {
      return {
        siteName: "Volkare's Camp",
        title: "Volkare's Camp parley",
        siteIconType: "camp",
      };
    }
    return {
      siteName: "Site",
      title: "Site parley",
      siteIconType: null,
    };
  }

  if (site.siteType === SITE_TYPE_CITY && site.cityColor && site.partnerCityColor) {
    const name = `${capitalize(site.cityColor)} and ${capitalize(site.partnerCityColor)} Megapolis`;
    return {
      siteName: name,
      title: `${name} parley`,
      siteIconType: getSiteIconType(site.siteType, site.cityColor),
    };
  }

  if (site.siteType === SITE_TYPE_REFUGEE_CAMP) {
    return {
      siteName: "Refugee Camp",
      title: "Refugee Camp parley",
      siteIconType: "camp",
    };
  }

  const siteName = formatSiteName(site.siteType, site);
  return {
    siteName,
    title: `${siteName} parley`,
    siteIconType: getSiteIconType(site.siteType, site.cityColor),
  };
}

/**
 * Concise 1-line arrival preview rendered under "Talk to the locals" before entering Parley.
 */
export function describeSiteArrivalPreview(
  state: ClientGameState,
  player: ClientPlayer,
  currentSite: ClientSite | null = getCurrentSite(state, player),
): string | null {
  const campAdjacent = isAtOrAdjacentConqueredCamp(state, player);
  const effectiveSite = currentSite && !currentSite.isBurned && !currentSite.isDestroyed ? currentSite : null;
  if (!effectiveSite && !campAdjacent) return null;

  const isConquerAndHold = isConquerAndHoldScenario(state.scenarioId);
  const cityColors = getCityColors(effectiveSite);
  const recruitSite =
    effectiveSite && isSiteAccessibleForRecruitment(state, player, effectiveSite)
      ? siteTypeToRecruitSite(effectiveSite.siteType)
      : null;

  const eligibleUnitsCount = state.offers.units.filter((unitId) => {
    const unit = getUnit(unitId);
    return unit
      ? isUnitEligibleAtParleySite(unit, recruitSite, cityColors, isConquerAndHold, campAdjacent)
      : false;
  }).length;

  const parts: string[] = [];
  const isBlueCity = !player.hasCombattedThisTurn && cityColors.includes(CITY_COLOR_BLUE);
  const isGreenCity = !player.hasCombattedThisTurn && cityColors.includes(CITY_COLOR_GREEN);
  const isRedCity = !player.hasCombattedThisTurn && cityColors.includes(CITY_COLOR_RED);
  const isWhiteCity = !player.hasCombattedThisTurn && cityColors.includes(CITY_COLOR_WHITE);
  const isMageTower =
    effectiveSite?.siteType === SITE_TYPE_MAGE_TOWER &&
    effectiveSite.isConquered &&
    !player.hasCombattedThisTurn;
  const isMonastery = effectiveSite?.siteType === SITE_TYPE_MONASTERY;
  const healCost = effectiveSite ? getSiteHealingCost(effectiveSite.siteType) : null;

  if (isBlueCity || isMageTower) {
    parts.push(`buy spells for ${SPELL_PURCHASE_COST} Influence and mana`);
  }
  if (isGreenCity) {
    parts.push(`buy actions for ${CITY_AA_PURCHASE_COST} Influence`);
  }
  if (isRedCity) {
    parts.push(`buy artifacts for ${CITY_ARTIFACT_PURCHASE_COST} Influence`);
  }
  if (isWhiteCity) {
    parts.push(`add an elite for ${CITY_ELITE_UNIT_COST} Influence`);
  }

  const monasteryAaCount = isMonastery ? state.offers.monasteryAdvancedActions.length : 0;
  if (isMonastery && monasteryAaCount > 0 && eligibleUnitsCount > 0) {
    parts.push(
      `${eligibleUnitsCount} ${eligibleUnitsCount === 1 ? "unit" : "units"} and ${monasteryAaCount} ${monasteryAaCount === 1 ? "action" : "actions"} to learn`,
    );
  } else {
    if (eligibleUnitsCount > 0) {
      parts.push(
        `${eligibleUnitsCount} ${eligibleUnitsCount === 1 ? "unit" : "units"} to recruit`,
      );
    }
    if (monasteryAaCount > 0) {
      parts.push(
        `${monasteryAaCount} ${monasteryAaCount === 1 ? "action" : "actions"} to learn`,
      );
    }
  }

  if (healCost !== null) {
    parts.push(`healing at ${healCost} Influence`);
  }

  if (campAdjacent) {
    parts.push(`add a regular unit for ${VOLKARE_CAMP_REGULAR_UNIT_COST} Influence`);
  }

  if (parts.length === 0) return null;

  const influence = computeEffectiveParleyInfluence(state, player);
  if (!influence.reputationApplied) {
    if (influence.pendingReputationBonus > 0) {
      parts.push(`reputation adds ${influence.pendingReputationBonus}`);
    } else if (influence.pendingReputationBonus < 0) {
      parts.push(`reputation adds ${-influence.pendingReputationBonus} to cost`);
    }
    const shields = influence.pendingCityShieldBonus + influence.pendingCampShieldBonus;
    if (shields > 0) {
      parts.push(`shields add ${shields}`);
    }
  }

  return capitalize(parts.join(", "));
}

/**
 * True when the player is actively parleying and can still execute at least one
 * affordable site purchase/heal right now (demotes End Turn to antique bronze).
 */
export function hasUnspentParleyPurchases(
  player: Pick<ClientPlayer, "isInteracting"> | null | undefined,
  siteActions: SiteActionInfo,
): boolean {
  if (!player?.isInteracting) return false;
  return (
    siteActions.recruitActions.length > 0 ||
    siteActions.buySpellActions.length > 0 ||
    siteActions.learnAAActions.length > 0 ||
    siteActions.buyCityAAActions.length > 0 ||
    siteActions.canBuyArtifact ||
    siteActions.canAddElite ||
    siteActions.canAddRegularUnit ||
    siteActions.canBuyCityAAFromDeck ||
    siteActions.canHealAtSite
  );
}

/**
 * Classify each playable hand card during Parley as either a direct card effect play
 * (Influence / Mana / Draw / Heal) or a sideways-for-Influence play.
 */
export function getParleyCardModes(
  cardActions: ReadonlyMap<number, CardActionGroup>,
): ReadonlyMap<number, ParleyCardMode> {
  const modes = new Map<number, ParleyCardMode>();
  for (const [handIndex, group] of cardActions) {
    if (group.basic != null || group.powered.length > 0) {
      modes.set(handIndex, "direct");
    } else if (group.sideways.some((s) => s.sidewaysAs === PLAY_SIDEWAYS_AS_INFLUENCE)) {
      modes.set(handIndex, "sideways-influence");
    }
  }
  return modes;
}

function hasStandardBasicMana(state: ClientGameState, player: ClientPlayer): boolean {
  const { crystals } = player;
  if (crystals.red > 0 || crystals.blue > 0 || crystals.green > 0 || crystals.white > 0) {
    return true;
  }
  const isDay = state.timeOfDay === "day";
  const isBasic = (color: string) =>
    color === MANA_RED || color === MANA_BLUE || color === MANA_GREEN || color === MANA_WHITE;
  if (player.manaTokens.some((t) => isBasic(t.color) || (isDay && t.color === MANA_GOLD))) {
    return true;
  }
  if (player.stolenManaDie && !player.stolenManaDie.isUsed) {
    return true;
  }
  if (
    !player.usedManaFromSource &&
    state.source.dice.some(
      (d) =>
        !d.isDepleted &&
        !d.takenByPlayerId &&
        (isBasic(d.color) || (isDay && d.color === MANA_GOLD)),
    )
  ) {
    return true;
  }
  return false;
}

/**
 * Build the complete Site Parley view-model for `SiteParleyBar` and `SiteParleyTray`.
 */
export function buildSiteParleyModel(
  state: ClientGameState,
  player: ClientPlayer,
  legalActions: readonly LegalAction[],
): SiteParleyModel {
  const hex = getCurrentHex(state, player);
  const rawSite = hex?.site ?? null;
  const site = rawSite && !rawSite.isBurned && !rawSite.isDestroyed ? rawSite : null;
  const campAdjacent = isAtOrAdjacentConqueredCamp(state, player);
  const siteActions = extractSiteActions([...legalActions]);
  const influence = computeEffectiveParleyInfluence(state, player, legalActions);
  const { siteName, title, siteIconType } = formatParleySiteTitle(site, campAdjacent);
  const isConquerAndHold = isConquerAndHoldScenario(state.scenarioId);
  const cityColors = getCityColors(site);
  const canUseCityCommerce = !player.hasCombattedThisTurn;

  // --- Row A: Direct site services ---
  const services: ParleyServiceItem[] = [];

  const healCost = site ? getSiteHealingCost(site.siteType) : null;
  if (healCost !== null) {
    const heroWoundsInHand = player.hand.filter((c) => c === CARD_WOUND).length;
    const woundedUnits = player.units.filter((u) => u.wounded && u.woundCount > 0);
    const hasWounds = heroWoundsInHand > 0 || woundedUnits.length > 0;
    const costText = `${healCost} Influence per Wound`;

    if (!hasWounds) {
      services.push({
        kind: PARLEY_SERVICE_HEAL,
        title: "Buy healing",
        costText,
        statusText: "No wounds to heal",
        isAvailable: false,
      });
    } else if (siteActions.canHealAtSite) {
      const targetText =
        heroWoundsInHand > 0 && woundedUnits.length > 0
          ? `${heroWoundsInHand + woundedUnits.length} targets ready`
          : heroWoundsInHand > 0
            ? `${heroWoundsInHand} ${heroWoundsInHand === 1 ? "wound" : "wounds"} in hand`
            : `${woundedUnits.length} wounded ${woundedUnits.length === 1 ? "unit" : "units"}`;
      services.push({
        kind: PARLEY_SERVICE_HEAL,
        title: "Buy healing",
        costText,
        statusText: targetText,
        isAvailable: true,
      });
    } else {
      let minCost = Infinity;
      if (heroWoundsInHand > 0) minCost = Math.min(minCost, healCost);
      for (const unit of woundedUnits) {
        const hpToBuy = Math.max(0, unit.level - player.healingPoints);
        minCost = Math.min(minCost, hpToBuy * healCost);
      }
      const shortfall = Number.isFinite(minCost)
        ? Math.max(1, minCost - influence.effectiveInfluence)
        : healCost;
      services.push({
        kind: PARLEY_SERVICE_HEAL,
        title: "Buy healing",
        costText,
        statusText: `Need ${shortfall} more Influence`,
        isAvailable: false,
      });
    }
  }

  if (canUseCityCommerce && cityColors.includes(CITY_COLOR_RED)) {
    const canBuy = siteActions.canBuyArtifact && siteActions.buyArtifactAction != null;
    services.push({
      kind: PARLEY_SERVICE_ARTIFACT,
      title: "Buy an Artifact",
      costText: `${CITY_ARTIFACT_PURCHASE_COST} Influence`,
      statusText: canBuy
        ? `${CITY_ARTIFACT_PURCHASE_COST} Influence`
        : state.deckCounts.artifacts <= 0
          ? "Artifact deck empty"
          : `Need ${Math.max(1, CITY_ARTIFACT_PURCHASE_COST - influence.effectiveInfluence)} more Influence`,
      isAvailable: canBuy,
      action: siteActions.buyArtifactAction,
    });
  }

  if (canUseCityCommerce && cityColors.includes(CITY_COLOR_GREEN)) {
    const canDraw =
      siteActions.canBuyCityAAFromDeck && siteActions.buyCityAAFromDeckAction != null;
    services.push({
      kind: PARLEY_SERVICE_BLIND_AA,
      title: "Draw blind Advanced Action",
      costText: `${CITY_AA_PURCHASE_COST} Influence from deck`,
      statusText: canDraw
        ? `${CITY_AA_PURCHASE_COST} Influence from deck`
        : state.deckCounts.advancedActions <= 0
          ? "Deck empty"
          : `Need ${Math.max(1, CITY_AA_PURCHASE_COST - influence.effectiveInfluence)} more Influence`,
      isAvailable: canDraw,
      action: siteActions.buyCityAAFromDeckAction,
    });
  }

  if (canUseCityCommerce && cityColors.includes(CITY_COLOR_WHITE)) {
    const canAdd = siteActions.canAddElite && siteActions.addEliteAction != null;
    services.push({
      kind: PARLEY_SERVICE_ADD_ELITE,
      title: "Add an Elite Unit to offer",
      costText: `${CITY_ELITE_UNIT_COST} Influence`,
      statusText: canAdd
        ? `${CITY_ELITE_UNIT_COST} Influence`
        : influence.effectiveInfluence >= CITY_ELITE_UNIT_COST
          ? "Elite deck empty"
          : `Need ${Math.max(1, CITY_ELITE_UNIT_COST - influence.effectiveInfluence)} more Influence`,
      isAvailable: canAdd,
      action: siteActions.addEliteAction,
    });
  }

  if (campAdjacent) {
    const canAdd = siteActions.canAddRegularUnit && siteActions.addRegularUnitAction != null;
    services.push({
      kind: PARLEY_SERVICE_ADD_REGULAR,
      title: "Add a Regular Unit to offer",
      costText: `${VOLKARE_CAMP_REGULAR_UNIT_COST} Influence`,
      statusText: canAdd
        ? `${VOLKARE_CAMP_REGULAR_UNIT_COST} Influence`
        : influence.effectiveInfluence >= VOLKARE_CAMP_REGULAR_UNIT_COST
          ? "Unit deck empty"
          : "Need 1 more Influence",
      isAvailable: canAdd,
      action: siteActions.addRegularUnitAction,
    });
  }

  // --- Row B: Eligible site offers ---
  const categories: ParleyOfferCategory[] = [];

  const recruitSite =
    site && isSiteAccessibleForRecruitment(state, player, site)
      ? siteTypeToRecruitSite(site.siteType)
      : null;
  const supportsUnits = recruitSite !== null || campAdjacent;
  const isGlade = site !== null && actsAsMagicalGlade(site.siteType) && !campAdjacent;

  if (supportsUnits) {
    const effectiveCommandSlots = getEffectiveCommandSlots(player);
    const commandSlotsFull = player.units.length >= effectiveCommandSlots;
    const hasOwnedThugs = player.units.some((u) => u.unitId === UNIT_THUGS);
    const hasOwnedHero = player.units.some((u) => {
      const def = getUnit(u.unitId);
      return def !== undefined && isHeroUnitId(def.id);
    });
    const indecisiveMarks = state.volkare?.indecisiveUnitMarks;
    const markPrefix = state.volkareQuest ? "Fearful" : "Indecisive";

    const unitCards: ParleyOfferCard[] = [];
    state.offers.units.forEach((unitId, offerIndex) => {
      const unit = getUnit(unitId);
      if (!unit) return;
      if (!isUnitEligibleAtParleySite(unit, recruitSite, cityColors, isConquerAndHold, campAdjacent)) {
        return;
      }

      const rawMark = indecisiveMarks?.[offerIndex];
      const markText = rawMark ? `${markPrefix} (${formatEntityName(rawMark)})` : undefined;

      const matchingRecruits = siteActions.recruitActions.filter(
        (r) => r.offerIndex === offerIndex && r.unitId === unitId,
      );
      if (matchingRecruits.length > 1) {
        const normalRecruit = matchingRecruits.find(
          (r) => !r.useBondsOfLoyalty && r.discountReputationPenalty === 0 && !r.manaColor,
        );
        const bondsRecruit = matchingRecruits.find(
          (r) => r.useBondsOfLoyalty && r.discountReputationPenalty === 0 && !r.manaColor,
        );
        const hasManaOptions = matchingRecruits.some((r) => r.manaColor !== undefined);
        const firstCost = matchingRecruits[0]?.influenceCost;
        const uniformSimpleMana =
          hasManaOptions &&
          matchingRecruits.every(
            (r) =>
              !r.useBondsOfLoyalty &&
              r.discountReputationPenalty === 0 &&
              r.influenceCost === firstCost &&
              r.manaColor !== undefined,
          );
        const caption =
          matchingRecruits.length === 2 && normalRecruit && bondsRecruit
            ? `Recruit (${bondsRecruit.influenceCost} Bonds or ${normalRecruit.influenceCost} Inf)`
            : uniformSimpleMana
              ? `Recruit for ${firstCost} Influence + mana`
              : `Recruit (${matchingRecruits
                  .map((r) => {
                    const tags: string[] = [];
                    if (r.useBondsOfLoyalty) tags.push("Bonds");
                    if (r.discountReputationPenalty !== 0) {
                      tags.push(`${r.discountReputationPenalty} Rep`);
                    }
                    if (r.manaColor) tags.push(formatEntityName(r.manaColor));
                    return tags.length > 0
                      ? `${r.influenceCost} ${tags.join(", ")}`
                      : `${r.influenceCost} Inf`;
                  })
                  .join(" or ")})`;
        unitCards.push({
          key: `unit-${unitId}-${offerIndex}`,
          id: unitId,
          offerIndex,
          kind: "unit",
          name: unit.name,
          isElite: unit.type === UNIT_TYPE_ELITE,
          canAcquire: true,
          caption,
          detail: markText,
          recruitSlotOptions: matchingRecruits,
        });
        return;
      }

      const singleRecruit = matchingRecruits[0];
      if (singleRecruit) {
        const singleTags: string[] = [];
        if (singleRecruit.useBondsOfLoyalty) singleTags.push("Bonds");
        if (singleRecruit.discountReputationPenalty !== 0) {
          singleTags.push(`${singleRecruit.discountReputationPenalty} Rep`);
        }
        const singleManaSuffix = singleRecruit.manaColor
          ? ` + ${formatEntityName(singleRecruit.manaColor)} mana`
          : "";
        const singleSuffix = singleTags.length > 0 ? ` (${singleTags.join(", ")})` : "";
        unitCards.push({
          key: `unit-${unitId}-${offerIndex}`,
          id: unitId,
          offerIndex,
          kind: "unit",
          name: unit.name,
          isElite: unit.type === UNIT_TYPE_ELITE,
          canAcquire: true,
          caption: `Recruit for ${singleRecruit.influenceCost} Influence${singleManaSuffix}${singleSuffix}`,
          detail: markText,
          action: singleRecruit.action,
        });
        return;
      }

      // Unaffordable or blocked — say exactly why.
      const pricing = computeUnaffordableUnitPricing(player, unit, recruitSite, isGlade, influence);
      let caption: string;
      let detail: string | undefined;

      const heroThugConflict =
        player.reputationBonusAppliedThisTurn &&
        ((isHeroUnitId(unit.id) && hasOwnedThugs) || (unit.id === UNIT_THUGS && hasOwnedHero));

      if (commandSlotsFull) {
        caption = `Command slots full (${player.units.length} of ${effectiveCommandSlots})`;
        detail = markText;
      } else if (heroThugConflict && pricing.shortfall === 0) {
        caption = "Cannot pair Heroes and Thugs";
        detail = markText;
      } else if (pricing.shortfall > 0) {
        caption = `Need ${pricing.shortfall} more Influence`;
        const repPenaltyNote =
          pricing.discountReputationPenalty !== 0
            ? `${pricing.discountReputationPenalty} Rep`
            : null;
        let costNote: string;
        if (pricing.displayCost !== pricing.baseCost) {
          if (pricing.usesReversedRep) {
            costNote = repPenaltyNote
              ? `${pricing.displayCost} Influence, reversed rep, ${repPenaltyNote} (base ${pricing.baseCost})`
              : `${pricing.displayCost} Influence, reversed rep (base ${pricing.baseCost})`;
          } else {
            costNote = repPenaltyNote
              ? `${pricing.displayCost} Influence (${repPenaltyNote}, base ${pricing.baseCost})`
              : `${pricing.displayCost} Influence (base ${pricing.baseCost})`;
          }
        } else {
          costNote = repPenaltyNote
            ? `${pricing.baseCost} Influence (${repPenaltyNote})`
            : `${pricing.baseCost} Influence`;
        }
        detail = markText ? `${costNote}, ${markText}` : costNote;
      } else if (unit.restrictedFromFreeRecruit && !hasStandardBasicMana(state, player)) {
        caption = "Need 1 basic mana";
        detail = markText;
      } else {
        caption = "Cannot recruit this turn";
        detail = markText;
      }

      unitCards.push({
        key: `unit-${unitId}-${offerIndex}`,
        id: unitId,
        offerIndex,
        kind: "unit",
        name: unit.name,
        isElite: unit.type === UNIT_TYPE_ELITE,
        canAcquire: false,
        caption,
        detail,
      });
    });

    categories.push({
      id: PARLEY_OFFER_TAB_UNITS,
      label: "Units",
      cards: unitCards,
      affordableCount: unitCards.filter((c) => c.canAcquire).length,
    });
  }

  // Monastery Advanced Actions
  if (site?.siteType === SITE_TYPE_MONASTERY && state.offers.monasteryAdvancedActions.length > 0) {
    const monasteryCards: ParleyOfferCard[] = state.offers.monasteryAdvancedActions.map(
      (cardId, offerIndex) => {
        const learnOpt = siteActions.learnAAActions.find(
          (o) => o.offerIndex === offerIndex && o.cardId === cardId,
        );
        if (learnOpt) {
          return {
            key: `monastery-aa-${cardId}-${offerIndex}`,
            id: cardId,
            offerIndex,
            kind: "card",
            name: formatEntityName(cardId),
            isMonasteryAction: true,
            canAcquire: true,
            caption: `Learn for ${MONASTERY_AA_PURCHASE_COST} Influence`,
            detail: "Monastery action",
            action: learnOpt.action,
          };
        }
        const shortfall = Math.max(1, MONASTERY_AA_PURCHASE_COST - influence.effectiveInfluence);
        return {
          key: `monastery-aa-${cardId}-${offerIndex}`,
          id: cardId,
          offerIndex,
          kind: "card",
          name: formatEntityName(cardId),
          isMonasteryAction: true,
          canAcquire: false,
          caption: `Need ${shortfall} more Influence`,
          detail: "Monastery action",
        };
      },
    );

    categories.push({
      id: PARLEY_OFFER_TAB_MONASTERY_AA,
      label: "Monastery actions",
      cards: monasteryCards,
      affordableCount: monasteryCards.filter((c) => c.canAcquire).length,
    });
  }

  // Spells (conquered Mage Tower or conquered Blue City / Blue Megapolis)
  const canBuySpellsAtSite =
    (site?.siteType === SITE_TYPE_MAGE_TOWER &&
      site.isConquered &&
      (!isConquerAndHold || isFriendlyOwnedSite(state, player, site)) &&
      !player.hasCombattedThisTurn) ||
    (canUseCityCommerce && cityColors.includes(CITY_COLOR_BLUE));

  if (canBuySpellsAtSite) {
    const spellCards: ParleyOfferCard[] = state.offers.spells.map((spellId, offerIndex) => {
      const buyOpt =
        siteActions.buySpellActions.find(
          (b) => b.offerIndex === offerIndex && b.cardId === spellId,
        ) ?? siteActions.buySpellActions.find((b) => b.cardId === spellId);

      if (buyOpt) {
        return {
          key: `spell-${spellId}-${offerIndex}`,
          id: spellId,
          offerIndex,
          kind: "card",
          name: formatEntityName(spellId),
          canAcquire: true,
          caption: `Buy for ${SPELL_PURCHASE_COST} Influence and ${buyOpt.manaColor} mana`,
          action: buyOpt.action,
        };
      }

      const spellColor = getCardManaColor(spellId);
      const manaLabel = spellColor ? `${spellColor} mana` : "matching mana";
      if (influence.effectiveInfluence >= SPELL_PURCHASE_COST) {
        return {
          key: `spell-${spellId}-${offerIndex}`,
          id: spellId,
          offerIndex,
          kind: "card",
          name: formatEntityName(spellId),
          canAcquire: false,
          caption: `Need ${manaLabel}`,
          detail: `${SPELL_PURCHASE_COST} Influence ready`,
        };
      }
      const shortfall = Math.max(1, SPELL_PURCHASE_COST - influence.effectiveInfluence);
      return {
        key: `spell-${spellId}-${offerIndex}`,
        id: spellId,
        offerIndex,
        kind: "card",
        name: formatEntityName(spellId),
        canAcquire: false,
        caption: `Need ${shortfall} more Influence`,
        detail: `Plus ${manaLabel}`,
      };
    });

    categories.push({
      id: PARLEY_OFFER_TAB_SPELLS,
      label: "Spells",
      cards: spellCards,
      affordableCount: spellCards.filter((c) => c.canAcquire).length,
    });
  }

  // Green City Advanced Actions
  if (canUseCityCommerce && cityColors.includes(CITY_COLOR_GREEN)) {
    const cityAaCards: ParleyOfferCard[] = state.offers.advancedActions.map((aaId, offerIndex) => {
      const buyOpt =
        siteActions.buyCityAAActions.find(
          (b) => b.offerIndex === offerIndex && b.cardId === aaId,
        ) ?? siteActions.buyCityAAActions.find((b) => b.cardId === aaId);

      if (buyOpt) {
        return {
          key: `city-aa-${aaId}-${offerIndex}`,
          id: aaId,
          offerIndex,
          kind: "card",
          name: formatEntityName(aaId),
          canAcquire: true,
          caption: `Learn for ${CITY_AA_PURCHASE_COST} Influence`,
          action: buyOpt.action,
        };
      }
      const shortfall = Math.max(1, CITY_AA_PURCHASE_COST - influence.effectiveInfluence);
      return {
        key: `city-aa-${aaId}-${offerIndex}`,
        id: aaId,
        offerIndex,
        kind: "card",
        name: formatEntityName(aaId),
        canAcquire: false,
        caption: `Need ${shortfall} more Influence`,
      };
    });

    categories.push({
      id: PARLEY_OFFER_TAB_CITY_AA,
      label: "Advanced actions",
      cards: cityAaCards,
      affordableCount: cityAaCards.filter((c) => c.canAcquire).length,
    });
  }

  const totalOfferCount = categories.reduce((sum, cat) => sum + cat.cards.length, 0);
  const affordableOffers = categories.reduce((sum, cat) => sum + cat.affordableCount, 0);
  const affordableServices = services.filter((s) => s.isAvailable).length;
  const affordableCount = affordableOffers + affordableServices;
  const hasInfluenceGatedOption =
    services.some((s) => !s.isAvailable && s.statusText.startsWith("Need ")) ||
    categories.some((cat) =>
      cat.cards.some((card) => !card.canAcquire && card.caption.startsWith("Need ")),
    );

  const instruction =
    affordableCount > 0
      ? "Select an available service or offer below, or play more cards for Influence."
      : !hasInfluenceGatedOption
        ? player.playedCardFromHandThisTurn
          ? "Nothing more available here. End your turn when ready."
          : "Nothing available here right now. Play a card to finish, or Undo to leave."
        : player.playedCardFromHandThisTurn
          ? "Play more cards for Influence to afford a service below, or end your turn."
          : "Play cards from your hand for Influence, turn a card sideways for 1 Influence, or Undo to leave.";

  const emptyOfferNote =
    totalOfferCount === 0 && supportsUnits
      ? "No units in the current offer can be recruited here."
      : null;

  return {
    siteName,
    title,
    siteIconType,
    influence,
    services,
    categories,
    totalOfferCount,
    affordableCount,
    instruction,
    emptyOfferNote,
  };
}

/** Site action IDs hosted directly by SiteParleyTray (suppressed in FreeMoves when tray is expanded). */
export const PARLEY_HOSTED_SITE_ITEM_IDS: ReadonlySet<string> = new Set([
  "heal",
  "recruit",
  "spell",
  "train-monastery",
  "train",
  "draw",
  "artifact",
  "elite",
  "regular-unit",
]);

export { SITE_VOLKARES_CAMP };
