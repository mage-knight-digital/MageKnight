/**
 * What lies in each offer, and what you may do with it right now.
 */

import { UNIT_TYPE_ELITE, getUnit } from "@mage-knight/shared";
import {
  extractLevelUpAAOptions,
  extractRewardSelectionActions,
  extractSiteActions,
} from "../../rust/legalActionUtils";
import type { ClientGameState, LegalAction } from "../../rust/types";

export const OFFER_PANE_UNITS = "units" as const;
export const OFFER_PANE_SPELLS = "spells" as const;
export const OFFER_PANE_ADVANCED_ACTIONS = "advancedActions" as const;

export type OfferPane =
  | typeof OFFER_PANE_UNITS
  | typeof OFFER_PANE_SPELLS
  | typeof OFFER_PANE_ADVANCED_ACTIONS;

export interface OfferCardData {
  readonly id: string;
  readonly canAcquire: boolean;
  /** What taking it does, or a note on why it can't be taken. Empty when there is nothing to add. */
  readonly acquireLabel: string;
  readonly isElite?: boolean;
  readonly onAcquire?: () => void;
  /** An Advanced Action a monastery put in the unit offer. */
  readonly isAction?: boolean;
}

const TAKE_REWARD = "Take this one";
const MONASTERY_ONLY_LABEL = "Monastery only";
const SPELL_COST = 7;
const MONASTERY_AA_COST = 6;
const CITY_AA_COST = 6;

/**
 * Derive card display and Rust LegalAction handlers for an offer pane.
 */
export function buildOfferPaneCards(
  pane: OfferPane,
  state: ClientGameState,
  legalActions: LegalAction[],
  sendAction: (action: LegalAction) => void
): OfferCardData[] {
  const siteInfo = extractSiteActions(legalActions);
  const rewardActions = extractRewardSelectionActions(legalActions);

  if (pane === OFFER_PANE_UNITS) {
    const unitCards: OfferCardData[] = state.offers.units.map((unitId, offerIndex) => {
      const unit = getUnit(unitId);
      const isElite = unit?.type === UNIT_TYPE_ELITE;

      const unitRewardOpt =
        rewardActions.cardOptions.find(
          (opt) => opt.unitId !== null && opt.rewardIndex === offerIndex && opt.unitId === unitId
        ) ??
        rewardActions.cardOptions.find((opt) => opt.unitId === unitId);

      if (unitRewardOpt) {
        return {
          id: unitId,
          canAcquire: true,
          acquireLabel: TAKE_REWARD,
          isElite,
          onAcquire: () => sendAction(unitRewardOpt.action),
        };
      }

      const recruitInfo =
        siteInfo.recruitActions.find(
          (r) => r.offerIndex === offerIndex && r.unitId === unitId
        ) ?? siteInfo.recruitActions.find((r) => r.unitId === unitId);

      return {
        id: unitId,
        canAcquire: Boolean(recruitInfo),
        acquireLabel: recruitInfo ? `Recruit for ${recruitInfo.influenceCost} Influence` : "",
        isElite,
        onAcquire: recruitInfo ? () => sendAction(recruitInfo.action) : undefined,
      };
    });

    // Monastery AAs sit in the unit offer per game rules.
    // Reserve exact (offerIndex, cardId) matches first so a fallback match cannot steal
    // another slot's exact action, then match remaining slots by cardId, and append any
    // unmatched learnAAActions defensively.
    const makeLearnableMonasteryCard = (cardId: string, action: LegalAction): OfferCardData => ({
      id: cardId,
      canAcquire: true,
      acquireLabel: `Learn for ${MONASTERY_AA_COST} Influence`,
      onAcquire: () => sendAction(action),
      isAction: true,
    });

    const matchedActionIndices = new Set<number>();
    const matchedBySlot = new Map<number, (typeof siteInfo.learnAAActions)[number]>();

    state.offers.monasteryAdvancedActions.forEach((aaId, offerIndex) => {
      const exactIdx = siteInfo.learnAAActions.findIndex(
        (a, i) => !matchedActionIndices.has(i) && a.offerIndex === offerIndex && a.cardId === aaId
      );
      if (exactIdx !== -1) {
        matchedActionIndices.add(exactIdx);
        matchedBySlot.set(offerIndex, siteInfo.learnAAActions[exactIdx]!);
      }
    });

    const monasteryCards: OfferCardData[] = state.offers.monasteryAdvancedActions.map(
      (aaId, offerIndex) => {
        let learnOpt = matchedBySlot.get(offerIndex);
        if (!learnOpt) {
          const fallbackIdx = siteInfo.learnAAActions.findIndex(
            (a, i) => !matchedActionIndices.has(i) && a.cardId === aaId
          );
          if (fallbackIdx !== -1) {
            matchedActionIndices.add(fallbackIdx);
            learnOpt = siteInfo.learnAAActions[fallbackIdx];
          }
        }

        if (learnOpt) {
          return makeLearnableMonasteryCard(aaId, learnOpt.action);
        }

        return {
          id: aaId,
          canAcquire: false,
          acquireLabel: MONASTERY_ONLY_LABEL,
          isAction: true,
        };
      }
    );

    siteInfo.learnAAActions.forEach((learnOpt, idx) => {
      if (!matchedActionIndices.has(idx)) {
        monasteryCards.push(makeLearnableMonasteryCard(learnOpt.cardId, learnOpt.action));
      }
    });

    return [...unitCards, ...monasteryCards];
  }

  if (pane === OFFER_PANE_SPELLS) {
    return state.offers.spells.map((spellId, offerIndex) => {
      const rewardOpt =
        rewardActions.cardOptions.find(
          (opt) => opt.unitId === null && opt.rewardIndex === offerIndex && opt.cardId === spellId
        ) ??
        rewardActions.cardOptions.find(
          (opt) => opt.unitId === null && opt.cardId === spellId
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
          (b) => b.offerIndex === offerIndex && b.cardId === spellId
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
          (opt) => opt.unitId === null && opt.rewardIndex === offerIndex && opt.cardId === aaId
        ) ??
        rewardActions.cardOptions.find(
          (opt) => opt.unitId === null && opt.cardId === aaId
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

      const buyCityOpt =
        siteInfo.buyCityAAActions.find(
          (b) => b.offerIndex === offerIndex && b.cardId === aaId
        ) ?? siteInfo.buyCityAAActions.find((b) => b.cardId === aaId);

      if (buyCityOpt) {
        return {
          id: aaId,
          canAcquire: true,
          acquireLabel: `Learn for ${CITY_AA_COST} Influence`,
          onAcquire: () => sendAction(buyCityOpt.action),
        };
      }

      return { id: aaId, canAcquire: false, acquireLabel: "" };
    });
  }

  return [];
}
