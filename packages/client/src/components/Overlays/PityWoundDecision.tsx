/**
 * PityWoundDecision - Lost Legion Envy & Pity lets the least-famous hero(es) remove 1 Wound before drawing.
 */

import { UI_ART } from "../../assets/ui";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import type { LegalAction } from "../../rust/generated";
import {
  ACTION_RESOLVE_PITY_WOUND,
  PENDING_KIND_PITY_WOUND,
  actionData,
  isAction,
} from "../../rust/types";
import { ChoicePlates } from "../ChoicePlates";
import { TableQuestion } from "../TableQuestion";

const ANSWERS = [
  { id: "remove", removeWound: true, text: "Remove 1 Wound from deck" },
  { id: "keep", removeWound: false, text: "Keep Wounds" },
] as const;

function findPityAction(legalActions: readonly LegalAction[], removeWound: boolean) {
  return legalActions.find(
    (action) =>
      isAction(action, ACTION_RESOLVE_PITY_WOUND) &&
      actionData(action)?.["remove_wound"] === removeWound
  );
}

export function PityWoundDecision() {
  const { sendAction, legalActions } = useGame();
  const player = useMyPlayer();

  if (player?.pending?.kind !== PENDING_KIND_PITY_WOUND) return null;

  // WHY: When multiple players tie for least Fame, all receive PityWoundChoice pending state,
  // but only the first receives legal actions. Mounting TableQuestion without plates would trap focus.
  const plates = ANSWERS.filter(({ removeWound }) => findPityAction(legalActions, removeWound) !== undefined);
  if (plates.length === 0) return null;

  return (
    <TableQuestion>
      <ChoicePlates
        question="Pity: remove a Wound?"
        note="You have the least Fame. You may remove 1 Wound from your deck before drawing your hand."
        medallionSrc={UI_ART.woundSealMedallion}
        plates={plates}
        onSelect={(id) => {
          const entry = ANSWERS.find((answer) => answer.id === id);
          if (!entry) return;
          const action = findPityAction(legalActions, entry.removeWound);
          if (action) sendAction(action);
        }}
      />
    </TableQuestion>
  );
}
