import { HandSubsetPicker } from "./HandSubsetPicker";

const PENDING_KIND_RETHINK = "rethink";

/** The Rethink tactic: swap up to three cards of your opening hand. */
export function RethinkDecision() {
  return (
    <HandSubsetPicker
      pendingKind={PENDING_KIND_RETHINK}
      question="Rethink your hand"
      note="Shuffle up to three cards back into your deck and draw as many."
    />
  );
}
