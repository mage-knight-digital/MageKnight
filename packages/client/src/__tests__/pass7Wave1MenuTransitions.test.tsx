import { afterEach, beforeEach, describe, expect, it, mock } from "bun:test";
import { act } from "react";
import { createRoot } from "react-dom/client";
import { HERO_ARYTHEA, HERO_TOVAK } from "@mage-knight/shared";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import {
  installHappyDomGlobals,
  mountInDom,
  type MountedDom,
} from "../../__tests__/helpers/domTestHarness";
import {
  CURTAIN_MODE_LAUNCH,
  CURTAIN_MODE_RETURN,
  LAUNCH_CURTAIN_ATTR,
  LaunchCurtain,
  REDUCED_MOTION_EXIT_MS,
} from "../components/Setup/LaunchCurtain";
import { resolveViewKindFromHistoryState } from "../components/Setup/menuHistory";
import { MainMenu } from "../components/Setup/MainMenu";
import { MenuScene } from "../components/Setup/MenuScene";
import { JoinGame } from "../components/Setup/JoinGame";
import { MusterStep } from "../components/Setup/MusterStep";
import {
  computeStepDirection,
  SETUP_FILTER_SOLO,
  SetupScreen,
} from "../components/Setup/SetupScreen";
import {
  getSoundAssignment,
  getSynthSoundEvents,
  playSound,
  setMuted,
} from "../utils/audioManager";
import { resetAudioSynthForTests, triggerSynthSound } from "../utils/audioSynth";
import { SOUND_EVENT_LABELS } from "../components/DebugPanel/debugPanelData";

function sleep(ms: number): Promise<void> {
  return new Promise((res) => setTimeout(res, ms));
}

function findButton(dom: MountedDom, label: string): HTMLButtonElement {
  const match = dom
    .queryAll("button")
    .find((el) => el.textContent?.trim().includes(label));
  if (!match) {
    throw new Error(`No button containing "${label}"`);
  }
  return match as HTMLButtonElement;
}

describe("Pass 7 Wave 1 — Menu, Setup Wizard & Launch Bridge Transitions", () => {
  beforeEach(() => {
    setMuted(false);
    resetAudioSynthForTests();
  });

  afterEach(() => {
    resetAudioSynthForTests();
  });

  describe("LaunchCurtain", () => {
    it("holds while loading, shows calm slow copy after softCapMs, parts with pointer-events: none on frame 0, and unmounts via onExited", async () => {
      const onExited = mock(() => {});
      const dom = mountInDom(
        <LaunchCurtain
          mode={CURTAIN_MODE_LAUNCH}
          isReady={false}
          onExited={onExited}
          minHoldMs={30}
          softCapMs={25}
          exitDurationMs={40}
        />,
      );

      try {
        const curtain = dom.query('[data-testid="launch-curtain"]') as HTMLElement;
        expect(curtain).not.toBeNull();
        expect(curtain.getAttribute("data-curtain-mode")).toBe("launch");
        expect(curtain.getAttribute("data-curtain-phase")).toBe("holding");
        expect(dom.happyWindow.document.documentElement.getAttribute(LAUNCH_CURTAIN_ATTR)).toBe(
          "holding",
        );
        expect(curtain.getAttribute("role")).toBe("status");
        expect(curtain.textContent).toContain("Preparing the Realm…");
        expect(dom.query(".launch-curtain__compass")).not.toBeNull();
        expect(dom.query(".launch-curtain__divider")).not.toBeNull();

        // Wait past softCapMs while still not ready
        await act(async () => {
          await sleep(45);
        });
        expect(curtain.textContent).toContain("Waiting for the table…");
        expect(onExited).not.toHaveBeenCalled();

        // Mark ready -> enters exiting phase immediately with pointer-events: none & aria-hidden
        dom.render(
          <LaunchCurtain
            mode={CURTAIN_MODE_LAUNCH}
            isReady={true}
            onExited={onExited}
            minHoldMs={30}
            softCapMs={25}
            exitDurationMs={40}
          />,
        );
        const exitingCurtain = dom.query('[data-testid="launch-curtain"]') as HTMLElement;
        expect(exitingCurtain.getAttribute("data-curtain-phase")).toBe("exiting");
        expect(dom.happyWindow.document.documentElement.getAttribute(LAUNCH_CURTAIN_ATTR)).toBe(
          "exiting",
        );
        expect(exitingCurtain.style.pointerEvents).toBe("none");
        expect(exitingCurtain.getAttribute("aria-hidden")).toBe("true");
        expect(onExited).not.toHaveBeenCalled();

        await act(async () => {
          await sleep(60);
        });
        expect(onExited).toHaveBeenCalledTimes(1);
      } finally {
        dom.unmount();
      }
    });

    it("falls back to exiting via maxWaitMs if isReady never arrives", async () => {
      const onExited = mock(() => {});
      const dom = mountInDom(
        <LaunchCurtain
          mode={CURTAIN_MODE_LAUNCH}
          isReady={false}
          onExited={onExited}
          minHoldMs={15}
          softCapMs={20}
          maxWaitMs={45}
          exitDurationMs={25}
        />,
      );
      try {
        expect(
          dom.query('[data-testid="launch-curtain"]')?.getAttribute("data-curtain-phase"),
        ).toBe("holding");
        await act(async () => {
          await sleep(65);
        });
        expect(
          dom.query('[data-testid="launch-curtain"]')?.getAttribute("data-curtain-phase"),
        ).toBe("exiting");
        await act(async () => {
          await sleep(45);
        });
        expect(onExited).toHaveBeenCalledTimes(1);
      } finally {
        dom.unmount();
      }
    });

    it("starts return-mode slate veil in exiting phase with immediate pointer-events: none and no compass chrome", async () => {
      const onExited = mock(() => {});
      const dom = mountInDom(
        <LaunchCurtain
          mode={CURTAIN_MODE_RETURN}
          isReady={true}
          onExited={onExited}
          exitDurationMs={30}
        />,
      );
      try {
        const curtain = dom.query('[data-testid="launch-curtain"]') as HTMLElement;
        expect(curtain.getAttribute("data-curtain-mode")).toBe("return");
        expect(curtain.getAttribute("data-curtain-phase")).toBe("exiting");
        expect(curtain.style.pointerEvents).toBe("none");
        expect(curtain.getAttribute("aria-hidden")).toBe("true");
        expect(dom.query(".launch-curtain__compass")).toBeNull();

        await act(async () => {
          await sleep(50);
        });
        expect(onExited).toHaveBeenCalledTimes(1);
      } finally {
        dom.unmount();
      }
    });

    it("cancels pending timers cleanly on rapid unmount", async () => {
      const onExited = mock(() => {});
      const dom = mountInDom(
        <LaunchCurtain
          mode={CURTAIN_MODE_LAUNCH}
          isReady={true}
          onExited={onExited}
          minHoldMs={20}
          exitDurationMs={25}
        />,
      );
      dom.unmount();
      await sleep(80);
      expect(onExited).not.toHaveBeenCalled();
    });

    it("collapses hold duration and finishes promptly under prefers-reduced-motion: reduce", async () => {
      const session = installHappyDomGlobals();
      Object.defineProperty(session.happyWindow, "matchMedia", {
        configurable: true,
        writable: true,
        value: (query: string) => ({
          matches: query.includes("prefers-reduced-motion"),
          media: query,
          onchange: null,
          addListener: () => {},
          removeListener: () => {},
          addEventListener: () => {},
          removeEventListener: () => {},
          dispatchEvent: () => false,
        }),
      });

      const container = session.happyWindow.document.createElement("div");
      session.happyWindow.document.body.appendChild(container);
      const root = createRoot(container as unknown as Element);
      const onExited = mock(() => {});

      try {
        act(() => {
          root.render(
            <LaunchCurtain
              mode={CURTAIN_MODE_LAUNCH}
              isReady={true}
              onExited={onExited}
              minHoldMs={500}
              exitDurationMs={500}
            />,
          );
        });
        const curtain = container.querySelector(
          '[data-testid="launch-curtain"]',
        ) as unknown as HTMLElement;
        expect(curtain.getAttribute("data-curtain-phase")).toBe("exiting");
        expect(curtain.style.pointerEvents).toBe("none");

        await act(async () => {
          await sleep(REDUCED_MOTION_EXIT_MS + 35);
        });
        expect(onExited).toHaveBeenCalledTimes(1);
      } finally {
        act(() => {
          root.unmount();
        });
        session.restore();
      }
    });
  });

  describe("Directional Setup Wizard & Muster CTA", () => {
    it("computes forward/back/null step directions accurately", () => {
      expect(computeStepDirection(0, 1)).toBe("forward");
      expect(computeStepDirection(1, 2)).toBe("forward");
      expect(computeStepDirection(2, 1)).toBe("back");
      expect(computeStepDirection(1, 0)).toBe("back");
      expect(computeStepDirection(1, 1)).toBeNull();
    });

    it("applies data-step-dir=forward on Adventure -> Party and back on Party -> Adventure, filling spine link", () => {
      const dom = mountInDom(
        <SetupScreen scenarioFilter={SETUP_FILTER_SOLO} viewDir="in" onBackToMenu={() => {}} />,
      );
      try {
        const screen = dom.query(".setup-screen") as HTMLElement;
        expect(screen.getAttribute("data-view-dir")).toBe("in");

        // Initial Adventure step has no stepDir yet
        const initialAdventure = dom.query(".setup-adventure") as HTMLElement;
        expect(initialAdventure.getAttribute("data-step-dir")).toBeNull();

        // Advance forward to Party
        const nextBtn = dom.query(".setup-adventure__next") as HTMLButtonElement;
        act(() => {
          nextBtn.click();
        });
        const partyBeat = dom.query(".setup-party") as HTMLElement;
        expect(partyBeat.getAttribute("data-step-dir")).toBe("forward");
        expect(partyBeat.classList.contains("setup-beat--enter")).toBe(true);
        expect(dom.queryAll(".setup-spine__link.is-done").length).toBeGreaterThanOrEqual(1);

        // Step back to Adventure via Muster back button
        const backBtn = dom.query('[data-testid="muster-back-btn"]') as HTMLButtonElement;
        act(() => {
          backBtn.click();
        });
        const returnedAdventure = dom.query(".setup-adventure") as HTMLElement;
        expect(returnedAdventure.getAttribute("data-step-dir")).toBe("back");
        expect(returnedAdventure.classList.contains("setup-beat--enter")).toBe(true);
      } finally {
        dom.unmount();
      }
    });

    it("triggers is-just-enabled micro-pop when Muster CTA flips from disabled to enabled", () => {
      const common = {
        availableHeroes: [HERO_ARYTHEA, HERO_TOVAK],
        activeSeatIndex: 0,
        onSelectSeat: () => {},
        onAssignHero: () => {},
        onClearSeat: () => {},
        onNext: () => {},
      };
      const dom = mountInDom(<MusterStep {...common} seats={[null]} allSelected={false} />);
      try {
        let cta = findButton(dom, "Review the muster");
        expect(cta.disabled).toBe(true);
        expect(cta.classList.contains("is-just-enabled")).toBe(false);

        dom.render(<MusterStep {...common} seats={[HERO_ARYTHEA]} allSelected={true} />);
        cta = findButton(dom, "Review the muster");
        expect(cta.disabled).toBe(false);
        expect(cta.classList.contains("is-just-enabled")).toBe(true);
      } finally {
        dom.unmount();
      }
    });
  });

  describe("Menu ↔ Join anchored vista & stagger indices", () => {
    it("keeps the exact same .setup-menu__scene DOM node mounted when switching menu <-> join", () => {
      const dom = mountInDom(
        <MenuScene title="Mage Knight" panelKey="menu" animatePanelSwap={false}>
          <MainMenu
            embedded
            onSelectSolo={() => {}}
            onSelectCreate={() => {}}
            onSelectJoin={() => {}}
            onSelectHotseat={() => {}}
          />
        </MenuScene>,
      );
      try {
        const sceneBefore = dom.query(".setup-menu__scene");
        expect(sceneBefore).not.toBeNull();
        const choiceItems = dom.queryAll(".setup-menu__choice-item") as HTMLElement[];
        expect(choiceItems.length).toBe(4);
        expect(choiceItems[0]!.style.getPropertyValue("--choice-index")).toBe("0");
        expect(choiceItems[3]!.style.getPropertyValue("--choice-index")).toBe("3");

        dom.render(
          <MenuScene title="Join Game" panelKey="join" animatePanelSwap={true}>
            <JoinGame
              embedded
              serverUrl="ws://localhost:3031/ws"
              onJoined={() => {}}
              onBackToMenu={() => {}}
            />
          </MenuScene>,
        );
        const sceneAfter = dom.query(".setup-menu__scene");
        expect(sceneAfter).toBe(sceneBefore);
        // Embedded JoinGame must not nest a second .setup-menu__scene
        expect(dom.queryAll(".setup-menu__scene").length).toBe(1);
        expect(dom.query(".setup-menu__panel-swap")).not.toBeNull();
        expect(dom.query(".setup-join--swap")).not.toBeNull();
      } finally {
        dom.unmount();
      }
    });
  });

  describe("Wave 1 audio cues & CSS invariants", () => {
    it("registers marchLaunch and pageTurn in audioManager and AudioTab labels", () => {
      const synthEvents = getSynthSoundEvents();
      expect(synthEvents).toContain("marchLaunch");
      expect(synthEvents).toContain("pageTurn");
      expect(getSoundAssignment("marchLaunch").soundIds).toEqual([]);
      expect(getSoundAssignment("pageTurn").soundIds).toEqual([]);
      expect(SOUND_EVENT_LABELS.marchLaunch).toBeTruthy();
      expect(SOUND_EVENT_LABELS.pageTurn).toBeTruthy();
    });

    it("synthesizes Wave 1 cues safely when AudioContext is absent", () => {
      expect(() => triggerSynthSound("marchLaunch", 1.0)).not.toThrow();
      expect(() => triggerSynthSound("pageTurn", 1.0)).not.toThrow();
      expect(() => playSound("marchLaunch")).not.toThrow();
      expect(() => playSound("pageTurn")).not.toThrow();
      expect(() => playSound("uiClick")).not.toThrow();
    });

    it("keeps LaunchCurtain.css and SetupScreen.css free of backdrop-filter and transition: all, and holds opaque frame 0 + SW DOM motion", () => {
      const stripComments = (css: string) => css.replace(/\/\*[\s\S]*?\*\//g, "");
      const setupDir = resolve(import.meta.dir, "../components/Setup");
      const launchCss = stripComments(readFileSync(resolve(setupDir, "LaunchCurtain.css"), "utf8"));
      const setupCss = stripComments(readFileSync(resolve(setupDir, "SetupScreen.css"), "utf8"));
      expect(launchCss).not.toMatch(/backdrop-filter/i);
      expect(launchCss).not.toMatch(/transition\s*:\s*all\b/i);
      expect(launchCss).not.toMatch(/launch-curtain-in\b/);
      expect(launchCss).not.toMatch(/launch-curtain__door/);
      expect(launchCss).toMatch(/launch-curtain-inner-lift\s+320ms/);
      expect(launchCss).toMatch(/launch-curtain-veil-dissolve\s+560ms/);
      expect(setupCss).not.toMatch(/backdrop-filter/i);
      expect(setupCss).not.toMatch(/transition\s*:\s*all\b/i);
      const swAnimBlock = setupCss.match(
        /:root\[data-software-webgl="true"\][^{]*\{[^}]*animation:\s*none;/s,
      );
      expect(swAnimBlock?.[0] ?? "").not.toContain(".setup-menu__choice-item");
      expect(swAnimBlock?.[0] ?? "").not.toContain(".setup-beat--enter");
    });

    it("resolves pre-game browser history views safely for popstate Back/Forward", () => {
      expect(resolveViewKindFromHistoryState(null)).toBe("menu");
      expect(resolveViewKindFromHistoryState({})).toBe("menu");
      expect(resolveViewKindFromHistoryState({ mkView: "invalid" })).toBe("menu");
      expect(resolveViewKindFromHistoryState({ mkView: "menu" })).toBe("menu");
      expect(resolveViewKindFromHistoryState({ mkView: "join" })).toBe("join");
      expect(resolveViewKindFromHistoryState({ mkView: "solo" })).toBe("solo");
      expect(resolveViewKindFromHistoryState({ mkView: "hotseat" })).toBe("hotseat");
      expect(resolveViewKindFromHistoryState({ mkView: "create" })).toBe("create");
    });
  });
});
