import { afterEach, beforeEach, describe, expect, it, mock } from "bun:test";
import { act } from "react";
import { createRoot } from "react-dom/client";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import {
  COMBAT_PHASE_ASSIGN_DAMAGE,
  COMBAT_PHASE_ATTACK,
  COMBAT_PHASE_BLOCK,
  COMBAT_PHASE_RANGED_SIEGE,
  ELEMENT_PHYSICAL,
  ENEMY_DIGGERS,
  ENEMY_ORC_SUMMONERS,
  type RustEvent,
} from "@mage-knight/shared";
import {
  installHappyDomGlobals,
  mountInDom,
} from "../../__tests__/helpers/domTestHarness";
import { UI_ART } from "../assets/ui";
import type { ClientCombatEnemy, ClientCombatState } from "../rust/types";
import {
  CombatClashHerald,
} from "../components/Combat/CombatClashHerald";
import {
  COMBAT_EXIT_MODE_DISSOLVE,
  COMBAT_EXIT_MODE_VICTORY,
  CombatExitOverlay,
} from "../components/Combat/CombatExitOverlay";
import {
  computeCombatSessionKey,
  computeEnemyArrivalDropPx,
  computeEnemyArrivalStaggerMs,
  didArriveViaUndo,
  ENEMY_ARRIVAL_BASE_DELAY_MS,
  ENEMY_ARRIVAL_DURATION_MS,
  ENEMY_ARRIVAL_INITIAL_SCALE,
  ENEMY_ARRIVAL_MAX_DROP_PX,
  getClashHeraldCopy,
  isMidProgressCombat,
  shouldSuppressCombatEntry,
} from "../components/Combat/combatTransitions";
import { CombatPhaseTrack } from "../components/Combat/CombatPhaseTrack";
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

function makeEnemy(overrides: Partial<ClientCombatEnemy> = {}): ClientCombatEnemy {
  return {
    instanceId: "diggers_0",
    enemyId: ENEMY_DIGGERS,
    name: "Diggers",
    color: "green",
    attack: 3,
    attackElement: ELEMENT_PHYSICAL,
    armor: 3,
    effectiveArmor: 3,
    fame: 2,
    resistances: [],
    effectiveResistances: [],
    abilities: [],
    attacks: null,
    isBlocked: false,
    isDefeated: false,
    isVolkare: false,
    isFactionLeader: false,
    ...overrides,
  };
}

function makeCombat(overrides: Partial<ClientCombatState> = {}): ClientCombatState {
  return {
    phase: COMBAT_PHASE_RANGED_SIEGE,
    enemies: [makeEnemy()],
    woundsThisCombat: 0,
    fameGained: 0,
    isAtFortifiedSite: false,
    isWallFortified: false,
    isCombatWon: false,
    isGhostlyAttack: false,
    ...overrides,
  } as ClientCombatState;
}

describe("Pass 7 Wave 2 — Combat Entry, Phase Shifts & Exit Choreography", () => {
  beforeEach(() => {
    setMuted(false);
    resetAudioSynthForTests();
  });

  afterEach(() => {
    resetAudioSynthForTests();
  });

  describe("Asset export & combatTransitions pure guards", () => {
    it("exports bespoke combatClashCrest asset from UI_ART as standalone WebP URL", () => {
      expect(typeof UI_ART.combatClashCrest).toBe("string");
      expect(UI_ART.combatClashCrest).toContain(".webp");
      expect(UI_ART.combatClashCrest.startsWith("data:")).toBe(false);
    });

    it("detects Undo events and suppresses entry herald/slams on Undo, replay, or mid-progress combat", () => {
      const undoEvents = [{ type: "undone", player_id: "player_1" }] as unknown as RustEvent[];
      const freshCombat = makeCombat();
      expect(didArriveViaUndo(undefined)).toBe(false);
      expect(didArriveViaUndo([])).toBe(false);
      expect(didArriveViaUndo(undoEvents)).toBe(true);

      expect(shouldSuppressCombatEntry({ combat: freshCombat })).toBe(false);
      expect(shouldSuppressCombatEntry({ combat: freshCombat, events: undoEvents })).toBe(true);
      expect(shouldSuppressCombatEntry({ combat: freshCombat, isReplay: true })).toBe(true);

      expect(isMidProgressCombat(makeCombat({ phase: COMBAT_PHASE_BLOCK }))).toBe(true);
      expect(isMidProgressCombat(makeCombat({ woundsThisCombat: 1 }))).toBe(true);
      expect(isMidProgressCombat(makeCombat({ enemies: [makeEnemy({ isBlocked: true })] }))).toBe(true);
      expect(isMidProgressCombat(makeCombat({ enemies: [makeEnemy({ isDefeated: true })] }))).toBe(true);
      expect(isMidProgressCombat(freshCombat)).toBe(false);
    });

    it("derives Clash Herald copy and fortification modifier chip cleanly", () => {
      expect(getClashHeraldCopy(makeCombat({ enemies: [makeEnemy({ color: "violet" })] }))).toEqual({
        headline: "TO ARMS",
        badge: null,
      });
      expect(getClashHeraldCopy(makeCombat())).toEqual({
        headline: "RAMPAGING CLASH",
        badge: null,
      });
      expect(getClashHeraldCopy(makeCombat({ isAtFortifiedSite: true }))).toEqual({
        headline: "FORTIFIED ASSAULT",
        badge: "Fortified site",
      });
      expect(getClashHeraldCopy(makeCombat({ isAtFortifiedSite: true, isWallFortified: true }))).toEqual({
        headline: "FORTIFIED ASSAULT",
        badge: "Fortified site + wall",
      });
      expect(
        getClashHeraldCopy(
          makeCombat({
            enemies: [makeEnemy({ isFactionLeader: true, enemyId: ENEMY_ORC_SUMMONERS })],
            isAtFortifiedSite: true,
          }),
        ),
      ).toEqual({
        headline: "CITY SIEGE",
        badge: "Fortified site",
      });
    });

    it("clamps enemy arrival drop/scale/stagger within 1280x600 safe bounds (<= 560ms for 6 enemies)", () => {
      expect(ENEMY_ARRIVAL_INITIAL_SCALE).toBeLessThanOrEqual(1.18);
      expect(computeEnemyArrivalDropPx(80)).toBe(ENEMY_ARRIVAL_MAX_DROP_PX);
      expect(computeEnemyArrivalDropPx(40)).toBe(24);
      const stagger6 = computeEnemyArrivalStaggerMs(6);
      expect(stagger6).toBeLessThanOrEqual(70);
      const lastLandingMs = ENEMY_ARRIVAL_BASE_DELAY_MS + 5 * stagger6 + ENEMY_ARRIVAL_DURATION_MS;
      expect(lastLandingMs).toBeLessThanOrEqual(560);
    });

    it("keeps combatSessionKey stable across mid-combat state updates and blocks/defeats", () => {
      const k1 = computeCombatSessionKey(makeCombat({ phase: COMBAT_PHASE_RANGED_SIEGE }));
      const k2 = computeCombatSessionKey(
        makeCombat({
          phase: COMBAT_PHASE_ATTACK,
          woundsThisCombat: 2,
          enemies: [makeEnemy({ isBlocked: true, isDefeated: true })],
        }),
      );
      expect(k1).toBe(k2);
    });
  });

  describe("CombatClashHerald lifecycle", () => {
    it("is always pointer-events: none + aria-hidden, cycles entering -> holding -> exiting, and unmounts via onDone", async () => {
      const onDone = mock(() => {});
      const dom = mountInDom(
        <CombatClashHerald
          headline="FORTIFIED ASSAULT"
          badge="Fortified site"
          anchorTopPx={240}
          onDone={onDone}
          enterMs={20}
          holdMs={25}
          exitMs={25}
        />,
      );
      try {
        const wrap = dom.query('[data-testid="combat-clash-herald-wrap"]') as HTMLElement;
        const herald = dom.query('[data-testid="combat-clash-herald"]') as HTMLElement;
        expect(wrap.getAttribute("aria-hidden")).toBe("true");
        expect(wrap.style.pointerEvents).toBe("none");
        expect(herald.getAttribute("data-herald-phase")).toBe("entering");
        expect(herald.textContent).toContain("FORTIFIED ASSAULT");
        expect(dom.query('[data-testid="combat-clash-herald-badge"]')?.textContent).toContain(
          "Fortified site",
        );
        const crestImg = dom.query(".combat-clash-herald__crest") as HTMLImageElement;
        expect(crestImg.getAttribute("src")).toBe(UI_ART.combatClashCrest);
        expect(crestImg.getAttribute("src")).not.toBe(UI_ART.combatDefeatedSeal);

        await act(async () => {
          await sleep(30);
        });
        expect(herald.getAttribute("data-herald-phase")).toBe("holding");

        await act(async () => {
          await sleep(25);
        });
        expect(herald.getAttribute("data-herald-phase")).toBe("exiting");

        await act(async () => {
          await sleep(35);
        });
        expect(onDone).toHaveBeenCalledTimes(1);
      } finally {
        dom.unmount();
      }
    });

    it("starts static in holding phase under prefers-reduced-motion: reduce", async () => {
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
      const onDone = mock(() => {});

      try {
        act(() => {
          root.render(<CombatClashHerald headline="TO ARMS" onDone={onDone} />);
        });
        const herald = container.querySelector(
          '[data-testid="combat-clash-herald"]',
        ) as unknown as HTMLElement;
        expect(herald.getAttribute("data-herald-phase")).toBe("holding");
      } finally {
        act(() => {
          root.unmount();
        });
        session.restore();
      }
    });
  });

  describe("CombatExitOverlay Victory vs Dissolve", () => {
    it("renders Victory crest with immediate pointer-events: none in victory mode and unmounts cleanly", async () => {
      const onDone = mock(() => {});
      const dom = mountInDom(
        <CombatExitOverlay mode={COMBAT_EXIT_MODE_VICTORY} onDone={onDone} durationMs={35} />,
      );
      try {
        const overlay = dom.query('[data-testid="combat-exit-overlay"]') as HTMLElement;
        expect(overlay.style.pointerEvents).toBe("none");
        expect(overlay.getAttribute("aria-hidden")).toBe("true");
        expect(overlay.getAttribute("data-exit-mode")).toBe("victory");
        expect(dom.query('[data-testid="combat-victory-crest"]')).not.toBeNull();
        expect(overlay.textContent).toContain("Victory");
        await act(async () => {
          await sleep(55);
        });
        expect(onDone).toHaveBeenCalledTimes(1);
      } finally {
        dom.unmount();
      }
    });

    it("omits Victory crest in dissolve mode (Undo / retreat / non-won exit)", async () => {
      const onDone = mock(() => {});
      const dom = mountInDom(
        <CombatExitOverlay mode={COMBAT_EXIT_MODE_DISSOLVE} onDone={onDone} durationMs={30} />,
      );
      try {
        const overlay = dom.query('[data-testid="combat-exit-overlay"]') as HTMLElement;
        expect(overlay.style.pointerEvents).toBe("none");
        expect(overlay.getAttribute("data-exit-mode")).toBe("dissolve");
        expect(dom.query('[data-testid="combat-victory-crest"]')).toBeNull();
        await act(async () => {
          await sleep(45);
        });
        expect(onDone).toHaveBeenCalledTimes(1);
      } finally {
        dom.unmount();
      }
    });

    it("cancels pending exit timer cleanly on rapid unmount / re-entry", async () => {
      const onDone = mock(() => {});
      const dom = mountInDom(
        <CombatExitOverlay mode={COMBAT_EXIT_MODE_VICTORY} onDone={onDone} durationMs={30} />,
      );
      dom.unmount();
      await sleep(60);
      expect(onDone).not.toHaveBeenCalled();
    });
  });

  describe("CombatPhaseTrack, Audio cues & CSS invariants", () => {
    it("renders keyed instruction crossfade class and lit connectors on phase advance", () => {
      const dom = mountInDom(<CombatPhaseTrack phase={COMBAT_PHASE_ASSIGN_DAMAGE} />);
      try {
        const instruction = dom.query(".phase-track__instruction") as HTMLElement;
        expect(instruction.classList.contains("phase-track__instruction--fade")).toBe(true);
        expect(dom.queryAll(".phase-track__connector--lit").length).toBe(2);
      } finally {
        dom.unmount();
      }
    });

    it("registers and safely synthesizes combatEnter and combatPhaseShift cues", () => {
      const synthEvents = getSynthSoundEvents();
      expect(synthEvents).toContain("combatEnter");
      expect(synthEvents).toContain("combatPhaseShift");
      expect(getSoundAssignment("combatEnter").soundIds).toEqual([]);
      expect(getSoundAssignment("combatPhaseShift").soundIds).toEqual([]);
      expect(SOUND_EVENT_LABELS.combatEnter).toBeTruthy();
      expect(SOUND_EVENT_LABELS.combatPhaseShift).toBeTruthy();
      expect(() => triggerSynthSound("combatEnter", 1.0)).not.toThrow();
      expect(() => triggerSynthSound("combatPhaseShift", 1.0)).not.toThrow();
      expect(() => playSound("combatEnter")).not.toThrow();
      expect(() => playSound("combatPhaseShift")).not.toThrow();
    });

    it("keeps Wave 2 CSS files free of backdrop-filter / transition: all and anchors InteractiveCombatBanner to measured var(--combat-phase-bottom)", () => {
      const stripComments = (css: string) => css.replace(/\/\*[\s\S]*?\*\//g, "");
      const combatDir = resolve(import.meta.dir, "../components/Combat");
      for (const file of [
        "CombatClashHerald.css",
        "CombatExitOverlay.css",
        "CombatPhaseTrack.css",
        "InteractiveCombatBanner.css",
      ]) {
        const css = stripComments(readFileSync(resolve(combatDir, file), "utf8"));
        expect(css).not.toMatch(/backdrop-filter/i);
        expect(css).not.toMatch(/transition\s*:\s*all\b/i);
      }
      const bannerCss = readFileSync(resolve(combatDir, "InteractiveCombatBanner.css"), "utf8");
      expect(bannerCss).toContain("var(--combat-phase-bottom");

      const enemyCardSrc = readFileSync(resolve(combatDir, "PixiEnemyCard.tsx"), "utf8");
      const arrivedIdx = enemyCardSrc.indexOf("arrived.add(id);");
      const timeoutIdx = enemyCardSrc.indexOf("scheduleTimeout(() => {", arrivedIdx);
      expect(arrivedIdx).toBeGreaterThan(-1);
      expect(timeoutIdx).toBeGreaterThan(-1);
      // Verify synchronous mark happens BEFORE scheduleTimeout callback inside the entry block
      const entrySlice = enemyCardSrc.slice(
        enemyCardSrc.indexOf("Mark arrived SYNCHRONOUSLY"),
        enemyCardSrc.indexOf("ENTRY_DELAY_MS + cardIndex"),
      );
      expect(entrySlice.indexOf("arrived.add(id)")).toBeLessThan(
        entrySlice.indexOf("scheduleTimeout("),
      );
    });
  });
});
