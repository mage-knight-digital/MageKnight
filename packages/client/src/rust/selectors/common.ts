import { actionType, type LegalAction } from "../types";

/** Check if any action of the given type exists in the list. */
export function hasAction(actions: readonly LegalAction[], type: string): boolean {
  return actions.some((a) => actionType(a) === type);
}

/** Find the first action of the given type. */
export function findAction(actions: readonly LegalAction[], type: string): LegalAction | undefined {
  return actions.find((a) => actionType(a) === type);
}
