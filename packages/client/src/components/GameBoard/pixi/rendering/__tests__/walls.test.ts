import { describe, expect, it } from "bun:test";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  COMBAT_PHASE_RANGED_SIEGE,
  HEX_DIRECTIONS,
  TERRAIN_PLAINS,
  TILE_ID_STARTING_A,
  getNeighbor,
} from "@mage-knight/shared";
import type { ClientHexState, HexEdge } from "../../../../../rust";
import { CombatPhaseTrack, getFortificationBadgeLabel } from "../../../../Combat/CombatPhaseTrack";
import { HexTooltip } from "../../../../HexTooltip";
import { hexToPixel } from "../../hexMath";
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

  it("computes aligned world-space segments on exact shared hex edges across all 6 directions", () => {
    // Non-origin anchor verifies world translation, edge alignment, and direction symmetry.
    const anchor = { q: 3, r: -2 };
    const anchorPixel = hexToPixel(anchor);

    for (const dir of HEX_DIRECTIONS) {
      const neighbor = getNeighbor(anchor, dir);
      const neighborPixel = hexToPixel(neighbor);
      const expectedMidX = (anchorPixel.x + neighborPixel.x) / 2;
      const expectedMidY = (anchorPixel.y + neighborPixel.y) / 2;

      const forwardSegs = computeWallEdgeSegments([{ a: anchor, b: neighbor }]);
      const reverseSegs = computeWallEdgeSegments([{ a: neighbor, b: anchor }]);
      expect(forwardSegs).toHaveLength(1);
      expect(reverseSegs).toHaveLength(1);

      const fwd = forwardSegs[0]!;
      const rev = reverseSegs[0]!;

      // Exact hex edge length and exact midpoint between the two world hex centers.
      expect(Math.hypot(fwd.end.x - fwd.start.x, fwd.end.y - fwd.start.y)).toBeCloseTo(HEX_SIZE, 4);
      expect((fwd.start.x + fwd.end.x) / 2).toBeCloseTo(expectedMidX, 4);
      expect((fwd.start.y + fwd.end.y) / 2).toBeCloseTo(expectedMidY, 4);

      // Reversed edge (b, a) traces the exact same boundary segment (endpoints reversed).
      expect(rev.start.x).toBeCloseTo(fwd.end.x, 4);
      expect(rev.start.y).toBeCloseTo(fwd.end.y, 4);
      expect(rev.end.x).toBeCloseTo(fwd.start.x, 4);
      expect(rev.end.y).toBeCloseTo(fwd.start.y, 4);
    }

    // Non-adjacent edges are skipped and endpoint exclusions filter only affected edges.
    const segments = computeWallEdgeSegments([
      ...wallEdges,
      { a: { q: 0, r: 0 }, b: { q: 2, r: 0 } },
    ]);
    expect(segments).toHaveLength(2);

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
    expect(htmlWithWall).toContain("Wall: normally +1 Move / Fortified");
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
    expect(htmlWithoutWall).not.toContain('data-testid="hex-tooltip-wall-badge"');
    expect(htmlWithoutWall).toContain('data-testid="hex-tooltip-terrain"');
    expect(htmlWithoutWall).toContain("Plains");
  });
});

describe("CombatPhaseTrack fortification badge", () => {
  it("distinguishes fortified site, wall fortified, and site + wall sources", () => {
    expect(getFortificationBadgeLabel(false, false)).toBeNull();
    expect(getFortificationBadgeLabel(true, false)).toBe("Fortified site");
    expect(getFortificationBadgeLabel(false, true)).toBe("Wall fortified");
    expect(getFortificationBadgeLabel(true, true)).toBe("Fortified site + wall");

    const wallOnlyHtml = renderToStaticMarkup(
      createElement(CombatPhaseTrack, {
        phase: COMBAT_PHASE_RANGED_SIEGE,
        isAtFortifiedSite: false,
        isWallFortified: true,
      })
    );
    expect(wallOnlyHtml).toContain("Wall fortified");
    expect(wallOnlyHtml).toContain('data-testid="combat-fortification-badge"');

    const siteAndWallHtml = renderToStaticMarkup(
      createElement(CombatPhaseTrack, {
        phase: COMBAT_PHASE_RANGED_SIEGE,
        isAtFortifiedSite: true,
        isWallFortified: true,
      })
    );
    expect(siteAndWallHtml).toContain("Fortified site + wall");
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
