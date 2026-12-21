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
