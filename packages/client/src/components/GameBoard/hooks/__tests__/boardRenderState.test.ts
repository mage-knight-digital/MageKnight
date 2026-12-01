import { describe, expect, it } from "bun:test";
import {
  CARD_MARCH,
  CARD_RAGE,
  HERO_ARYTHEA,
  HERO_TOVAK,
  MANA_RED,
  TERRAIN_PLAINS,
  type ClientMapState,
  type ClientPlayer,
  type RuinsTokenId,
} from "@mage-knight/shared";
import {
  computeHeroRenderSignature,
  computeHeroVisualKey,
  computeMapRenderSignatures,
  getPositionedPlayerIds,
  getTileSlots,
  planBoardLayerUpdates,
  pruneKnownTileIds,
  resolvePostRenderMapSignatures,
  shouldDeferEnemiesToTileReveal,
} from "../boardRenderState";

function createBaseMap(): ClientMapState {
  return {
    tiles: [
      {
        centerCoord: { q: 0, r: 0 },
        revealed: true,
        tileId: "starting_a",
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
        enemies: [{ color: "green", isRevealed: false }],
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
        ruinsToken: { isRevealed: false },
        shieldTokens: [],
      },
    },
    tileSlots: {
      "0,0": { coord: { q: 0, r: 0 }, row: 0, filled: true },
      "1,-3": { coord: { q: 1, r: -3 }, row: 1, filled: false },
    },
  };
}

function createBasePlayer(
  overrides: Partial<ClientPlayer> = {}
): ClientPlayer {
  return {
    id: "player_0",
    hero: HERO_ARYTHEA,
    position: { q: 0, r: 0 },
    fame: 0,
    level: 1,
    reputation: 0,
    armor: 2,
    handLimit: 5,
    commandTokens: 1,
    hand: [CARD_MARCH, CARD_RAGE],
    deckCount: 14,
    discardCount: 0,
    playArea: [],
    units: [],
    attachedBanners: [],
    crystals: { red: 0, blue: 0, green: 0, white: 0 },
    skills: [],
    keptEnemyTokens: [],
    movePoints: 0,
    influencePoints: 0,
    manaTokens: [],
    hasMovedThisTurn: false,
    hasTakenActionThisTurn: false,
    hasCombattedThisTurn: false,
    usedManaFromSource: false,
    playedCardFromHandThisTurn: false,
    isResting: false,
    knockedOut: false,
    selectedTactic: null,
    tacticFlipped: false,
    pending: null,
    pendingChoice: null,
    combatAccumulator: {
      attack: {
        normal: 0,
        ranged: 0,
        siege: 0,
        normalElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
        rangedElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
        siegeElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
      },
      block: 0,
      blockElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
    },
    pendingRewards: [],
    pendingGladeWoundChoice: false,
    pendingDiscard: null,
    pendingDeepMineChoice: null,
    pendingUnitMaintenance: null,
    healingPoints: 0,
    stolenManaDie: null,
    pendingLevelUpRewards: [],
    pendingLevelUps: [],
    ...overrides,
  };
}

describe("boardRenderState", () => {
  it("handles null and undefined inputs safely", () => {
    const emptySig = computeMapRenderSignatures(null);
    expect(emptySig).toEqual({
      combined: "",
      tiles: "",
      tileSlots: "",
      enemies: "",
      ruins: "",
    });
    expect(computeMapRenderSignatures(undefined)).toEqual(emptySig);
    expect(getTileSlots(null)).toBeUndefined();
    expect(getTileSlots(undefined)).toBeUndefined();
    expect(computeHeroRenderSignature(null, "player_0", true)).toBe("");
    expect(computeHeroRenderSignature(undefined, null, false)).toBe("");

    const nextSig = computeMapRenderSignatures(createBaseMap());
    expect(planBoardLayerUpdates(null, nextSig)).toEqual({
      renderBoardShape: true,
      renderTiles: true,
      renderEnemies: true,
      renderRuins: true,
    });
    expect(planBoardLayerUpdates(emptySig, nextSig)).toEqual({
      renderBoardShape: true,
      renderTiles: true,
      renderEnemies: true,
      renderRuins: true,
    });
  });

  it("keeps map and hero signatures identical across JSON-cloned non-map state updates", () => {
    const map1 = createBaseMap();
    const player1 = createBasePlayer();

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
        manaTokens: [{ color: MANA_RED, source: "card" }],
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
        "1,-3": mapA.tileSlots["1,-3"]!,
        "0,0": mapA.tileSlots["0,0"]!,
      },
    };

    expect(computeMapRenderSignatures(mapB)).toEqual(
      computeMapRenderSignatures(mapA)
    );
  });

  it("keeps map signature unchanged while changing hero signature on hero movement, position nulling, player switch, and right-click changes", () => {
    const map1 = createBaseMap();
    const map2 = JSON.parse(JSON.stringify(map1)) as ClientMapState;
    const playerBefore = createBasePlayer({ position: { q: 0, r: 0 } });
    const playerAfter = createBasePlayer({ position: { q: 1, r: -1 } });
    const playerNullPos = createBasePlayer({ position: null });
    const playerTwo = createBasePlayer({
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
      renderEnemies: false,
      renderRuins: false,
    });
  });

  it("plans enemy + ruins updates (and skips tiles/boardShape) when an enemy is revealed, killed, or reordered in multi-enemy hexes", () => {
    const baseMap = createBaseMap();
    const twoEnemiesMap: ClientMapState = {
      ...baseMap,
      hexes: {
        ...baseMap.hexes,
        "1,0": {
          ...baseMap.hexes["1,0"]!,
          enemies: [
            { color: "green", isRevealed: false },
            { color: "brown", isRevealed: false },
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
            { color: "brown", isRevealed: false },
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
      renderEnemies: true,
      renderRuins: true,
    });

    const reorderedMap: ClientMapState = {
      ...oneRevealedMap,
      hexes: {
        ...oneRevealedMap.hexes,
        "1,0": {
          ...oneRevealedMap.hexes["1,0"]!,
          enemies: [
            { color: "brown", isRevealed: false },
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
      renderEnemies: true,
      renderRuins: true,
    });

    const oneKilledMap: ClientMapState = {
      ...oneRevealedMap,
      hexes: {
        ...oneRevealedMap.hexes,
        "1,0": {
          ...oneRevealedMap.hexes["1,0"]!,
          enemies: [{ color: "brown", isRevealed: false }],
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
      renderEnemies: true,
      renderRuins: true,
    });
  });

  it("plans ruins-only updates when only a ruins token changes", () => {
    const prevMap = createBaseMap();
    const revealedRuinsMap: ClientMapState = {
      ...prevMap,
      hexes: {
        ...prevMap.hexes,
        "0,1": {
          ...prevMap.hexes["0,1"]!,
          ruinsToken: { isRevealed: true, tokenId: "altar_blue" as RuinsTokenId },
        },
      },
    };

    const revealPlan = planBoardLayerUpdates(
      computeMapRenderSignatures(prevMap),
      computeMapRenderSignatures(revealedRuinsMap)
    );
    expect(revealPlan).toEqual({
      renderBoardShape: false,
      renderTiles: false,
      renderEnemies: false,
      renderRuins: true,
    });

    const removedRuinsMap: ClientMapState = {
      ...revealedRuinsMap,
      hexes: {
        ...revealedRuinsMap.hexes,
        "0,1": {
          ...revealedRuinsMap.hexes["0,1"]!,
          ruinsToken: null,
        },
      },
    };

    const removePlan = planBoardLayerUpdates(
      computeMapRenderSignatures(revealedRuinsMap),
      computeMapRenderSignatures(removedRuinsMap)
    );
    expect(removePlan).toEqual({
      renderBoardShape: false,
      renderTiles: false,
      renderEnemies: false,
      renderRuins: true,
    });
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
      renderEnemies: true,
      renderRuins: true,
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

    // Normal reveal (wasFlipInProgress=false) commits the newly rendered enemies/ruins signatures
    expect(resolvePostRenderMapSignatures(prevSig, nextSig, plan, false)).toEqual(
      nextSig
    );

    // Update arriving while flip was already in flight (wasFlipInProgress=true) preserves old enemies/ruins
    const deferredSig = resolvePostRenderMapSignatures(
      prevSig,
      nextSig,
      plan,
      true
    );
    expect(deferredSig.tiles).toBe(nextSig.tiles);
    expect(deferredSig.enemies).toBe(prevSig.enemies);
    expect(deferredSig.ruins).toBe(prevSig.ruins);

    // Next pass after flip finishes sees the pending enemy/ruins diff
    expect(planBoardLayerUpdates(deferredSig, nextSig)).toEqual({
      renderBoardShape: false,
      renderTiles: false,
      renderEnemies: true,
      renderRuins: true,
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

  it("resolves both camelCase tileSlots and legacy snake_case tile_slots", () => {
    const camelMap = createBaseMap();
    expect(getTileSlots(camelMap)).toBe(camelMap.tileSlots);

    const legacySlots = {
      "0,0": { coord: { q: 0, r: 0 }, row: 0, filled: true },
      "2,-1": { coord: { q: 2, r: -1 }, row: 1, filled: false },
    };
    const snakeMap = {
      tiles: camelMap.tiles,
      hexes: camelMap.hexes,
      tile_slots: legacySlots,
    } as unknown as ClientMapState;

    expect(getTileSlots(snakeMap)).toBe(legacySlots);
    expect(computeMapRenderSignatures(snakeMap).tileSlots).toContain("2,-1:2,-1:0");
  });
});
