import { actionData, isAction, type LegalAction } from "../../rust/types";

export const PENDING_KIND_TACTIC_DECISION = "tactic_decision" as const;
export const PENDING_KIND_RETHINK = "rethink" as const;
export const DECISION_MANA_STEAL = "mana_steal" as const;
export const DECISION_PREPARATION = "preparation" as const;
const ACTION_RESOLVE_TACTIC_DECISION = "ResolveTacticDecision";

/** The payload of a tactic decision, or null for any other action. */
export function getTacticDecisionData(action: LegalAction): Record<string, unknown> | null {
  if (!isAction(action, ACTION_RESOLVE_TACTIC_DECISION)) return null;
  return (actionData(action)?.["data"] as Record<string, unknown> | undefined) ?? null;
}

export function findTacticDecision(legalActions: readonly LegalAction[], type: string): LegalAction | undefined {
  return legalActions.find((action) => getTacticDecisionData(action)?.["type"] === type);
}
