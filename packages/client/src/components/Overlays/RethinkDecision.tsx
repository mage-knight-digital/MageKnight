import type { PickerButton } from "../PiecePicker";
import { HandSubsetPicker } from "./HandSubsetPicker";
import { PENDING_KIND_RETHINK } from "./tacticDecision";

/** The Rethink tactic: swap up to three cards of your opening hand. */
export function RethinkDecision({ returnAction }: { readonly returnAction?: PickerButton } = {}) {
  return (
    <HandSubsetPicker
      pendingKind={PENDING_KIND_RETHINK}
      question="Rethink your hand"
      note="Shuffle up to three cards back into your deck and draw as many."
      extraAction={returnAction}
    />
  );
}
