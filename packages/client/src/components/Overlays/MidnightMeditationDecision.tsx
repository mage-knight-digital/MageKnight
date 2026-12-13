import { HandSubsetPicker } from "./HandSubsetPicker";

const PENDING_KIND_MIDNIGHT_MEDITATION = "midnight_meditation";

/** The Midnight Meditation tactic: swap up to five cards before your turn. */
export function MidnightMeditationDecision() {
  return (
    <HandSubsetPicker
      pendingKind={PENDING_KIND_MIDNIGHT_MEDITATION}
      question="Midnight Meditation"
      note="Shuffle up to five cards back into your deck and draw as many."
    />
  );
}
