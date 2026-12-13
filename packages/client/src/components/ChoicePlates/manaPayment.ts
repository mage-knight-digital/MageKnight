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

function isPayment(options: readonly AnswerOption[]): boolean {
  return options.length > 0 && options.every(({ text }) => parseManaPaymentText(text) !== null);
}

/** The question in fewer words than the engine's, when it is about paying. */
export function getChoiceQuestion(label: string, options: readonly AnswerOption[]): string {
  return isPayment(options) ? PAYMENT_QUESTION : label;
}

/** The single payment option, only when the engine offers exactly one legal payment. */
export function getOnlyPayment<Option extends AnswerOption>(options: readonly Option[]): Option | null {
  return isPayment(options) && options.length === 1 ? options[0] ?? null : null;
}
