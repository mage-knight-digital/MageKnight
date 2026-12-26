import { useGame } from "../../hooks/useGame";
import { useIsMyTurn } from "../../hooks/useIsMyTurn";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import {
  isCooperativeAssaultResponder,
  isVolkareCoopActiveParticipant,
} from "../../rust/legalActionUtils";
import "./WaitingOverlay.css";

/**
 * Semi-transparent overlay shown when it is not the local player's turn.
 * Displays a waiting message with the current player's name.
 *
 * Uses pointer-events: none to allow viewing the game state without interaction.
 */
export function WaitingOverlay() {
  const { state, legalActions } = useGame();
  const isMyTurn = useIsMyTurn();
  const myPlayer = useMyPlayer();

  // Don't show overlay if it's my turn, if I own an active pending choice
  // or cooperative assault response, if no state is loaded, or if the game ended
  const isCoopResponder =
    isCooperativeAssaultResponder(state, myPlayer?.id, legalActions) ||
    isVolkareCoopActiveParticipant(state, myPlayer?.id, legalActions);
  const hasOwnPending =
    (myPlayer?.pending != null && legalActions.length > 0) || isCoopResponder;
  if (isMyTurn || hasOwnPending || !state || state.gameEnded) return null;

  // Find current player's hero name
  const currentPlayer = state.players.find(
    (p) => p.id === state.currentPlayerId
  );
  const playerName = currentPlayer?.hero ?? "another player";

  return (
    <div className="waiting-overlay">
      <div className="waiting-overlay__message">
        {state.pendingCooperativeAssault
          ? "Waiting for cooperative assault responses..."
          : state.pendingVolkareCoop
            ? state.pendingVolkareCoop.phase === "proposing"
              ? "Waiting for Volkare defense split proposal..."
              : state.pendingVolkareCoop.phase === "awaiting_responses"
                ? "Waiting for Volkare cooperative responses..."
                : `Waiting for ${playerName}'s Volkare cooperative battle...`
            : state.cooperativeAssault
              ? `Waiting for ${playerName}'s cooperative city assault...`
              : `Waiting for ${playerName}'s turn...`}
      </div>
    </div>
  );
}
