import { describe, expect, it } from "bun:test";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  COMBAT_PHASE_RANGED_SIEGE,
  TERRAIN_PLAINS,
  TILE_ID_STARTING_A,
} from "@mage-knight/shared";
import type { ClientHexState, HexEdge } from "../../../../../rust";
import { CombatPhaseTrack, getFortificationBadgeLabel } from "../../../../Combat/CombatPhaseTrack";
import { HexTooltip } from "../../../../HexTooltip";
import { HEX_SIZE } from "../../types";
import { createWorldLayers } from "../../worldLayers";
import {
  WALL_GRAPHICS_LABEL,
  computeWallEdgeSegments,
  hasWallBetween,
  renderWalls,
} from "../walls";

describe("walls geometry and Pixi rendering", () => {
  const wallEdges: HexEdge[] = [
    { a: { q: 0, r: 0 }, b: { q: 1, r: 0 } },
    { a: { q: 0, r: 0 }, b: { q: 1, r: -1 } },
  ];

  it("checks wall adjacency symmetrically and rejects non-adjacent or missing edges", () => {
    expect(hasWallBetween(wallEdges, { q: 0, r: 0 }, { q: 1, r: 0 })).toBe(true);
    expect(hasWallBetween(wallEdges, { q: 1, r: 0 }, { q: 0, r: 0 })).toBe(true);
    expect(hasWallBetween(wallEdges, { q: 0, r: 0 }, { q: 0, r: 1 })).toBe(false);
    expect(hasWallBetween(wallEdges, { q: 0, r: 0 }, { q: 2, r: 0 })).toBe(false);
    expect(hasWallBetween([], { q: 0, r: 0 }, { q: 1, r: 0 })).toBe(false);
    expect(hasWallBetween(undefined, { q: 0, r: 0 }, { q: 1, r: 0 })).toBe(false);
    expect(hasWallBetween(wallEdges, null, { q: 1, r: 0 })).toBe(false);

    // Even if a non-adjacent edge were present in the list, distance != 1 is rejected.
    const malformed: HexEdge[] = [{ a: { q: 0, r: 0 }, b: { q: 2, r: 0 } }];
    expect(hasWallBetween(malformed, { q: 0, r: 0 }, { q: 2, r: 0 })).toBe(false);
  });

  it("computes aligned world-space segments of exact hex edge length and respects exclusions", () => {
    const segments = computeWallEdgeSegments([
      ...wallEdges,
      { a: { q: 0, r: 0 }, b: { q: 2, r: 0 } }, // non-adjacent -> skipped
    ]);
    expect(segments).toHaveLength(2);

    for (const seg of segments) {
      const dx = seg.end.x - seg.start.x;
      const dy = seg.end.y - seg.start.y;
      const edgeLength = Math.hypot(dx, dy);
      expect(edgeLength).toBeCloseTo(HEX_SIZE, 4);
    }

    // Excluding one endpoint hides that edge while keeping unrelated wall edges.
    const filtered = computeWallEdgeSegments(wallEdges, new Set(["1,0"]));
    expect(filtered).toHaveLength(1);
    expect(filtered[0]?.edge).toEqual({ a: { q: 0, r: 0 }, b: { q: 1, r: -1 } });
  });

  it("renders a single labeled Graphics child on layers.walls and clears it when walls empty", () => {
    const { layers } = createWorldLayers();

    renderWalls(layers, wallEdges);
    expect(layers.walls.children).toHaveLength(1);
    expect(layers.walls.children[0]?.label).toBe(WALL_GRAPHICS_LABEL);
    expect(layers.walls.children[0]?.eventMode).toBe("none");

    renderWalls(layers, []);
    expect(layers.walls.children).toHaveLength(0);
  });
});

describe("HexTooltip wall-crossing indicator", () => {
  const emptyPlainsHex: ClientHexState = {
    coord: { q: 1, r: 0 },
    tileId: TILE_ID_STARTING_A,
    terrain: TERRAIN_PLAINS,
    site: null,
    rampagingEnemies: [],
    enemies: [],
    ruinsToken: null,
    shieldTokens: [],
  };

  it("shows the wall-crossing badge even on a plain hex when separated by a wall", () => {
    const htmlWithWall = renderToStaticMarkup(
      createElement(HexTooltip, {
        hex: emptyPlainsHex,
        coord: emptyPlainsHex.coord,
        position: { x: 100, y: 100 },
        isVisible: true,
        isSeparatedByWall: true,
      })
    );
    expect(htmlWithWall).toContain("Wall: +1 Move / Fortified");
    expect(htmlWithWall).toContain('data-testid="hex-tooltip-wall-badge"');

    const htmlWithoutWall = renderToStaticMarkup(
      createElement(HexTooltip, {
        hex: emptyPlainsHex,
        coord: emptyPlainsHex.coord,
        position: { x: 100, y: 100 },
        isVisible: true,
        isSeparatedByWall: false,
      })
    );
    expect(htmlWithoutWall).toBe("");
  });
});

describe("CombatPhaseTrack fortification badge", () => {
  it("distinguishes fortified site, wall fortified, and site + wall sources", () => {
    expect(getFortificationBadgeLabel(false, false)).toBeNull();
    expect(getFortificationBadgeLabel(true, false)).toBe("Fortified Site");
    expect(getFortificationBadgeLabel(false, true)).toBe("Wall Fortified");
    expect(getFortificationBadgeLabel(true, true)).toBe("Fortified Site + Wall");

    const wallOnlyHtml = renderToStaticMarkup(
      createElement(CombatPhaseTrack, {
        phase: COMBAT_PHASE_RANGED_SIEGE,
        isAtFortifiedSite: false,
        isWallFortified: true,
      })
    );
    expect(wallOnlyHtml).toContain("Wall Fortified");
    expect(wallOnlyHtml).toContain('data-testid="combat-fortification-badge"');

    const siteAndWallHtml = renderToStaticMarkup(
      createElement(CombatPhaseTrack, {
        phase: COMBAT_PHASE_RANGED_SIEGE,
        isAtFortifiedSite: true,
        isWallFortified: true,
      })
    );
    expect(siteAndWallHtml).toContain("Fortified Site + Wall");
    expect(siteAndWallHtml).not.toContain("Double Fortified");

    const wonHtml = renderToStaticMarkup(
      createElement(CombatPhaseTrack, {
        phase: COMBAT_PHASE_RANGED_SIEGE,
        isWon: true,
        isAtFortifiedSite: true,
        isWallFortified: true,
      })
    );
    expect(wonHtml).not.toContain("combat-fortification-badge");
  });
});
