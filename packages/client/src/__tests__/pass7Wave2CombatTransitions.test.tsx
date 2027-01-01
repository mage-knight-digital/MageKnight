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
import type { ClientCombatEnemy, ClientCombatState, ClientMapState } from "../rust/types";
import {
  CombatClashHerald,
} from "../components/Combat/CombatClashHerald";
import {
  COMBAT_EXIT_MODE_DISSOLVE,
  COMBAT_EXIT_MODE_VICTORY,
  CombatExitOverlay,
} from "../components/Combat/CombatExitOverlay";
import {
  CLASH_HERALD_DELAY_MS,
  CLASH_HERALD_ENTER_MS,
  CLASH_HERALD_HOLD_MS,
  computeCombatSessionKey,
  computeEnemyArrivalBaseDelayMs,
  computeEnemyArrivalDropPx,
  computeEnemyArrivalStaggerMs,
  didArriveViaUndo,
  ENEMY_ARRIVAL_BASE_DELAY_MS,
  ENEMY_ARRIVAL_DURATION_MS,
  ENEMY_ARRIVAL_INITIAL_SCALE,
  ENEMY_ARRIVAL_MAX_DROP_PX,
  getClashHeraldCopy,
  isMidProgressCombat,
  resolveCombatFocusHex,
  shouldSuppressCombatEntry,
} from "../components/Combat/combatTransitions";
import { CombatPhaseTrack } from "../components/Combat/CombatPhaseTrack";
import { clampCameraCenter, createInitialCameraState } from "../components/GameBoard/pixi/camera";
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

    it("detects Undo only on the most recent event and re-enables entry herald on subsequent attacks", () => {
      const undoEvents = [{ type: "undone", player_id: "player_1" }] as unknown as RustEvent[];
      const undoThenAttack = [
        { type: "undone", player_id: "player_1" },
        { type: "combat_started", player_id: "player_1" },
      ] as unknown as RustEvent[];
      const freshCombat = makeCombat();
      expect(didArriveViaUndo(undefined)).toBe(false);
      expect(didArriveViaUndo([])).toBe(false);
      expect(didArriveViaUndo(undoEvents)).toBe(true);
      expect(didArriveViaUndo(undoThenAttack)).toBe(false);

      expect(shouldSuppressCombatEntry({ combat: freshCombat })).toBe(false);
      expect(shouldSuppressCombatEntry({ combat: freshCombat, events: undoEvents })).toBe(true);
      expect(shouldSuppressCombatEntry({ combat: freshCombat, events: undoThenAttack })).toBe(false);
      expect(shouldSuppressCombatEntry({ combat: freshCombat, isReplay: true })).toBe(true);

      expect(isMidProgressCombat(makeCombat({ phase: COMBAT_PHASE_BLOCK }))).toBe(true);
      expect(isMidProgressCombat(makeCombat({ woundsThisCombat: 1 }))).toBe(true);
      expect(isMidProgressCombat(makeCombat({ enemies: [makeEnemy({ isBlocked: true })] }))).toBe(true);
      expect(isMidProgressCombat(makeCombat({ enemies: [makeEnemy({ isDefeated: true })] }))).toBe(true);
      expect(isMidProgressCombat(freshCombat)).toBe(false);
    });

    it("resolves combat focus hex across site assault, adjacent rampaging enemy, and fallback", () => {
      const diggersCombat = makeCombat({ enemies: [makeEnemy({ enemyId: ENEMY_DIGGERS })] });
      const summonersCombat = makeCombat({
        enemies: [makeEnemy({ enemyId: ENEMY_ORC_SUMMONERS })],
      });
      const baseHex = {
        terrain: "plains",
        tileId: "tile_1",
        site: null,
        rampagingEnemies: [],
        ruinsToken: null,
        shieldTokens: [],
      };
      const map = {
        hexes: {
          "0,0": {
            ...baseHex,
            coord: { q: 0, r: 0 },
            enemies: [],
          },
          "1,0": {
            ...baseHex,
            coord: { q: 1, r: 0 },
            enemies: [{ color: "green", isRevealed: true, tokenId: `${ENEMY_DIGGERS}_1` }],
          },
          "0,1": {
            ...baseHex,
            coord: { q: 0, r: 1 },
            enemies: [{ color: "brown", isRevealed: true, tokenId: `${ENEMY_ORC_SUMMONERS}_2` }],
          },
        },
        tiles: [],
      } as unknown as ClientMapState;

      // Adjacent rampaging engagement matches exact combat enemyId -> (1, 0)
      expect(resolveCombatFocusHex(map, { q: 0, r: 0 }, diggersCombat)).toEqual({ q: 1, r: 0 });
      // Site assault on player's own hex takes top priority over adjacent hex
      expect(resolveCombatFocusHex(map, { q: 0, r: 1 }, summonersCombat)).toEqual({ q: 0, r: 1 });
      // Missing map falls back to player position
      expect(resolveCombatFocusHex(null, { q: 2, r: -1 }, diggersCombat)).toEqual({ q: 2, r: -1 });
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

    it("sequences enemy arrival slams cleanly after the Clash Herald within safe 1280x600 bounds", () => {
      expect(ENEMY_ARRIVAL_INITIAL_SCALE).toBeLessThanOrEqual(1.45);
      expect(computeEnemyArrivalDropPx(80)).toBe(ENEMY_ARRIVAL_MAX_DROP_PX);
      expect(computeEnemyArrivalDropPx(40)).toBeCloseTo(32.8, 1);
      expect(ENEMY_ARRIVAL_BASE_DELAY_MS).toBeGreaterThanOrEqual(
        CLASH_HERALD_DELAY_MS + CLASH_HERALD_ENTER_MS + CLASH_HERALD_HOLD_MS - 40,
      );
      expect(computeEnemyArrivalBaseDelayMs(CLASH_HERALD_DELAY_MS)).toBe(ENEMY_ARRIVAL_BASE_DELAY_MS);
      expect(computeEnemyArrivalBaseDelayMs(0)).toBe(CLASH_HERALD_ENTER_MS + CLASH_HERALD_HOLD_MS - 20);
      const stagger6 = computeEnemyArrivalStaggerMs(6);
      expect(stagger6).toBeLessThanOrEqual(95);
      const lastLandingMs = ENEMY_ARRIVAL_BASE_DELAY_MS + 5 * stagger6 + ENEMY_ARRIVAL_DURATION_MS;
      expect(lastLandingMs).toBeLessThanOrEqual(1650);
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
          enterMs={30}
          holdMs={60}
          exitMs={40}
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

    it("delays mounting while delayMs > 0 so beat 1 map focus stays uncluttered", async () => {
      const onDone = mock(() => {});
      const dom = mountInDom(
        <CombatClashHerald
          headline="TO ARMS"
          onDone={onDone}
          delayMs={35}
          enterMs={15}
          holdMs={15}
          exitMs={15}
        />,
      );
      try {
        expect(dom.query('[data-testid="combat-clash-herald"]')).toBeNull();
        await act(async () => {
          await sleep(45);
        });
        expect(dom.query('[data-testid="combat-clash-herald"]')).not.toBeNull();
        await act(async () => {
          await sleep(60);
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

    it("defers CombatPhaseTrack entrance via --phase-track-delay when entryDelayMs is set", () => {
      const delayed = mountInDom(
        <CombatPhaseTrack phase={COMBAT_PHASE_RANGED_SIEGE} entryDelayMs={940} />,
      );
      try {
        const el = delayed.query(".phase-track") as HTMLElement;
        expect(el.style.getPropertyValue("--phase-track-delay")).toBe("940ms");
      } finally {
        delayed.unmount();
      }

      const immediate = mountInDom(<CombatPhaseTrack phase={COMBAT_PHASE_RANGED_SIEGE} />);
      try {
        const el = immediate.query(".phase-track") as HTMLElement;
        expect(el.style.getPropertyValue("--phase-track-delay")).toBe("");
      } finally {
        immediate.unmount();
      }
    });

    it("clamps camera targetCenter against targetZoom so zoomed-out combat plunge preserves the engaged hex", () => {
      const camera = createInitialCameraState();
      camera.screenWidth = 1440;
      camera.screenHeight = 900;
      camera.minZoom = 0.25;
      camera.bounds = { minX: -900, maxX: 900, minY: -600, maxY: 600 };
      camera.zoom = 0.45;
      camera.targetZoom = 1.32;
      camera.targetCenter = { x: 260, y: -140 };

      clampCameraCenter(camera);

      expect(camera.targetCenter.x).toBe(260);
      expect(camera.targetCenter.y).toBe(-140);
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

      const phaseCss = readFileSync(resolve(combatDir, "CombatPhaseTrack.css"), "utf8");
      expect(phaseCss).toMatch(/phase-track-arrive[^;]*backwards/);
      expect(phaseCss).not.toMatch(/phase-track-arrive[^;]*\bboth\b/);

      const clashCss = readFileSync(resolve(combatDir, "CombatClashHerald.css"), "utf8");
      for (const selector of [
        ".combat-clash-herald__ring",
        ".combat-clash-herald__slash",
        ".combat-clash-herald__crest",
        ".combat-clash-herald__plaque",
      ]) {
        expect(clashCss).toContain(`[data-herald-phase="holding"] ${selector}`);
      }

      const enemyCardSrc = readFileSync(resolve(combatDir, "PixiEnemyCard.tsx"), "utf8");
      expect(enemyCardSrc).toContain("arrivalDeadlinesRef");
      expect(enemyCardSrc).toContain("entryTimersRef");
      expect(enemyCardSrc).toContain("remainingMs");
    });
  });
});
