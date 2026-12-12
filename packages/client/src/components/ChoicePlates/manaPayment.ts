/**
 * Which mana pays, when the rules leave it open. The engine lists every token,
 * die and crystal that would do, so two dice of one color make two answers
 * that read the same and are the same.
 */

export const PAYMENT_TEXT = /^Spend .*\b(?:die|token|crystal)\b/i;

const PAYMENT_QUESTION = "Pay with";

export interface AnswerOption {
  readonly id: string;
  readonly text: string;
}

function isPayment(options: readonly AnswerOption[]): boolean {
  return options.length > 0 && options.every(({ text }) => PAYMENT_TEXT.test(text));
}

/** The question in fewer words than the engine's, when it is about paying. */
export function getChoiceQuestion(label: string, options: readonly AnswerOption[]): string {
  return isPayment(options) ? PAYMENT_QUESTION : label;
}

/** Leaves out payments that read the same. Any other answers may only look alike, so they stay. */
export function getDistinctAnswers<Option extends AnswerOption>(options: readonly Option[]): readonly Option[] {
  if (!isPayment(options)) return options;
  return options.filter(({ text }, index) => options.findIndex((other) => other.text === text) === index);
}

/** The one way to pay, when there is nothing to choose between. */
export function getOnlyPayment<Option extends AnswerOption>(options: readonly Option[]): Option | null {
  const distinct = getDistinctAnswers(options);
  return isPayment(options) && distinct.length === 1 ? distinct[0] ?? null : null;
}
