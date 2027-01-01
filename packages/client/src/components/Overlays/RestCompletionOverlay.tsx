/**
 * RestCompletionOverlay - what you discard when you rest.
 *
 * - Standard Rest: one card other than a Wound, then any number of Wounds.
 * - Slow Recovery: one Wound, when you hold nothing else.
 * - If you healed your last card away while resting, there is nothing to discard.
 */

import { memo } from "react";
import { CARD_WOUND, formatEntityName } from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { extractSiteActions, extractSubsetSelectOptions, findAction } from "../../rust/legalActionUtils";
import {
  ACTION_SUBSET_CONFIRM,
  ACTION_UNDO,
  PENDING_KIND_REST_WOUND_DISCARD,
  actionData,
  isAction,
} from "../../rust/types";
import { ChoicePlates } from "../ChoicePlates";
import { PIECE_CARD, PiecePicker } from "../PiecePicker";
import { TableQuestion } from "../TableQuestion";

const ACTION_COMPLETE_REST = "CompleteRest";
const FINISH_RESTING = "Finish resting";
const HEAL_UNIT_PLATE_ID = "heal-unit";
const HEAL_UNIT_LABEL = "Heal a Unit";

export interface RestCompletionOverlayProps {
  readonly onOpenHealing?: () => void;
  readonly isHealingOpen?: boolean;
}

function describeWoundDiscard(count: number): string {
  if (count === 0) return "Keep the Wounds";
  return count === 1 ? "Discard one Wound" : `Discard ${count} Wounds`;
}

export const RestCompletionOverlay = memo(function RestCompletionOverlay({
  onOpenHealing,
  isHealingOpen = false,
}: RestCompletionOverlayProps = {}) {
  const { sendAction, legalActions } = useGame();
  const player = useMyPlayer();
  if (!player || isHealingOpen) return null;

  const hand = Array.isArray(player.hand) ? player.hand : [];
  const undoAction = findAction(legalActions, ACTION_UNDO);
  const undo = undoAction && { label: "Undo", onClick: () => sendAction(undoAction) };

  if (player.pending?.kind === PENDING_KIND_REST_WOUND_DISCARD) {
    // The engine counts the Wounds alone, not their place in the hand.
    const wounds = hand.filter((cardId) => cardId === CARD_WOUND);
    const picked = new Set(player.pending.selected ?? []);
    const options = new Map(extractSubsetSelectOptions(legalActions).map(({ index, action }) => [index, action]));
    const confirmAction = findAction(legalActions, ACTION_SUBSET_CONFIRM);
    return (
      <PiecePicker
        question="Discard any Wounds as well?"
        note="They go to your discard pile, so they will come back when you shuffle."
        groups={[{
          id: PENDING_KIND_REST_WOUND_DISCARD,
          pieces: wounds.map((cardId, index) => {
            const action = options.get(index);
            return {
              id: String(index),
              kind: PIECE_CARD,
              artId: cardId,
              name: formatEntityName(cardId),
              isPicked: picked.has(index),
              onPick: action ? () => sendAction(action) : undefined,
            };
          }),
        }]}
        confirm={confirmAction && { label: describeWoundDiscard(picked.size), onClick: () => sendAction(confirmAction) }}
        undo={undo}
      />
    );
  }

  const restActions = player.isResting ? legalActions.filter((action) => isAction(action, ACTION_COMPLETE_REST)) : [];
  const [firstAction] = restActions;
  if (!firstAction) return null;

  const siteActions = extractSiteActions(legalActions);
  const canHealUnits = Boolean(onOpenHealing) && (siteActions.canHealAtSite || siteActions.canSpendHealingFromPool);
  const healUnitButton = canHealUnits && onOpenHealing
    ? { label: siteActions.spendHealingHeroAction ? "Heal" : HEAL_UNIT_LABEL, onClick: onOpenHealing }
    : undefined;

  const pieces = restActions.flatMap((action) => {
    const handIndex = actionData(action)?.["discard_hand_index"] as number | null | undefined;
    const cardId = handIndex == null ? undefined : hand[handIndex];
    if (!cardId) return [];
    return [{
      id: String(handIndex),
      kind: PIECE_CARD,
      artId: cardId,
      name: formatEntityName(cardId),
      onPick: () => sendAction(action),
    }];
  });

  if (pieces.length === 0) {
    const plates = [
      { id: ACTION_COMPLETE_REST, text: FINISH_RESTING },
      ...(healUnitButton ? [{ id: HEAL_UNIT_PLATE_ID, text: HEAL_UNIT_LABEL }] : []),
    ];
    return (
      <TableQuestion>
        <ChoicePlates
          question="Your hand is empty"
          note="There is nothing left to discard."
          plates={plates}
          onSelect={(id) => {
            if (id === HEAL_UNIT_PLATE_ID) healUnitButton?.onClick();
            else sendAction(firstAction);
          }}
          onUndo={undo?.onClick}
        />
      </TableQuestion>
    );
  }

  const woundCount = hand.filter((cardId) => cardId === CARD_WOUND).length;
  const isSlowRecovery = hand.length > 0 && woundCount === hand.length;
  const restNote = isSlowRecovery
    ? "You hold only Wounds, so you discard one Wound instead of acting."
    : woundCount > 0
      ? `Discard one non-Wound card first, then discard any of your ${woundCount} ${woundCount === 1 ? "Wound" : "Wounds"}. You will still draw up to your hand limit at end of turn.`
      : "Discard one card instead of acting. You will draw back up to your hand limit at end of turn.";
  return (
    <PiecePicker
      question={isSlowRecovery ? "Slow Recovery: discard one Wound" : "Standard Rest: discard one card"}
      note={restNote}
      groups={[{ id: ACTION_COMPLETE_REST, pieces }]}
      extraAction={healUnitButton}
      undo={undo}
    />
  );
});
