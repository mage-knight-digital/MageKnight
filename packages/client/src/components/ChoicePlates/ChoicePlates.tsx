/**
 * ChoicePlates - a question the rules ask, answered by picking one plate.
 *
 * Used beside a card that offers a choice, and on its own for choices that
 * come from skills, units and sites. The wording is the engine's, shortened.
 */

import { useEffect, useId, useRef, useState } from "react";
import { ManaPiece } from "../ManaPiece";
import { TableGlyph, TABLE_GLYPH_UNDO } from "../TableGlyph";
import { getChoiceManaVariant, getChoicePicture } from "./choicePicture";
import { getAnswerTexts } from "./answerWords";
import { playSound } from "../../utils/audioManager";
import { observeElementsResize } from "../../utils/observeResize";
import "./ChoicePlates.css";

/** Past this many options the plates stand in two columns. */
const SINGLE_COLUMN_LIMIT = 5;

export interface ChoicePlate {
  readonly id: string;
  readonly text: string;
  /** What it does, in smaller words under the text. */
  readonly detail?: string;
  /** Optional second line beneath detail (e.g., crimson Knockout warning on Hero damage plate). */
  readonly secondaryDetail?: string;
  readonly secondaryDetailTone?: "default" | "danger";
  /** Given for plates that are gathered before confirming. */
  readonly isPicked?: boolean;
  readonly isDisabled?: boolean;
  readonly testId?: string;
}

interface ChoicePlatesProps {
  readonly question: string;
  readonly note?: string;
  /** Optional medallion emblem displayed beside the heading (e.g. crimson wound seal). */
  readonly medallionSrc?: string;
  readonly tone?: "default" | "alert";
  readonly plates: readonly ChoicePlate[];
  readonly onSelect: (id: string) => void;
  /** Takes the last play back. Left out when the engine allows no undo. */
  readonly onUndo?: () => void;
  readonly undoTestId?: string;
  /** Settles a question whose plates are gathered one by one. */
  readonly confirm?: { readonly label: string; readonly onConfirm: () => void; readonly testId?: string };
  /** Puts the question away unanswered, for questions the player opened. */
  readonly onCancel?: () => void;
  readonly cancelLabel?: string;
  readonly cancelTestId?: string;
}

/** Keep "armor N" together on one line without altering plain-text spaces for screen readers or tests. */
function renderNoOrphanArmorText(text: string) {
  const parts = text.split(/(\barmor \d+\b)/gi);
  if (parts.length === 1) return text;
  return parts.map((part, i) =>
    /^armor \d+$/i.test(part) ? (
      <span key={i} className="choice-plates__nowrap">
        {part}
      </span>
    ) : (
      part
    ),
  );
}

function PlatePicture({ text }: { readonly text: string }) {
  const picture = getChoicePicture(text);
  if (!picture) return null;
  return picture.kind === "mana" ? (
    <ManaPiece
      className="choice-plates__picture"
      color={picture.color}
      variant={getChoiceManaVariant(text)}
    />
  ) : (
    <TableGlyph name={picture.name} className="choice-plates__picture" />
  );
}

export function ChoicePlates({
  question,
  note,
  medallionSrc,
  tone = "default",
  plates,
  onSelect,
  onUndo,
  undoTestId,
  confirm,
  onCancel,
  cancelLabel = "Not yet",
  cancelTestId,
}: ChoicePlatesProps) {
  const questionId = useId();
  const listRef = useRef<HTMLDivElement | null>(null);
  const [canScrollDown, setCanScrollDown] = useState(false);
  const isWide = plates.length > SINGLE_COLUMN_LIMIT;
  const answers = getAnswerTexts(plates.map(({ text }) => text));
  const rootClassName = tone === "alert" ? "choice-plates choice-plates--alert" : "choice-plates";

  useEffect(() => {
    const el = listRef.current;
    if (!el) return;
    const sync = () => {
      const hasMore = el.scrollHeight - el.clientHeight - el.scrollTop > 4;
      setCanScrollDown((prev) => (prev === hasMore ? prev : hasMore));
    };
    sync();
    el.addEventListener("scroll", sync, { passive: true });
    const stopObserving = observeElementsResize([el], sync);
    return () => {
      el.removeEventListener("scroll", sync);
      stopObserving();
    };
  }, [plates.length, question]);

  return (
    <div className={rootClassName} role="group" aria-labelledby={questionId}>
      {medallionSrc ? (
        <div className="choice-plates__header">
          <img
            className="choice-plates__medallion"
            src={medallionSrc}
            alt=""
            aria-hidden="true"
          />
          <h2 className="choice-plates__question" id={questionId}>{question}</h2>
        </div>
      ) : (
        <h2 className="choice-plates__question" id={questionId}>{question}</h2>
      )}
      {note && <p className="choice-plates__note">{note}</p>}
      <div
        ref={listRef}
        className={`choice-plates__list ${isWide ? "choice-plates__list--wide" : ""}`}
        data-can-scroll-down={canScrollDown ? "true" : undefined}
      >
        {plates.map((plate, index) => (
          <button
            key={plate.id}
            type="button"
            className="choice-plates__plate"
            onClick={() => {
              playSound("uiClick");
              onSelect(plate.id);
            }}
            disabled={plate.isDisabled}
            aria-pressed={plate.isPicked}
            data-testid={plate.testId}
          >
            <PlatePicture text={plate.text} />
            <span className="choice-plates__plate-text">
              <span>{renderNoOrphanArmorText(answers[index] ?? plate.text)}</span>
              {plate.detail && <small className="choice-plates__detail">{plate.detail}</small>}
              {plate.secondaryDetail && (
                <small
                  className={
                    plate.secondaryDetailTone === "danger"
                      ? "choice-plates__detail choice-plates__detail--danger"
                      : "choice-plates__detail"
                  }
                >
                  {plate.secondaryDetail}
                </small>
              )}
            </span>
          </button>
        ))}
      </div>
      {confirm && (
        <button
          type="button"
          className="choice-plates__plate choice-plates__plate--confirm"
          onClick={() => {
            playSound("uiClick");
            confirm.onConfirm();
          }}
          data-testid={confirm.testId}
        >
          {confirm.label}
        </button>
      )}
      {onUndo && (
        <button
          type="button"
          className="choice-plates__undo"
          onClick={() => {
            playSound("uiUndo");
            onUndo();
          }}
          data-testid={undoTestId}
        >
          <TableGlyph name={TABLE_GLYPH_UNDO} />
          Undo
        </button>
      )}
      {onCancel && (
        <button
          type="button"
          className="choice-plates__undo"
          onClick={() => {
            playSound("uiClick");
            onCancel();
          }}
          data-testid={cancelTestId}
        >
          {cancelLabel}
        </button>
      )}
    </div>
  );
}
