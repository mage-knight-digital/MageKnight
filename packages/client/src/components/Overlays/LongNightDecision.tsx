import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import {
  actionData,
  TACTIC_DECISION_DATA_LONG_NIGHT_ACTIVATE,
  TACTIC_DECISION_DATA_LONG_NIGHT_SKIP,
} from "../../rust/types";

const PENDING_KIND_TACTIC_DECISION = "tactic_decision" as const;
const LONG_NIGHT_DECK_REFILL_COUNT = 3;

export function LongNightDecision() {
  const { sendAction, legalActions } = useGame();
  const player = useMyPlayer();

  if (!player || player.pending?.kind !== PENDING_KIND_TACTIC_DECISION) {
    return null;
  }

  const tacticActions = legalActions.filter(
    (a) => typeof a !== "string" && "ResolveTacticDecision" in a
  );
  const activateAction = tacticActions.find((a) => {
    const data = actionData(a)?.["data"] as Record<string, unknown> | undefined;
    return data?.["type"] === TACTIC_DECISION_DATA_LONG_NIGHT_ACTIVATE;
  });
  const skipAction = tacticActions.find((a) => {
    const data = actionData(a)?.["data"] as Record<string, unknown> | undefined;
    return data?.["type"] === TACTIC_DECISION_DATA_LONG_NIGHT_SKIP;
  });

  if (!activateAction && !skipAction) {
    return null;
  }

  const handCount = Array.isArray(player.hand) ? player.hand.length : player.hand;
  const drawLimitStr = player.pending?.options?.[0];
  const drawLimit = drawLimitStr
    ? parseInt(drawLimitStr, 10) || player.handLimit
    : player.handLimit;
  const refillCount = Math.min(LONG_NIGHT_DECK_REFILL_COUNT, player.discardCount);

  const handleActivate = () => {
    if (activateAction) sendAction(activateAction);
  };

  const handleSkip = () => {
    if (skipAction) sendAction(skipAction);
  };

  return (
    <div className="overlay">
      <div className="overlay__content choice-selection">
        <h2 className="choice-selection__title">Long Night</h2>
        <p style={{ color: "#999", marginBottom: "1rem", textAlign: "center" }}>
          Your Deed deck emptied while drawing up to your hand limit ({handCount} / {drawLimit}).
          Activate Long Night to shuffle your discard pile, put {refillCount} card{refillCount === 1 ? "" : "s"} into your deck, and continue drawing?
        </p>

        <div style={{ display: "flex", gap: "1rem", justifyContent: "center" }}>
          {activateAction && (
            <button
              type="button"
              onClick={handleActivate}
              style={{
                padding: "1rem 2rem",
                borderRadius: "6px",
                background: "#27ae60",
                color: "#fff",
                border: "none",
                cursor: "pointer",
                fontSize: "1rem",
                fontWeight: 600,
              }}
              title="Flip Long Night, shuffle discard pile, put up to 3 cards in deck, and keep drawing"
            >
              Activate Long Night
              <div style={{ fontSize: "0.7rem", fontWeight: 400, marginTop: "0.25rem" }}>
                Add {refillCount} card{refillCount === 1 ? "" : "s"} to deck &amp; keep drawing
              </div>
            </button>
          )}

          {skipAction && (
            <button
              type="button"
              onClick={handleSkip}
              style={{
                padding: "1rem 2rem",
                borderRadius: "6px",
                background: "#2c3e50",
                color: "#fff",
                border: "none",
                cursor: "pointer",
                fontSize: "1rem",
                fontWeight: 600,
              }}
              title="Keep Long Night unflipped and stop drawing"
            >
              Skip
              <div style={{ fontSize: "0.7rem", fontWeight: 400, marginTop: "0.25rem" }}>
                Stop drawing ({handCount} card{handCount === 1 ? "" : "s"} in hand)
              </div>
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
