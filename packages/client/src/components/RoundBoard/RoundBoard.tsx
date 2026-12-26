import { useEffect, useId, useState } from "react";
import {
  DAY_NIGHT_MODE_DARKNESS_IS_COMING,
  MANA_GOLD,
  TIME_OF_DAY_DAY,
  TIME_OF_DAY_NIGHT,
  formatDayNightSequenceSummary,
  formatTimeOfDay,
  formatTimeOfDayGlyph,
} from "@mage-knight/shared";
import { getBoardImageUrl } from "../../assets/assetPaths";
import { UI_REVEAL_TIMING } from "../../contexts/GameIntroContext";
import { useRegisterOverlay } from "../../contexts/OverlayContext";
import { useGame } from "../../hooks/useGame";
import { useHeldKeyboard } from "../../hooks/useHeldKeyboard";
import { REVEAL_HIDDEN, REVEAL_REVEALING, useIntroReveal } from "../../hooks/useIntroReveal";
import { PlayerListPanel } from "../PlayerList";
import { HotkeyHelp } from "./HotkeyHelp";
import "./RoundBoard.css";

interface ConcedeConfirmDialogProps {
  readonly onCancel: () => void;
  readonly onConfirm: () => void;
}

function ConcedeConfirmDialog({ onCancel, onConfirm }: ConcedeConfirmDialogProps) {
  const titleId = useId();
  const descId = useId();
  useRegisterOverlay(true);
  const heldKeyboard = useHeldKeyboard();

  useEffect(() => {
    const handleModalKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        onCancel();
        return;
      }
      if (e.key !== "Tab") {
        e.stopPropagation();
      }
    };
    const handleWindowKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        onCancel();
      }
    };
    const modal = heldKeyboard.ref.current;
    modal?.addEventListener("keydown", handleModalKeyDown);
    window.addEventListener("keydown", handleWindowKeyDown);
    return () => {
      modal?.removeEventListener("keydown", handleModalKeyDown);
      window.removeEventListener("keydown", handleWindowKeyDown);
    };
  }, [onCancel, heldKeyboard.ref]);

  return (
    <div className="concede-dialog__overlay" onClick={onCancel}>
      <div
        {...heldKeyboard}
        className="concede-dialog__modal"
        data-testid="concede-confirm-dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        aria-describedby={descId}
        tabIndex={-1}
        onClick={(e) => e.stopPropagation()}
      >
        <h2 id={titleId} className="concede-dialog__title">
          Concede Match?
        </h2>
        <p id={descId} className="concede-dialog__body">
          This ends the game immediately and awards victory to your opponent.
        </p>
        <div className="concede-dialog__actions">
          <button
            type="button"
            className="concede-dialog__btn concede-dialog__btn--cancel"
            data-testid="concede-cancel-btn"
            onClick={onCancel}
          >
            Cancel
          </button>
          <button
            type="button"
            className="concede-dialog__btn concede-dialog__btn--confirm"
            data-testid="concede-confirm-btn"
            onClick={onConfirm}
          >
            Concede
          </button>
        </div>
      </div>
    </div>
  );
}

interface RoundPip {
  readonly roundNumber: number;
  readonly glyph: string;
  readonly label: string;
  readonly title: string;
  readonly modifierClass: "is-day" | "is-night" | "is-uncertain";
}

/** The day and night board, in the corner of the table: what time it is and how long is left. */
export function RoundBoard() {
  const { state, concedeGame } = useGame();
  const revealState = useIntroReveal(UI_REVEAL_TIMING.topBar);
  const [isHelpOpen, setIsHelpOpen] = useState(false);
  const [isConcedeOpen, setIsConcedeOpen] = useState(false);

  const canOfferConcede =
    state !== null &&
    state.concedeAllowed === true &&
    !state.gameEnded &&
    Boolean(concedeGame);

  if (!canOfferConcede && isConcedeOpen) {
    setIsConcedeOpen(false);
  }

  if (!state || revealState === REVEAL_HIDDEN) return null;

  const handleConfirmConcede = () => {
    setIsConcedeOpen(false);
    if (state.concedeAllowed === true && !state.gameEnded && concedeGame) {
      concedeGame();
    }
  };

  const isDarknessIsComing = state.dayNightSequence?.mode === DAY_NIGHT_MODE_DARKNESS_IS_COMING;
  const isEternalNight = isDarknessIsComing && Boolean(state.darknessFallen);
  const roundSequence = state.roundSchedule ?? [];
  const sequenceSummary = formatDayNightSequenceSummary(state.dayNightSequence);

  const pips: readonly RoundPip[] = isEternalNight
    ? []
    : isDarknessIsComing && state.totalRounds > 0
      ? Array.from({ length: state.totalRounds }, (_, index) => {
          const roundNumber = index + 1;
          const isKnownDay = roundNumber <= state.round;
          const label = isKnownDay
            ? `Round ${roundNumber}: ${formatTimeOfDay(TIME_OF_DAY_DAY)}`
            : `Round ${roundNumber}: Undetermined`;
          return {
            roundNumber,
            glyph: isKnownDay ? formatTimeOfDayGlyph(TIME_OF_DAY_DAY) : "?",
            label,
            title: isKnownDay
              ? label
              : "Undetermined — rolls 2 mana dice at end of each Day round",
            modifierClass: isKnownDay ? "is-day" : "is-uncertain",
          };
        })
      : roundSequence.map((roundTime, index) => {
          const roundNumber = index + 1;
          const label = `Round ${roundNumber}: ${formatTimeOfDay(roundTime)}`;
          return {
            roundNumber,
            glyph: formatTimeOfDayGlyph(roundTime),
            label,
            title: label,
            modifierClass: roundTime === TIME_OF_DAY_NIGHT ? "is-night" : "is-day",
          };
        });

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
          ) : pips.length > 0 ? (
            <ol
              className="round-board__sequence"
              aria-label={`Day and Night sequence: ${sequenceSummary}`}
              title={`Day / Night: ${sequenceSummary}`}
            >
              {pips.map(({ roundNumber, glyph, label, title, modifierClass }) => {
                const isCurrent = roundNumber === state.round;
                const isPast = roundNumber < state.round;
                const pipClassName = [
                  "round-board__pip",
                  modifierClass,
                  isCurrent ? "is-current" : "",
                  isPast ? "is-past" : "",
                ]
                  .filter(Boolean)
                  .join(" ");
                return (
                  <li
                    key={roundNumber}
                    className={pipClassName}
                    aria-current={isCurrent ? "step" : undefined}
                    aria-label={label}
                    title={title}
                  >
                    {glyph}
                  </li>
                );
              })}
            </ol>
          ) : null}
          {state.magicalSeals && state.magicalSeals.length > 0 && (() => {
            const lowestSeal = state.magicalSeals[0];
            if (!lowestSeal) return null;
            const cap = Math.max(0, lowestSeal.threshold - 1);
            const lowestSealCostLabel =
              lowestSeal.color === MANA_GOLD ? "any legal mana color" : `${lowestSeal.color} mana`;
            return (
              <div
                className="round-board__seals"
                data-testid="magical-seals-strip"
                aria-label={`Magical Seals — Fame capped at ${cap} until Row ${lowestSeal.row} ${lowestSeal.color} seal is broken`}
                title={`Fame capped at ${cap} until Row ${lowestSeal.row} (${lowestSealCostLabel}) seal is removed`}
              >
                <span className="round-board__seals-label">Seals · cap {cap}</span>
                <ol className="round-board__seals-list" aria-label="Remaining Magical Seals">
                  {state.magicalSeals.map((seal, index) => (
                    <li
                      key={seal.row}
                      className={`round-board__seal round-board__seal--${seal.color}${index === 0 ? " is-blocking" : ""}`}
                      data-testid={`magical-seal-${seal.row}`}
                      title={
                        index === 0
                          ? `Row ${seal.row} (Fame ${seal.threshold}+): blocked — pay 1 ${lowestSealCostLabel} to remove`
                          : `Row ${seal.row} (Fame ${seal.threshold}+): ${seal.color} seal`
                      }
                    >
                      <span className="round-board__seal-dot" aria-hidden="true" />
                      {seal.row}
                    </li>
                  ))}
                </ol>
              </div>
            );
          })()}
        </div>
        <button className="round-board__help" type="button" onClick={() => setIsHelpOpen(true)}>
          Keys
        </button>
        {canOfferConcede && (
          <button
            className="round-board__help round-board__concede"
            type="button"
            data-testid="topbar-concede-btn"
            onClick={() => setIsConcedeOpen(true)}
          >
            Concede
          </button>
        )}
        <PlayerListPanel />
      </header>
      {/* Outside the board, so it lies over the other plates. */}
      <HotkeyHelp isOpen={isHelpOpen} onClose={() => setIsHelpOpen(false)} />
      {isConcedeOpen && canOfferConcede && (
        <ConcedeConfirmDialog
          onCancel={() => setIsConcedeOpen(false)}
          onConfirm={handleConfirmConcede}
        />
      )}
    </>
  );
}
