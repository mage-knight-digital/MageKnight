import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import {
  ACTION_CANCEL_VOLKARE_COOP,
  ACTION_DECLINE_VOLKARE_COOP_DEFENSE,
  ACTION_PROPOSE_VOLKARE_COOP,
  ACTION_RESPOND_TO_VOLKARE_COOP,
  type LegalAction,
} from "../../rust/types";
import { formatAction } from "../../utils/formatAction";
import { ChoicePlates } from "../ChoicePlates";
import { TableQuestion } from "../TableQuestion";

/**
 * Modal overlay for Volkare Cooperative Assault & Defense proposals,
 * responses, and coordinator cancellation/decline (#491).
 *
 * Attention-to-Combat choices (`ResolveVolkareAttack`) reuse `VolkareAttackOverlay`.
 */
export function VolkareCoopOverlay() {
  const { state, legalActions, sendAction, epoch } = useGame();
  const myPlayer = useMyPlayer();
  const coop = state?.pendingVolkareCoop;
  if (!coop || !myPlayer || state.combat != null) return null;

  const formatDistribution = (action: LegalAction): string => {
    if (typeof action === "string" || !(ACTION_PROPOSE_VOLKARE_COOP in action)) {
      return "";
    }
    return action.ProposeVolkareCoop.distribution
      .map((entry) => {
        const player = state.players[entry.playerIdx];
        const label = player?.hero ?? `Player ${entry.playerIdx + 1}`;
        return `${label}: ${entry.eliteCount}E / ${entry.commonCount}C`;
      })
      .join(" · ");
  };

  if (coop.phase === "proposing" && coop.proposerId === myPlayer.id) {
    const plates: { id: string; text: string; detail: string; action: LegalAction }[] = [];
    for (const [index, action] of legalActions.entries()) {
      if (action === ACTION_DECLINE_VOLKARE_COOP_DEFENSE) {
        plates.push({
          id: "decline",
          text: formatAction(action),
          detail: "Fail cooperative defense and report to the scenario.",
          action,
        });
      } else if (typeof action !== "string" && ACTION_PROPOSE_VOLKARE_COOP in action) {
        plates.push({
          id: `propose-${index}`,
          text: formatDistribution(action),
          detail: action.ProposeVolkareCoop.invited_player_idxs.length === 0
            ? "Fight all troops yourself without waiting for responses."
            : "Propose this Elite/Common split to the assigned defenders.",
          action,
        });
      }
    }
    if (plates.length === 0) return null;
    return (
      <TableQuestion>
        <ChoicePlates
          question="Volkare attacks! Choose how to divide his Elite and Common troops."
          plates={plates}
          onSelect={(id) => {
            const match = plates.find((plate) => plate.id === id);
            if (match) sendAction(match.action, epoch);
          }}
        />
      </TableQuestion>
    );
  }

  if (coop.phase === "awaiting_responses") {
    const summary = coop.distribution
      .map((entry) => {
        const player = state.players[entry.playerIdx];
        const label = player?.hero ?? `Player ${entry.playerIdx + 1}`;
        return `${label}: ${entry.eliteCount}E / ${entry.commonCount}C`;
      })
      .join(" · ");
    const plates: { id: string; text: string; detail: string; action: LegalAction }[] = [];
    for (const action of legalActions) {
      if (action === ACTION_CANCEL_VOLKARE_COOP) {
        plates.push({
          id: "cancel",
          text: formatAction(action),
          detail: "Withdraw your cooperative assault proposal.",
          action,
        });
      } else if (typeof action !== "string" && ACTION_RESPOND_TO_VOLKARE_COOP in action) {
        const accept = action.RespondToVolkareCoop.accept;
        plates.push({
          id: accept ? "accept" : "decline",
          text: formatAction(action),
          detail: accept
            ? coop.mode === "assault"
              ? "Flip your Round Order token and join the assault on Volkare."
              : "Accept this troop split for cooperative defense."
            : coop.mode === "assault"
              ? "Cancel the cooperative assault proposal."
              : "Return to the coordinator to propose another split.",
          action,
        });
      }
    }
    if (plates.length === 0) return null;
    const title = coop.mode === "assault"
      ? `Volkare Cooperative Assault (${summary})`
      : `Volkare Cooperative Defense (${summary})`;
    return (
      <TableQuestion>
        <ChoicePlates
          question={title}
          plates={plates}
          onSelect={(id) => {
            const match = plates.find((plate) => plate.id === id);
            if (match) sendAction(match.action, epoch);
          }}
        />
      </TableQuestion>
    );
  }

  return null;
}
