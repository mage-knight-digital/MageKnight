import { describe, expect, it } from "bun:test";
import {
  CARD_MARCH,
  CARD_RAGE,
  HERO_ARYTHEA,
  HERO_TOVAK,
  MANA_BLUE,
  MANA_RED,
  TERRAIN_PLAINS,
} from "@mage-knight/shared";
import type { ClientMapState, ClientPlayer } from "../../../../rust";
import {
  INCOMPLETE_LAYER_SIGNATURE,
  computeHeroRenderSignature,
  computeHeroVisualKey,
  computeMapRenderSignatures,
  computeShieldRenderKey,
  getPositionedPlayerIds,
  planBoardLayerUpdates,
  pruneKnownTileIds,
  resolvePostRenderMapSignatures,
  resolvePostRenderShieldKey,
  shouldDeferEnemiesToTileReveal,
  shouldRenderShieldLayer,
} from "../boardRenderState";
import {
  createMinimalPlayer,
  TEST_RUINS_TOKEN_ALTAR_BLUE,
  TEST_RUINS_TOKEN_ENEMY_GREEN_BROWN,
} from "../../../../../__tests__/helpers/clientStateFixtures";

function createBaseMap(): ClientMapState {
  return {
    tiles: [
      {
        centerCoord: { q: 0, r: 0 },
        revealed: true,
        tileId: "starting_a",
        rotation: 0,
      },
    ],
    hexes: {
      "0,0": {
        coord: { q: 0, r: 0 },
        terrain: TERRAIN_PLAINS,
        tileId: "starting_a",
        site: null,
        rampagingEnemies: [],
        enemies: [],
        ruinsToken: null,
        shieldTokens: [],
      },
      "1,0": {
        coord: { q: 1, r: 0 },
        terrain: TERRAIN_PLAINS,
        tileId: "starting_a",
        site: null,
        rampagingEnemies: [],
        enemies: [{ color: "green", isRevealed: false, tokenId: null }],
        ruinsToken: null,
        shieldTokens: [],
      },
      "0,1": {
        coord: { q: 0, r: 1 },
        terrain: TERRAIN_PLAINS,
        tileId: "starting_a",
        site: null,
        rampagingEnemies: [],
        enemies: [],
        ruinsToken: null,
        shieldTokens: [],
      },
    },
    tileSlots: {
      "0,0": { coord: { q: 0, r: 0 }, row: 0, filled: true },
      "1,-3": { coord: { q: 1, r: -3 }, row: 1, filled: false },
    },
  };
}

describe("boardRenderState", () => {
  it("handles null and undefined inputs safely", () => {
    const emptySig = computeMapRenderSignatures(null);
    expect(emptySig).toEqual({
      combined: "",
      tiles: "",
      cityMarkers: "",
      overlays: "",
      walls: "",
      tileSlots: "",
      enemies: "",
      ruins: "",
      shields: "",
    });
    expect(computeMapRenderSignatures(undefined)).toEqual(emptySig);
    expect(computeHeroRenderSignature(null, "player_0", true)).toBe("");
    expect(computeHeroRenderSignature(undefined, null, false)).toBe("");

    const nextSig = computeMapRenderSignatures(createBaseMap());
    expect(planBoardLayerUpdates(null, nextSig)).toEqual({
      renderBoardShape: true,
      renderTiles: true,
      renderCityMarkers: true,
      renderOverlays: true,
      renderWalls: true,
      renderEnemies: true,
      renderRuins: true,
      renderShields: true,
    });
    expect(planBoardLayerUpdates(emptySig, nextSig)).toEqual({
      renderBoardShape: true,
      renderTiles: true,
      renderCityMarkers: true,
      renderOverlays: true,
      renderWalls: true,
      renderEnemies: true,
      renderRuins: true,
      renderShields: true,
    });
  });

  it("keeps map and hero signatures identical across JSON-cloned non-map state updates", () => {
    const map1 = createBaseMap();
    const player1 = createMinimalPlayer({
      hero: HERO_ARYTHEA,
      hand: [CARD_MARCH, CARD_RAGE],
      deckCount: 14,
    });

    // Simulate WebSocket JSON.parse creating fresh object references while changing non-map state
    const map2 = JSON.parse(JSON.stringify(map1)) as ClientMapState;
    const player2 = JSON.parse(
      JSON.stringify({
        ...player1,
        movePoints: 4,
        fame: 7,
        hand: [CARD_RAGE],
        playArea: [CARD_MARCH],
        playedCardFromHandThisTurn: true,
        manaTokens: [{ color: MANA_RED }],
        crystals: { red: 1, blue: 0, green: 0, white: 0 },
      })
    ) as ClientPlayer;

    const mapSig1 = computeMapRenderSignatures(map1);
    const mapSig2 = computeMapRenderSignatures(map2);
    expect(mapSig2).toEqual(mapSig1);
    expect(mapSig2.combined).toBe(mapSig1.combined);

    const heroSig1 = computeHeroRenderSignature([player1], "player_0", true);
    const heroSig2 = computeHeroRenderSignature([player2], "player_0", true);
    expect(heroSig2).toBe(heroSig1);
  });

  it("is invariant to insertion order of hexes and tileSlots keys", () => {
    const mapA = createBaseMap();
    const mapB: ClientMapState = {
      tiles: mapA.tiles,
      hexes: {
        "0,1": mapA.hexes["0,1"]!,
        "1,0": mapA.hexes["1,0"]!,
        "0,0": mapA.hexes["0,0"]!,
      },
      tileSlots: {
        "1,-3": mapA.tileSlots!["1,-3"]!,
        "0,0": mapA.tileSlots!["0,0"]!,
      },
    };

    expect(computeMapRenderSignatures(mapB)).toEqual(
      computeMapRenderSignatures(mapA)
    );
  });

  it("keeps map signature unchanged while changing hero signature on hero movement, position nulling, player switch, and right-click changes", () => {
    const map1 = createBaseMap();
    const map2 = JSON.parse(JSON.stringify(map1)) as ClientMapState;
    const playerBefore = createMinimalPlayer({ hero: HERO_ARYTHEA, position: { q: 0, r: 0 } });
    const playerAfter = createMinimalPlayer({ hero: HERO_ARYTHEA, position: { q: 1, r: -1 } });
    const playerNullPos = createMinimalPlayer({ hero: HERO_ARYTHEA, position: null });
    const playerTwo = createMinimalPlayer({
      id: "player_1",
      hero: HERO_TOVAK,
      position: { q: 1, r: -1 },
    });

    expect(computeMapRenderSignatures(map2).combined).toBe(
      computeMapRenderSignatures(map1).combined
    );
    expect(
      computeHeroRenderSignature([playerAfter], "player_0", true)
    ).not.toBe(computeHeroRenderSignature([playerBefore], "player_0", true));
    expect(
      computeHeroRenderSignature([playerNullPos], "player_0", true)
    ).not.toBe(computeHeroRenderSignature([playerBefore], "player_0", true));
    expect(
      computeHeroRenderSignature([playerAfter, playerTwo], "player_1", true)
    ).not.toBe(
      computeHeroRenderSignature([playerAfter, playerTwo], "player_0", true)
    );
    expect(
      computeHeroRenderSignature([playerAfter], "player_0", false)
    ).not.toBe(computeHeroRenderSignature([playerAfter], "player_0", true));

    // Positioned players filter out null-position players so stale hero containers are cleaned up
    expect(getPositionedPlayerIds([playerNullPos, playerTwo])).toEqual(
      new Set(["player_1"])
    );

    // Solo hero move preserves visual key so the hero container is moved without rebuilding sprites/masks
    expect(computeHeroVisualKey(HERO_ARYTHEA, true, 0, 1, true)).toBe(
      computeHeroVisualKey(HERO_ARYTHEA, true, 0, 1, true)
    );

    // Sharing a hex or switching local player in hotseat changes the visual key
    expect(computeHeroVisualKey(HERO_ARYTHEA, true, 0, 2, true)).not.toBe(
      computeHeroVisualKey(HERO_ARYTHEA, true, 0, 1, true)
    );
    expect(computeHeroVisualKey(HERO_TOVAK, false, 0, 1, false)).not.toBe(
      computeHeroVisualKey(HERO_TOVAK, true, 0, 1, true)
    );
  });

  it("plans tile + board shape updates when a new tile is explored", () => {
    const prevMap = createBaseMap();
    const nextMap: ClientMapState = {
      ...prevMap,
      tiles: [
        ...prevMap.tiles,
        {
          centerCoord: { q: 1, r: -3 },
          revealed: true,
          tileId: "countryside_1",
          rotation: 0,
        },
      ],
      tileSlots: {
        ...prevMap.tileSlots,
        "1,-3": { coord: { q: 1, r: -3 }, row: 1, filled: true },
      },
    };

    const plan = planBoardLayerUpdates(
      computeMapRenderSignatures(prevMap),
      computeMapRenderSignatures(nextMap)
    );

    expect(plan).toEqual({
      renderBoardShape: true,
      renderTiles: true,
      renderCityMarkers: false,
      renderOverlays: false,
      renderWalls: false,
      renderEnemies: false,
      renderRuins: false,
      renderShields: false,
    });
  });

  it("plans enemy updates (and skips tiles/boardShape) when an enemy is revealed, killed, or reordered in multi-enemy hexes", () => {
    const baseMap = createBaseMap();
    const twoEnemiesMap: ClientMapState = {
      ...baseMap,
      hexes: {
        ...baseMap.hexes,
        "1,0": {
          ...baseMap.hexes["1,0"]!,
          enemies: [
            { color: "green", isRevealed: false, tokenId: null },
            { color: "brown", isRevealed: false, tokenId: null },
          ],
        },
      },
    };

    const oneRevealedMap: ClientMapState = {
      ...twoEnemiesMap,
      hexes: {
        ...twoEnemiesMap.hexes,
        "1,0": {
          ...twoEnemiesMap.hexes["1,0"]!,
          enemies: [
            { color: "green", isRevealed: true, tokenId: "orc_1" },
            { color: "brown", isRevealed: false, tokenId: null },
          ],
        },
      },
    };

    expect(
      planBoardLayerUpdates(
        computeMapRenderSignatures(twoEnemiesMap),
        computeMapRenderSignatures(oneRevealedMap)
      )
    ).toEqual({
      renderBoardShape: false,
      renderTiles: false,
      renderCityMarkers: false,
      renderOverlays: false,
      renderWalls: false,
      renderEnemies: true,
      renderRuins: false,
      renderShields: false,
    });

    const reorderedMap: ClientMapState = {
      ...oneRevealedMap,
      hexes: {
        ...oneRevealedMap.hexes,
        "1,0": {
          ...oneRevealedMap.hexes["1,0"]!,
          enemies: [
            { color: "brown", isRevealed: false, tokenId: null },
            { color: "green", isRevealed: true, tokenId: "orc_1" },
          ],
        },
      },
    };

    expect(
      planBoardLayerUpdates(
        computeMapRenderSignatures(oneRevealedMap),
        computeMapRenderSignatures(reorderedMap)
      )
    ).toEqual({
      renderBoardShape: false,
      renderTiles: false,
      renderCityMarkers: false,
      renderOverlays: false,
      renderWalls: false,
      renderEnemies: true,
      renderRuins: false,
      renderShields: false,
    });

    const oneKilledMap: ClientMapState = {
      ...oneRevealedMap,
      hexes: {
        ...oneRevealedMap.hexes,
        "1,0": {
          ...oneRevealedMap.hexes["1,0"]!,
          enemies: [{ color: "brown", isRevealed: false, tokenId: null }],
        },
      },
    };

    expect(
      planBoardLayerUpdates(
        computeMapRenderSignatures(oneRevealedMap),
        computeMapRenderSignatures(oneKilledMap)
      )
    ).toEqual({
      renderBoardShape: false,
      renderTiles: false,
      renderCityMarkers: false,
      renderOverlays: false,
      renderWalls: false,
      renderEnemies: true,
      renderRuins: false,
      renderShields: false,
    });
  });

  it("plans shield-only updates when shieldTokens or conquered city status change", () => {
    const ORIGIN_HEX = "0,0";
    const SITE_TYPE_CITY = "city";
    const PLAYER_0 = "player_0";
    const PLAYER_1 = "player_1";

    const baseMap = createBaseMap();
    const partialAssaultMap: ClientMapState = {
      ...baseMap,
      hexes: {
        ...baseMap.hexes,
        [ORIGIN_HEX]: {
          ...baseMap.hexes[ORIGIN_HEX]!,
          tileId: "core_6_blue_city",
          site: {
            siteType: SITE_TYPE_CITY,
            owner: null,
            isConquered: false,
            isBurned: false,
            cityColor: MANA_BLUE,
            mineColor: null,
          },
          shieldTokens: [PLAYER_0],
        },
      },
    };

    expect(
      planBoardLayerUpdates(
        computeMapRenderSignatures(baseMap),
        computeMapRenderSignatures(partialAssaultMap)
      )
    ).toEqual({
      renderBoardShape: false,
      renderTiles: false,
      renderCityMarkers: false,
      renderOverlays: false,
      renderWalls: false,
      renderEnemies: false,
      renderRuins: false,
      renderShields: true,
    });

    // 1. Conquest-state invalidation isolated: shieldTokens stays UNCHANGED while site conquers/gains owner.
    const conqueredSameTokensMap: ClientMapState = {
      ...partialAssaultMap,
      hexes: {
        ...partialAssaultMap.hexes,
        [ORIGIN_HEX]: {
          ...partialAssaultMap.hexes[ORIGIN_HEX]!,
          site: {
            siteType: SITE_TYPE_CITY,
            owner: PLAYER_0,
            isConquered: true,
            isBurned: false,
            cityColor: MANA_BLUE,
            mineColor: null,
          },
          shieldTokens: [PLAYER_0],
        },
      },
    };

    expect(
      planBoardLayerUpdates(
        computeMapRenderSignatures(partialAssaultMap),
        computeMapRenderSignatures(conqueredSameTokensMap)
      )
    ).toEqual({
      renderBoardShape: false,
      renderTiles: false,
      renderCityMarkers: false,
      renderOverlays: false,
      renderWalls: false,
      renderEnemies: false,
      renderRuins: false,
      renderShields: true,
    });

    // 2. Shield-token invalidation isolated: site stays UNCHANGED while shieldTokens adds/reorders tokens.
    const addedShieldMap: ClientMapState = {
      ...partialAssaultMap,
      hexes: {
        ...partialAssaultMap.hexes,
        [ORIGIN_HEX]: {
          ...partialAssaultMap.hexes[ORIGIN_HEX]!,
          shieldTokens: [PLAYER_0, PLAYER_1],
        },
      },
    };
    const reorderedShieldMap: ClientMapState = {
      ...partialAssaultMap,
      hexes: {
        ...partialAssaultMap.hexes,
        [ORIGIN_HEX]: {
          ...partialAssaultMap.hexes[ORIGIN_HEX]!,
          shieldTokens: [PLAYER_1, PLAYER_0],
        },
      },
    };

    expect(
      planBoardLayerUpdates(
        computeMapRenderSignatures(partialAssaultMap),
        computeMapRenderSignatures(addedShieldMap)
      )
    ).toEqual({
      renderBoardShape: false,
      renderTiles: false,
      renderCityMarkers: false,
      renderOverlays: false,
      renderWalls: false,
      renderEnemies: false,
      renderRuins: false,
      renderShields: true,
    });
    expect(
      planBoardLayerUpdates(
        computeMapRenderSignatures(addedShieldMap),
        computeMapRenderSignatures(reorderedShieldMap)
      )
    ).toEqual({
      renderBoardShape: false,
      renderTiles: false,
      renderCityMarkers: false,
      renderOverlays: false,
      renderWalls: false,
      renderEnemies: false,
      renderRuins: false,
      renderShields: true,
    });

    // 3. Shield render-commit lifecycle:
    //    - Cancelled intro (didRenderShields = false) preserves null key so next pass still renders
    //      even when map signatures are unchanged (planRenderShields = false).
    //    - Committed render suppresses redundant redraw on identical follow-up pass.
    //    - Hero-binding change invalidates the shield key even when map signatures are unchanged.
    const shieldsSig = computeMapRenderSignatures(conqueredSameTokensMap).shields;
    const initialPlayers = [
      createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA }),
      createMinimalPlayer({ id: PLAYER_1, hero: HERO_TOVAK }),
    ];
    const swappedPlayers = [
      createMinimalPlayer({ id: PLAYER_0, hero: HERO_TOVAK }),
      createMinimalPlayer({ id: PLAYER_1, hero: HERO_ARYTHEA }),
    ];

    const keyInitial = computeShieldRenderKey(shieldsSig, initialPlayers);
    const keyAfterCancelledIntro = resolvePostRenderShieldKey(null, keyInitial, false);
    expect(keyAfterCancelledIntro).toBeNull();
    expect(shouldRenderShieldLayer(keyAfterCancelledIntro, keyInitial, false)).toBe(true);

    const keyAfterRender = resolvePostRenderShieldKey(
      keyAfterCancelledIntro,
      keyInitial,
      true
    );
    expect(keyAfterRender).toBe(keyInitial);
    expect(shouldRenderShieldLayer(keyAfterRender, keyInitial, false)).toBe(false);

    const keyAfterHeroChange = computeShieldRenderKey(shieldsSig, swappedPlayers);
    expect(keyAfterHeroChange).not.toBe(keyInitial);
    expect(shouldRenderShieldLayer(keyAfterRender, keyAfterHeroChange, false)).toBe(true);
  });

  it("supports replay backward scrubbing for removed tiles and unrevealed enemies", () => {
    const mapAfterExplore: ClientMapState = {
      ...createBaseMap(),
      tiles: [
        ...createBaseMap().tiles,
        {
          centerCoord: { q: 1, r: -3 },
          revealed: true,
          tileId: "countryside_1",
          rotation: 0,
        },
      ],
    };
    const knownTileIds = new Set(["starting_a", "countryside_1"]);

    // Scrubbing backward removes countryside_1
    const mapBeforeExplore = createBaseMap();
    pruneKnownTileIds(knownTileIds, mapBeforeExplore.tiles);
    expect(knownTileIds).toEqual(new Set(["starting_a"]));

    // Scrubbing backward also detects tile removal and enemy unreveal
    const enemyRevealedMap: ClientMapState = {
      ...mapBeforeExplore,
      hexes: {
        ...mapBeforeExplore.hexes,
        "1,0": {
          ...mapBeforeExplore.hexes["1,0"]!,
          enemies: [{ color: "green", isRevealed: true, tokenId: "orc_1" }],
        },
      },
    };
    expect(
      planBoardLayerUpdates(
        computeMapRenderSignatures(enemyRevealedMap),
        computeMapRenderSignatures(mapBeforeExplore)
      )
    ).toEqual({
      renderBoardShape: false,
      renderTiles: false,
      renderCityMarkers: false,
      renderOverlays: false,
      renderWalls: false,
      renderEnemies: true,
      renderRuins: false,
      renderShields: false,
    });
    expect(
      planBoardLayerUpdates(
        computeMapRenderSignatures(mapAfterExplore),
        computeMapRenderSignatures(mapBeforeExplore)
      ).renderTiles
    ).toBe(true);
  });

  it("resolves post-render map signatures without self-poisoning normal reveals while preserving deferred flip updates", () => {
    const prevMap = createBaseMap();
    const revealedMap: ClientMapState = {
      ...prevMap,
      tiles: [
        ...prevMap.tiles,
        {
          centerCoord: { q: 1, r: -3 },
          revealed: true,
          tileId: "countryside_1",
          rotation: 0,
        },
      ],
      hexes: {
        ...prevMap.hexes,
        "1,0": {
          ...prevMap.hexes["1,0"]!,
          enemies: [{ color: "green", isRevealed: true, tokenId: "orc_1" }],
        },
      },
    };

    const prevSig = computeMapRenderSignatures(prevMap);
    const nextSig = computeMapRenderSignatures(revealedMap);
    const plan = planBoardLayerUpdates(prevSig, nextSig);

    // Normal reveal (wasFlipInProgress=false) commits the newly rendered enemies signature
    expect(
      resolvePostRenderMapSignatures(prevSig, nextSig, plan, { deferEnemyCommit: false })
    ).toEqual(nextSig);

    // Update arriving while flip was already in flight (wasFlipInProgress=true) preserves old enemies
    const deferredSig = resolvePostRenderMapSignatures(prevSig, nextSig, plan, {
      deferEnemyCommit: true,
    });
    expect(deferredSig.tiles).toBe(nextSig.tiles);
    expect(deferredSig.enemies).toBe(prevSig.enemies);

    // Next pass after flip finishes sees the pending enemy diff
    expect(planBoardLayerUpdates(deferredSig, nextSig)).toEqual({
      renderBoardShape: false,
      renderTiles: false,
      renderCityMarkers: false,
      renderOverlays: false,
      renderWalls: false,
      renderEnemies: true,
      renderRuins: false,
      renderShields: false,
    });
  });

  it("defers enemy rendering only when renderTiles actually reveals at least one tile", () => {
    expect(
      shouldDeferEnemiesToTileReveal({
        isExploration: true,
        hasAnimManager: true,
        hasParticleManager: true,
        revealingTileCount: 1,
        revealingHexCount: 7,
      })
    ).toBe(true);

    expect(
      shouldDeferEnemiesToTileReveal({
        isExploration: true,
        hasAnimManager: true,
        hasParticleManager: true,
        revealingTileCount: 0,
        revealingHexCount: 7,
      })
    ).toBe(false);
  });

  it("changes tile signature across rotations 0..=5", () => {
    const baseMap = createBaseMap();
    const signatures = [0, 1, 2, 3, 4, 5].map((rotation) =>
      computeMapRenderSignatures({
        ...baseMap,
        tiles: [
          {
            centerCoord: { q: 0, r: 0 },
            revealed: true,
            tileId: "starting_a",
            rotation,
          },
        ],
      })
    );

    expect(new Set(signatures.map((s) => s.tiles)).size).toBe(6);

    for (let r = 1; r <= 5; r++) {
      expect(planBoardLayerUpdates(signatures[0]!, signatures[r]!)).toEqual({
        renderBoardShape: false,
        renderTiles: true,
        renderCityMarkers: false,
        renderOverlays: false,
        renderWalls: false,
        renderEnemies: false,
        renderRuins: false,
        renderShields: false,
      });
    }
  });

  it("plans ruins-only updates across placement, reveal, token change, and conquest without redrawing enemies", () => {
    const emptyMap = createBaseMap();
    const unrevealedRuinsMap: ClientMapState = {
      ...emptyMap,
      hexes: {
        ...emptyMap.hexes,
        "0,1": {
          ...emptyMap.hexes["0,1"]!,
          ruinsToken: { isRevealed: false, tokenId: null },
        },
      },
    };
    const revealedRuinsMap: ClientMapState = {
      ...emptyMap,
      hexes: {
        ...emptyMap.hexes,
        "0,1": {
          ...emptyMap.hexes["0,1"]!,
          ruinsToken: { isRevealed: true, tokenId: TEST_RUINS_TOKEN_ALTAR_BLUE },
        },
      },
    };
    const swappedRuinsMap: ClientMapState = {
      ...emptyMap,
      hexes: {
        ...emptyMap.hexes,
        "0,1": {
          ...emptyMap.hexes["0,1"]!,
          ruinsToken: { isRevealed: true, tokenId: TEST_RUINS_TOKEN_ENEMY_GREEN_BROWN },
        },
      },
    };

    const emptySig = computeMapRenderSignatures(emptyMap);
    const unrevealedSig = computeMapRenderSignatures(unrevealedRuinsMap);
    const revealedSig = computeMapRenderSignatures(revealedRuinsMap);
    const swappedSig = computeMapRenderSignatures(swappedRuinsMap);

    for (const [prev, next] of [
      [emptySig, unrevealedSig],
      [unrevealedSig, revealedSig],
      [revealedSig, swappedSig],
      [revealedSig, emptySig],
    ] as const) {
      expect(planBoardLayerUpdates(prev, next)).toEqual({
        renderBoardShape: false,
        renderTiles: false,
        renderCityMarkers: false,
        renderOverlays: false,
        renderWalls: false,
        renderEnemies: false,
        renderRuins: true,
        renderShields: false,
      });
    }

    // Deferred commit during a ruins-only reveal or exploration preserves prev.ruins
    // so a follow-up pass after flip/interruption still redraws the ruins layer.
    const ruinsOnlyPlan = planBoardLayerUpdates(unrevealedSig, revealedSig);
    const deferredRuinsSig = resolvePostRenderMapSignatures(
      unrevealedSig,
      revealedSig,
      ruinsOnlyPlan,
      { deferEnemyCommit: true }
    );
    expect(deferredRuinsSig.ruins).toBe(unrevealedSig.ruins);
    expect(deferredRuinsSig.enemies).toBe(revealedSig.enemies);
    expect(planBoardLayerUpdates(deferredRuinsSig, revealedSig)).toEqual({
      renderBoardShape: false,
      renderTiles: false,
      renderCityMarkers: false,
      renderOverlays: false,
      renderWalls: false,
      renderEnemies: false,
      renderRuins: true,
      renderShields: false,
    });

    // Adding an enemy on the SAME hex as an active ruins token updates ruins layout signature
    const sharedHexEnemyRuinsMap: ClientMapState = {
      ...revealedRuinsMap,
      hexes: {
        ...revealedRuinsMap.hexes,
        "0,1": {
          ...revealedRuinsMap.hexes["0,1"]!,
          enemies: [{ color: "green", isRevealed: true, tokenId: "orc_1" }],
        },
      },
    };
    expect(
      planBoardLayerUpdates(
        revealedSig,
        computeMapRenderSignatures(sharedHexEnemyRuinsMap)
      )
    ).toEqual({
      renderBoardShape: false,
      renderTiles: false,
      renderCityMarkers: false,
      renderOverlays: false,
      renderWalls: false,
      renderEnemies: true,
      renderRuins: true,
      renderShields: false,
    });

    // Incomplete ruins render forces retry on both next frame and scrub-back without blocking tiles
    const incompleteSig = resolvePostRenderMapSignatures(
      unrevealedSig,
      revealedSig,
      ruinsOnlyPlan,
      { ruinsRenderIncomplete: true }
    );
    expect(planBoardLayerUpdates(incompleteSig, revealedSig).renderRuins).toBe(true);
    expect(planBoardLayerUpdates(incompleteSig, unrevealedSig).renderRuins).toBe(true);
    expect(planBoardLayerUpdates(incompleteSig, revealedSig).renderTiles).toBe(false);

    // Incomplete enemy render forces retry on both next frame and scrub-back without blocking unrelated layers
    const enemyMap: ClientMapState = {
      ...emptyMap,
      hexes: {
        ...emptyMap.hexes,
        "1,0": {
          ...emptyMap.hexes["1,0"]!,
          enemies: [{ color: "green", isRevealed: true, tokenId: "orc_1" }],
        },
      },
    };
    const enemySig = computeMapRenderSignatures(enemyMap);
    const enemyOnlyPlan = planBoardLayerUpdates(emptySig, enemySig);
    const incompleteEnemySig = resolvePostRenderMapSignatures(
      emptySig,
      enemySig,
      enemyOnlyPlan,
      { enemyRenderIncomplete: true }
    );
    expect(planBoardLayerUpdates(incompleteEnemySig, enemySig)).toEqual({
      renderBoardShape: false,
      renderTiles: false,
      renderCityMarkers: false,
      renderOverlays: false,
      renderWalls: false,
      renderEnemies: true,
      renderRuins: false,
      renderShields: false,
    });
    expect(planBoardLayerUpdates(incompleteEnemySig, emptySig).renderEnemies).toBe(true);
  });

  it("isolates overlay tile signature updates and tracks incomplete overlay renders", () => {
    const baseMap = createBaseMap();
    const baseSig = computeMapRenderSignatures(baseMap);

    const withOverlayMap: ClientMapState = {
      ...baseMap,
      hexes: {
        ...baseMap.hexes,
        "1,0": {
          ...baseMap.hexes["1,0"]!,
          overlayTile: "hidden_valley",
        },
      },
    };
    const withOverlaySig = computeMapRenderSignatures(withOverlayMap);
    expect(withOverlaySig.overlays).toBe("1,0:hidden_valley");
    expect(planBoardLayerUpdates(baseSig, withOverlaySig)).toEqual({
      renderBoardShape: false,
      renderTiles: false,
      renderCityMarkers: false,
      renderOverlays: true,
      renderWalls: false,
      renderEnemies: false,
      renderRuins: false,
      renderShields: false,
    });

    const swappedOverlayMap: ClientMapState = {
      ...baseMap,
      hexes: {
        ...baseMap.hexes,
        "1,0": {
          ...baseMap.hexes["1,0"]!,
          overlayTile: "necropolis",
        },
      },
    };
    const swappedOverlaySig = computeMapRenderSignatures(swappedOverlayMap);
    expect(planBoardLayerUpdates(withOverlaySig, swappedOverlaySig)).toEqual({
      renderBoardShape: false,
      renderTiles: false,
      renderCityMarkers: false,
      renderOverlays: true,
      renderWalls: false,
      renderEnemies: false,
      renderRuins: false,
      renderShields: false,
    });

    // Incomplete overlay render forces retry on the next pass without affecting other layers.
    const overlayPlan = planBoardLayerUpdates(baseSig, withOverlaySig);
    const incompleteOverlaySig = resolvePostRenderMapSignatures(
      baseSig,
      withOverlaySig,
      overlayPlan,
      { overlayRenderIncomplete: true }
    );
    expect(planBoardLayerUpdates(incompleteOverlaySig, withOverlaySig)).toEqual({
      renderBoardShape: false,
      renderTiles: false,
      renderCityMarkers: false,
      renderOverlays: true,
      renderWalls: false,
      renderEnemies: false,
      renderRuins: false,
      renderShields: false,
    });
    expect(planBoardLayerUpdates(incompleteOverlaySig, baseSig).renderOverlays).toBe(true);
  });

  it("tracks cityMarkers cityColor changes and keeps non-map updates invariant", () => {
    const baseMap = createBaseMap();
    const greenCityMap = {
      ...baseMap,
      hexes: {
        ...baseMap.hexes,
        "2,0": {
          coord: { q: 2, r: 0 },
          terrain: "plains" as const,
          tileId: "core_5_green_city" as const,
          site: {
            siteType: "city" as const,
            owner: null,
            isConquered: false,
            isBurned: false,
            cityColor: "green" as const,
            mineColor: null,
          },
          rampagingEnemies: [],
          enemies: [],
          ruinsToken: null,
          shieldTokens: [],
        },
      },
    };
    const redCityOnGreenTileMap = {
      ...greenCityMap,
      hexes: {
        ...greenCityMap.hexes,
        "2,0": {
          ...greenCityMap.hexes["2,0"],
          site: {
            ...greenCityMap.hexes["2,0"].site,
            cityColor: "red" as const,
          },
        },
      },
    };

    const greenSig = computeMapRenderSignatures(greenCityMap);
    const clonedGreenSig = computeMapRenderSignatures(
      JSON.parse(JSON.stringify(greenCityMap))
    );
    const redSig = computeMapRenderSignatures(redCityOnGreenTileMap);

    expect(clonedGreenSig.cityMarkers).toBe(greenSig.cityMarkers);
    expect(planBoardLayerUpdates(greenSig, clonedGreenSig).renderCityMarkers).toBe(false);

    const swapPlan = planBoardLayerUpdates(greenSig, redSig);
    expect(swapPlan.renderCityMarkers).toBe(true);
    expect(swapPlan.renderTiles).toBe(false);
    expect(swapPlan.renderOverlays).toBe(false);

    const incompleteCitySig = resolvePostRenderMapSignatures(greenSig, redSig, swapPlan, {
      cityMarkersRenderIncomplete: true,
    });
    expect(incompleteCitySig.cityMarkers).toBe(INCOMPLETE_LAYER_SIGNATURE);
    expect(planBoardLayerUpdates(incompleteCitySig, redSig).renderCityMarkers).toBe(true);
  });

  it("tracks wall edge changes independently and preserves deferred wall commits", () => {
    const baseMap = createBaseMap();
    const baseSig = computeMapRenderSignatures(baseMap);
    expect(baseSig.walls).toBe("");

    const walledMap: ClientMapState = {
      ...baseMap,
      walls: [
        { a: { q: 0, r: 0 }, b: { q: 1, r: 0 } },
        { a: { q: 0, r: 0 }, b: { q: 0, r: 1 } },
      ],
    };
    const walledSig = computeMapRenderSignatures(walledMap);
    expect(walledSig.walls).toBe("0,0:0,1|0,0:1,0");

    const wallPlan = planBoardLayerUpdates(baseSig, walledSig);
    expect(wallPlan).toEqual({
      renderBoardShape: false,
      renderTiles: false,
      renderCityMarkers: false,
      renderOverlays: false,
      renderWalls: true,
      renderEnemies: false,
      renderRuins: false,
      renderShields: false,
    });

    // Deferring wall commit during exploration reveal keeps prev.walls so follow-up redraws if cancelled,
    // while enemy-only flip deferral still commits fully-rendered walls.
    const deferredDuringReveal = resolvePostRenderMapSignatures(baseSig, walledSig, wallPlan, {
      deferEnemyCommit: true,
      deferWallCommit: true,
    });
    expect(deferredDuringReveal.walls).toBe(baseSig.walls);
    expect(planBoardLayerUpdates(deferredDuringReveal, walledSig).renderWalls).toBe(true);

    const committedDuringEnemyFlip = resolvePostRenderMapSignatures(baseSig, walledSig, wallPlan, {
      deferEnemyCommit: true,
      deferWallCommit: false,
    });
    expect(committedDuringEnemyFlip.walls).toBe(walledSig.walls);
    expect(planBoardLayerUpdates(committedDuringEnemyFlip, walledSig).renderWalls).toBe(false);
  });
});
