import { describe, expect, it, mock } from "bun:test";
import { Container } from "pixi.js";
import { act, memo, useEffect, useState } from "react";
import { CardInteractionProvider, useCardInteraction } from "../src/components/CardInteraction";
import {
  AnimationDispatcherProvider,
  useAnimationDispatcher,
} from "../src/contexts/AnimationDispatcherContext";
import {
  CinematicProvider,
  useCinematic,
  type CinematicSequence,
} from "../src/contexts/CinematicContext";
import { GameIntroProvider, useGameIntro } from "../src/contexts/GameIntroContext";
import { PixiAppProvider, usePixiApp } from "../src/contexts/PixiAppContext";
import { createMockPixiApp, createPixiDomHarness, PixiTestBinder } from "./helpers/pixiDomHarness";

describe("context provider memoization and timer cleanup", () => {
  it("does not re-render React.memo consumers on unrelated parent re-renders or overlay registration", async () => {
    const harness = createPixiDomHarness();
    const { app, overlayLayer } = createMockPixiApp();

    let pixiRenders = 0;
    let cardInteractionRenders = 0;
    let gameIntroRenders = 0;
    let cinematicRenders = 0;
    let animDispatcherRenders = 0;
    let pixiHandle: ReturnType<typeof usePixiApp> | null = null;

    const PixiConsumer = memo(function PixiConsumer() {
      pixiRenders += 1;
      const ctx = usePixiApp();
      useEffect(() => {
        pixiHandle = ctx;
      }, [ctx]);
      return null;
    });

    const CardInteractionConsumer = memo(function CardInteractionConsumer() {
      cardInteractionRenders += 1;
      useCardInteraction();
      return null;
    });

    const GameIntroConsumer = memo(function GameIntroConsumer() {
      gameIntroRenders += 1;
      useGameIntro();
      return null;
    });

    const CinematicConsumer = memo(function CinematicConsumer() {
      cinematicRenders += 1;
      useCinematic();
      return null;
    });

    const AnimDispatcherConsumer = memo(function AnimDispatcherConsumer() {
      animDispatcherRenders += 1;
      useAnimationDispatcher();
      return null;
    });

    function Tree({ tick }: { tick: number }) {
      return (
        <div data-tick={tick}>
          <AnimationDispatcherProvider>
            <GameIntroProvider initialComplete>
              <CinematicProvider>
                <PixiAppProvider>
                  <PixiTestBinder app={app} overlayLayer={overlayLayer}>
                    <CardInteractionProvider>
                      <PixiConsumer />
                      <CardInteractionConsumer />
                      <GameIntroConsumer />
                      <CinematicConsumer />
                      <AnimDispatcherConsumer />
                    </CardInteractionProvider>
                  </PixiTestBinder>
                </PixiAppProvider>
              </CinematicProvider>
            </GameIntroProvider>
          </AnimationDispatcherProvider>
        </div>
      );
    }

    try {
      await act(async () => {
        harness.root.render(<Tree tick={0} />);
      });

      const baseline = {
        pixi: pixiRenders,
        cardInteraction: cardInteractionRenders,
        gameIntro: gameIntroRenders,
        cinematic: cinematicRenders,
        animDispatcher: animDispatcherRenders,
      };

      // Unrelated parent re-render must leave every memoized consumer untouched.
      await act(async () => {
        harness.root.render(<Tree tick={1} />);
      });
      await act(async () => {
        harness.root.render(<Tree tick={2} />);
      });

      expect(pixiRenders).toBe(baseline.pixi);
      expect(cardInteractionRenders).toBe(baseline.cardInteraction);
      expect(gameIntroRenders).toBe(baseline.gameIntro);
      expect(cinematicRenders).toBe(baseline.cinematic);
      expect(animDispatcherRenders).toBe(baseline.animDispatcher);

      // Registering/unregistering overlays must not change PixiAppContext value identity.
      const tempOverlay = new Container();
      expect(pixiHandle).not.toBeNull();
      await act(async () => {
        pixiHandle!.registerOverlay("temp", tempOverlay);
        pixiHandle!.unregisterOverlay("temp");
      });
      expect(pixiRenders).toBe(baseline.pixi);
      expect(tempOverlay.destroyed).toBe(true);
    } finally {
      app.destroy(true);
      await harness.cleanup();
    }
  });

  it("clears pending CinematicProvider step timer on unmount", async () => {
    const harness = createPixiDomHarness();
    const onComplete = mock(() => {});
    const onSecondStep = mock(() => {});

    function Starter() {
      const { playCinematic } = useCinematic();
      const [started, setStarted] = useState(false);

      useEffect(() => {
        if (started) return;
        setStarted(true);
        const sequence: CinematicSequence = {
          id: "test-cinematic",
          name: "Test Cinematic",
          onComplete,
          steps: [
            {
              id: "step-1",
              description: "Wait step",
              duration: 50,
              execute: () => {},
            },
            {
              id: "step-2",
              description: "Should never run after unmount",
              duration: 0,
              execute: onSecondStep,
            },
          ],
        };
        playCinematic(sequence);
      }, [playCinematic, started]);

      return null;
    }

    try {
      await act(async () => {
        harness.root.render(
          <CinematicProvider>
            <Starter />
          </CinematicProvider>
        );
      });

      await act(async () => {
        harness.root.render(null);
      });

      await new Promise((resolve) => setTimeout(resolve, 100));
      expect(onSecondStep).not.toHaveBeenCalled();
      expect(onComplete).not.toHaveBeenCalled();
    } finally {
      await harness.cleanup();
    }
  });
});
