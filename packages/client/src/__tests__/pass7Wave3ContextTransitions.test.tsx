import { afterEach, beforeEach, describe, expect, it, mock } from "bun:test";
import { act } from "react";
import { createRoot } from "react-dom/client";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { TIME_OF_DAY_DAY, TIME_OF_DAY_NIGHT } from "@mage-knight/shared";
import {
  installHappyDomGlobals,
  mountInDom,
} from "../../__tests__/helpers/domTestHarness";
import { UI_ART } from "../assets/ui";
import {
  formatRoundHeraldLabel,
  RoundHerald,
} from "../components/RoundBoard/RoundHerald";
import {
  DEV_WORLD_VFX_ROUND_HERALD,
  dispatchDevWorldVfxPreview,
  subscribeDevWorldVfxPreview,
} from "../utils/devWorldVfxPreview";
import {
  getSoundAssignment,
  getSynthSoundEvents,
  playSound,
  setMuted,
} from "../utils/audioManager";
import { resetAudioSynthForTests, triggerSynthSound } from "../utils/audioSynth";
import { SOUND_EVENT_LABELS } from "../components/DebugPanel/debugPanelData";
import { OfferView, type OfferPane } from "../components/OfferView";
import { GameContext } from "../contexts/GameContext";
import { OverlayProvider, useIsOverlayActive } from "../contexts/OverlayContext";
import {
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
} from "../../__tests__/helpers/clientStateFixtures";

function sleep(ms: number): Promise<void> {
  return new Promise((res) => setTimeout(res, ms));
}

function stripComments(css: string): string {
  return css.replace(/\/\*[\s\S]*?\*\//g, "");
}

describe("Pass 7 Wave 3 — Shared Overlay Primitives, Offer/Parley & Round Herald", () => {
  beforeEach(() => {
    setMuted(false);
    resetAudioSynthForTests();
  });

  afterEach(() => {
    resetAudioSynthForTests();
  });

  describe("Shared transitions.css & CSS invariants", () => {
    it("defines all .wt-* classes, duration tokens, reduced-motion block, and zero backdrop-filter/transition:all", () => {
      const srcDir = resolve(import.meta.dir, "..");
      const transitionsCss = stripComments(
        readFileSync(resolve(srcDir, "styles/animations/transitions.css"), "utf8"),
      );
      const indexCss = readFileSync(resolve(srcDir, "styles/index.css"), "utf8");
      expect(indexCss).toContain('@import "./animations/transitions.css";');

      for (const token of ["--dur-micro", "--dur-context", "--dur-ceremonial"]) {
        expect(transitionsCss).toContain(token);
      }
      for (const cls of [".wt-scrim-in", ".wt-modal-in", ".wt-banner-in", ".wt-tab-fade", ".wt-exit-fade"]) {
        expect(transitionsCss).toContain(cls);
      }
      expect(transitionsCss).toContain("@media (prefers-reduced-motion: reduce)");
      expect(transitionsCss).not.toMatch(/backdrop-filter/i);
      expect(transitionsCss).not.toMatch(/transition\s*:\s*all\b/i);

      for (const rel of [
        "components/OfferView/OfferView.css",
        "components/SiteParley/SiteParleyTray.css",
        "components/RoundBoard/RoundHerald.css",
        "components/RoundBoard/RoundBoard.css",
        "components/Combat/CombatClashHerald.css",
        "components/Combat/CombatExitOverlay.css",
      ]) {
        const css = stripComments(readFileSync(resolve(srcDir, rel), "utf8"));
        expect(css).not.toMatch(/backdrop-filter/i);
        expect(css).not.toMatch(/transition\s*:\s*all\b/i);
      }
    });

    it("fixes OfferView single-row header at <=1020px and adds SiteParleyTray + Wave 2 plaque SW fallbacks", () => {
      const srcDir = resolve(import.meta.dir, "..");
      const offerCss = readFileSync(resolve(srcDir, "components/OfferView/OfferView.css"), "utf8");
      expect(offerCss).toContain("@media (max-width: 1020px)");
      expect(offerCss).toContain("flex-wrap: nowrap;");
      expect(offerCss).toContain(".offer-view__tab::after");
      expect(offerCss).toContain('.offer-view[data-exiting="true"] *');
      expect(offerCss).not.toMatch(/offer-card-deal[^;]*\bboth\b/);
      expect(offerCss).toMatch(/offer-card-deal[^;]*backwards/);

      const parleyCss = readFileSync(
        resolve(srcDir, "components/SiteParley/SiteParleyTray.css"),
        "utf8",
      );
      expect(parleyCss).toContain(':root[data-software-webgl="true"] .parley-tray__slot');
      expect(parleyCss).toContain(".parley-tray--exiting");

      const clashCss = readFileSync(
        resolve(srcDir, "components/Combat/CombatClashHerald.css"),
        "utf8",
      );
      const exitCss = readFileSync(
        resolve(srcDir, "components/Combat/CombatExitOverlay.css"),
        "utf8",
      );
      expect(clashCss).toContain("box-shadow: 0 10px 28px rgb(4 6 12 / 0.72);");
      expect(exitCss).toContain("box-shadow: 0 10px 28px rgb(4 6 12 / 0.72);");
    });
  });

  describe("OfferView non-blocking close & rapid reopen", () => {
    it("releases overlay lock, ignores Escape, honors changed initialTab on rapid reopen, and unmounts after 220ms", async () => {
      const player = createMinimalPlayer();
      const state = createMinimalState({ players: [player] });
      const ctx = createMockGameContext(state, []);
      const onClose = mock(() => {});
      let latestOverlayActive = false;

      function OverlayProbe() {
        latestOverlayActive = useIsOverlayActive();
        return null;
      }

      const wrap = (isVisible: boolean, initialTab: OfferPane = "units") => (
        <OverlayProvider>
          <OverlayProbe />
          <GameContext.Provider value={ctx}>
            <OfferView isVisible={isVisible} initialTab={initialTab} onClose={onClose} />
          </GameContext.Provider>
        </OverlayProvider>
      );

      const dom = mountInDom(wrap(true, "units"));
      try {
        const openDialog = dom.query(".offer-view") as HTMLElement;
        expect(openDialog).not.toBeNull();
        expect(openDialog.classList.contains("wt-scrim-in")).toBe(true);
        expect(openDialog.getAttribute("data-exiting")).toBeNull();
        expect(latestOverlayActive).toBe(true);

        // Trigger close -> exiting phase with immediate pointer-events: none and overlay lock released
        dom.render(wrap(false, "units"));
        const exitingDialog = dom.query(".offer-view") as HTMLElement;
        expect(exitingDialog).not.toBeNull();
        expect(exitingDialog.getAttribute("data-exiting")).toBe("true");
        expect(exitingDialog.style.pointerEvents).toBe("none");
        expect(exitingDialog.getAttribute("aria-hidden")).toBe("true");
        expect(exitingDialog.classList.contains("wt-exit-fade")).toBe(true);
        expect(latestOverlayActive).toBe(false);

        // Pressing Escape while exiting must NOT invoke onClose again
        const escEvent = new dom.happyWindow.KeyboardEvent("keydown", {
          key: "Escape",
          bubbles: true,
        });
        act(() => {
          dom.happyWindow.dispatchEvent(escEvent);
        });
        expect(onClose).not.toHaveBeenCalled();

        // Rapid reopen with a new initialTab cancels exit AND switches to the requested tab
        dom.render(wrap(true, "spells"));
        const reopened = dom.query(".offer-view") as HTMLElement;
        expect(reopened.getAttribute("data-exiting")).toBeNull();
        expect(latestOverlayActive).toBe(true);
        const pressedTab = dom.query('.offer-view__tab[aria-pressed="true"]');
        expect(pressedTab?.textContent).toContain("Spells");

        // Close again and let full 220ms exit animation complete before unmount
        dom.render(wrap(false, "spells"));
        await act(async () => {
          await sleep(260);
        });
        expect(dom.query(".offer-view")).toBeNull();
      } finally {
        dom.unmount();
      }
    });
  });

  describe("RoundHerald ribbon & dev preview bus", () => {
    it("formats Day/Night transition and same-sky round increment copy accurately", () => {
      expect(
        formatRoundHeraldLabel({ round: 2, timeOfDay: TIME_OF_DAY_NIGHT, skyChanged: true }),
      ).toBe("Round 2 — Night Falls");
      expect(
        formatRoundHeraldLabel({ round: 3, timeOfDay: TIME_OF_DAY_DAY, skyChanged: true }),
      ).toBe("Round 3 — Dawn Breaks");
      expect(
        formatRoundHeraldLabel({ round: 4, timeOfDay: TIME_OF_DAY_DAY, skyChanged: false }),
      ).toBe("Round 4 — Day");
      expect(
        formatRoundHeraldLabel({ round: 4, timeOfDay: TIME_OF_DAY_NIGHT, skyChanged: false }),
      ).toBe("Round 4 — Night");
    });

    it("cycles entering -> holding -> exiting with pointer-events: none and swaps Day/Night crest", async () => {
      const onDone = mock(() => {});
      const dom = mountInDom(
        <RoundHerald
          payload={{ round: 2, timeOfDay: TIME_OF_DAY_NIGHT, skyChanged: true }}
          anchorTopPx={160}
          onDone={onDone}
          enterMs={30}
          holdMs={60}
          exitMs={40}
        />,
      );
      try {
        const wrap = dom.query('[data-testid="round-herald-wrap"]') as HTMLElement;
        const herald = dom.query('[data-testid="round-herald"]') as HTMLElement;
        expect(wrap.style.pointerEvents).toBe("none");
        expect(wrap.getAttribute("aria-hidden")).toBe("true");
        expect(herald.getAttribute("data-herald-phase")).toBe("entering");
        expect(herald.textContent).toContain("Round 2 — Night Falls");
        const crest = dom.query(".round-herald__crest") as HTMLImageElement;
        expect(crest.getAttribute("src")).toBe(UI_ART.crestMoonNight);

        const observed: string[] = [herald.getAttribute("data-herald-phase") ?? ""];
        const observer = new dom.happyWindow.MutationObserver(() => {
          const next = herald.getAttribute("data-herald-phase") ?? "";
          if (observed.at(-1) !== next) observed.push(next);
        });
        observer.observe(herald as unknown as Parameters<typeof observer.observe>[0], {
          attributes: true,
          attributeFilter: ["data-herald-phase"],
        });

        try {
          const deadline = Date.now() + 800;
          while (onDone.mock.calls.length === 0 && Date.now() < deadline) {
            await act(async () => {
              await sleep(15);
            });
          }
        } finally {
          observer.disconnect();
        }
        expect(observed).toEqual(["entering", "holding", "exiting"]);
        expect(onDone).toHaveBeenCalledTimes(1);
      } finally {
        dom.unmount();
      }
    });

    it("starts static in holding phase under prefers-reduced-motion: reduce", () => {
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

      try {
        act(() => {
          root.render(
            <RoundHerald
              payload={{ round: 3, timeOfDay: TIME_OF_DAY_DAY, skyChanged: true }}
              onDone={() => {}}
            />,
          );
        });
        const herald = container.querySelector('[data-testid="round-herald"]') as unknown as HTMLElement;
        expect(herald.getAttribute("data-herald-phase")).toBe("holding");
        const crest = container.querySelector(".round-herald__crest") as unknown as HTMLImageElement;
        expect(crest.getAttribute("src")).toBe(UI_ART.crestSunDay);
      } finally {
        act(() => {
          root.unmount();
        });
        session.restore();
      }
    });

    it("dispatches DEV_WORLD_VFX_ROUND_HERALD preview cleanly", () => {
      const received: string[] = [];
      const unsub = subscribeDevWorldVfxPreview((kind) => received.push(kind));
      try {
        dispatchDevWorldVfxPreview(DEV_WORLD_VFX_ROUND_HERALD);
        expect(received).toEqual([DEV_WORLD_VFX_ROUND_HERALD]);
      } finally {
        unsub();
      }
    });
  });

  describe("Wave 3 procedural audio cues", () => {
    it("registers and safely synthesizes drawerOpen, drawerClose, and roundAdvance", () => {
      const synthEvents = getSynthSoundEvents();
      for (const cue of ["drawerOpen", "drawerClose", "roundAdvance"] as const) {
        expect(synthEvents).toContain(cue);
        expect(getSoundAssignment(cue).soundIds).toEqual([]);
        expect(SOUND_EVENT_LABELS[cue]).toBeTruthy();
        expect(() => triggerSynthSound(cue, 1.0)).not.toThrow();
        expect(() => playSound(cue)).not.toThrow();
      }
    });
  });
});
