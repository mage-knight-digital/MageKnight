import { useGame } from "../../hooks/useGame";
import { useIsMyTurn } from "../../hooks/useIsMyTurn";
import { useMyPlayer } from "../../hooks/useMyPlayer";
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

  // Don't show overlay if it's my turn, if I own an active pending choice, if no state is loaded, or if the game ended
  const hasOwnPending = myPlayer?.pending != null && legalActions.length > 0;
  if (isMyTurn || hasOwnPending || !state || state.gameEnded) return null;

  // Find current player's hero name
  const currentPlayer = state.players.find(
    (p) => p.id === state.currentPlayerId
  );
  const playerName = currentPlayer?.hero ?? "another player";

  return (
    <div className="waiting-overlay">
      <div className="waiting-overlay__message">
        Waiting for {playerName}&apos;s turn...
      </div>
    </div>
  );
}
