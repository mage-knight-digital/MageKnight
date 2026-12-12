import { useState } from "react";
import { TIME_OF_DAY_NIGHT } from "@mage-knight/shared";
import { assetUrl } from "../../assets/assetPaths";
import { UI_REVEAL_TIMING } from "../../contexts/GameIntroContext";
import { useGame } from "../../hooks/useGame";
import { REVEAL_HIDDEN, REVEAL_REVEALING, useIntroReveal } from "../../hooks/useIntroReveal";
import { PlayerListPanel } from "../PlayerList";
import { HotkeyHelp } from "./HotkeyHelp";
import "./RoundBoard.css";

const DAY_BOARD_URL = assetUrl("heroes/day_board.png");
const NIGHT_BOARD_URL = assetUrl("heroes/night_board.png");

/** The day and night board, in the corner of the table: what time it is and how long is left. */
export function RoundBoard() {
  const { state } = useGame();
  const revealState = useIntroReveal(UI_REVEAL_TIMING.topBar);
  const [isHelpOpen, setIsHelpOpen] = useState(false);

  if (!state || revealState === REVEAL_HIDDEN) return null;

  const isNight = state.timeOfDay === TIME_OF_DAY_NIGHT;

  return (
    <>
      <header className={revealState === REVEAL_REVEALING ? "round-board round-board--arriving" : "round-board"}>
        <div
          className="round-board__sky"
          style={{ backgroundImage: `url("${isNight ? NIGHT_BOARD_URL : DAY_BOARD_URL}")` }}
        >
          <span className="round-board__time">{isNight ? "Night" : "Day"}</span>
          <span className="round-board__round">
            Round {state.round}
            {state.totalRounds ? ` of ${state.totalRounds}` : ""}
          </span>
        </div>
        <button className="round-board__help" type="button" onClick={() => setIsHelpOpen(true)}>
          Keys
        </button>
        <PlayerListPanel />
      </header>
      {/* Outside the board, so it lies over the other plates. */}
      <HotkeyHelp isOpen={isHelpOpen} onClose={() => setIsHelpOpen(false)} />
    </>
  );
}
