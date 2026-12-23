/**
 * Game Intro Sequence Context
 *
 * Coordinates the theatrical opening sequence when a game first loads:
 * 1. Tiles cascade onto the board (staggered by position)
 * 2. Enemies flip onto their hexes (after tiles settle)
 * 3. Hero emerges through portal (dramatic entrance after enemies)
 * 4. Mana source dice reveal (players see available mana before choosing tactics)
 * 5. Tactic cards are dealt, with your own side of the table (after mana source settles)
 * 6. The turn controls settle in once a tactic is picked
 * 7. "The Hold" - a brief pause before the game becomes interactive
 *
 * This creates an Inscryption-style layered reveal that feels intentional
 * and polished rather than everything appearing at once.
 *
 * Phase transitions are now driven by the AnimationDispatcher events,
 * which fire when CSS animations actually complete (not estimated timing).
 *
 * Disney Animation Principles Applied:
 * - Staging: Direct attention through sequence (board → threats → hero entrance → resources → choices → tools)
 * - Anticipation: Hero portal builds tension before reveal, tactics wait for the moment
 * - Overlapping Action: UI elements animate during/after tactics, not as separate phase
 * - Follow-through: Elements settle with overshoot before resting
 * - The Hold: Brief pause at end lets everything "breathe" before interactivity
 */

import {
  createContext,
  useContext,
  useState,
  useCallback,
  useMemo,
  useRef,
  useEffect,
  type ReactNode,
} from "react";
import { useAnimationDispatcher } from "./AnimationDispatcherContext";
import { ReplayContext } from "./ReplayContext";
import {
  notifyIntroCompleteForSpriteWarming,
  suspendBackgroundSpriteWarming,
} from "../utils/pixiTextureLoader";

export type IntroPhase =
  | "idle" // Before game loads
  | "tiles" // Tiles are cascading in
  | "enemies" // Enemies are flipping onto board
  | "hero" // Hero is emerging through portal
  | "mana-source" // Mana source dice are revealing (before tactics so player can plan)
  | "tactics" // Tactic cards are dealing
  | "ui-settle" // UI elements (deck, end turn) are animating in
  | "complete"; // Intro sequence finished, game interactive

const INTRO_PHASE_ORDER: Readonly<Record<IntroPhase, number>> = {
  idle: 0,
  tiles: 1,
  enemies: 2,
  hero: 3,
  "mana-source": 4,
  tactics: 5,
  "ui-settle": 6,
  complete: 7,
};

/** UI element reveal timing (relative to ui-settle phase start) */
export const UI_REVEAL_TIMING = {
  /** Top bar slides down first - sets the frame */
  topBar: { delay: 0, duration: 400 },
  /** Mana source appears with top bar - player needs to see resources */
  manaSource: { delay: 50, duration: 500 },
  /** The hero mat slides in with the mana */
  heroMat: { delay: 150, duration: 400 },
  /** End turn seal stamps down after mana settles */
  endTurnSeal: { delay: 300, duration: 450 },
  /** Deck/discard slides in last - lowest priority */
  deckDiscard: { delay: 450, duration: 400 },
  /** The Hold - pause before game becomes interactive (Disney's "the breath") */
  holdDuration: 250,
} as const;

interface GameIntroContextValue {
  /** Current phase of the intro sequence */
  phase: IntroPhase;
  /** Whether the intro sequence has completed (for components that just need to know if they should animate) */
  isIntroComplete: boolean;
  /** Whether we're at mana-source phase or later (mana source should start revealing) */
  shouldRevealManaSource: boolean;
  /** Whether the tactics have been dealt (UI elements should start revealing) */
  shouldRevealUI: boolean;
  /** Start the intro sequence (called when game state first arrives) */
  startIntro: (tileCount: number, enemyCount: number) => void;
  /** Get the stagger delay for a tile based on its index */
  getTileDelay: (index: number) => number;
  /** Get the stagger delay for an enemy based on its index */
  getEnemyDelay: (index: number) => number;
}

const GameIntroContext = createContext<GameIntroContextValue | null>(null);

// Timing constants (in milliseconds) - used for stagger delays only
const TILE_STAGGER_MS = 120; // Delay between each tile
const ENEMY_STAGGER_MS = 80; // Delay between each enemy

// Calculate total UI settle duration (last element delay + its duration + hold)
const UI_SETTLE_TOTAL_MS =
  UI_REVEAL_TIMING.deckDiscard.delay +
  UI_REVEAL_TIMING.deckDiscard.duration +
  UI_REVEAL_TIMING.holdDuration;

export function GameIntroProvider({
  children,
  initialComplete = false,
}: {
  children: ReactNode;
  initialComplete?: boolean;
}) {
  const isReplay = useContext(ReplayContext) !== null;
  const startComplete = isReplay || initialComplete;
  const [phase, setPhase] = useState<IntroPhase>(startComplete ? "complete" : "idle");
  const hasStarted = useRef(startComplete);
  const { on: onAnimationEvent, emit: emitAnimationEvent } =
    useAnimationDispatcher();

  // Track edge-case listener cleanup function
  const edgeCaseUnsubRef = useRef<(() => void) | null>(null);
  // Track UI settle timeout for cleanup
  const uiSettleTimeoutRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  // Monotonic phase transition so late/out-of-order animation events can never
  // regress the intro sequence backwards (e.g. tiles-complete after hero-complete).
  const advancePhase = useCallback((next: IntroPhase) => {
    setPhase((current) =>
      INTRO_PHASE_ORDER[next] > INTRO_PHASE_ORDER[current] ? next : current
    );
  }, []);

  const isIntroComplete = phase === "complete";

  // Keep background sprite-sheet warming paused across all non-complete intro
  // phases (one continuous suspension so intermediate transitions never briefly
  // release the gate), and signal readiness once complete.
  useEffect(() => {
    if (isIntroComplete) {
      notifyIntroCompleteForSpriteWarming();
      return;
    }
    return suspendBackgroundSpriteWarming();
  }, [isIntroComplete]);

  // Subscribe to animation events to drive phase transitions
  useEffect(() => {
    // When tiles animation completes, transition to enemies phase
    const unsubTiles = onAnimationEvent("tiles-complete", () => {
      advancePhase("enemies");
    });

    // When enemies animation completes, transition to hero phase
    const unsubEnemies = onAnimationEvent("enemies-complete", () => {
      advancePhase("hero");
    });

    // When hero emerges through portal, transition to mana-source phase
    const unsubHero = onAnimationEvent("hero-complete", () => {
      advancePhase("mana-source");
    });

    // When mana source animation completes, transition to tactics phase
    const unsubManaSource = onAnimationEvent("mana-source-complete", () => {
      advancePhase("tactics");
    });

    // When tactics animation completes, transition to ui-settle phase
    const unsubTactics = onAnimationEvent("tactics-complete", () => {
      advancePhase("ui-settle");
      emitAnimationEvent("ui-settle-start");

      // After UI elements have settled + The Hold, complete the intro
      if (uiSettleTimeoutRef.current !== null) {
        clearTimeout(uiSettleTimeoutRef.current);
      }
      uiSettleTimeoutRef.current = setTimeout(() => {
        uiSettleTimeoutRef.current = null;
        advancePhase("complete");
        emitAnimationEvent("intro-complete");
      }, UI_SETTLE_TOTAL_MS);
    });

    return () => {
      unsubTiles();
      unsubEnemies();
      unsubHero();
      unsubManaSource();
      unsubTactics();
      // Clean up any edge-case listener that might still be active
      if (edgeCaseUnsubRef.current) {
        edgeCaseUnsubRef.current();
        edgeCaseUnsubRef.current = null;
      }
      // Clean up UI settle timeout
      if (uiSettleTimeoutRef.current) {
        clearTimeout(uiSettleTimeoutRef.current);
        uiSettleTimeoutRef.current = null;
      }
    };
  }, [onAnimationEvent, emitAnimationEvent, advancePhase]);

  const startIntro = useCallback(
    (tileCount: number, enemyCount: number) => {
      // Only run intro once per game session
      if (hasStarted.current) return;
      hasStarted.current = true;

      // Handle edge case: no tiles or enemies to animate
      // In this case, we still need to progress through phases
      if (tileCount === 0) {
        // Skip directly to enemies phase if no tiles
        advancePhase("enemies");
        emitAnimationEvent("tiles-complete");
      } else {
        // Start with tiles phase
        advancePhase("tiles");
      }

      // Handle edge case: no enemies to animate
      if (enemyCount === 0) {
        // We'll emit enemies-complete right after tiles-complete
        // but only if tiles exist (otherwise we already moved to enemies)
        if (tileCount > 0) {
          // Register a one-time listener to emit enemies-complete after tiles
          // Store in ref for cleanup on unmount
          edgeCaseUnsubRef.current = onAnimationEvent("tiles-complete", () => {
            emitAnimationEvent("enemies-complete");
            if (edgeCaseUnsubRef.current) {
              edgeCaseUnsubRef.current();
              edgeCaseUnsubRef.current = null;
            }
          });
        } else {
          // No tiles AND no enemies - emit enemies-complete immediately
          emitAnimationEvent("enemies-complete");
        }
      }
    },
    [emitAnimationEvent, onAnimationEvent, advancePhase]
  );

  const getTileDelay = useCallback((index: number): number => {
    return index * TILE_STAGGER_MS;
  }, []);

  const getEnemyDelay = useCallback((index: number): number => {
    // Return just the stagger delay for this enemy (relative to when enemies phase starts)
    return index * ENEMY_STAGGER_MS;
  }, []);

  // Mana source should reveal once we're at mana-source phase or later
  const shouldRevealManaSource =
    phase === "mana-source" ||
    phase === "tactics" ||
    phase === "ui-settle" ||
    phase === "complete";

  // Your side of the table comes out with the tactics: which one to pick depends on your hand
  const shouldRevealUI = phase === "tactics" || phase === "ui-settle" || phase === "complete";

  const value = useMemo<GameIntroContextValue>(
    () => ({
      phase,
      isIntroComplete,
      shouldRevealManaSource,
      shouldRevealUI,
      startIntro,
      getTileDelay,
      getEnemyDelay,
    }),
    [phase, isIntroComplete, shouldRevealManaSource, shouldRevealUI, startIntro, getTileDelay, getEnemyDelay]
  );

  return (
    <GameIntroContext.Provider value={value}>
      {children}
    </GameIntroContext.Provider>
  );
}

export function useGameIntro(): GameIntroContextValue {
  const context = useContext(GameIntroContext);
  if (!context) {
    throw new Error("useGameIntro must be used within a GameIntroProvider");
  }
  return context;
}
