import { describe, expect, it } from "bun:test";

describe("useGameBoardRenderer issue #71", () => {
  it("does not pass full state into useGameBoardRenderer or depend on non-map state in its board render effect", async () => {
    const rendererSource = await Bun.file(
      new URL(
        "../src/components/GameBoard/hooks/useGameBoardRenderer.ts",
        import.meta.url
      )
    ).text();
    const gridSource = await Bun.file(
      new URL(
        "../src/components/GameBoard/PixiHexGrid.tsx",
        import.meta.url
      )
    ).text();

    // PixiHexGrid should pass narrowed map/players/timeOfDay props instead of full state
    expect(gridSource).not.toMatch(/useGameBoardRenderer\(\{\s*isInitialized,\s*state,/s);
    expect(gridSource).toContain("map:");
    expect(gridSource).toMatch(
      /useEffect\(\(\)\s*=>\s*\{\s*resetRendererRef\.current = resetRenderer;\s*\},\s*\[resetRenderer\]\)/s
    );

    // useGameBoardRenderer should not take full ClientGameState or depend on full state / exploreTargets / isInCinematic / playCinematic / onHeroRightClick
    expect(rendererSource).not.toContain("state: ClientGameState | null");
    expect(rendererSource).not.toMatch(/,\s*state,\s*player\?\.position/s);
    expect(rendererSource).not.toMatch(/\[\s*isInitialized,\s*state,/s);
    expect(rendererSource).toContain("wasFlipInProgress");
    expect(rendererSource).toContain("postFlipUpdateCounter");
    expect(rendererSource).toContain("shouldRenderShieldLayer");
    expect(rendererSource).toContain("resolvePostRenderShieldKey");
    expect(rendererSource).toContain("lastRenderedShieldKeyRef");
  });
});
