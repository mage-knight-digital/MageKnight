/**
 * TableQuestion - stops play while the rules wait for an answer.
 *
 * Holds one question: ChoicePlates for words, PiecePicker for cards, units and
 * skills. The table stays in view behind it, but out of reach.
 */

import type { ReactNode } from "react";
import { useRegisterOverlay } from "../../contexts/OverlayContext";
import { useHeldKeyboard } from "../../hooks/useHeldKeyboard";
import "./TableQuestion.css";

interface TableQuestionProps {
  readonly children: ReactNode;
  readonly testId?: string;
  /** The engine's name for the step, when one question has several. */
  readonly phase?: string;
  /** Darkens the table so that a spread of cards stands out from it. */
  readonly isSpread?: boolean;
}

export function TableQuestion({ children, testId, phase, isSpread = false }: TableQuestionProps) {
  useRegisterOverlay(true);
  const heldKeyboard = useHeldKeyboard();
  return (
    <div
      {...heldKeyboard}
      className={`table-question wt-scrim-in ${isSpread ? "table-question--spread" : ""}`}
      data-testid={testId}
      data-phase={phase}
    >
      {children}
    </div>
  );
}
