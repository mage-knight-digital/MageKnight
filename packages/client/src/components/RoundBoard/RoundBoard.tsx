import { useState } from "react";
import {
  DAY_NIGHT_MODE_DARKNESS_IS_COMING,
  TIME_OF_DAY_DAY,
  TIME_OF_DAY_NIGHT,
  formatDayNightSequenceSummary,
  formatTimeOfDay,
  formatTimeOfDayGlyph,
} from "@mage-knight/shared";
import { getBoardImageUrl } from "../../assets/assetPaths";
import { UI_REVEAL_TIMING } from "../../contexts/GameIntroContext";
import { useGame } from "../../hooks/useGame";
import { REVEAL_HIDDEN, REVEAL_REVEALING, useIntroReveal } from "../../hooks/useIntroReveal";
import { PlayerListPanel } from "../PlayerList";
import { HotkeyHelp } from "./HotkeyHelp";
import "./RoundBoard.css";

/** The day and night board, in the corner of the table: what time it is and how long is left. */
export function RoundBoard() {
  const { state } = useGame();
  const revealState = useIntroReveal(UI_REVEAL_TIMING.topBar);
  const [isHelpOpen, setIsHelpOpen] = useState(false);

  if (!state || revealState === REVEAL_HIDDEN) return null;

  const isDarknessIsComing = state.dayNightSequence?.mode === DAY_NIGHT_MODE_DARKNESS_IS_COMING;
  const isEternalNight = isDarknessIsComing && Boolean(state.darknessFallen);
  const roundSequence = state.roundSchedule ?? [];
  const sequenceSummary = formatDayNightSequenceSummary(state.dayNightSequence);

  return (
    <>
      <header className={revealState === REVEAL_REVEALING ? "round-board round-board--arriving" : "round-board"}>
        <div className="round-board__plate">
          <div
            className="round-board__sky"
            style={{ backgroundImage: `url("${getBoardImageUrl(state.timeOfDay)}")` }}
          >
            <span className="round-board__time">{formatTimeOfDay(state.timeOfDay)}</span>
            <span className="round-board__round">
              Round {state.round}
              {state.totalRounds ? ` of ${state.totalRounds}` : ""}
            </span>
          </div>
          {isEternalNight ? (
            <div
              className="round-board__darkness-badge"
              title="Darkness has fallen — Night until the end of the game"
            >
              <span aria-hidden="true">{formatTimeOfDayGlyph(TIME_OF_DAY_NIGHT)}</span>{" "}
              Eternal Night
            </div>
          ) : isDarknessIsComing && state.totalRounds > 0 ? (
            <ol
              className="round-board__sequence"
              aria-label={`Day and Night sequence: ${sequenceSummary}`}
              title={`Day / Night: ${sequenceSummary}`}
            >
              {Array.from({ length: state.totalRounds }, (_, index) => {
                const roundNumber = index + 1;
                const isKnownDay = roundNumber <= state.round;
                const isCurrent = roundNumber === state.round;
                const isPast = roundNumber < state.round;
                const pipClassName = [
                  "round-board__pip",
                  isKnownDay ? "is-day" : "is-uncertain",
                  isCurrent ? "is-current" : "",
                  isPast ? "is-past" : "",
                ]
                  .filter(Boolean)
                  .join(" ");
                const label = isKnownDay
                  ? `Round ${roundNumber}: ${formatTimeOfDay(TIME_OF_DAY_DAY)}`
                  : `Round ${roundNumber}: Undetermined`;
                return (
                  <li
                    key={roundNumber}
                    className={pipClassName}
                    aria-current={isCurrent ? "step" : undefined}
                    aria-label={label}
                    title={
                      isKnownDay
                        ? label
                        : "Undetermined — rolls 2 mana dice at end of each Day round"
                    }
                  >
                    {isKnownDay ? formatTimeOfDayGlyph(TIME_OF_DAY_DAY) : "?"}
                  </li>
                );
              })}
            </ol>
          ) : roundSequence.length > 0 ? (
            <ol
              className="round-board__sequence"
              aria-label={`Day and Night sequence: ${sequenceSummary}`}
              title={`Day / Night: ${sequenceSummary}`}
            >
              {roundSequence.map((roundTime, index) => {
                const roundNumber = index + 1;
                const isCurrent = roundNumber === state.round;
                const isPast = roundNumber < state.round;
                const isPipNight = roundTime === TIME_OF_DAY_NIGHT;
                const pipClassName = [
                  "round-board__pip",
                  isPipNight ? "is-night" : "is-day",
                  isCurrent ? "is-current" : "",
                  isPast ? "is-past" : "",
                ]
                  .filter(Boolean)
                  .join(" ");
                const label = `Round ${roundNumber}: ${formatTimeOfDay(roundTime)}`;
                return (
                  <li
                    key={roundNumber}
                    className={pipClassName}
                    aria-current={isCurrent ? "step" : undefined}
                    aria-label={label}
                    title={label}
                  >
                    {formatTimeOfDayGlyph(roundTime)}
                  </li>
                );
              })}
            </ol>
          ) : null}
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
