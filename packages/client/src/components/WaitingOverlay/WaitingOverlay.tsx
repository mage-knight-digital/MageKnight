import { memo } from "react";
import { useGame } from "../../hooks/useGame";
import { useIsMyTurn } from "../../hooks/useIsMyTurn";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import {
  extractInteractiveCombatColorActions,
  isCooperativeAssaultResponder,
  isVolkareCoopActiveParticipant,
} from "../../rust/legalActionUtils";
import {
  PVP_PHASE_DEFENDER_ATTENDANCE,
  PVP_SUB_PHASE_ASSIGN_DAMAGE,
  PVP_SUB_PHASE_BLOCK,
  VOLKARE_COOP_PHASE_AWAITING_RESPONSES,
  VOLKARE_COOP_PHASE_PROPOSING,
} from "../../rust/types";
import "./WaitingOverlay.css";

/**
 * Semi-transparent overlay shown when it is not the local player's turn.
 * Displays a waiting message with the current player's name.
 *
 * Uses pointer-events: none to allow viewing the game state without interaction.
 */
export const WaitingOverlay = memo(function WaitingOverlay() {
  const { state, legalActions } = useGame();
  const isMyTurn = useIsMyTurn();
  const myPlayer = useMyPlayer();

  const interactiveCombat = state?.combat?.interactiveCombat;
  const isInteractiveOverseer = extractInteractiveCombatColorActions(legalActions).length > 0;
  const isWaitingForOverseer =
    interactiveCombat?.revealStatus === "awaiting_selection" &&
    legalActions.length === 0;

  // Don't show overlay if it's my turn (unless waiting on overseer die pick),
  // if I own an active pending choice / cooperative assault response / overseer pick,
  // if no state is loaded, or if the game ended.
  const isCoopResponder =
    isCooperativeAssaultResponder(state, myPlayer?.id, legalActions) ||
    isVolkareCoopActiveParticipant(state, myPlayer?.id, legalActions);
  const hasOwnPending =
    (myPlayer?.pending != null && legalActions.length > 0) ||
    isCoopResponder ||
    isInteractiveOverseer;
  if (((isMyTurn && !isWaitingForOverseer) || hasOwnPending) || !state || state.gameEnded) {
    return null;
  }

  // Find current player's hero name
  const currentPlayer = state.players.find(
    (p) => p.id === state.currentPlayerId
  );
  const playerName = currentPlayer?.hero ?? "another player";
  const overseerPlayer = interactiveCombat
    ? state.players.find((p) => p.id === interactiveCombat.overseerId)
    : undefined;
  const overseerName = overseerPlayer?.hero ?? "the overseer";
  const pvp = state.pvpCombat;
  const pvpMessage = pvp
    ? pvp.phase === PVP_PHASE_DEFENDER_ATTENDANCE
      ? `Waiting for ${playerName} to choose Defender Attendance...`
      : pvp.subPhase === PVP_SUB_PHASE_BLOCK
        ? `Waiting for ${playerName} to block in PvP combat...`
        : pvp.subPhase === PVP_SUB_PHASE_ASSIGN_DAMAGE
          ? `Waiting for ${playerName} to assign PvP damage...`
          : `Waiting for ${playerName} to declare a PvP attack...`
    : null;

  return (
    <div className="waiting-overlay">
      <div className="waiting-overlay__message">
        {isWaitingForOverseer
          ? `Waiting for ${overseerName} to select interactive combat die...`
          : pvpMessage
            ? pvpMessage
            : state.pendingCooperativeAssault
              ? "Waiting for cooperative assault responses..."
              : state.pendingVolkareCoop
                ? state.pendingVolkareCoop.phase === VOLKARE_COOP_PHASE_PROPOSING
                  ? "Waiting for Volkare defense split proposal..."
                  : state.pendingVolkareCoop.phase === VOLKARE_COOP_PHASE_AWAITING_RESPONSES
                    ? "Waiting for Volkare cooperative responses..."
                    : `Waiting for ${playerName}'s Volkare cooperative battle...`
                : state.cooperativeAssault
                  ? `Waiting for ${playerName}'s cooperative city assault...`
                  : `Waiting for ${playerName}'s turn...`}
      </div>
    </div>
  );
});
