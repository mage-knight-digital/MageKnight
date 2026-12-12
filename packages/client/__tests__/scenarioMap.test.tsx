import { describe, expect, it } from "bun:test";
import { act } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  SETUP_FILTER_HOTSEAT,
  SETUP_FILTER_SOLO,
  SETUP_SCENARIOS,
  SetupScreen,
  getSetupScenarioMap,
} from "../src/components/Setup/SetupScreen";
import { ScenarioMapPreview } from "../src/components/Setup/ScenarioMapPreview";
import { hexToPixel } from "../src/components/GameBoard/pixi/hexMath";
import { TILE_HEIGHT, TILE_WIDTH } from "../src/components/GameBoard/pixi/types";
import { mountInDom } from "./helpers/domTestHarness";

type Dom = ReturnType<typeof mountInDom>;

/** The tile pictures on screen, by file name, with the centre of each. */
function drawnTiles(dom: Dom) {
  return dom.queryAll("image").map((image) => ({
    tileId: image.getAttribute("href")!.match(/(\w+)\.\w+$/)![1]!,
    x: Number(image.getAttribute("x")) + TILE_WIDTH / 2,
    y: Number(image.getAttribute("y")) + TILE_HEIGHT / 2,
  }));
}

describe("scenario map preview", () => {
  it("has a map for every scenario and player count", () => {
    for (const scenario of SETUP_SCENARIOS) {
      for (let players = scenario.minPlayers; players <= scenario.maxPlayers; players++) {
        const tiles = getSetupScenarioMap(scenario.key, players)!;
        const html = renderToStaticMarkup(<ScenarioMapPreview tiles={tiles} />);
        expect(html.match(/<image /g)).toHaveLength(tiles.length);
      }
    }
  });

  it("shows a drill's own small map, not its scenario's", () => {
    expect(getSetupScenarioMap("exploration_tiny", 1)).toHaveLength(4);
    expect(getSetupScenarioMap("exploration", 1)).toHaveLength(6);
  });

  it("draws the selected scenario's map on the setup screen", () => {
    const html = renderToStaticMarkup(<SetupScreen scenarioFilter={SETUP_FILTER_SOLO} />);
    expect(html.match(/<image /g)).toHaveLength(12);
    expect(html).toContain("starting_a.png");
  });

  it("draws a four-player map on the open start, with nothing behind its coast", () => {
    const dom = mountInDom(<SetupScreen scenarioFilter={SETUP_FILTER_HOTSEAT} />);
    try {
      const chooseFour = dom
        .queryAll("button")
        .find((button) => button.getAttribute("aria-label") === "4 players")!;
      act(() => (chooseFour as HTMLButtonElement).click());

      const tiles = drawnTiles(dom);
      expect(tiles).toHaveLength(19);
      expect(tiles[0]).toEqual({ tileId: "starting_b", ...hexToPixel({ q: 0, r: 0 }) });
      const behindTheCoast = [
        { q: -3, r: 2 },
        { q: -1, r: 3 },
        { q: -2, r: -1 },
      ].map(hexToPixel);
      for (const tile of tiles) {
        for (const spot of behindTheCoast) {
          expect(Math.hypot(tile.x - spot.x, tile.y - spot.y)).toBeGreaterThan(TILE_WIDTH / 2);
        }
      }
    } finally {
      dom.unmount();
    }
  });
});
