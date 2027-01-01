/**
 * PiecePicker - a question answered by picking cards, units or skills.
 *
 * The pieces are laid out over the table at the largest size that fits. Picking
 * one answers the question, unless there is a confirm button: then pieces are
 * picked one by one and the button settles it.
 */

import type { CSSProperties } from "react";
import { useViewport } from "../../hooks/useViewport";
import { TableGlyph, TABLE_GLYPH_UNDO } from "../TableGlyph";
import { TableQuestion } from "../TableQuestion";
import { Piece } from "./Piece";
import type { PieceKind } from "./pieceFace";
import { getPieceHeight, PIECE_GAP } from "./pieceLayout";
import "./PiecePicker.css";

export interface PieceOption {
  readonly id: string;
  readonly kind: PieceKind;
  readonly artId: string;
  readonly name: string;
  readonly caption?: string;
  readonly detail?: string;
  /** Given for pieces that are gathered before confirming. */
  readonly isPicked?: boolean;
  /** Left out when the piece can't be picked now. */
  readonly onPick?: () => void;
  readonly testId?: string;
  readonly ariaLabel?: string;
  readonly handIndex?: number;
}

export interface PieceGroup {
  readonly id: string;
  readonly heading?: string;
  readonly note?: string;
  readonly pieces: readonly PieceOption[];
}

export interface PickerButton {
  readonly label: string;
  readonly onClick: () => void;
  readonly testId?: string;
}

interface PiecePickerProps {
  readonly question: string;
  readonly note?: string;
  /** Optional heraldic crest emblem displayed above the header banner (e.g. Level-Up rewards). */
  readonly emblemSrc?: string;
  /** Play a crisp 380ms celebratory entrance shimmer on the crest emblem (disabled on reduced-motion). */
  readonly celebrateEmblem?: boolean;
  readonly groups: readonly PieceGroup[];
  /** Settles the question. Gold, as the thing to press next. */
  readonly confirm?: PickerButton;
  /** Leaves without taking anything, where the rules allow it. */
  readonly decline?: PickerButton;
  /** Optional side action reachable without leaving the picker (e.g. healing a Unit while resting). */
  readonly extraAction?: PickerButton;
  readonly undo?: PickerButton;
  readonly testId?: string;
  readonly phase?: string;
}

function Group({ group, height }: { readonly group: PieceGroup; readonly height: number }) {
  return (
    <section className="piece-picker__group">
      {group.heading && <h3 className="piece-picker__heading">{group.heading}</h3>}
      {group.note && <p className="piece-picker__note">{group.note}</p>}
      <ul className="piece-row" style={{ gap: PIECE_GAP }}>
        {group.pieces.map(({ id, ...piece }, index) => (
          <li key={id} style={{ "--deal-order": index } as CSSProperties}>
            <Piece {...piece} height={height} />
          </li>
        ))}
      </ul>
    </section>
  );
}

export function PiecePicker({ question, note, emblemSrc, celebrateEmblem = false, groups, confirm, decline, extraAction, undo, testId, phase }: PiecePickerProps) {
  const viewport = useViewport();
  const height = getPieceHeight(
    viewport,
    groups.flatMap(({ pieces, heading }) =>
      pieces[0] ? [{ kind: pieces[0].kind, count: pieces.length, hasHeading: heading !== undefined }] : [],
    ),
  );

  return (
    <TableQuestion testId={testId} phase={phase} isSpread>
      <div className="piece-picker wt-modal-in" role="dialog" aria-modal="true" aria-label={question}>
        {emblemSrc && (
          <img
            className={
              celebrateEmblem
                ? "piece-picker__emblem piece-picker__emblem--celebrate"
                : "piece-picker__emblem"
            }
            src={emblemSrc}
            alt=""
            aria-hidden="true"
            data-testid="piece-picker-emblem"
          />
        )}
        <header className="piece-picker__header">
          <h2 className="piece-picker__question">{question}</h2>
          {note && <p className="piece-picker__note">{note}</p>}
        </header>
        {groups.map((group) => (
          <Group key={group.id} group={group} height={height} />
        ))}
        {(confirm ?? decline ?? extraAction ?? undo) && (
          <div className="piece-picker__buttons">
            {undo && (
              <button type="button" className="piece-picker__button" onClick={undo.onClick} data-testid={undo.testId}>
                <TableGlyph name={TABLE_GLYPH_UNDO} />
                {undo.label}
              </button>
            )}
            {extraAction && (
              <button type="button" className="piece-picker__button" onClick={extraAction.onClick} data-testid={extraAction.testId}>
                {extraAction.label}
              </button>
            )}
            {decline && (
              <button type="button" className="piece-picker__button" onClick={decline.onClick} data-testid={decline.testId}>
                {decline.label}
              </button>
            )}
            {confirm && (
              <button
                type="button"
                className="piece-picker__button piece-picker__button--confirm"
                onClick={confirm.onClick}
                data-testid={confirm.testId}
              >
                {confirm.label}
              </button>
            )}
          </div>
        )}
      </div>
    </TableQuestion>
  );
}
