import { afterEach, describe, expect, it, spyOn } from "bun:test";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, resolve } from "node:path";
import { Container, type Ticker } from "pixi.js";
import { HERO_ARYTHEA } from "@mage-knight/shared";
import {
  CircleShadow,
  createMagicSparkles,
  DropShadow,
  HexOutlineTracer,
  ParticleManager,
  PORTAL_HERO_EMERGE_DURATION_MS,
  PORTAL_HOLD_DURATION_MS,
  PORTAL_OPEN_DURATION_MS,
  PortalEffect,
  TileOutlineTracer,
} from "../src/components/GameBoard/pixi/particles";
import {
  MAX_WORLD_PARTICLES_GPU,
  MAX_WORLD_PARTICLES_SW,
} from "../src/utils/juiceCapabilities";
import * as audioManager from "../src/utils/audioManager";
import {
  getAudioSynthDebugState,
  resetAudioSynthForTests,
} from "../src/utils/audioSynth";
import { setSoftwareWebGLRendererForTests } from "../src/utils/webglCapabilities";

const CLIENT_SRC = resolve(import.meta.dir, "../src");

function collectCssFiles(dir: string): string[] {
  const results: string[] = [];
  for (const entry of readdirSync(dir)) {
    const full = join(dir, entry);
    const st = statSync(full);
    if (st.isDirectory()) {
      results.push(...collectCssFiles(full));
    } else if (entry.endsWith(".css")) {
      results.push(full);
    }
  }
  return results;
}

function withReducedMotion(enabled: boolean, fn: () => void): void {
  const prevMatchMedia = globalThis.matchMedia;
  const prevWindowMatchMedia =
    typeof window !== "undefined" ? window.matchMedia : undefined;
  const stub = ((query: string) => ({
    matches: enabled && query.includes("prefers-reduced-motion"),
    media: query,
    onchange: null,
    addListener: () => {},
    removeListener: () => {},
    addEventListener: () => {},
    removeEventListener: () => {},
    dispatchEvent: () => false,
  })) as typeof window.matchMedia;
  globalThis.matchMedia = stub;
  if (typeof window !== "undefined") {
    window.matchMedia = stub;
  }
  try {
    fn();
  } finally {
    globalThis.matchMedia = prevMatchMedia;
    if (typeof window !== "undefined" && prevWindowMatchMedia) {
      window.matchMedia = prevWindowMatchMedia;
    }
  }
}

interface FakeAudioNode {
  connectedTo: unknown[];
  disconnected: boolean;
  connect: (dest: unknown) => void;
  disconnect: () => void;
}

function createFakeAudioContextClass() {
  const createdGains: Array<FakeAudioNode & { gain: { value: number; setValueAtTime: () => void; linearRampToValueAtTime: () => void; exponentialRampToValueAtTime: () => void } }> = [];
  const createdSources: Array<FakeAudioNode & { onended: (() => void) | null; start: () => void; stop: () => void; buffer: unknown; playbackRate: { value: number } }> = [];
  const createdOscs: Array<FakeAudioNode & { type: string; onended: (() => void) | null; start: () => void; stop: () => void; frequency: { setValueAtTime: () => void; exponentialRampToValueAtTime: () => void } }> = [];
  let createBufferCount = 0;

  class FakeAudioContext {
    state = "running";
    currentTime = 0;
    sampleRate = 44100;
    destination = { kind: "destination" };

    resume() {
      this.state = "running";
      return Promise.resolve();
    }

    close() {
      return Promise.resolve();
    }

    createBuffer(_channels: number, length: number, sampleRate: number) {
      createBufferCount += 1;
      const data = new Float32Array(length);
      return {
        length,
        sampleRate,
        getChannelData: () => data,
      };
    }

    createGain() {
      const node = {
        connectedTo: [] as unknown[],
        disconnected: false,
        gain: {
          value: 1,
          setValueAtTime: () => {},
          linearRampToValueAtTime: () => {},
          exponentialRampToValueAtTime: () => {},
        },
        connect(dest: unknown) {
          this.connectedTo.push(dest);
        },
        disconnect() {
          this.disconnected = true;
        },
      };
      createdGains.push(node);
      return node;
    }

    createDynamicsCompressor() {
      return {
        threshold: { value: 0 },
        ratio: { value: 1 },
        knee: { value: 0 },
        attack: { value: 0 },
        release: { value: 0 },
        connect() {},
        disconnect() {},
      };
    }

    createBiquadFilter() {
      return {
        type: "lowpass",
        frequency: {
          value: 440,
          setValueAtTime: () => {},
          exponentialRampToValueAtTime: () => {},
        },
        Q: { value: 1, setValueAtTime: () => {} },
        connect() {},
        disconnect() {},
      };
    }

    createOscillator() {
      const osc = {
        type: "sine",
        connectedTo: [] as unknown[],
        disconnected: false,
        onended: null as (() => void) | null,
        frequency: {
          setValueAtTime: () => {},
          exponentialRampToValueAtTime: () => {},
        },
        connect(dest: unknown) {
          this.connectedTo.push(dest);
        },
        disconnect() {
          this.disconnected = true;
        },
        start() {},
        stop() {},
      };
      createdOscs.push(osc);
      return osc;
    }

    createBufferSource() {
      const src = {
        buffer: null as unknown,
        playbackRate: { value: 1 },
        connectedTo: [] as unknown[],
        disconnected: false,
        onended: null as (() => void) | null,
        connect(dest: unknown) {
          this.connectedTo.push(dest);
        },
        disconnect() {
          this.disconnected = true;
        },
        start() {},
        stop() {},
      };
      createdSources.push(src);
      return src;
    }
  }

  return {
    FakeAudioContext,
    createdGains,
    createdSources,
    createdOscs,
    getCreateBufferCount: () => createBufferCount,
  };
}

describe("Pass 6 Wave 4 — Perf Pooling, SwiftShader Scaling & Reduced-Motion Hardening", () => {
  afterEach(() => {
    setSoftwareWebGLRendererForTests(null);
    resetAudioSynthForTests();
    audioManager.resetManaInfuseDedupForTests();
    audioManager.resetLevelUpDedupForTests();
    audioManager.setMuted(false);
    audioManager.setMasterVolume(1.0);
  });

  describe("1. Zero-allocation transform-driven shadows", () => {
    it("DropShadow builds hex-cluster polygon once and drives scale/alpha/offsetY via transforms without clear() or poly() rebuilds", () => {
      const container = new Container();
      const shadow = new DropShadow(container, { x: 100, y: 200 }, 56);
      const gfx = shadow.getGraphics();
      const clearSpy = spyOn(gfx, "clear");
      const polySpy = spyOn(gfx, "poly");

      shadow.scale = 1.5;
      shadow.alpha = 0.24;
      shadow.offsetY = 12;
      shadow.scale = 1.0;
      shadow.alpha = 0;

      expect(clearSpy).toHaveBeenCalledTimes(0);
      expect(polySpy).toHaveBeenCalledTimes(0);
      expect(gfx.scale.x).toBe(1.0);
      expect(gfx.position.x).toBe(100);
      expect(gfx.position.y).toBe(212);
      expect(gfx.alpha).toBe(0);

      shadow.destroy();
      expect(gfx.destroyed).toBe(true);
      // Idempotent destroy
      shadow.destroy();
      container.destroy();
    });

    it("CircleShadow builds circle geometry once and drives scale/alpha via transforms without clear() or circle() rebuilds", () => {
      const container = new Container();
      const shadow = new CircleShadow(container, { x: 50, y: 75 }, 22);
      const gfx = shadow.getGraphics();
      const clearSpy = spyOn(gfx, "clear");
      const circleSpy = spyOn(gfx, "circle");

      shadow.scale = 1.4;
      shadow.alpha = 0.5;
      shadow.scale = 0.85;
      shadow.alpha = 0.15;

      expect(clearSpy).toHaveBeenCalledTimes(0);
      expect(circleSpy).toHaveBeenCalledTimes(0);
      expect(gfx.scale.x).toBeCloseTo(0.85, 5);
      expect(gfx.alpha).toBeCloseTo(0.15, 5);
      expect(gfx.position.x).toBe(50);
      expect(gfx.position.y).toBe(75);

      shadow.destroy();
      expect(gfx.destroyed).toBe(true);
      container.destroy();
    });
  });

  describe("2. ParticleManager global world particle cap & zero-work idle early-return", () => {
    it("enforces MAX_WORLD_PARTICLES_GPU (180) on GPU and MAX_WORLD_PARTICLES_SW (64) on SwiftShader by evicting oldest bursts", () => {
      const container = new Container();

      // Hardware GPU cap <= 180
      setSoftwareWebGLRendererForTests(false);
      withReducedMotion(false, () => {
        const pm = new ParticleManager();
        for (let i = 0; i < 12; i++) {
          pm.dustBurst(container, { x: i * 10, y: 0 });
        }
        expect(pm.getActiveParticleCount()).toBeLessThanOrEqual(MAX_WORLD_PARTICLES_GPU);
        expect(pm.getActiveParticleCount()).toBeGreaterThan(0);
        pm.clear();
        expect(pm.getActiveParticleCount()).toBe(0);
        expect(pm.getActiveEffectCount()).toBe(0);
      });

      // SwiftShader cap <= 64
      setSoftwareWebGLRendererForTests(true);
      withReducedMotion(false, () => {
        const pm = new ParticleManager();
        for (let i = 0; i < 12; i++) {
          pm.dustBurst(container, { x: i * 10, y: 0 });
          pm.miniDustBurst(container, { x: i * 10, y: 20 }, 18);
        }
        expect(pm.getActiveParticleCount()).toBeLessThanOrEqual(MAX_WORLD_PARTICLES_SW);
        expect(pm.getActiveParticleCount()).toBeGreaterThan(0);
        pm.clear();
      });

      container.destroy({ children: true });
    });

    it("early-returns with zero work when idle after all bursts settle", () => {
      const container = new Container();
      let tickerFn: ((t: Ticker) => void) | null = null;
      const fakeTicker = {
        add: (fn: (t: Ticker) => void) => {
          tickerFn = fn;
        },
        remove: () => {
          tickerFn = null;
        },
      } as unknown as Ticker;

      setSoftwareWebGLRendererForTests(false);
      withReducedMotion(false, () => {
        const pm = new ParticleManager();
        pm.attach(fakeTicker);

        // Idle tick before any burst: 0 effects, 0 particles
        expect(pm.getActiveEffectCount()).toBe(0);
        tickerFn?.({ elapsedMS: 16, deltaMS: 16 } as Ticker);
        expect(pm.getActiveEffectCount()).toBe(0);

        // Spawn burst, expire it cleanly, verify idle returns strictly to 0 effects & 0 children
        pm.miniDustBurst(container, { x: 0, y: 0 }, 18, undefined, {
          warmOchre: true,
          maxLifeMs: 250,
          baseCount: 6,
        });
        expect(pm.getActiveEffectCount()).toBe(1);
        (pm as unknown as { update: (dt: number) => void }).update(300);
        expect(pm.getActiveEffectCount()).toBe(0);
        expect(pm.getActiveParticleCount()).toBe(0);
        expect(container.children.length).toBe(0);

        pm.detach();
      });

      container.destroy({ children: true });
    });
  });

  describe("3. ParticleEmitter, OutlineTracers & PortalEffect scaling, swap-remove & reduced-motion safety", () => {
    it("scales createMagicSparkles (16 GPU / 7 SwiftShader / 0 reduced-motion) and fires onComplete immediately on reduced-motion", () => {
      const container = new Container();

      setSoftwareWebGLRendererForTests(false);
      withReducedMotion(false, () => {
        const gpu = createMagicSparkles(container, { x: 0, y: 0 });
        expect(gpu.getParticleCount()).toBe(16);
        expect(gpu.update(1000)).toBe(false);
        expect(gpu.isAlive()).toBe(false);
      });

      setSoftwareWebGLRendererForTests(true);
      withReducedMotion(false, () => {
        const sw = createMagicSparkles(container, { x: 0, y: 0 });
        expect(sw.getParticleCount()).toBe(7);
        sw.destroy();
      });

      setSoftwareWebGLRendererForTests(false);
      let completed = false;
      withReducedMotion(true, () => {
        const rm = createMagicSparkles(container, { x: 0, y: 0 }, () => {
          completed = true;
        });
        expect(rm.getParticleCount()).toBe(0);
        expect(rm.isAlive()).toBe(false);
        expect(completed).toBe(true);
      });

      container.destroy({ children: true });
    });

    it("scales TileOutlineTracer & HexOutlineTracer sparkles for SwiftShader/reduced-motion and completes cleanly", () => {
      const container = new Container();

      // TileOutlineTracer: SwiftShader spawns 10 circuit-complete burst sparkles (vs 24 GPU)
      setSoftwareWebGLRendererForTests(true);
      withReducedMotion(false, () => {
        const tracer = new TileOutlineTracer(container, { x: 0, y: 0 }, 100);
        tracer.update(105);
        expect(tracer.getParticleCount()).toBe(10);
        tracer.destroy();
      });

      // TileOutlineTracer: reduced-motion spawns 0 sparkles and still invokes onComplete on schedule
      setSoftwareWebGLRendererForTests(false);
      let tileTracerDone = false;
      withReducedMotion(true, () => {
        const tracer = new TileOutlineTracer(container, { x: 0, y: 0 }, 100, 0x88ccff, () => {
          tileTracerDone = true;
        });
        tracer.update(105);
        expect(tracer.getParticleCount()).toBe(0);
        tracer.update(250);
        expect(tileTracerDone).toBe(true);
        tracer.update(850);
        expect(tracer.isAlive()).toBe(false);
      });

      // HexOutlineTracer: reduced-motion spawns 0 sparkles and completes cleanly
      let hexTracerDone = false;
      withReducedMotion(true, () => {
        const hex = new HexOutlineTracer(container, { x: 0, y: 0 }, 100, 0x88ccff, () => {
          hexTracerDone = true;
        });
        hex.update(50);
        expect(hex.getParticleCount()).toBe(0);
        expect(hex.update(60)).toBe(false);
        expect(hexTracerDone).toBe(true);
      });

      container.destroy({ children: true });
    });

    it("scales PortalEffect swirl particles (15 GPU / 6 SwiftShader / 0 reduced-motion) while preserving hero-emerge timeline", () => {
      const container = new Container();

      setSoftwareWebGLRendererForTests(false);
      withReducedMotion(false, () => {
        const gpu = new PortalEffect(container, { x: 0, y: 0 }, { heroId: HERO_ARYTHEA });
        expect(gpu.getParticleCount()).toBe(15);
        gpu.destroy();
      });

      setSoftwareWebGLRendererForTests(true);
      withReducedMotion(false, () => {
        const sw = new PortalEffect(container, { x: 0, y: 0 }, { heroId: HERO_ARYTHEA });
        expect(sw.getParticleCount()).toBe(6);
        sw.destroy();
      });

      setSoftwareWebGLRendererForTests(false);
      let emerged = 0;
      let completed = 0;
      withReducedMotion(true, () => {
        const rm = new PortalEffect(container, { x: 0, y: 0 }, {
          heroId: HERO_ARYTHEA,
          onHeroEmerge: () => {
            emerged += 1;
          },
          onComplete: () => {
            completed += 1;
          },
        });
        expect(rm.getParticleCount()).toBe(0);
        rm.update(PORTAL_OPEN_DURATION_MS + PORTAL_HOLD_DURATION_MS + 10);
        expect(emerged).toBe(1);
        expect(rm.getParticleCount()).toBe(0);
        rm.update(PORTAL_HERO_EMERGE_DURATION_MS);
        expect(completed).toBe(1);
        rm.destroy();
      });

      container.destroy({ children: true });
    });

    it("source audit: zero .splice(), [...].sort(), or vertices.map() inside Pixi VFX hot loops", () => {
      const hotFiles = [
        resolve(CLIENT_SRC, "components/GameBoard/pixi/particles/shadows.ts"),
        resolve(CLIENT_SRC, "components/GameBoard/pixi/particles/dustEffects.ts"),
        resolve(CLIENT_SRC, "components/GameBoard/pixi/particles/ParticleEmitter.ts"),
        resolve(CLIENT_SRC, "components/GameBoard/pixi/particles/outlineTracers.ts"),
        resolve(CLIENT_SRC, "components/GameBoard/pixi/particles/PortalEffect.ts"),
        resolve(CLIENT_SRC, "components/Combat/combatVfx.ts"),
        resolve(CLIENT_SRC, "components/Combat/PixiScreenEffects.tsx"),
        resolve(CLIENT_SRC, "components/Hand/PixiPlayArea.tsx"),
      ];

      for (const filePath of hotFiles) {
        const source = readFileSync(filePath, "utf8");
        expect(source).not.toMatch(/\.splice\(/);
        expect(source).not.toMatch(/\[\.\.\.this\.particles\]\.sort/);
        expect(source).not.toMatch(/this\.vertices\.map\(/);
      }
    });
  });

  describe("4. CSS GPU, SwiftShader & reduced-motion audit across all client stylesheets", () => {
    it("enforces zero backdrop-filter declarations repo-wide and reduced-motion / SwiftShader hygiene across Pass 6 CSS", () => {
      const allCss = collectCssFiles(CLIENT_SRC);
      expect(allCss.length).toBeGreaterThan(10);

      for (const filePath of allCss) {
        const css = readFileSync(filePath, "utf8");
        // Strip block comments before checking property declarations
        const stripped = css.replace(/\/\*[\s\S]*?\*\//g, "");
        expect(stripped).not.toMatch(/\bbackdrop-filter\s*:/i);
      }

      const pass6CssFiles = [
        "components/CardInteraction/UnifiedCardMenu.css",
        "components/TurnActions/TurnActions.css",
        "components/ChoicePlates/ChoicePlates.css",
        "components/Hand/UnitRow.css",
        "components/OfferView/OfferView.css",
        "components/Combat/CombatPhaseTrack.css",
        "components/RoundBoard/RoundBoard.css",
        "components/HeroMat/HeroMat.css",
        "components/PiecePicker/PiecePicker.css",
      ];

      for (const rel of pass6CssFiles) {
        const css = readFileSync(resolve(CLIENT_SRC, rel), "utf8");
        expect(css).toContain("@media (prefers-reduced-motion: reduce)");
        // No @keyframes block may animate expensive filter: drop-shadow(...)
        const keyframeBlocks = css.match(/@keyframes\s+[^{]+\{[\s\S]*?\n\}/g) ?? [];
        for (const block of keyframeBlocks) {
          expect(block).not.toMatch(/drop-shadow\(/);
        }
      }

      // Animated crests disable drop-shadow under software WebGL
      const roundCss = readFileSync(resolve(CLIENT_SRC, "components/RoundBoard/RoundBoard.css"), "utf8");
      const pickerCss = readFileSync(resolve(CLIENT_SRC, "components/PiecePicker/PiecePicker.css"), "utf8");
      expect(roundCss).toContain(':root[data-software-webgl="true"] .round-board__crest');
      expect(pickerCss).toContain(':root[data-software-webgl="true"] .piece-picker__emblem');
    });
  });

  describe("5. Audio node cleanup & reduced-motion independence", () => {
    it("plays synth audio normally under prefers-reduced-motion, reuses one noise buffer, disconnects voiceGain onended, and silences on mute/volume=0", () => {
      const g = globalThis as Record<string, unknown>;
      const prevAudioContext = g["AudioContext"];
      const fake = createFakeAudioContextClass();
      g["AudioContext"] = fake.FakeAudioContext;

      try {
        resetAudioSynthForTests();
        audioManager.setMuted(false);
        audioManager.setMasterVolume(1.0);

        // Under prefers-reduced-motion: reduce, procedural audio STILL plays normally!
        withReducedMotion(true, () => {
          audioManager.playSound("heroStep");
          audioManager.playSound("conquestStamp");
          audioManager.playSound("offerAcquire");
        });

        // One single pre-baked noise buffer across all triggers (zero per-trigger buffer allocation)
        expect(fake.getCreateBufferCount()).toBe(1);
        expect(getAudioSynthDebugState().hasNoiseBuffer).toBe(true);
        expect(fake.createdOscs.length).toBeGreaterThan(0);
        expect(fake.createdSources.length).toBeGreaterThan(0);

        // Trigger all onended callbacks -> every child node AND every per-voice GainNode disconnects cleanly
        for (const osc of fake.createdOscs) {
          osc.onended?.();
          expect(osc.disconnected).toBe(true);
        }
        for (const src of fake.createdSources) {
          src.onended?.();
          expect(src.disconnected).toBe(true);
        }
        // Index 0 is masterGainNode (stays connected); all subsequent per-voice & envelope gains disconnect
        expect(fake.createdGains[0]?.disconnected).toBe(false);
        for (let i = 1; i < fake.createdGains.length; i++) {
          expect(fake.createdGains[i]?.disconnected).toBe(true);
        }

        // Mute silences new triggers
        const oscCountBeforeMute = fake.createdOscs.length;
        audioManager.setMuted(true);
        audioManager.playSound("combatVictory");
        expect(fake.createdOscs.length).toBe(oscCountBeforeMute);

        // Volume = 0 silences new triggers
        audioManager.setMuted(false);
        audioManager.setMasterVolume(0);
        audioManager.playSound("levelUp");
        expect(fake.createdOscs.length).toBe(oscCountBeforeMute);
      } finally {
        resetAudioSynthForTests();
        if (prevAudioContext === undefined) {
          delete g["AudioContext"];
        } else {
          g["AudioContext"] = prevAudioContext;
        }
      }
    });
  });
});
