import { useGame } from "../../hooks/useGame";
import { useIsMyTurn } from "../../hooks/useIsMyTurn";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { isCooperativeAssaultResponder } from "../../rust/legalActionUtils";
import type { RustClientGameState } from "../../rust/types";
import "./WaitingOverlay.css";

/**
 * Semi-transparent overlay shown when it is not the local player's turn.
 * Displays a waiting message with the current player's name.
 *
 * Uses pointer-events: none to allow viewing the game state without interaction.
 */
export function WaitingOverlay() {
  const game = useGame();
  const { legalActions } = game;
  const state: RustClientGameState | null = game.state;
  const isMyTurn = useIsMyTurn();
  const myPlayer = useMyPlayer();

  // Don't show overlay if it's my turn, if I own an active pending choice
  // or cooperative assault response, or if no state is loaded
  const isCoopResponder = isCooperativeAssaultResponder(
    state,
    myPlayer?.id,
    legalActions,
  );
  const hasOwnPending =
    (myPlayer?.pending != null && legalActions.length > 0) || isCoopResponder;
  if (isMyTurn || hasOwnPending || !state) return null;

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
          : `Waiting for ${playerName}'s turn...`}
      </div>
    </div>
  );
}
