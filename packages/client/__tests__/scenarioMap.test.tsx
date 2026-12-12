import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { renderToStaticMarkup } from "react-dom/server";
import {
  SETUP_FILTER_SOLO,
  SETUP_SCENARIOS,
  SetupScreen,
  getSetupScenarioLaunchConfig,
} from "../src/components/Setup/SetupScreen";
import {
  MAP_LAYOUT_OPEN,
  MAP_LAYOUT_WEDGE,
  layOutScenarioMap,
} from "../src/components/Setup/scenarioMap";
import { hexToPixel } from "../src/components/GameBoard/pixi/hexMath";
import { TILE_HEIGHT } from "../src/components/GameBoard/pixi/types";

const ENGINE_SCENARIOS = readFileSync(
  join(import.meta.dir, "../../engine-rs/crates/mk-data/src/scenarios.rs"),
  "utf8"
);
const ENGINE_SHAPE_WEDGE = "Wedge";

/** Scenario ids double as the names of the functions that build them. */
function engineTiles(scenarioId: string) {
  const match = new RegExp(
    `pub fn ${scenarioId}\\(\\) -> ScenarioConfig \\{\\s*ScenarioConfig \\{\\s*` +
      `countryside_tile_count: (\\d+),\\s*core_tile_count: (\\d+),\\s*` +
      `city_tile_count: (\\d+),\\s*map_shape: MapShape::(\\w+),`
  ).exec(ENGINE_SCENARIOS);
  if (!match) throw new Error(`No engine scenario "${scenarioId}"`);
  return {
    layout: match[4] === ENGINE_SHAPE_WEDGE ? MAP_LAYOUT_WEDGE : MAP_LAYOUT_OPEN,
    countryside: Number(match[1]),
    core: Number(match[2]),
    cities: Number(match[3]),
  };
}

const maps = SETUP_SCENARIOS.flatMap((scenario) =>
  Array.from({ length: scenario.maxPlayers - scenario.minPlayers + 1 }, (_, index) => {
    const players = (scenario.minPlayers + index) as 1 | 2 | 3 | 4;
    return { scenario, players, tiles: scenario.mapTiles[players]! };
  })
);

describe("scenario map preview", () => {
  for (const { scenario, players, tiles } of maps) {
    const name = `${scenario.title}, ${players} player(s)`;

    it(`deals every tile once without overlap: ${name}`, () => {
      const placed = layOutScenarioMap(tiles);
      expect(placed).toHaveLength(1 + tiles.countryside + tiles.core + tiles.cities);
      expect(new Set(placed.map((tile) => tile.tileId)).size).toBe(placed.length);

      // Touching tiles sit sqrt(21) hexes apart, about 0.92 of a tile's height.
      for (const [index, a] of placed.entries()) {
        for (const b of placed.slice(index + 1)) {
          expect(Math.hypot(a.x - b.x, a.y - b.y)).toBeGreaterThan(TILE_HEIGHT * 0.9);
        }
      }
    });

    const launch = getSetupScenarioLaunchConfig(scenario.key, players)!;
    if (!launch.serverScenario) {
      it(`matches the engine's tile counts: ${name}`, () => {
        expect(tiles).toEqual(engineTiles(launch.scenarioId));
      });
    }
  }

  it("follows the engine's wedge: first tiles north-east and east of the start", () => {
    const placed = layOutScenarioMap({
      layout: MAP_LAYOUT_WEDGE,
      countryside: 2,
      core: 0,
      cities: 0,
    });
    expect(placed.map(({ x, y }) => ({ x, y }))).toEqual([
      hexToPixel({ q: 0, r: 0 }),
      hexToPixel({ q: 1, r: -3 }),
      hexToPixel({ q: 3, r: -2 }),
    ]);
  });

  it("keeps the city off the coast", () => {
    const placed = layOutScenarioMap({
      layout: MAP_LAYOUT_WEDGE,
      countryside: 2,
      core: 0,
      cities: 1,
    });
    const city = placed.find((tile) => tile.tileId === "core_8_red_city")!;
    expect({ x: city.x, y: city.y }).toEqual(hexToPixel({ q: 4, r: -5 }));
  });

  it("draws the selected scenario's map on the setup screen", () => {
    const html = renderToStaticMarkup(<SetupScreen scenarioFilter={SETUP_FILTER_SOLO} />);
    expect(html.match(/<image /g)).toHaveLength(12);
    expect(html).toContain("starting_a.png");
  });
});
