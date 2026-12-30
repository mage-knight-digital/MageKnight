/**
 * ManaSourceOverlay - the shared mana dice, in the corner of the table.
 *
 * The dice only show what the Source holds. One is used up by powering a card,
 * so there is nothing to press here. They tumble when they are rerolled, and
 * land one by one when the game opens.
 */

import { memo, useState, useEffect, useRef } from "react";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import {
  useGameIntro,
  UI_REVEAL_TIMING,
} from "../../contexts/GameIntroContext";
import { useAnimationDispatcher } from "../../contexts/AnimationDispatcherContext";
import { MANA_BLACK, MANA_GOLD, TIME_OF_DAY_NIGHT, type ManaColor, type TimeOfDay } from "@mage-knight/shared";
import { playSound } from "../../utils/audioManager";
import { ManaPiece } from "../ManaPiece";
import "./ManaSourceOverlay.css";

export function getDormantDieTooltip(color: ManaColor, timeOfDay: TimeOfDay): string {
  if (color === MANA_BLACK && timeOfDay !== TIME_OF_DAY_NIGHT) {
    return "Black mana is dormant by day";
  }
  if (color === MANA_GOLD && timeOfDay === TIME_OF_DAY_NIGHT) {
    return "Gold mana is dormant at night";
  }
  return `${color.charAt(0).toUpperCase()}${color.slice(1)} mana is dormant ${timeOfDay === TIME_OF_DAY_NIGHT ? "at night" : "by day"}`;
}

function DormantLockGlyph({ isNight }: { readonly isNight: boolean }) {
  return (
    <svg
      className="mana-source-overlay__dormant-svg"
      viewBox="0 0 16 16"
      width="12"
      height="12"
      aria-hidden="true"
      focusable="false"
    >
      {isNight ? (
        <path
          fill="currentColor"
          d="M10.8 2.2a5.8 5.8 0 1 0 3 10.6 4.7 4.7 0 0 1-3-10.6Z"
        />
      ) : (
        <>
          <circle cx="8" cy="8" r="3.4" fill="currentColor" />
          <path
            stroke="currentColor"
            strokeWidth="1.7"
            strokeLinecap="round"
            d="M2.5 13.5 13.5 2.5"
          />
        </>
      )}
    </svg>
  );
}

// Animation durations must match CSS
const ROLL_ANIMATION_MS = 700;
const TAKEN_ANIMATION_MS = 400;
// Stagger delay between dice
const STAGGER_DELAY_MS = 80;

export const ManaSourceOverlay = memo(function ManaSourceOverlay() {
  const { state } = useGame();
  const player = useMyPlayer();
  const { shouldRevealManaSource, isIntroComplete } = useGameIntro();
  const { emit: emitAnimationEvent } = useAnimationDispatcher();

  // Track intro animation state
  // If intro is already complete (replay mode, hot reload), start visible immediately
  const [introAnimState, setIntroAnimState] = useState<
    "hidden" | "revealing" | "visible"
  >(isIntroComplete ? "visible" : "hidden");

  // Track if we've animated in already
  const hasAnimatedRef = useRef(isIntroComplete);

  // Track which dice are currently animating
  const [rollingDieIds, setRollingDieIds] = useState<Set<string>>(new Set());
  const [takenDieIds, setTakenDieIds] = useState<Set<string>>(new Set());
  const [lastTakenColor, setLastTakenColor] = useState<ManaColor | undefined>(undefined);

  // Keep the previous dice snapshot in state so animation changes are derived
  // during render rather than triggering a synchronous effect update.
  const dice = state?.source.dice;
  const [previousDice, setPreviousDice] = useState(dice);

  if (dice !== previousDice) {
    const previousById = new Map(previousDice?.map((die) => [die.id, die]));
    const changedDieIds = (dice ?? [])
      .filter((die) => previousById.get(die.id)?.color !== undefined && previousById.get(die.id)?.color !== die.color)
      .map((die) => die.id);
    const newlyTakenDice = (dice ?? [])
      .filter((die) => previousById.get(die.id)?.takenByPlayerId === null && die.takenByPlayerId !== null);
    const newlyTakenDieIds = newlyTakenDice.map((die) => die.id);

    setPreviousDice(dice);
    if (changedDieIds.length > 0) setRollingDieIds(new Set(changedDieIds));
    if (newlyTakenDieIds.length > 0) {
      setTakenDieIds(new Set(newlyTakenDieIds));
      setLastTakenColor(newlyTakenDice[0]?.color);
    }
  }

  useEffect(() => {
    if (rollingDieIds.size === 0) return;
    playSound("manaDiceRoll");
    const duration = ROLL_ANIMATION_MS + rollingDieIds.size * STAGGER_DELAY_MS;
    const timeout = setTimeout(() => setRollingDieIds(new Set()), duration);
    return () => clearTimeout(timeout);
  }, [rollingDieIds]);

  useEffect(() => {
    if (takenDieIds.size === 0) return;
    playSound("manaInfuse", lastTakenColor ? { manaColor: lastTakenColor } : undefined);
    const timeout = setTimeout(() => setTakenDieIds(new Set()), TAKEN_ANIMATION_MS);
    return () => clearTimeout(timeout);
  }, [takenDieIds, lastTakenColor]);

  // Trigger reveal animation when shouldRevealManaSource becomes true
  useEffect(() => {
    if (shouldRevealManaSource && !hasAnimatedRef.current) {
      hasAnimatedRef.current = true;

      // Calculate total animation time including dice stagger
      const diceCount = state?.source.dice.length ?? 0;
      const totalDiceStagger = diceCount * STAGGER_DELAY_MS;
      const totalAnimTime =
        UI_REVEAL_TIMING.manaSource.delay +
        UI_REVEAL_TIMING.manaSource.duration +
        totalDiceStagger;

      // Start the reveal animation
      const revealTimer = setTimeout(() => {
        setIntroAnimState("revealing");
      }, UI_REVEAL_TIMING.manaSource.delay);

      const visibleTimer = setTimeout(() => {
        setIntroAnimState("visible");
      }, UI_REVEAL_TIMING.manaSource.delay + UI_REVEAL_TIMING.manaSource.duration);

      // Emit completion event after all dice have animated in
      const completeTimer = setTimeout(() => {
        emitAnimationEvent("mana-source-complete");
      }, totalAnimTime);

      return () => {
        clearTimeout(revealTimer);
        clearTimeout(visibleTimer);
        clearTimeout(completeTimer);
      };
    }
  }, [shouldRevealManaSource, state?.source.dice.length, emitAnimationEvent]);

  // If intro is already complete on mount (e.g., hot reload), show immediately
  useEffect(() => {
    if (isIntroComplete && !hasAnimatedRef.current) {
      hasAnimatedRef.current = true;
      setIntroAnimState("visible");
    }
  }, [isIntroComplete]);

  if (!state) return null;

  const myId = player?.id;

  // Calculate stagger index for each rolling die
  const rollingDieArray = Array.from(rollingDieIds);

  const isDense = state.source.dice.length >= 5;

  // Build overlay class names based on intro animation state
  const overlayClassNames = [
    "mana-source-overlay",
    introAnimState === "hidden" && "mana-source-overlay--intro-hidden",
    introAnimState === "revealing" && "mana-source-overlay--intro-reveal",
  ]
    .filter(Boolean)
    .join(" ");

  return (
    <div
      className={overlayClassNames}
      data-testid="mana-source-overlay"
      data-dense={isDense ? "true" : undefined}
      role="group"
      aria-label="The Source"
    >
      <span className="mana-source-overlay__label">Source</span>
      <div className="mana-source-overlay__dice">
        {state.source.dice.map((die) => {
          const isTakenByMe = die.takenByPlayerId === myId;
          const isTaken = die.takenByPlayerId !== null;
          const isRolling = rollingDieIds.has(die.id);
          const staggerDelay = Math.max(rollingDieArray.indexOf(die.id), 0) * STAGGER_DELAY_MS;

          const isDormant = !isTaken && die.isDepleted;
          const isNight = state.timeOfDay === TIME_OF_DAY_NIGHT;

          const classNames = [
            "mana-source-overlay__die",
            isTaken && "mana-source-overlay__die--gone",
            isDormant && "mana-source-overlay__die--depleted",
            isRolling && "mana-source-overlay__die--rolling",
            takenDieIds.has(die.id) && "mana-source-overlay__die--taken",
          ]
            .filter(Boolean)
            .join(" ");

          let title = `${die.color} die, free to use`;
          if (isTaken) {
            title = `${die.color} die, taken by ${isTakenByMe ? "you" : "another player"}`;
          } else if (isDormant) {
            title = getDormantDieTooltip(die.color, state.timeOfDay);
          }

          return (
            <span
              key={die.id}
              className={classNames}
              data-testid="mana-die"
              data-dormant={isDormant ? "true" : undefined}
              data-taken={isTaken ? "true" : undefined}
              style={isRolling ? { animationDelay: `${staggerDelay}ms` } : undefined}
              title={title}
            >
              <ManaPiece color={die.color} variant="die" alt={title} />
              {isDormant && (
                <span
                  className={`mana-source-overlay__dormant-badge ${isNight ? "is-night" : "is-day"}`}
                  data-testid="mana-die-dormant-badge"
                  aria-hidden="true"
                >
                  <DormantLockGlyph isNight={isNight} />
                </span>
              )}
            </span>
          );
        })}
      </div>
    </div>
  );
});
