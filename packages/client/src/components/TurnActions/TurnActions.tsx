import { useEffect, useState, useRef, useMemo } from "react";
import {
  TACTIC_LONG_NIGHT,
  TACTIC_MIDNIGHT_MEDITATION,
  TACTIC_THE_RIGHT_MOMENT,
} from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { useIsMyTurn } from "../../hooks/useIsMyTurn";
import {
  useGameIntro,
  UI_REVEAL_TIMING,
} from "../../contexts/GameIntroContext";
import {
  extractSiteActions,
  extractTurnOptions,
  type TurnOptions,
} from "../../rust/legalActionUtils";
import type { LegalAction } from "../../rust/types";
import "./TurnActions.css";

export interface TurnActionsProps {
  /** Callback to open the healing allocation overlay */
  onOpenHealing?: () => void;
}

export interface TurnSealState {
  readonly action?: LegalAction;
  readonly label: "Forfeit" | "End Turn";
  readonly title: string;
  readonly disabled: boolean;
}

/**
 * Derive the primary turn-ending seal button state from legal actions.
 * Routes forced ForfeitTurn when present and otherwise EndTurn.
 */
export function resolveTurnSealState(
  turnOptions: TurnOptions,
  isMyTurn: boolean,
  hasTactic: boolean
): TurnSealState {
  const isForfeit = turnOptions.canForfeitTurn && turnOptions.forfeitTurnAction != null;
  const action = isForfeit ? turnOptions.forfeitTurnAction : turnOptions.endTurnAction;
  return {
    action,
    label: isForfeit ? "Forfeit" : "End Turn",
    title: isForfeit ? "Forfeit your turn" : "End your turn",
    disabled: !isMyTurn || !hasTactic || action == null,
  };
}

export interface TurnSealButtonProps {
  readonly sealState: TurnSealState;
  readonly epoch: number;
  readonly className?: string;
  readonly onDispatch: (action: LegalAction, actionEpoch: number) => void;
}

export function TurnSealButton({
  sealState,
  epoch,
  className = "end-turn-seal",
  onDispatch,
}: TurnSealButtonProps) {
  return (
    <button
      className={className}
      onClick={() => {
        if (!sealState.disabled && sealState.action) {
          onDispatch(sealState.action, epoch);
        }
      }}
      disabled={sealState.disabled}
      type="button"
      data-testid="end-turn-btn"
      title={sealState.title}
    >
      <span className="end-turn-seal__icon">⚔</span>
      <span className="end-turn-seal__text">{sealState.label}</span>
    </button>
  );
}

export function TurnActions({ onOpenHealing }: TurnActionsProps = {}) {
  const { state, sendAction, legalActions, epoch } = useGame();
  const player = useMyPlayer();
  const { isIntroComplete } = useGameIntro();

  const isMyTurn = useIsMyTurn();
  // Must check player exists AND has a tactic (not null/undefined)
  const hasTactic = player != null && player.selectedTactic != null;

  // Derive turn options from legalActions
  const turnOptions: TurnOptions = useMemo(
    () => extractTurnOptions(legalActions),
    [legalActions]
  );
  const siteActions = useMemo(
    () => extractSiteActions(legalActions),
    [legalActions]
  );
  const canOpenHealing =
    Boolean(onOpenHealing) &&
    isMyTurn &&
    (siteActions.canHealAtSite || siteActions.spendHealingUnitActions.length > 0);

  // End turn seal should only appear after a tactic is selected
  // - "hidden": No tactic selected yet, or intro is running
  // - "revealing": Tactic just selected, animating in
  // - "visible": Fully visible
  // If intro is already complete and tactic selected (replay mode), start visible
  const skipIntroAnim = isIntroComplete && hasTactic;
  const [sealAnimState, setSealAnimState] = useState<
    "hidden" | "revealing" | "visible"
  >(skipIntroAnim ? "visible" : "hidden");

  // Track if we've already animated in (to avoid re-animating)
  const hasAnimatedRef = useRef(skipIntroAnim);

  // Reveal with animation when tactic is selected (after intro)
  useEffect(() => {
    // Don't animate if intro is still running
    if (!isIntroComplete) return;
    // Don't animate if no tactic selected
    if (!hasTactic) return;
    // Don't re-animate if we've already shown it
    if (hasAnimatedRef.current) return;

    hasAnimatedRef.current = true;

    // Animate in
    setSealAnimState("revealing");

    const visibleTimer = setTimeout(() => {
      setSealAnimState("visible");
    }, UI_REVEAL_TIMING.endTurnSeal.duration);

    return () => clearTimeout(visibleTimer);
  }, [hasTactic, isIntroComplete]);

  // If tactic is already selected on mount (e.g., hot reload), show immediately
  useEffect(() => {
    if (hasTactic && isIntroComplete && !hasAnimatedRef.current) {
      hasAnimatedRef.current = true;
      setSealAnimState("visible");
    }
  }, [hasTactic, isIntroComplete]);

  const canUndo = turnOptions.canUndo;
  const canActivateRightMoment =
    turnOptions.canActivateTactic && player?.selectedTactic === TACTIC_THE_RIGHT_MOMENT;
  const canActivateLongNight =
    turnOptions.canActivateTactic && player?.selectedTactic === TACTIC_LONG_NIGHT;
  const canActivateMidnightMeditation =
    turnOptions.canActivateTactic && player?.selectedTactic === TACTIC_MIDNIGHT_MEDITATION;

  const canDeclareRest = turnOptions.canDeclareRest;
  const canAnnounceEndOfRound = turnOptions.canAnnounceEndOfRound;
  const sealState = resolveTurnSealState(turnOptions, isMyTurn, hasTactic);

  // Ctrl+Z / Cmd+Z keyboard shortcut for undo
  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key === "z") {
        e.preventDefault();
        if (canUndo && isMyTurn && turnOptions.undoAction) {
          sendAction(turnOptions.undoAction, epoch);
        }
      }
    };

    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [canUndo, isMyTurn, sendAction, turnOptions.undoAction, epoch]);

  if (!state || !player) return null;

  const handleUndo = () => {
    if (turnOptions.undoAction) {
      sendAction(turnOptions.undoAction, epoch);
    }
  };

  const handleActivateTactic = () => {
    if (turnOptions.activateTacticAction) {
      sendAction(turnOptions.activateTacticAction, epoch);
    }
  };

  const handleDeclareRest = () => {
    if (turnOptions.declareRestAction) {
      sendAction(turnOptions.declareRestAction, epoch);
    }
  };

  const handleAnnounceEndOfRound = () => {
    if (turnOptions.announceEndOfRoundAction) {
      sendAction(turnOptions.announceEndOfRoundAction, epoch);
    }
  };

  // Build seal class names based on intro animation state
  const sealClassNames = [
    "end-turn-seal",
    sealAnimState === "revealing" && "end-turn-seal--intro-reveal",
  ]
    .filter(Boolean)
    .join(" ");

  // Don't render the seal at all until we're ready to show it
  const showSeal = sealAnimState !== "hidden";

  return (
    <>
      {/* End Turn / Forfeit - fixed bottom left, styled like a seal/sigil */}
      {/* Only render after tactic is selected */}
      {showSeal && (
        <TurnSealButton
          sealState={sealState}
          epoch={epoch}
          className={sealClassNames}
          onDispatch={sendAction}
        />
      )}

      {/* Other actions - right side - only show after tactic selected */}
      {showSeal && (
        <div className="turn-actions">
          {/* Tactic buttons */}
          {canActivateRightMoment && (
            <button
              className="turn-actions__btn turn-actions__btn--tactic"
              onClick={handleActivateTactic}
              type="button"
              title="Take another turn after this one"
            >
              Right Moment
            </button>
          )}
          {canActivateLongNight && (
            <button
              className="turn-actions__btn turn-actions__btn--tactic-dark"
              onClick={handleActivateTactic}
              type="button"
              title="Shuffle discard, put 3 cards back in deck"
            >
              Long Night
            </button>
          )}
          {canActivateMidnightMeditation && (
            <button
              className="turn-actions__btn turn-actions__btn--tactic-dark"
              onClick={handleActivateTactic}
              type="button"
              title="Shuffle hand cards into deck, draw same amount"
            >
              Meditation
            </button>
          )}

          {/* Healing button (site healing or accumulated healing points for units) */}
          {canOpenHealing && (
            <button
              className="turn-actions__btn turn-actions__btn--heal"
              onClick={onOpenHealing}
              type="button"
              title="Allocate healing points to hero wounds or wounded units"
              data-testid="open-healing-btn"
            >
              {siteActions.canHealAtSite
                ? "Heal..."
                : `Heal Unit (${player.healingPoints} HP)`}
            </button>
          )}

          {/* Rest button */}
          {canDeclareRest && (
            <button
              className="turn-actions__btn turn-actions__btn--rest"
              onClick={handleDeclareRest}
              type="button"
              title="Declare rest - discard cards to cycle your deck"
            >
              Rest
            </button>
          )}

          {canAnnounceEndOfRound && (
            <button
              className="turn-actions__btn turn-actions__btn--announce"
              onClick={handleAnnounceEndOfRound}
              type="button"
              data-testid="announce-end-of-round-btn"
              title="Announce end of round and pass"
            >
              Announce Round End
            </button>
          )}

          {/* Undo button */}
          <button
            className="turn-actions__btn turn-actions__btn--undo"
            onClick={handleUndo}
            disabled={!isMyTurn || !canUndo}
            type="button"
            title="Undo last action (Ctrl+Z)"
            data-testid="undo-btn"
          >
            ↩
          </button>
        </div>
      )}
    </>
  );
}
