/**
 * GladeWoundDecision - a Magical Glade or Hidden Valley lets you throw away one Wound as your turn ends.
 */

import { hexKey, SITE_HIDDEN_VALLEY } from "@mage-knight/shared";
import { UI_ART } from "../../assets/ui";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { actionData, isAction } from "../../rust/types";
import { ChoicePlates } from "../ChoicePlates";
import { TableQuestion } from "../TableQuestion";

const PENDING_KIND_GLADE_WOUND = "glade_wound_choice";
const ACTION_RESOLVE_GLADE_WOUND = "ResolveGladeWound";

const ANSWERS = [
  { id: "hand", text: "One from your hand" },
  { id: "discard", text: "One from your discard pile" },
  { id: "skip", text: "Keep them all" },
] as const;

export function GladeWoundDecision() {
  const { state, sendAction, legalActions } = useGame();
  const player = useMyPlayer();

  if (player?.pending?.kind !== PENDING_KIND_GLADE_WOUND) return null;

  const siteType =
    state && player.position
      ? state.map.hexes[hexKey(player.position)]?.site?.siteType
      : null;
  const note =
    siteType === SITE_HIDDEN_VALLEY
      ? "You ended your turn on the Hidden Valley."
      : "You ended your turn on a Magical Glade.";

  const findChoice = (choice: string) =>
    legalActions.find(
      (action) => isAction(action, ACTION_RESOLVE_GLADE_WOUND) && actionData(action)?.["choice"] === choice
    );

  return (
    <TableQuestion>
      <ChoicePlates
        question="Throw away a Wound?"
        note={note}
        medallionSrc={UI_ART.woundSealMedallion}
        plates={ANSWERS.filter(({ id }) => findChoice(id) !== undefined)}
        onSelect={(id) => {
          const action = findChoice(id);
          if (action) sendAction(action);
        }}
      />
    </TableQuestion>
  );
}
