import { describe, expect, it } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { HERO_ARYTHEA, HERO_TOVAK, type ClientPlayer } from "@mage-knight/shared";
import { PlayerEntry } from "../src/components/PlayerList/PlayerEntry";
import { createMinimalPlayer } from "./helpers/clientStateFixtures";

describe("PlayerEntry round-order token flipped indicator", () => {
  it("renders the SKIP NEXT badge and accessible title when roundOrderTokenFlipped is true", () => {
    const player = createMinimalPlayer({
      id: "player_1",
      hero: HERO_TOVAK,
      roundOrderTokenFlipped: true,
    });

    const html = renderToStaticMarkup(
      <PlayerEntry player={player} isActive={false} isLocalPlayer={true} />
    );

    expect(html).toContain("player-entry--token-flipped");
    expect(html).toContain("player-entry__badge--flipped");
    expect(html).toContain("SKIP NEXT");
    expect(html).toContain("YOU");
    expect(html).toContain("Round Order token flipped — next turn skipped");
    expect(html).toContain(
      "tovak - Waiting (Round Order token flipped — next turn skipped)"
    );
  });

  it("renders cleanly alongside active turn state (e.g., cooperative Step 8)", () => {
    const player = createMinimalPlayer({
      id: "player_1",
      hero: HERO_ARYTHEA,
      roundOrderTokenFlipped: true,
    });

    const html = renderToStaticMarkup(
      <PlayerEntry player={player} isActive={true} isLocalPlayer={false} />
    );

    expect(html).toContain("player-entry--active");
    expect(html).toContain("player-entry--token-flipped");
    expect(html).toContain("SKIP NEXT");
    expect(html).toContain(
      "arythea - Active Turn (Round Order token flipped — next turn skipped)"
    );
  });

  it("omits flipped badge and class when roundOrderTokenFlipped is false", () => {
    const player = createMinimalPlayer({
      id: "player_0",
      hero: HERO_ARYTHEA,
      roundOrderTokenFlipped: false,
    });

    const html = renderToStaticMarkup(
      <PlayerEntry player={player} isActive={true} isLocalPlayer={true} />
    );

    expect(html).not.toContain("player-entry--token-flipped");
    expect(html).not.toContain("player-entry__badge--flipped");
    expect(html).not.toContain("SKIP NEXT");
    expect(html).toContain("YOU");
    expect(html).toContain('title="arythea - Active Turn"');
  });

  it("handles legacy snapshots missing roundOrderTokenFlipped gracefully", () => {
    const legacyPlayer = {
      ...createMinimalPlayer({ id: "player_0", hero: HERO_ARYTHEA }),
      roundOrderTokenFlipped: undefined,
    } as unknown as ClientPlayer;

    const html = renderToStaticMarkup(
      <PlayerEntry player={legacyPlayer} isActive={false} isLocalPlayer={false} />
    );

    expect(html).not.toContain("player-entry--token-flipped");
    expect(html).not.toContain("SKIP NEXT");
    expect(html).toContain('title="arythea - Waiting"');
  });
});
