import { afterEach, describe, expect, it } from "bun:test";
import { TIME_OF_DAY_DAY, TIME_OF_DAY_NIGHT } from "@mage-knight/shared";
import {
  assetUrl,
  getAssetsBaseUrl,
  getBoardImageUrl,
  getEnemyTokenBackUrl,
  getRuinsTokenFaceUrl,
  setAssetsBaseUrlForSession,
} from "../src/assets/assetPaths";
import { TEST_RUINS_TOKEN_ALTAR_BLUE } from "./helpers/clientStateFixtures";

afterEach(() => {
  setAssetsBaseUrlForSession(null);
});

describe("assetUrl", () => {
  it("joins a relative path under the default asset root", () => {
    expect(assetUrl("icons/attack.png")).toBe("/assets/icons/attack.png");
  });

  it("strips a leading slash on the path argument", () => {
    expect(assetUrl("/icons/attack.png")).toBe("/assets/icons/attack.png");
  });

  it("returns the asset root for an empty path", () => {
    expect(assetUrl("")).toBe("/assets");
  });

  it("joins paths under a configured CDN base", () => {
    setAssetsBaseUrlForSession("https://cdn.example.com/mageknight/v2/assets/");

    expect(assetUrl("icons/attack.png")).toBe(
      "https://cdn.example.com/mageknight/v2/assets/icons/attack.png"
    );
    expect(getAssetsBaseUrl()).toBe("https://cdn.example.com/mageknight/v2/assets");
  });

  it("resets to default when session override is cleared", () => {
    setAssetsBaseUrlForSession("https://cdn.example.com/mageknight/v2/assets/");
    setAssetsBaseUrlForSession(null);

    expect(assetUrl("icons/attack.png")).toBe("/assets/icons/attack.png");
  });

  it("resolves day and night board URLs under the active asset base", () => {
    expect(getBoardImageUrl(TIME_OF_DAY_DAY)).toBe("/assets/heroes/day_board.png");
    expect(getBoardImageUrl(TIME_OF_DAY_NIGHT)).toBe("/assets/heroes/night_board.png");

    setAssetsBaseUrlForSession("https://cdn.example.com/assets");
    expect(getBoardImageUrl(TIME_OF_DAY_NIGHT)).toBe(
      "https://cdn.example.com/assets/heroes/night_board.png"
    );
  });

  it("resolves Ancient Ruins token back and face URLs under the active asset base", () => {
    expect(getEnemyTokenBackUrl("yellow")).toBe("/assets/enemies/backs/yellow.png");
    expect(getRuinsTokenFaceUrl(TEST_RUINS_TOKEN_ALTAR_BLUE)).toBe(
      `/assets/sites/ruins/${TEST_RUINS_TOKEN_ALTAR_BLUE}.png`
    );

    setAssetsBaseUrlForSession("https://cdn.example.com/assets");
    expect(getEnemyTokenBackUrl("yellow")).toBe(
      "https://cdn.example.com/assets/enemies/backs/yellow.png"
    );
    expect(getRuinsTokenFaceUrl(TEST_RUINS_TOKEN_ALTAR_BLUE)).toBe(
      `https://cdn.example.com/assets/sites/ruins/${TEST_RUINS_TOKEN_ALTAR_BLUE}.png`
    );
  });

  it("reads MK_ASSETS_BASE_URL from import.meta.env when no session override is set", () => {
    const previous = process.env["MK_ASSETS_BASE_URL"];
    try {
      process.env["MK_ASSETS_BASE_URL"] = "https://cdn.example.com/mageknight/v3/assets/";
      expect(getAssetsBaseUrl()).toBe("https://cdn.example.com/mageknight/v3/assets");
      expect(assetUrl("icons/attack.png")).toBe(
        "https://cdn.example.com/mageknight/v3/assets/icons/attack.png"
      );
    } finally {
      if (previous === undefined) {
        delete process.env["MK_ASSETS_BASE_URL"];
      } else {
        process.env["MK_ASSETS_BASE_URL"] = previous;
      }
    }
  });
});
