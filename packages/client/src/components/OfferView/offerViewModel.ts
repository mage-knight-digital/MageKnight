/**
 * Pure view-model for what lies in each offer and how unit rewards are resolved.
 */

import {
  formatEntityName,
  getUnit,
  RECRUIT_SITE_CAMP,
  RECRUIT_SITE_CITY,
  RECRUIT_SITE_KEEP,
  RECRUIT_SITE_MAGE_TOWER,
  RECRUIT_SITE_MAGICAL_GLADE,
  RECRUIT_SITE_MONASTERY,
  RECRUIT_SITE_VILLAGE,
  UNIT_STATE_READY,
  UNIT_TYPE_ELITE,
  type RecruitSite,
} from "@mage-knight/shared";
import {
  extractLevelUpAAOptions,
  extractRewardSelectionActions,
  extractSiteActions,
  type RecruitActionInfo,
} from "../../rust/legalActionUtils";
import { REPUTATION_INFLUENCE_BONUS, X_SPACE_REPUTATION } from "../../rust/generated/siteRules";
import {
  PENDING_KIND_SITE_REWARD_CHOICE,
  type ClientGameState,
  type ClientPlayer,
  type LegalAction,
  type UnitId,
} from "../../rust/types";

export const OFFER_PANE_UNITS = "units" as const;
export const OFFER_PANE_SPELLS = "spells" as const;
export const OFFER_PANE_ADVANCED_ACTIONS = "advancedActions" as const;

export type OfferPane =
  | typeof OFFER_PANE_UNITS
  | typeof OFFER_PANE_SPELLS
  | typeof OFFER_PANE_ADVANCED_ACTIONS;

export const RECRUIT_SITE_LABELS: Record<RecruitSite, string> = {
  [RECRUIT_SITE_VILLAGE]: "Village",
  [RECRUIT_SITE_KEEP]: "Keep",
  [RECRUIT_SITE_MAGE_TOWER]: "Mage Tower",
  [RECRUIT_SITE_MONASTERY]: "Monastery",
  [RECRUIT_SITE_CITY]: "City",
  [RECRUIT_SITE_CAMP]: "Camp",
  [RECRUIT_SITE_MAGICAL_GLADE]: "Glade",
};

export const RECRUIT_SITE_CALLOUT_LABELS: Record<RecruitSite, string> = {
  [RECRUIT_SITE_VILLAGE]: "Village",
  [RECRUIT_SITE_KEEP]: "Keep",
  [RECRUIT_SITE_MAGE_TOWER]: "Mage Tower",
  [RECRUIT_SITE_MONASTERY]: "Monastery",
  [RECRUIT_SITE_CITY]: "City",
  [RECRUIT_SITE_CAMP]: "Refugee Camp",
  [RECRUIT_SITE_MAGICAL_GLADE]: "Magical Glade",
};

/** Relative asset paths for the game's painted site miniatures (null falls back to clean vector glyph). */
export const RECRUIT_SITE_ART_PATHS: Record<RecruitSite, string | null> = {
  [RECRUIT_SITE_VILLAGE]: "sites/village.png",
  [RECRUIT_SITE_KEEP]: "sites/keep.png",
  [RECRUIT_SITE_MAGE_TOWER]: "sites/mage_tower.png",
  [RECRUIT_SITE_MONASTERY]: "sites/monastery.png",
  [RECRUIT_SITE_CITY]: "sites/city_blue.png",
  [RECRUIT_SITE_CAMP]: "sites/refugee_camp.png",
  [RECRUIT_SITE_MAGICAL_GLADE]: null,
};

export interface OfferRecruitSite {
  readonly site: RecruitSite;
  readonly label: string;
  readonly artPath: string | null;
}

/** Readable site names where a unit may be recruited (canonical unit metadata). */
export function getUnitRecruitSiteLabels(unitId: string): readonly string[] {
  const unit = getUnit(unitId);
  if (!unit) return [];
  return unit.recruitSites.map((site) => RECRUIT_SITE_LABELS[site]);
}

/** Canonical recruit site entries with full labels and painted miniature art paths for the hover callout. */
export function getUnitRecruitSites(unitId: string): readonly OfferRecruitSite[] {
  const unit = getUnit(unitId);
  if (!unit) return [];
  return unit.recruitSites.map((site) => ({
    site,
    label: RECRUIT_SITE_CALLOUT_LABELS[site],
    artPath: RECRUIT_SITE_ART_PATHS[site],
  }));
}

export interface RecruitCalloutAnchor {
  readonly left: number;
  readonly right: number;
  readonly top: number;
  readonly bottom: number;
  readonly width: number;
  readonly height: number;
}

export interface RecruitCalloutPlacement {
  readonly left: number;
  readonly top: number;
  readonly maxWidth: number;
  readonly placement: "below" | "above";
  readonly caretOffsetX: number;
}

const CALLOUT_EDGE_MARGIN = 12;
const CALLOUT_ANCHOR_GAP = 10;

/**
 * Compute viewport-clamped fixed coordinates for the Unit hover Recruit At callout.
 * Prefers anchoring directly below the hovered card socket and flips cleanly above when
 * bottom space is tight so the callout never clips off-screen or covers the card face.
 */
export function computeRecruitCalloutPosition(
  anchor: RecruitCalloutAnchor,
  viewport: { readonly width: number; readonly height: number },
  siteCount: number,
): RecruitCalloutPlacement {
  const preferredWidth = siteCount >= 4 ? 360 : siteCount === 3 ? 336 : siteCount === 2 ? 256 : 188;
  const maxWidth = Math.max(168, Math.min(preferredWidth, viewport.width - CALLOUT_EDGE_MARGIN * 2));
  const halfWidth = maxWidth / 2;
  const anchorCenterX = anchor.left + anchor.width / 2;
  const minCenterX = halfWidth + CALLOUT_EDGE_MARGIN;
  const maxCenterX = Math.max(minCenterX, viewport.width - halfWidth - CALLOUT_EDGE_MARGIN);
  const left = Math.max(minCenterX, Math.min(maxCenterX, anchorCenterX));
  const maxCaretShift = Math.max(0, halfWidth - 22);
  const caretOffsetX = Math.max(-maxCaretShift, Math.min(maxCaretShift, anchorCenterX - left));

  const estimatedHeight = siteCount >= 4 ? 124 : 88;
  const belowTop = anchor.bottom + CALLOUT_ANCHOR_GAP;
  const fitsBelow = belowTop + estimatedHeight <= viewport.height - CALLOUT_EDGE_MARGIN;
  const aboveTop = anchor.top - CALLOUT_ANCHOR_GAP;
  const fitsAbove = aboveTop - estimatedHeight >= CALLOUT_EDGE_MARGIN;

  if (fitsBelow || !fitsAbove) {
    return {
      left: Math.round(left),
      top: Math.round(Math.min(belowTop, Math.max(CALLOUT_EDGE_MARGIN, viewport.height - estimatedHeight - CALLOUT_EDGE_MARGIN))),
      maxWidth: Math.round(maxWidth),
      placement: "below",
      caretOffsetX: Math.round(caretOffsetX),
    };
  }

  return {
    left: Math.round(left),
    top: Math.round(aboveTop),
    maxWidth: Math.round(maxWidth),
    placement: "above",
    caretOffsetX: Math.round(caretOffsetX),
  };
}

export interface OfferAcquireOption {
  readonly id: string;
  readonly label: string;
  readonly shortLabel: string;
  readonly action: LegalAction;
}

export interface OfferCardData {
  readonly id: string;
  readonly canAcquire: boolean;
  /** What taking it does, or a note on why it can't be taken. Empty when there is nothing to add. */
  readonly acquireLabel: string;
  /** Quiet secondary note (e.g. effective recruitment cost with Reputation modifier, or Monastery AA hint). */
  readonly detail?: string;
  /** Readable recruitment site labels for Unit offer cards. */
  readonly recruitSites?: readonly string[];
  /** Canonical recruit site entries (site key, readable label, miniature art path) for the hover callout. */
  readonly recruitSiteDetails?: readonly OfferRecruitSite[];
  readonly isElite?: boolean;
  readonly onAcquire?: () => void;
  /** Present when both Normal and Bonds of Loyalty recruitment slots are legal for this card. */
  readonly recruitSlotOptions?: readonly RecruitActionInfo[];
  /** Present when multiple AA acquire paths (e.g. Green City, Learning Discard, Learning Hand) are legal. */
  readonly acquireOptions?: readonly OfferAcquireOption[];
  /** An Advanced Action a monastery put in the unit offer. */
  readonly isAction?: boolean;
  /** Indecisive Unit crystal color marking this unit offer slot (Volkare's Return / Blitz). */
  readonly indecisiveColor?: string;
}

export interface EffectiveUnitRecruitCost {
  readonly baseCost: number;
  readonly effectiveCost: number;
  readonly reputationModifier: number;
  readonly isBlockedByXSpace: boolean;
  readonly label: string;
}

/**
 * Compute a unit's effective Influence recruitment cost for the current player's
 * Reputation track position (respecting reversed-reputation units such as Thugs).
 */
export function computeEffectiveUnitRecruitCost(
  unitId: string,
  reputation: number,
): EffectiveUnitRecruitCost | null {
  const unit = getUnit(unitId);
  if (!unit) return null;
  const baseCost = unit.influence;
  if (reputation === X_SPACE_REPUTATION) {
    return {
      baseCost,
      effectiveCost: baseCost,
      reputationModifier: 0,
      isBlockedByXSpace: true,
      label: `Base ${baseCost} Influence (reputation X)`,
    };
  }
  const repBonus = REPUTATION_INFLUENCE_BONUS[reputation] ?? 0;
  // Positive reputation bonus adds Influence (lowering card cost); reversed-reputation units invert it.
  const costDelta = unit.reversedReputation ? repBonus : -repBonus;
  const effectiveCost = Math.max(0, baseCost + costDelta);
  const label =
    costDelta === 0
      ? `Cost ${baseCost} Influence`
      : `${effectiveCost} Influence with rep (base ${baseCost})`;
  return {
    baseCost,
    effectiveCost,
    reputationModifier: costDelta,
    isBlockedByXSpace: false,
    label,
  };
}

export interface UnitRewardBanner {
  readonly title: string;
  readonly subtitle: string;
}

export interface DisbandUnitCardData {
  readonly instanceId: string;
  readonly unitId: UnitId;
  readonly isElite: boolean;
  readonly isWounded: boolean;
  readonly isReady: boolean;
  readonly isDisbandable: boolean;
  readonly isSelected: boolean;
  readonly statusLabel?: string;
}

export interface UnitRewardViewModel {
  readonly isActive: boolean;
  readonly requiresDisband: boolean;
  readonly hasNoEligibleDisband: boolean;
  readonly effectiveDisbandUnitId: string | null;
  readonly disbandUnits: readonly DisbandUnitCardData[];
  readonly banner: UnitRewardBanner;
  readonly forfeitAction?: LegalAction;
}

const TAKE_REWARD = "Take this one";
const SELECT_UNIT_REWARD_FREE = "Select (Free)";
const REPLACE_UNIT_REWARD_FREE = "Replace (Free)";
const DISBAND_FIRST_LABEL = "Disband first";
const UNAVAILABLE_LABEL = "Unavailable";
const BONDS_PROTECTED_LABEL = "Bonds (Protected)";
const MONASTERY_ONLY_LABEL = "Monastery only";
const SPELL_COST = 7;
const MONASTERY_AA_COST = 6;
const CITY_AA_COST = 6;

const EMPTY_BANNER: UnitRewardBanner = { title: "", subtitle: "" };

const INACTIVE_UNIT_REWARD: UnitRewardViewModel = {
  isActive: false,
  requiresDisband: false,
  hasNoEligibleDisband: false,
  effectiveDisbandUnitId: null,
  disbandUnits: [],
  banner: EMPTY_BANNER,
};

export function getUnitDisplayName(unitId: string): string {
  return getUnit(unitId)?.name ?? formatEntityName(unitId);
}

/**
 * Returns true iff the player has a pending site reward choice involving a Unit
 * (direct free recruit, command-limit disband+recruit, or forfeit-only).
 */
export function isUnitRewardActive(
  player: ClientPlayer | null | undefined,
  legalActions: LegalAction[],
): boolean {
  if (player?.pending?.kind !== PENDING_KIND_SITE_REWARD_CHOICE) return false;
  const rewardActions = extractRewardSelectionActions(legalActions);
  return (
    rewardActions.cardOptions.some((opt) => opt.unitId !== null) ||
    rewardActions.disbandUnitOptions.length > 0 ||
    rewardActions.forfeitUnitAction !== undefined
  );
}

/**
 * Derive banner text, disband-strip card states, and forfeit action for a pending unit reward.
 */
export function buildUnitRewardViewModel(
  player: ClientPlayer | null | undefined,
  legalActions: LegalAction[],
  selectedDisbandUnitId: string | null,
): UnitRewardViewModel {
  if (player?.pending?.kind !== PENDING_KIND_SITE_REWARD_CHOICE) {
    return INACTIVE_UNIT_REWARD;
  }

  const rewardActions = extractRewardSelectionActions(legalActions);
  const directUnitOptions = rewardActions.cardOptions.filter((opt) => opt.unitId !== null);
  const { disbandUnitOptions, forfeitUnitAction } = rewardActions;

  const isActive =
    directUnitOptions.length > 0 ||
    disbandUnitOptions.length > 0 ||
    forfeitUnitAction !== undefined;
  if (!isActive) return INACTIVE_UNIT_REWARD;

  if (directUnitOptions.length > 0) {
    return {
      isActive: true,
      requiresDisband: false,
      hasNoEligibleDisband: false,
      effectiveDisbandUnitId: null,
      disbandUnits: [],
      banner: {
        title: "Unit Reward — Recruit 1 Unit (Free)",
        subtitle: "No influence cost — select a unit from the offer or forfeit.",
      },
      forfeitAction: forfeitUnitAction,
    };
  }

  const disbandableInstanceIds = new Set(disbandUnitOptions.map((o) => o.unitInstanceId));
  const hasNoEligibleDisband = disbandUnitOptions.length === 0;
  const effectiveDisbandUnitId =
    !hasNoEligibleDisband &&
    selectedDisbandUnitId !== null &&
    disbandableInstanceIds.has(selectedDisbandUnitId)
      ? selectedDisbandUnitId
      : null;

  const disbandUnits: DisbandUnitCardData[] = player.units.map((u) => {
    const isDisbandable = !hasNoEligibleDisband && disbandableInstanceIds.has(u.instanceId);
    return {
      instanceId: u.instanceId,
      unitId: u.unitId,
      isElite: getUnit(u.unitId)?.type === UNIT_TYPE_ELITE,
      isWounded: u.wounded,
      isReady: u.state === UNIT_STATE_READY,
      isDisbandable,
      isSelected: effectiveDisbandUnitId === u.instanceId,
      statusLabel: isDisbandable ? undefined : BONDS_PROTECTED_LABEL,
    };
  });

  if (hasNoEligibleDisband) {
    return {
      isActive: true,
      requiresDisband: true,
      hasNoEligibleDisband: true,
      effectiveDisbandUnitId: null,
      disbandUnits,
      banner: {
        title: "Unit Reward — Cannot Disband",
        subtitle:
          "Command limit full and no eligible unit can be disbanded. Forfeit the reward to continue.",
      },
      forfeitAction: forfeitUnitAction,
    };
  }

  if (effectiveDisbandUnitId === null) {
    return {
      isActive: true,
      requiresDisband: true,
      hasNoEligibleDisband: false,
      effectiveDisbandUnitId: null,
      disbandUnits,
      banner: {
        title: "Unit Reward — Command Limit Full",
        subtitle: "Select one of your units below to disband first, then pick a reward unit.",
      },
      forfeitAction: forfeitUnitAction,
    };
  }

  const selectedUnit = player.units.find((u) => u.instanceId === effectiveDisbandUnitId);
  const selectedUnitName = selectedUnit ? getUnitDisplayName(selectedUnit.unitId) : "unit";

  return {
    isActive: true,
    requiresDisband: true,
    hasNoEligibleDisband: false,
    effectiveDisbandUnitId,
    disbandUnits,
    banner: {
      title: "Unit Reward — Disband & Recruit (Free)",
      subtitle: `Disbanding ${selectedUnitName} — select a reward unit from the offer.`,
    },
    forfeitAction: forfeitUnitAction,
  };
}

/**
 * Derive card display and Rust LegalAction handlers for an offer pane.
 */
export function buildOfferPaneCards(
  pane: OfferPane,
  state: ClientGameState,
  legalActions: LegalAction[],
  sendAction: (action: LegalAction) => void,
  selectedDisbandUnitId?: string | null,
): OfferCardData[] {
  const siteInfo = extractSiteActions(legalActions);
  const rewardActions = extractRewardSelectionActions(legalActions);

  if (pane === OFFER_PANE_UNITS) {
    const directUnitOptions = rewardActions.cardOptions.filter((opt) => opt.unitId !== null);
    const { disbandUnitOptions, forfeitUnitAction } = rewardActions;
    const isForfeitOnlyUnitReward =
      directUnitOptions.length === 0 &&
      disbandUnitOptions.length === 0 &&
      forfeitUnitAction !== undefined;
    const isDisbandUnitReward =
      directUnitOptions.length === 0 && disbandUnitOptions.length > 0;
    const disbandableInstanceIds = isDisbandUnitReward
      ? new Set(disbandUnitOptions.map((o) => o.unitInstanceId))
      : null;
    const effectiveDisbandUnitId =
      disbandableInstanceIds !== null &&
      selectedDisbandUnitId != null &&
      disbandableInstanceIds.has(selectedDisbandUnitId)
        ? selectedDisbandUnitId
        : null;

    const indecisiveMarks = state.volkare?.indecisiveUnitMarks;
    const unitCards: OfferCardData[] = state.offers.units.map((unitId, offerIndex) => {
      const unit = getUnit(unitId);
      const isElite = unit?.type === UNIT_TYPE_ELITE;
      const recruitSites = getUnitRecruitSiteLabels(unitId);
      const recruitSiteDetails = getUnitRecruitSites(unitId);
      const recruitSitesField =
        recruitSites.length > 0 ? { recruitSites, recruitSiteDetails } : {};
      const rawMark = indecisiveMarks?.[offerIndex];
      const markField = rawMark ? { indecisiveColor: rawMark } : {};

      const unitRewardOpt =
        directUnitOptions.find((opt) => opt.rewardIndex === offerIndex && opt.unitId === unitId) ??
        directUnitOptions.find((opt) => opt.unitId === unitId);

      if (unitRewardOpt) {
        return {
          id: unitId,
          canAcquire: true,
          acquireLabel: SELECT_UNIT_REWARD_FREE,
          isElite,
          ...recruitSitesField,
          ...markField,
          onAcquire: () => sendAction(unitRewardOpt.action),
        };
      }

      if (isDisbandUnitReward) {
        if (effectiveDisbandUnitId !== null) {
          const match = disbandUnitOptions.find(
            (opt) => opt.unitInstanceId === effectiveDisbandUnitId && opt.rewardUnitId === unitId,
          );
          if (match) {
            return {
              id: unitId,
              canAcquire: true,
              acquireLabel: REPLACE_UNIT_REWARD_FREE,
              isElite,
              ...recruitSitesField,
              ...markField,
              onAcquire: () => sendAction(match.action),
            };
          }
        } else if (disbandUnitOptions.some((opt) => opt.rewardUnitId === unitId)) {
          return {
            id: unitId,
            canAcquire: false,
            acquireLabel: DISBAND_FIRST_LABEL,
            isElite,
            ...recruitSitesField,
            ...markField,
            onAcquire: undefined,
          };
        }
      }

      if (isForfeitOnlyUnitReward) {
        return {
          id: unitId,
          canAcquire: false,
          acquireLabel: UNAVAILABLE_LABEL,
          isElite,
          ...recruitSitesField,
          ...markField,
          onAcquire: undefined,
        };
      }

      let matchingRecruits = siteInfo.recruitActions.filter(
        (r) => r.offerIndex === offerIndex && r.unitId === unitId,
      );
      if (matchingRecruits.length === 0) {
        const firstFallback = siteInfo.recruitActions.find((r) => r.unitId === unitId);
        if (firstFallback) {
          matchingRecruits = siteInfo.recruitActions.filter(
            (r) => r.offerIndex === firstFallback.offerIndex && r.unitId === unitId,
          );
        }
      }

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
        const acquireLabel =
          matchingRecruits.length === 2 && normalRecruit && bondsRecruit
            ? `Recruit: ${bondsRecruit.influenceCost} (Bonds) / ${normalRecruit.influenceCost} Inf`
            : uniformSimpleMana
              ? `Recruit for ${firstCost} Influence + mana`
              : `Recruit: ${matchingRecruits
                  .map((r) => {
                    const tags: string[] = [];
                    if (r.useBondsOfLoyalty) tags.push("Bonds");
                    if (r.discountReputationPenalty !== 0) {
                      tags.push(`${r.discountReputationPenalty} Rep`);
                    }
                    if (r.manaColor) tags.push(formatEntityName(r.manaColor));
                    return tags.length > 0
                      ? `${r.influenceCost} (${tags.join(", ")})`
                      : `${r.influenceCost} Inf`;
                  })
                  .join(" / ")}`;
        return {
          id: unitId,
          canAcquire: true,
          acquireLabel,
          isElite,
          ...recruitSitesField,
          ...markField,
          recruitSlotOptions: matchingRecruits,
        };
      }

      const singleRecruit = matchingRecruits[0];
      const viewerPlayer =
        state.players.find((p) => p.id === (state.viewerPlayerId ?? state.currentPlayerId)) ??
        state.players[0];
      const costSummary =
        !singleRecruit && viewerPlayer
          ? computeEffectiveUnitRecruitCost(unitId, viewerPlayer.reputation)
          : null;
      const singleTags: string[] = [];
      if (singleRecruit?.useBondsOfLoyalty) singleTags.push("Bonds");
      if (singleRecruit && singleRecruit.discountReputationPenalty !== 0) {
        singleTags.push(`${singleRecruit.discountReputationPenalty} Rep`);
      }
      const singleManaSuffix = singleRecruit?.manaColor
        ? ` + ${formatEntityName(singleRecruit.manaColor)} mana`
        : "";
      const singleSuffix = singleTags.length > 0 ? ` (${singleTags.join(", ")})` : "";
      return {
        id: unitId,
        canAcquire: Boolean(singleRecruit),
        acquireLabel: singleRecruit
          ? `Recruit for ${singleRecruit.influenceCost} Influence${singleManaSuffix}${singleSuffix}`
          : "",
        ...(costSummary ? { detail: costSummary.label } : {}),
        isElite,
        ...recruitSitesField,
        ...markField,
        onAcquire: singleRecruit ? () => sendAction(singleRecruit.action) : undefined,
      };
    });

    const monasteryCards = state.offers.monasteryAdvancedActions.map(
      (cardId, offerIndex): OfferCardData => {
        const learnAction = siteInfo.learnAAActions.find(
          (option) => option.offerIndex === offerIndex && option.cardId === cardId,
        )?.action;

        return {
          id: cardId,
          canAcquire: Boolean(learnAction),
          acquireLabel: learnAction ? `Learn for ${MONASTERY_AA_COST} Influence` : MONASTERY_ONLY_LABEL,
          onAcquire: learnAction ? () => sendAction(learnAction) : undefined,
          isAction: true,
        };
      },
    );

    return [...unitCards, ...monasteryCards];
  }

  if (pane === OFFER_PANE_SPELLS) {
    return state.offers.spells.map((spellId, offerIndex) => {
      const rewardOpt =
        rewardActions.cardOptions.find(
          (opt) => opt.unitId === null && opt.rewardIndex === offerIndex && opt.cardId === spellId,
        ) ??
        rewardActions.cardOptions.find(
          (opt) => opt.unitId === null && opt.cardId === spellId,
        );

      if (rewardOpt) {
        return {
          id: spellId,
          canAcquire: true,
          acquireLabel: TAKE_REWARD,
          onAcquire: () => sendAction(rewardOpt.action),
        };
      }

      const buySpellOpt =
        siteInfo.buySpellActions.find(
          (b) => b.offerIndex === offerIndex && b.cardId === spellId,
        ) ?? siteInfo.buySpellActions.find((b) => b.cardId === spellId);

      if (buySpellOpt) {
        return {
          id: spellId,
          canAcquire: true,
          acquireLabel: `Buy for ${SPELL_COST} Influence and ${buySpellOpt.manaColor} mana`,
          onAcquire: () => sendAction(buySpellOpt.action),
        };
      }

      return { id: spellId, canAcquire: false, acquireLabel: "" };
    });
  }

  if (pane === OFFER_PANE_ADVANCED_ACTIONS) {
    const levelUpAAs = extractLevelUpAAOptions(legalActions);

    return state.offers.advancedActions.map((aaId, offerIndex) => {
      const rewardOpt =
        rewardActions.cardOptions.find(
          (opt) => opt.unitId === null && opt.rewardIndex === offerIndex && opt.cardId === aaId,
        ) ??
        rewardActions.cardOptions.find(
          (opt) => opt.unitId === null && opt.cardId === aaId,
        );

      if (rewardOpt) {
        return {
          id: aaId,
          canAcquire: true,
          acquireLabel: TAKE_REWARD,
          onAcquire: () => sendAction(rewardOpt.action),
        };
      }

      const levelUpOpt = levelUpAAs.find((opt) => opt.advancedActionId === aaId);
      if (levelUpOpt) {
        return {
          id: aaId,
          canAcquire: true,
          acquireLabel: TAKE_REWARD,
          onAcquire: () => sendAction(levelUpOpt.action),
        };
      }

      const aaOptions: OfferAcquireOption[] = [];
      const buyCityOpt =
        siteInfo.buyCityAAActions.find(
          (b) => b.offerIndex === offerIndex && b.cardId === aaId,
        ) ?? siteInfo.buyCityAAActions.find((b) => b.cardId === aaId);

      if (buyCityOpt) {
        aaOptions.push({
          id: "city",
          label: `Learn for ${CITY_AA_COST} Influence`,
          shortLabel: `${CITY_AA_COST} (City)`,
          action: buyCityOpt.action,
        });
      }

      const matchingLearning = siteInfo.learningAAActions.filter(
        (l) => l.offerIndex === offerIndex && l.cardId === aaId,
      );
      const learningOpts =
        matchingLearning.length > 0
          ? matchingLearning
          : siteInfo.learningAAActions.filter((l) => l.cardId === aaId);
      for (const opt of learningOpts) {
        const isHand = opt.destination === "hand";
        const cost = isHand ? 9 : CITY_AA_COST;
        const destLabel = isHand ? "Hand" : "Discard";
        aaOptions.push({
          id: `learning-${opt.destination}`,
          label: `Learn for ${cost} Influence (${destLabel})`,
          shortLabel: `${cost} (${destLabel})`,
          action: opt.action,
        });
      }

      if (aaOptions.length === 1) {
        const only = aaOptions[0]!;
        return {
          id: aaId,
          canAcquire: true,
          acquireLabel: only.label,
          onAcquire: () => sendAction(only.action),
        };
      }

      if (aaOptions.length > 1) {
        return {
          id: aaId,
          canAcquire: true,
          acquireLabel: `Learn: ${aaOptions.map((o) => o.shortLabel).join(" / ")}`,
          acquireOptions: aaOptions,
        };
      }

      return { id: aaId, canAcquire: false, acquireLabel: "" };
    });
  }

  return [];
}
