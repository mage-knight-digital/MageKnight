/** The engine's answers in fewer and plainer words. */

import { parseManaPaymentText } from "@mage-knight/shared";

const HEALING_TEXT = /^Healing (\d+)$/;
const DRAW_TEXT = /^Draw (\d+)$/;
/** Stands between an answer and what follows from it. */
const OUTCOME_SEPARATOR = " → ";

function toPlainWords(text: string): string {
  const paid = parseManaPaymentText(text);
  if (paid) {
    const payment = paid.toLowerCase();
    return payment.charAt(0).toUpperCase() + payment.slice(1);
  }
  const healing = HEALING_TEXT.exec(text)?.[1];
  if (healing) return `Heal ${healing}`;
  const draw = DRAW_TEXT.exec(text)?.[1];
  if (draw) return draw === "1" ? "Draw a card" : `Draw ${draw} cards`;
  return text.replaceAll(OUTCOME_SEPARATOR, ": ").replaceAll(" OR ", " or ");
}

/** Says what follows from an answer only where that tells the answers apart. */
export function getAnswerTexts(texts: readonly string[]): string[] {
  const outcomes = new Set(texts.map((text) => text.split(OUTCOME_SEPARATOR).slice(1).join(OUTCOME_SEPARATOR)));
  const isSameOutcome = texts.length > 1 && outcomes.size === 1;
  return texts.map((text) => toPlainWords(isSameOutcome ? text.split(OUTCOME_SEPARATOR)[0] ?? text : text));
}
