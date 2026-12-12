import { describe, expect, it } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  ALL_EXPANSIONS,
  BASE_HEROES,
  EXPANSION_KRANG,
  HERO_ARYTHEA,
  HERO_KRANG,
  HERO_LORE,
  HERO_TOVAK,
  getAvailableHeroes,
} from "@mage-knight/shared";
import { MarchReview } from "../src/components/Setup/MarchReview";
import { MusterStep } from "../src/components/Setup/MusterStep";
import { SETUP_SCENARIOS, getSetupScenarioMap } from "../src/components/Setup/SetupScreen";
import { openingSentences } from "../src/components/Setup/heroMeta";
import { layOutHeroTile } from "../src/components/Setup/heroTileLayout";

const ignore = () => {};
const ROOM_SIZE = 3;
const LORE_LIMIT = 420;

function renderMuster(props: Partial<Parameters<typeof MusterStep>[0]> = {}) {
  return renderToStaticMarkup(
    <MusterStep
      availableHeroes={BASE_HEROES}
      seats={[null]}
      activeSeatIndex={0}
      allSelected={false}
      onSelectSeat={ignore}
      onAssignHero={ignore}
      onClearSeat={ignore}
      onNext={ignore}
      {...props}
    />
  );
}

describe("hero tile layout", () => {
  for (let count = 1; count <= 10; count++) {
    it(`fits ${count} heroes together without overlap`, () => {
      const { hexes, across, down } = layOutHeroTile(count);
      expect(hexes).toHaveLength(count);

      for (const [index, a] of hexes.entries()) {
        expect(a.x + 1).toBeLessThanOrEqual(across);
        expect(a.y + 1).toBeLessThanOrEqual(down);
        for (const b of hexes.slice(index + 1)) {
          // Hexes in one row sit a full width apart; stepped rows are offset by half.
          const sameRow = a.y === b.y;
          const nextRow = Math.abs(a.y - b.y) === 0.75;
          if (sameRow) expect(Math.abs(a.x - b.x)).toBeGreaterThanOrEqual(1);
          if (nextRow) expect(Math.abs(a.x - b.x) % 1).toBe(0.5);
        }
      }
    });
  }

  it("makes one map tile from the full roster", () => {
    const { hexes } = layOutHeroTile(getAvailableHeroes(ALL_EXPANSIONS).length);
    const rowSizes = [0, 0.75, 1.5].map((y) => hexes.filter((hex) => hex.y === y).length);
    expect(rowSizes).toEqual([2, 3, 2]);
  });
});

describe("hero lore", () => {
  it("stops at the end of a sentence", () => {
    for (const { flavorText } of Object.values(HERO_LORE)) {
      const opening = openingSentences(flavorText, LORE_LIMIT);
      expect(flavorText.startsWith(opening)).toBe(true);
      expect(opening.length).toBeLessThanOrEqual(LORE_LIMIT);
      expect(opening).toMatch(/[.?!]$/);
    }
  });

  it("keeps the first sentence even when it is too long", () => {
    expect(openingSentences("One long sentence. Two.", 5)).toBe("One long sentence.");
  });
});

describe("hero step", () => {
  it("skips the player list when one person is choosing", () => {
    const html = renderMuster();
    expect(html).not.toContain('aria-label="Players"');
    expect(html).toContain("Pick a hero to continue.");
  });

  it("marks heroes other players have taken", () => {
    const html = renderMuster({ seats: [HERO_ARYTHEA, null], activeSeatIndex: 1 });
    expect(html).toContain('aria-label="Players"');
    expect(html).toContain("Player 2, pick a hero.");
    expect(html.match(/aria-disabled="true"/g)).toHaveLength(1);
  });

  it("lets a lone player switch heroes after choosing", () => {
    const html = renderMuster({ seats: [HERO_ARYTHEA], allSelected: true });
    expect(html).not.toContain("aria-disabled");
  });

  it("explains the invite when creating an online room", () => {
    expect(renderMuster({ onlineRoomSize: ROOM_SIZE })).toContain(
      "The others pick theirs when they join."
    );
    const html = renderMuster({
      onlineRoomSize: ROOM_SIZE,
      seats: [HERO_TOVAK],
      allSelected: true,
      isSubmitting: true,
    });
    expect(html).toContain("Creating room");
    expect(html).toContain("disabled");
  });
});

describe("march step", () => {
  it("shows the party, the map and any expansions in play", () => {
    const scenario = SETUP_SCENARIOS.find((option) => option.maxPlayers > 1)!;
    const html = renderToStaticMarkup(
      <MarchReview
        scenario={scenario}
        seats={[HERO_ARYTHEA, HERO_KRANG]}
        mapTiles={getSetupScenarioMap(scenario.key, 2)}
        enabledExpansions={[EXPANSION_KRANG]}
        isLaunchable
        onBack={ignore}
        onLaunch={ignore}
      />
    );
    expect(html).toContain(scenario.title);
    expect(html).toContain("Player 2");
    expect(html).toContain("<dt>With</dt>");
    expect(html).toContain("starting_");
  });
});
