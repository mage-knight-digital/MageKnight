import { beforeAll, describe, expect, it, spyOn } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { act } from "react";
import { getYoga, LayoutSystem } from "@pixi/layout";
import { Assets, Container, Texture } from "pixi.js";
import {
  COMBAT_PHASE_ASSIGN_DAMAGE,
  COMBAT_PHASE_ATTACK,
  COMBAT_PHASE_BLOCK,
  ELEMENT_COLD_FIRE,
  ELEMENT_FIRE,
  ELEMENT_ICE,
  ELEMENT_PHYSICAL,
  ENEMY_DIGGERS,
  ENEMY_GUARDSMEN,
  ENEMY_PROWLERS,
  MANA_BLUE,
  MANA_RED,
} from "@mage-knight/shared";
import { CombatPhaseTrack } from "../src/components/Combat/CombatPhaseTrack";
import {
  CombatVfxPool,
  IMPACT_ELEMENT_SIEGE,
  type CombatImpactElement,
} from "../src/components/Combat/combatVfx";
import { ENEMY_PLATE_BAND3_HEIGHT } from "../src/components/Combat/combatLayout";
import { PixiEnemyCard, type EnemyCardData } from "../src/components/Combat/PixiEnemyCard";
import { PixiEnemyTokens } from "../src/components/Combat/PixiEnemyTokens";
import {
  disposeScreenEffectsTextures,
  EFFECT_ATTACK,
  EFFECT_BLOCK,
  EFFECT_DAMAGE,
  PixiScreenEffects,
  resolveCombatShakeSpec,
} from "../src/components/Combat/PixiScreenEffects";
import {
  DEV_VFX_PREVIEW_BLOCK,
  DEV_VFX_PREVIEW_DEFEAT,
  DEV_VFX_PREVIEW_VICTORY,
  DEV_VFX_PREVIEW_WOUND,
  dispatchDevCombatVfxPreview,
  resolveAttackImpactElement,
  resolveBlockImpactElement,
  useCombatEffects,
  type CombatEffectsState,
} from "../src/components/Combat/useCombatEffects";
import { PlaytestTab } from "../src/components/DebugPanel/PlaytestTab";
import { AnimationManager } from "../src/components/GameBoard/pixi/animations";
import { TurnActions } from "../src/components/TurnActions/TurnActions";
import { AnimationDispatcherProvider } from "../src/contexts/AnimationDispatcherContext";
import { GameContext } from "../src/contexts/GameContext";
import { GameIntroProvider } from "../src/contexts/GameIntroContext";
import { PixiAppProvider } from "../src/contexts/PixiAppContext";
import type { ClientCombatAccumulator, ClientCombatState } from "../src/rust/types";
import * as audioManager from "../src/utils/audioManager";
import * as audioSynth from "../src/utils/audioSynth";
import {
  MAX_COMBAT_PARTICLES_GPU,
  MAX_COMBAT_PARTICLES_SW,
} from "../src/utils/juiceCapabilities";
import { PIXI_Z_INDEX } from "../src/utils/pixiLayers";
import { setSoftwareWebGLRendererForTests } from "../src/utils/webglCapabilities";
import {
  createCombatEnemy,
  createCombatState,
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
  createZeroCombatAccumulator,
} from "./helpers/clientStateFixtures";
import { mountInDom } from "./helpers/domTestHarness";
import {
  createMockPixiApp,
  createPixiDomHarness,
  PixiTestBinder,
} from "./helpers/pixiDomHarness";

const CLIENT_SRC = resolve(import.meta.dir, "../src");

function withReducedMotion(enabled: boolean, fn: () => void): void {
  const prevWindow = globalThis.window;
  const targetWindow = (prevWindow ?? {}) as Window & { matchMedia?: typeof window.matchMedia };
  const prevMatchMedia = targetWindow.matchMedia;
  targetWindow.matchMedia = ((query: string) =>
    ({
      matches: enabled && query.includes("prefers-reduced-motion"),
      media: query,
      onchange: null,
      addListener: () => {},
      removeListener: () => {},
      addEventListener: () => {},
      removeEventListener: () => {},
      dispatchEvent: () => false,
    }) as MediaQueryList);
  if (!prevWindow) {
    Object.defineProperty(globalThis, "window", { value: targetWindow, configurable: true });
  }
  try {
    fn();
  } finally {
    if (!prevWindow) {
      Reflect.deleteProperty(globalThis, "window");
    } else {
      targetWindow.matchMedia = prevMatchMedia;
    }
  }
}

describe("Pass 6 Wave 2: Combat Impact, Elemental VFX, Recoil, Lethal Snap & Defeat Payoffs", () => {
  beforeAll(async () => {
    if (!getYoga()) {
      const layoutSystem = new LayoutSystem();
      await layoutSystem.init({
        layout: { autoUpdate: false, enableDebug: false, debugModificationCount: 0, throttle: 0 },
      });
    }
  });

  describe("1. Wave 1 P2 polish: audioManager manaInfuse 80ms dedup window", () => {
    it("deduplicates simultaneous manaInfuse triggers within 80ms and allows subsequent triggers >= 80ms", () => {
      const synthSpy = spyOn(audioSynth, "triggerSynthSound").mockImplementation(() => true);
      const origNow = performance.now.bind(performance);
      let fakeNow = 5000;
      performance.now = () => fakeNow;
      audioManager.setMuted(false);
      audioManager.setMasterVolume(1);
      audioManager.resetManaInfuseDedupForTests();

      try {
        audioManager.playSound("manaInfuse", { manaColor: MANA_RED });
        fakeNow += 25;
        audioManager.playSound("manaInfuse", { manaColor: MANA_RED });
        fakeNow += 45; // 70ms total (< 80ms)
        audioManager.playSound("manaInfuse", { manaColor: MANA_BLUE });
        expect(synthSpy).toHaveBeenCalledTimes(1);

        // Advance past 80ms window -> rings cleanly again
        fakeNow += 15; // 85ms since first call
        audioManager.playSound("manaInfuse", { manaColor: MANA_BLUE });
        expect(synthSpy).toHaveBeenCalledTimes(2);
      } finally {
        performance.now = origNow;
        synthSpy.mockRestore();
        audioManager.resetManaInfuseDedupForTests();
      }
    });
  });

  describe("2. useCombatEffects rich diffing, element priority, multi-kill Fame & combat SFX", () => {
    it("resolves dominant attack & block elements with Siege > ColdFire > Fire > Ice > Physical priority", () => {
      const zero = createZeroCombatAccumulator();

      const siegeAcc: ClientCombatAccumulator = {
        ...zero,
        attack: {
          ...zero.attack,
          siege: 5,
          siegeElements: { physical: 5, fire: 0, ice: 0, coldFire: 0 },
        },
      };
      expect(resolveAttackImpactElement(siegeAcc, zero)).toBe(IMPACT_ELEMENT_SIEGE);

      const fireAcc: ClientCombatAccumulator = {
        ...zero,
        attack: {
          ...zero.attack,
          normal: 6,
          normalElements: { physical: 2, fire: 4, ice: 0, coldFire: 0 },
        },
      };
      expect(resolveAttackImpactElement(fireAcc, zero)).toBe(ELEMENT_FIRE);

      const coldFireAcc: ClientCombatAccumulator = {
        ...zero,
        attack: {
          ...zero.attack,
          ranged: 6,
          rangedElements: { physical: 0, fire: 3, ice: 0, coldFire: 3 },
        },
      };
      // Tie between coldFire=3 and fire=3 breaks in favor of cold_fire
      expect(resolveAttackImpactElement(coldFireAcc, zero)).toBe(ELEMENT_COLD_FIRE);

      const iceBlockAcc: ClientCombatAccumulator = {
        ...zero,
        block: 4,
        blockElements: { physical: 1, fire: 0, ice: 3, coldFire: 0 },
      };
      expect(resolveBlockImpactElement(iceBlockAcc, zero)).toBe(ELEMENT_ICE);
      expect(resolveAttackImpactElement(zero, zero)).toBe(ELEMENT_PHYSICAL);
    });

    it("tracks multi-kill defeatedFameById, justWonCombat, woundDelta, justDamagedByIds, and fires staggered procedural combat SFX", async () => {
      const playSpy = spyOn(audioManager, "playSound").mockImplementation(() => {});
      let latest!: CombatEffectsState;

      function Probe({
        combat,
        acc,
      }: {
        readonly combat: ClientCombatState;
        readonly acc: ClientCombatAccumulator;
      }) {
        latest = useCombatEffects(combat, acc);
        return null;
      }

      const e0 = createCombatEnemy({
        instanceId: "enemy_0",
        enemyId: ENEMY_DIGGERS,
        name: "Diggers",
        fame: 2,
        attacksDamageRemaining: [
          { totalDamage: 3, remainingDamage: 3, element: ELEMENT_PHYSICAL, isBrutal: false, isPoison: false, isParalyze: false },
        ],
      });
      const e1 = createCombatEnemy({
        instanceId: "enemy_1",
        enemyId: ENEMY_PROWLERS,
        name: "Prowlers",
        fame: 3,
      });
      const zeroAcc = createZeroCombatAccumulator();
      const fireAcc: ClientCombatAccumulator = {
        ...zeroAcc,
        attack: {
          ...zeroAcc.attack,
          normal: 8,
          normalElements: { physical: 2, fire: 6, ice: 0, coldFire: 0 },
        },
      };

      const startCombat = createCombatState({
        phase: COMBAT_PHASE_ASSIGN_DAMAGE,
        enemies: [e0, e1],
        woundsThisCombat: 0,
        fameGained: 0,
        isCombatWon: false,
      });
      const dom = mountInDom(<Probe combat={startCombat} acc={zeroAcc} />);

      try {
        // Step A: Wound lands from enemy_0 (remainingDamage drops 3 -> 0, wounds 0 -> 1)
        const afterWound = createCombatState({
          phase: COMBAT_PHASE_ASSIGN_DAMAGE,
          enemies: [
            {
              ...e0,
              attacksDamageRemaining: [
                { totalDamage: 3, remainingDamage: 0, element: ELEMENT_PHYSICAL, isBrutal: false, isPoison: false, isParalyze: false },
              ],
            },
            e1,
          ],
          woundsThisCombat: 1,
          fameGained: 0,
          isCombatWon: false,
        });
        dom.render(<Probe combat={afterWound} acc={fireAcc} />);
        expect(latest.effect).toBe(EFFECT_DAMAGE);
        expect(latest.woundDelta).toBe(1);
        expect(latest.justDamagedByIds).toEqual(["enemy_0"]);
        expect(playSpy.mock.calls.map(([ev]) => ev)).toContain("combatWound");

        // Step B: Multi-kill Fire attack defeats BOTH enemies & wins combat!
        playSpy.mockClear();
        const afterMultiKill = createCombatState({
          phase: COMBAT_PHASE_ATTACK,
          enemies: [
            { ...e0, isDefeated: true },
            { ...e1, isDefeated: true },
          ],
          woundsThisCombat: 1,
          fameGained: 5,
          isCombatWon: true,
        });
        dom.render(<Probe combat={afterMultiKill} acc={zeroAcc} />);
        expect(latest.effect).toBe(EFFECT_ATTACK);
        expect(latest.impactElement).toBe(ELEMENT_FIRE);
        expect(latest.justDefeatedIds).toEqual(["enemy_0", "enemy_1"]);
        expect(latest.defeatedFameById).toEqual({ enemy_0: 2, enemy_1: 3 });
        expect(latest.fameDelta).toBe(5);
        expect(latest.justWonCombat).toBe(true);
        // Immediate element hit sound fired synchronously
        expect(playSpy.mock.calls.map(([ev]) => ev)).toContain("combatHitFire");

        // Staggered combatDefeat (+55ms) and combatVictory (+140ms) fire on schedule
        await new Promise((resolve) => setTimeout(resolve, 180));
        const called = playSpy.mock.calls.map(([ev]) => ev);
        expect(called).toContain("combatDefeat");
        expect(called).toContain("combatVictory");
      } finally {
        playSpy.mockRestore();
        dom.unmount();
      }
    });
  });

  describe("3. CombatVfxPool zero-allocation caps, SwiftShader scaling, idle zero-draw & reduced-motion", () => {
    it("enforces GPU/SwiftShader caps, early-returns on idle, and degrades to zero particles under reduced-motion", () => {
      const parent = new Container();
      const pool = new CombatVfxPool(parent);
      const clearSpy = spyOn(pool.graphics, "clear");

      try {
        // Idle early-return: zero clear() / draw calls when activeCount === 0
        expect(pool.isIdle).toBe(true);
        pool.update(16);
        pool.update(16);
        expect(clearSpy).toHaveBeenCalledTimes(0);

        // GPU mode: spawns all 5 elements + shatter + shield clang + victory embers, capped at 120
        setSoftwareWebGLRendererForTests(false);
        withReducedMotion(false, () => {
          const elements: readonly CombatImpactElement[] = [
            ELEMENT_PHYSICAL,
            ELEMENT_FIRE,
            ELEMENT_ICE,
            ELEMENT_COLD_FIRE,
            IMPACT_ELEMENT_SIEGE,
          ];
          for (const el of elements) {
            pool.spawnElementalBurst(el, 200, 200, 48);
          }
          pool.spawnShieldClang(300, 200, 48);
          pool.spawnDefeatShatter(400, 200, 48);
          pool.spawnVictoryEmbers(1280, 800);
          pool.spawnVictoryEmbers(1280, 800);
          expect(pool.activeParticleCount).toBeLessThanOrEqual(MAX_COMBAT_PARTICLES_GPU);
          expect(pool.activeParticleCount).toBe(MAX_COMBAT_PARTICLES_GPU);
          expect(pool.activeShapeCount).toBeGreaterThan(0);

          // Advance past max particle/shape lifetime -> returns cleanly to idle with 0 draw calls after
          for (let step = 0; step < 15; step++) {
            pool.update(50);
          }
          expect(pool.isIdle).toBe(true);
          clearSpy.mockClear();
          pool.update(16);
          expect(clearSpy).toHaveBeenCalledTimes(0);
        });

        // SwiftShader mode: 0.4x burst density & hard cap at 48
        setSoftwareWebGLRendererForTests(true);
        withReducedMotion(false, () => {
          pool.spawnVictoryEmbers(1280, 800);
          expect(pool.activeParticleCount).toBe(10); // ceil(24 * 0.4) = 10

          for (let i = 0; i < 6; i++) {
            pool.spawnElementalBurst(ELEMENT_FIRE, 200, 200, 48);
          }
          expect(pool.activeParticleCount).toBeLessThanOrEqual(MAX_COMBAT_PARTICLES_SW);
          pool.clear();
        });

        // Reduced motion: 0 particles spawned; elemental hit spawns only static 140ms rim pulse shape
        setSoftwareWebGLRendererForTests(false);
        withReducedMotion(true, () => {
          pool.spawnElementalBurst(ELEMENT_ICE, 200, 200, 48);
          pool.spawnShieldClang(300, 200, 48);
          pool.spawnDefeatShatter(400, 200, 48);
          pool.spawnVictoryEmbers(1280, 800);
          expect(pool.activeParticleCount).toBe(0);
          expect(pool.activeShapeCount).toBe(2); // 1 elemental pulse + 1 block pulse
          pool.update(200);
          expect(pool.isIdle).toBe(true);
        });
      } finally {
        clearSpy.mockRestore();
        setSoftwareWebGLRendererForTests(null);
        pool.destroy();
        parent.destroy({ children: true });
      }
    });
  });

  describe("4. PixiScreenEffects radial crimson edge-vignette & zeroed combat stage micro-shake", () => {
    it("shakes strictly combat stage containers (never HAND/PLAY_AREA), zeroes on complete/unmount, and respects reduced-motion", async () => {
      expect(resolveCombatShakeSpec({ activeEffect: EFFECT_BLOCK })).toEqual({
        amplitude: 2.5,
        durationMs: 140,
        horizontalOnly: true,
      });
      expect(resolveCombatShakeSpec({ activeEffect: EFFECT_ATTACK, impactElement: ELEMENT_PHYSICAL, defeatedCount: 1 })).toEqual({
        amplitude: 4.5,
        durationMs: 190,
        horizontalOnly: false,
      });
      expect(resolveCombatShakeSpec({ activeEffect: EFFECT_ATTACK, impactElement: IMPACT_ELEMENT_SIEGE, defeatedCount: 1 })).toEqual({
        amplitude: 5.5,
        durationMs: 220,
        horizontalOnly: false,
      });
      expect(resolveCombatShakeSpec({ activeEffect: EFFECT_DAMAGE })).toEqual({
        amplitude: 6.0,
        durationMs: 240,
        horizontalOnly: false,
      });

      const harness = createPixiDomHarness({ width: 1280, height: 800 });
      const { app, overlayLayer } = createMockPixiApp(1280, 800);
      const battleground = new Container();
      battleground.label = "battleground";
      battleground.zIndex = PIXI_Z_INDEX.COMBAT_BACKGROUND;
      const enemyCards = new Container();
      enemyCards.label = "enemy-cards-test";
      enemyCards.zIndex = PIXI_Z_INDEX.ENEMY_CARDS;
      const hand = new Container();
      hand.label = "floating-hand";
      hand.zIndex = PIXI_Z_INDEX.HAND;
      const playArea = new Container();
      playArea.label = "play-area";
      playArea.zIndex = PIXI_Z_INDEX.PLAY_AREA;
      overlayLayer.addChild(battleground, enemyCards, hand, playArea);

      try {
        disposeScreenEffectsTextures();
        await act(async () => {
          harness.root.render(
            <PixiAppProvider>
              <PixiTestBinder app={app} overlayLayer={overlayLayer}>
                <PixiScreenEffects activeEffect={EFFECT_DAMAGE} effectKey={1} />
              </PixiTestBinder>
            </PixiAppProvider>,
          );
        });

        const fxRoot = overlayLayer.children.find((c) => c.label.startsWith("screen-effects-")) as Container;
        expect(fxRoot.getChildByLabel("wound-edge-vignette")).not.toBeNull();
        expect(fxRoot.getChildByLabel("flash-damage")).toBeNull();

        // Mid-shake: prime ticker at start so first elapsed delta is deterministically 35ms
        const start = performance.now();
        app.ticker.update(start);
        app.ticker.update(start + 35);
        expect(Math.hypot(enemyCards.x, enemyCards.y)).toBeGreaterThan(0);
        expect(Math.hypot(battleground.x, battleground.y)).toBeGreaterThan(0);
        expect(hand.x).toBe(0);
        expect(hand.y).toBe(0);
        expect(playArea.x).toBe(0);
        expect(playArea.y).toBe(0);

        // After settle: combat stage containers return to exact (0, 0)
        for (let step = 2; step <= 8; step++) {
          app.ticker.update(start + step * 55);
        }
        expect(enemyCards.x).toBe(0);
        expect(enemyCards.y).toBe(0);
        expect(battleground.x).toBe(0);
        expect(battleground.y).toBe(0);
        expect(fxRoot.getChildByLabel("wound-edge-vignette")).toBeNull();

        // Reduced motion: opacity-only vignette renders, ZERO stage shake!
        withReducedMotion(true, () => {
          act(() => {
            harness.root.render(
              <PixiAppProvider>
                <PixiTestBinder app={app} overlayLayer={overlayLayer}>
                  <PixiScreenEffects activeEffect={EFFECT_DAMAGE} effectKey={2} />
                </PixiTestBinder>
              </PixiAppProvider>,
            );
          });
        });
        expect(fxRoot.getChildByLabel("wound-edge-vignette")).not.toBeNull();
        app.ticker.update(start + 600);
        expect(enemyCards.x).toBe(0);
        expect(enemyCards.y).toBe(0);
      } finally {
        disposeScreenEffectsTextures();
        await harness.cleanup();
        overlayLayer.destroy({ children: true });
      }
    });
  });

  describe("5. PixiEnemyTokens multi-kill +N Fame popups, recoil & strike lunge", () => {
    it("renders +N Fame above EVERY enemy in a multi-kill and restores token pose after recoil and strike lunge", async () => {
      const harness = createPixiDomHarness({ width: 1280, height: 800 });
      const loadSpy = spyOn(Assets, "load").mockImplementation(async () => Texture.WHITE);
      const getSpy = spyOn(Assets, "get").mockImplementation(() => Texture.WHITE);
      const { app, overlayLayer } = createMockPixiApp(1280, 800);

      const e0 = createCombatEnemy({ instanceId: "enemy_0", enemyId: ENEMY_DIGGERS, fame: 2 });
      const e1 = createCombatEnemy({ instanceId: "enemy_1", enemyId: ENEMY_PROWLERS, fame: 3 });

      const renderTokens = (props: Partial<Parameters<typeof PixiEnemyTokens>[0]>) =>
        harness.root.render(
          <PixiAppProvider>
            <PixiTestBinder app={app} overlayLayer={overlayLayer}>
              <PixiEnemyTokens
                enemies={[{ enemy: e0 }, { enemy: e1 }]}
                {...props}
              />
            </PixiTestBinder>
          </PixiAppProvider>,
        );

      try {
        await act(async () => {
          renderTokens({ effectKey: 0 });
        });
        await act(async () => {
          await Promise.resolve();
          await Promise.resolve();
        });

        // Multi-kill both enemies simultaneously -> BOTH get +N Fame popups on persistent fxLayer!
        await act(async () => {
          renderTokens({
            enemies: [
              { enemy: { ...e0, isDefeated: true } },
              { enemy: { ...e1, isDefeated: true } },
            ],
            justDefeatedIds: ["enemy_0", "enemy_1"],
            defeatedFameById: { enemy_0: 2, enemy_1: 3 },
            impactElement: ELEMENT_FIRE,
            justWonCombat: true,
            fameDelta: 5,
            effectKey: 1,
          });
        });

        const fxLayer = overlayLayer.children.find((c) => c.label.startsWith("enemy-fx-")) as Container;
        expect(fxLayer).toBeDefined();
        expect(fxLayer.getChildByLabel("fx-fame-pop-enemy_0")).not.toBeNull();
        expect(fxLayer.getChildByLabel("fx-fame-pop-enemy_1")).not.toBeNull();

        // Advance ticker past recoil (220ms) & popups -> token containers settle cleanly back to scale 1
        const start = performance.now();
        for (let step = 1; step <= 18; step++) {
          app.ticker.update(start + step * 75);
        }
        const tokensRoot = overlayLayer.children.find((c) => c.label.startsWith("enemy-tokens-")) as Container;
        for (const child of tokensRoot.children) {
          expect(child.scale.x).toBeCloseTo(1, 3);
        }
        expect(fxLayer.getChildByLabel("fx-fame-pop-enemy_0")).toBeNull();
        expect(fxLayer.getChildByLabel("fx-fame-pop-enemy_1")).toBeNull();

        // Preview / same-enemies regression: incrementing effectKey WITHOUT changing `enemies`
        // MUST still fire elemental burst, shatter, +N Fame popup, and shield-clang VFX!
        const elemSpy = spyOn(CombatVfxPool.prototype, "spawnElementalBurst");
        const clangSpy = spyOn(CombatVfxPool.prototype, "spawnShieldClang");
        const stableEnemies = [{ enemy: e0 }, { enemy: e1 }];
        try {
          await act(async () => {
            renderTokens({ enemies: stableEnemies, effectKey: 1 });
          });
          elemSpy.mockClear();
          clangSpy.mockClear();

          await act(async () => {
            renderTokens({
              enemies: stableEnemies,
              justDefeatedIds: ["enemy_0"],
              defeatedFameById: { enemy_0: 2 },
              impactElement: ELEMENT_ICE,
              fameDelta: 2,
              effectKey: 2,
            });
          });
          expect(elemSpy).toHaveBeenCalledTimes(1);
          expect(elemSpy.mock.calls[0]![0]).toBe(ELEMENT_ICE);
          expect(fxLayer.getChildByLabel("fx-fame-pop-enemy_0")).not.toBeNull();

          await act(async () => {
            renderTokens({
              enemies: stableEnemies,
              justBlockedIds: ["enemy_1"],
              effectKey: 3,
            });
          });
          expect(clangSpy).toHaveBeenCalledTimes(1);
        } finally {
          elemSpy.mockRestore();
          clangSpy.mockRestore();
        }
      } finally {
        loadSpy.mockRestore();
        getSpy.mockRestore();
        await harness.cleanup();
        overlayLayer.destroy({ children: true });
      }
    });
  });

  describe("6. PixiEnemyCard Band 3 threshold snap, pointerdown detent & 0.00px Band 3 Y invariance", () => {
    it("snaps centered visual wrapper on warn->pass + tallyTick and depresses inner wrap on pointerdown while preserving 0.00px Band 3 Y variance", async () => {
      const playSpy = spyOn(audioManager, "playSound").mockImplementation(() => {});
      const animateSpy = spyOn(AnimationManager.prototype, "animate");
      const harness = createPixiDomHarness({ width: 1280, height: 800 });
      const { app, overlayLayer } = createMockPixiApp(1280, 800);

      const makeCards = (tone: "warn" | "pass"): EnemyCardData[] => [
        {
          enemy: createCombatEnemy({ instanceId: "enemy_0", enemyId: ENEMY_DIGGERS }),
          position: { x: 200, y: 200 },
          tokenRadius: 44,
          width: 204,
          isTargeted: false,
          phase: COMBAT_PHASE_BLOCK,
          moves: [
            {
              id: "block-0",
              label: "Block",
              preview: {
                label: tone === "pass" ? "✓ Blocks (4/3)" : "Needs 1 blk",
                shortBadge: tone === "pass" ? "✓ Blocks" : "-1",
                tone,
              },
            },
          ],
        },
        {
          enemy: createCombatEnemy({ instanceId: "enemy_1", enemyId: ENEMY_PROWLERS }),
          position: { x: 440, y: 200 },
          tokenRadius: 44,
          width: 204,
          isTargeted: false,
          phase: COMBAT_PHASE_BLOCK,
          moves: [],
        },
        {
          enemy: createCombatEnemy({ instanceId: "enemy_2", enemyId: ENEMY_GUARDSMEN, isBlocked: true }),
          position: { x: 680, y: 200 },
          tokenRadius: 44,
          width: 204,
          isTargeted: false,
          phase: COMBAT_PHASE_BLOCK,
          moves: [],
        },
      ];

      try {
        await act(async () => {
          harness.root.render(
            <PixiAppProvider>
              <PixiTestBinder app={app} overlayLayer={overlayLayer}>
                <PixiEnemyCard enemies={makeCards("warn")} isNight={false} skipEntryAnimation />
              </PixiTestBinder>
            </PixiAppProvider>,
          );
        });

        animateSpy.mockClear();
        playSpy.mockClear();

        // Cross warn -> pass on enemy_0
        await act(async () => {
          harness.root.render(
            <PixiAppProvider>
              <PixiTestBinder app={app} overlayLayer={overlayLayer}>
                <PixiEnemyCard enemies={makeCards("pass")} isNight={false} skipEntryAnimation />
              </PixiTestBinder>
            </PixiAppProvider>,
          );
        });

        expect(playSpy.mock.calls.map(([ev]) => ev)).toContain("tallyTick");
        const snapAnimIds = animateSpy.mock.calls.map(([id]) => id);
        expect(snapAnimIds).toContain("band3-snap-enemy_0");
        expect(snapAnimIds).toContain("band3-sheen-enemy_0");

        const cardsRoot = overlayLayer.children[0] as Container;
        const c0 = cardsRoot.children.find((c) => c.label === "enemy-card-enemy_0") as Container;
        const c1 = cardsRoot.children.find((c) => c.label === "enemy-card-enemy_1") as Container;
        const c2 = cardsRoot.children.find((c) => c.label === "enemy-card-enemy_2") as Container;

        // Band 3 outer Yoga height & Y position stay strictly 0.00px variance across all 3 enemies
        const band3Ys = [c0, c1, c2].map((card) => {
          const band3 = card.children[2] as Container;
          expect(band3.layout?.style.height).toBe(ENEMY_PLATE_BAND3_HEIGHT);
          return card.y + band3.y;
        });
        expect(Math.max(...band3Ys) - Math.min(...band3Ys)).toBe(0);

        // Pointerdown detent shifts pivot.y = -1 (+1px visual depression) and pointerup restores cleanly
        const btn = c0.children[2] as Container;
        btn.emit("pointerdown", {} as never);
        expect(btn.pivot.y).toBe(-1);
        btn.emit("pointerup", {} as never);
        expect(btn.pivot.y).toBe(0);
      } finally {
        playSpy.mockRestore();
        animateSpy.mockRestore();
        await harness.cleanup();
        overlayLayer.destroy({ children: true });
      }
    });
  });

  describe("7. Combat Victory flourish (CombatPhaseTrack + TurnSealButton)", () => {
    it("applies .phase-track--won and .end-turn-seal--combat-won on victory with reduced-motion CSS guards", () => {
      const trackDom = mountInDom(
        <CombatPhaseTrack phase={COMBAT_PHASE_ATTACK} isWon />,
      );
      try {
        expect(trackDom.query(".phase-track--won")).not.toBeNull();
      } finally {
        trackDom.unmount();
      }

      const player = createMinimalPlayer({ selectedTactic: "early_bird" });
      const wonState = createMinimalState({
        players: [player],
        combat: createCombatState({ phase: COMBAT_PHASE_ATTACK, isCombatWon: true }),
      });
      const turnDom = mountInDom(
        <GameContext.Provider value={createMockGameContext(wonState, ["EndCombatPhase"])}>
          <AnimationDispatcherProvider>
            <GameIntroProvider initialComplete>
              <TurnActions />
            </GameIntroProvider>
          </AnimationDispatcherProvider>
        </GameContext.Provider>,
      );
      try {
        expect(turnDom.query(".end-turn-seal--combat-won")).not.toBeNull();
      } finally {
        turnDom.unmount();
      }

      const phaseCss = readFileSync(resolve(CLIENT_SRC, "components/Combat/CombatPhaseTrack.css"), "utf8");
      expect(phaseCss).toContain(".phase-track--won::after");
      expect(phaseCss).toContain("prefers-reduced-motion: reduce");
    });

    it("renders dev-only Combat VFX Preview buttons in PlaytestTab and triggers all 9 preview effects via useCombatEffects", async () => {
      const playSpy = spyOn(audioManager, "playSound").mockImplementation(() => {});
      const combat = createCombatState({
        phase: COMBAT_PHASE_ATTACK,
        enemies: [
          createCombatEnemy({ instanceId: "enemy_0", enemyId: ENEMY_DIGGERS, name: "Diggers", fame: 2 }),
          createCombatEnemy({ instanceId: "enemy_1", enemyId: ENEMY_PROWLERS, name: "Prowlers", fame: 3 }),
        ],
      });
      let latestEffects: CombatEffectsState | null = null;
      function Harness() {
        latestEffects = useCombatEffects(combat);
        return <PlaytestTab />;
      }

      const combatState = createMinimalState({ combat });
      const ctx = {
        ...createMockGameContext(combatState, []),
        launchDevFixture: () => true,
      };

      const dom = mountInDom(
        <GameContext.Provider value={ctx}>
          <Harness />
        </GameContext.Provider>,
      );

      try {
        expect(dom.query('[data-testid="playtest-combat-vfx-section"]')).not.toBeNull();
        const fireBtn = dom.query(`[data-testid="playtest-vfx-${ELEMENT_FIRE}"]`) as HTMLButtonElement | null;
        expect(fireBtn).not.toBeNull();
        expect(fireBtn?.disabled).toBe(false);

        await act(async () => {
          fireBtn?.click();
        });
        expect(latestEffects!.effect).toBe(EFFECT_ATTACK);
        expect(latestEffects!.impactElement).toBe(ELEMENT_FIRE);
        expect(latestEffects!.justDefeatedIds).toEqual(["enemy_0"]);

        for (const el of [ELEMENT_PHYSICAL, ELEMENT_ICE, ELEMENT_COLD_FIRE, IMPACT_ELEMENT_SIEGE] as const) {
          await act(async () => {
            dispatchDevCombatVfxPreview(el);
          });
          expect(latestEffects!.impactElement).toBe(el);
          expect(latestEffects!.justDefeatedIds).toEqual(["enemy_0"]);
        }

        await act(async () => {
          dispatchDevCombatVfxPreview(DEV_VFX_PREVIEW_BLOCK);
        });
        expect(latestEffects!.effect).toBe(EFFECT_BLOCK);
        expect(latestEffects!.justBlockedIds).toEqual(["enemy_0"]);

        await act(async () => {
          dispatchDevCombatVfxPreview(DEV_VFX_PREVIEW_WOUND);
        });
        expect(latestEffects!.effect).toBe(EFFECT_DAMAGE);
        expect(latestEffects!.woundDelta).toBe(2);

        await act(async () => {
          dispatchDevCombatVfxPreview(DEV_VFX_PREVIEW_DEFEAT);
        });
        expect(latestEffects!.justDefeatedIds).toEqual(["enemy_0", "enemy_1"]);
        expect(latestEffects!.fameDelta).toBe(5);

        await act(async () => {
          dispatchDevCombatVfxPreview(DEV_VFX_PREVIEW_VICTORY);
        });
        expect(latestEffects!.justWonCombat).toBe(true);
      } finally {
        playSpy.mockRestore();
        dom.unmount();
      }
    });
  });
});
