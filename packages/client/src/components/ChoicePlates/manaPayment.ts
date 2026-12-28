/**
 * Which mana pays, when the rules leave it open. Distinct legal payment actions
 * are never merged by label alone, since options with matching text can spend
 * different pools (for example a shared Source die vs. a Mana Steal die).
 */

import { parseManaPaymentText } from "@mage-knight/shared";

const PAYMENT_QUESTION = "Pay with";

export interface AnswerOption {
  readonly id: string;
  readonly text: string;
}

export function isManaPaymentChoice(options: readonly AnswerOption[]): boolean {
  return options.length > 0 && options.every(({ text }) => parseManaPaymentText(text) !== null);
}

/** The question in fewer words than the engine's, when it is about paying. */
export function getChoiceQuestion(label: string, options: readonly AnswerOption[]): string {
  return isManaPaymentChoice(options) ? PAYMENT_QUESTION : label;
}

/** The single payment option, only when the engine offers exactly one legal payment. */
export function getOnlyPayment<Option extends AnswerOption>(options: readonly Option[]): Option | null {
  return isManaPaymentChoice(options) && options.length === 1 ? options[0] ?? null : null;
}

/**
 * Resolve a single-option choice automatically without interrupting the player with a
 * 1-button ChoicePlate modal:
 * - Single mana payments still wait when Undo is available so the player can confirm or back out.
 * - Single non-payment card/effect outcomes (e.g., Determination basic "Block 2" in Block phase)
 *   execute directly while TurnPlate's Undo remains available.
 */
export function getAutoResolvableSingleChoice<Option extends AnswerOption>(
  options: readonly Option[],
  canUndo: boolean,
): Option | null {
  if (options.length !== 1) return null;
  if (isManaPaymentChoice(options)) {
    return canUndo ? null : (options[0] ?? null);
  }
  return options[0] ?? null;
}
