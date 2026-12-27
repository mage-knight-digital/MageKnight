import { afterEach, describe, expect, it, spyOn } from "bun:test";
import { Assets } from "pixi.js";
import { CARD_MARCH } from "@mage-knight/shared";
import { loadAtlas } from "../src/utils/cardAtlas";
import {
  disposeAllTextures,
  getCardTexture,
  getPlaceholderFallbackCount,
  getPlaceholderTexture,
} from "../src/utils/pixiTextureLoader";
import { createPixiDomHarness, stubAtlasFetch } from "./helpers/pixiDomHarness";

describe("pixiTextureLoader placeholder fallback counter", () => {
  afterEach(() => {
    disposeAllTextures();
  });

  it("increments on missing sprite data and failed texture loads, and resets on disposeAllTextures", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    const fetchSpy = stubAtlasFetch();
    const loadSpy = spyOn(Assets, "load").mockRejectedValue(new Error("simulated network failure"));
    const warnSpy = spyOn(console, "warn").mockImplementation(() => {});

    try {
      await loadAtlas();
      expect(getPlaceholderFallbackCount()).toBe(0);

      // Missing sprite data branch.
      const missingTex = await getCardTexture("not_a_real_card" as typeof CARD_MARCH);
      expect(missingTex).toBe(getPlaceholderTexture());
      expect(getPlaceholderFallbackCount()).toBe(1);

      // Assets.load catch branch.
      const failedTex = await getCardTexture(CARD_MARCH);
      expect(failedTex).toBe(getPlaceholderTexture());
      expect(getPlaceholderFallbackCount()).toBe(2);

      disposeAllTextures();
      expect(getPlaceholderFallbackCount()).toBe(0);
    } finally {
      warnSpy.mockRestore();
      loadSpy.mockRestore();
      fetchSpy.mockRestore();
      await harness.cleanup();
    }
  });
});

describe("pixiTextureLoader Bun HMR transform", () => {
  it("compiles self-accepting HMR via direct hmr.accept() so Bun dev server never throws indirect-access errors", async () => {
    const clientDir = new URL("..", import.meta.url).pathname;
    const probe = [
      'import homepage from "./index.html";',
      "const server = Bun.serve({ port: 0, development: { hmr: true }, routes: { '/': homepage } });",
      "try {",
      "  const html = await fetch(server.url).then((r) => r.text());",
      '  const match = html.match(/src="(\\/_bun\\/client\\/[^"]+\\.js)"/);',
      '  if (!match) throw new Error("Missing HMR client chunk in HTML");',
      "  const js = await fetch(new URL(match[1], server.url)).then((r) => r.text());",
      '  const idx = js.indexOf("[HMR] pixiTextureLoader");',
      '  if (idx === -1) throw new Error("Missing pixiTextureLoader HMR block");',
      "  console.log(js.slice(Math.max(0, idx - 140), idx + 60));",
      "} finally {",
      "  server.stop(true);",
      "}",
    ].join("\n");

    const proc = Bun.spawn([process.execPath, "-e", probe], {
      cwd: clientDir,
      stdout: "pipe",
      stderr: "pipe",
    });
    const [exitCode, stdout, stderr] = await Promise.all([
      proc.exited,
      new Response(proc.stdout).text(),
      new Response(proc.stderr).text(),
    ]);
    expect(exitCode, stderr).toBe(0);
    expect(stdout).toContain("hmr.accept()");
    expect(stdout).not.toContain("indirectHot.accept");
    expect(stdout).not.toContain("hotMeta");
  }, 15_000);
});
