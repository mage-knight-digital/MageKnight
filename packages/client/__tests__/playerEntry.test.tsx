import { describe, expect, it } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { HERO_ARYTHEA, HERO_TOVAK } from "@mage-knight/shared";
import { PlayerEntry } from "../src/components/PlayerList/PlayerEntry";
import {
  TEST_PLAYER_0,
  TEST_PLAYER_1,
  createMinimalPlayer,
} from "./helpers/clientStateFixtures";

describe("PlayerEntry round-order token flipped indicator", () => {
  it("shows public relic counts including zero only for participating scenarios", () => {
    const render = (relicPieces?: number) => renderToStaticMarkup(
      <PlayerEntry player={createMinimalPlayer({ relicPieces })} isActive={false} isLocalPlayer={false} />
    );
    expect(render()).not.toContain("relic");
    expect(render(0)).toContain("0 relic pieces");
    expect(render(1)).toContain("1 relic piece");
    expect(render(2)).toContain("2 relic pieces");
  });

  it("says the next turn is skipped when roundOrderTokenFlipped is true", () => {
    const player = createMinimalPlayer({
      id: TEST_PLAYER_1,
      hero: HERO_TOVAK,
      roundOrderTokenFlipped: true,
    });

    const html = renderToStaticMarkup(
      <PlayerEntry player={player} isActive={false} isLocalPlayer={true} />
    );

    expect(html).toContain("player-entry--token-flipped");
    expect(html).toContain("Skips the next turn");
    expect(html).toContain("Tovak");
    expect(html).toContain(">you<");
    expect(html).not.toContain("aria-current");
  });

  it("renders cleanly alongside active turn state (e.g., cooperative Step 8)", () => {
    const player = createMinimalPlayer({
      id: TEST_PLAYER_1,
      hero: HERO_ARYTHEA,
      roundOrderTokenFlipped: true,
    });

    const html = renderToStaticMarkup(
      <PlayerEntry player={player} isActive={true} isLocalPlayer={false} />
    );

    expect(html).toContain("player-entry--active");
    expect(html).toContain("player-entry--token-flipped");
    expect(html).toContain("Skips the next turn");
    expect(html).toContain('aria-current="true"');
  });

  it("omits flipped badge and class when roundOrderTokenFlipped is false", () => {
    const player = createMinimalPlayer({
      id: TEST_PLAYER_0,
      hero: HERO_ARYTHEA,
      roundOrderTokenFlipped: false,
    });

    const html = renderToStaticMarkup(
      <PlayerEntry player={player} isActive={true} isLocalPlayer={true} />
    );

    expect(html).not.toContain("player-entry--token-flipped");
    expect(html).not.toContain("Skips the next turn");
    expect(html).toContain("Arythea");
    expect(html).toContain(">you<");
  });
});
