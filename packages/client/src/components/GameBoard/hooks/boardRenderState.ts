import type {
  ClientMapState,
  ClientPlayer,
  ClientTileSlot,
} from "@mage-knight/shared";

export interface MapRenderSignatures {
  readonly combined: string;
  readonly tiles: string;
  readonly tileSlots: string;
  readonly enemies: string;
  readonly ruins: string;
  readonly shields: string;
}

export interface BoardLayerUpdatePlan {
  readonly renderBoardShape: boolean;
  readonly renderTiles: boolean;
  readonly renderEnemies: boolean;
  readonly renderRuins: boolean;
  readonly renderShields: boolean;
}

export interface DeferEnemiesParams {
  readonly isExploration: boolean;
  readonly hasAnimManager: boolean;
  readonly hasParticleManager: boolean;
  readonly revealingTileCount: number;
  readonly revealingHexCount: number;
}

type ClientMapWithLegacyTileSlots = ClientMapState & {
  readonly tile_slots?: Record<string, ClientTileSlot>;
};

const EMPTY_MAP_SIGNATURES: MapRenderSignatures = {
  combined: "",
  tiles: "",
  tileSlots: "",
  enemies: "",
  ruins: "",
  shields: "",
};

/**
 * Resolve tile slots from either camelCase (`tileSlots`) or legacy snake_case (`tile_slots`).
 */
export function getTileSlots(
  map: ClientMapState | null | undefined
): Record<string, ClientTileSlot> | undefined {
  if (!map) return undefined;
  return map.tileSlots ?? (map as ClientMapWithLegacyTileSlots).tile_slots;
}

/**
 * Compute deterministic string signatures for the map slices consumed by the Pixi board renderer.
 * Used to prevent full board re-renders when unrelated game state changes across JSON updates.
 */
export function computeMapRenderSignatures(
  map: ClientMapState | null | undefined
): MapRenderSignatures {
  if (!map) return EMPTY_MAP_SIGNATURES;

  const tiles = map.tiles
    .map(
      (t) =>
        `${t.centerCoord.q},${t.centerCoord.r}:${t.revealed ? 1 : 0}:${t.tileId ?? ""}`
    )
    .join("|");

  const rawTileSlots = getTileSlots(map);
  const tileSlots = rawTileSlots
    ? Object.keys(rawTileSlots)
        .sort()
        .map((k) => {
          const slot = rawTileSlots[k];
          if (!slot) return "";
          return `${k}:${slot.coord.q},${slot.coord.r}:${slot.filled ? 1 : 0}`;
        })
        .filter(Boolean)
        .join("|")
    : "";

  const hexKeys = Object.keys(map.hexes).sort();

  const enemies = hexKeys
    .map((k) => {
      const hex = map.hexes[k];
      if (!hex || hex.enemies.length === 0) return "";
      const list = hex.enemies
        .map((e) => `${e.color}:${e.isRevealed ? 1 : 0}:${e.tokenId ?? ""}`)
        .join(",");
      return `${k}:${list}`;
    })
    .filter(Boolean)
    .join("|");

  const ruins = hexKeys
    .map((k) => {
      const hex = map.hexes[k];
      if (!hex || hex.ruinsToken == null) return "";
      return `${k}:${hex.ruinsToken.isRevealed ? 1 : 0}:${hex.ruinsToken.tokenId ?? ""}`;
    })
    .filter(Boolean)
    .join("|");

  const shields = hexKeys
    .map((k) => {
      const hex = map.hexes[k];
      const tokens = hex?.shieldTokens;
      if (!hex || !tokens || tokens.length === 0) return "";
      const siteState = hex.site
        ? `${hex.site.siteType}:${hex.site.isConquered ? 1 : 0}:${hex.site.owner ?? ""}`
        : "";
      return `${k}:${siteState}:${tokens.join(",")}`;
    })
    .filter(Boolean)
    .join("|");

  return {
    combined: `${tiles}#${tileSlots}#${enemies}#${ruins}#${shields}`,
    tiles,
    tileSlots,
    enemies,
    ruins,
    shields,
  };
}

/**
 * Determine which static map layers need re-rendering between two map signatures.
 * Ruins tokens live inside `layers.enemies`, so re-rendering enemies always requires re-rendering ruins.
 */
export function planBoardLayerUpdates(
  prev: MapRenderSignatures | null,
  next: MapRenderSignatures
): BoardLayerUpdatePlan {
  if (!prev || prev.combined === "") {
    return {
      renderBoardShape: true,
      renderTiles: true,
      renderEnemies: true,
      renderRuins: true,
      renderShields: true,
    };
  }

  const renderBoardShape = prev.tileSlots !== next.tileSlots;
  const renderTiles = prev.tiles !== next.tiles;
  const renderEnemies = prev.enemies !== next.enemies;
  const renderRuins = renderEnemies || prev.ruins !== next.ruins;
  const renderShields = prev.shields !== next.shields;

  return {
    renderBoardShape,
    renderTiles,
    renderEnemies,
    renderRuins,
    renderShields,
  };
}

/**
 * Resolve the signatures to commit after a render pass.
 * When enemy and ruins rendering was skipped or deferred (flip animation already in
 * flight, or tile-reveal callback still pending), preserve their previous signatures
 * so a catch-up or interrupting render pass will still draw them.
 */
export function resolvePostRenderMapSignatures(
  prev: MapRenderSignatures | null,
  next: MapRenderSignatures,
  layerPlan: BoardLayerUpdatePlan,
  deferEnemyCommit: boolean
): MapRenderSignatures {
  if (
    deferEnemyCommit &&
    prev &&
    (layerPlan.renderEnemies || layerPlan.renderRuins)
  ) {
    return {
      ...next,
      enemies: prev.enemies,
      ruins: prev.ruins,
    };
  }

  return next;
}

/**
 * Determine whether enemy/ruins rendering should be deferred to the tile reveal completion callback.
 * Only defer when `renderTiles` actually scheduled at least one reveal animation that will invoke `onRevealComplete`.
 */
export function shouldDeferEnemiesToTileReveal(
  params: DeferEnemiesParams
): boolean {
  return (
    params.isExploration &&
    params.hasAnimManager &&
    params.hasParticleManager &&
    params.revealingTileCount > 0 &&
    params.revealingHexCount > 0
  );
}

/**
 * Return the set of player IDs that currently have a board position.
 */
export function getPositionedPlayerIds(
  players: readonly ClientPlayer[]
): Set<string> {
  const ids = new Set<string>();
  for (const player of players) {
    if (player.position != null) {
      ids.add(player.id);
    }
  }
  return ids;
}

/**
 * Remove tile IDs from `knownTileIds` that are no longer present in `tiles` (e.g. replay backward scrub).
 */
export function pruneKnownTileIds(
  knownTileIds: Set<string>,
  tiles: readonly ClientMapState["tiles"][number][]
): void {
  const currentIds = new Set<string>();
  for (const tile of tiles) {
    if (tile.tileId) {
      currentIds.add(tile.tileId);
    }
  }
  for (const id of knownTileIds) {
    if (!currentIds.has(id)) {
      knownTileIds.delete(id);
    }
  }
}

/**
 * Compute a deterministic signature for hero rendering (player IDs, heroes, positions, local player, right-click handler presence).
 */
export function computeHeroRenderSignature(
  players: readonly ClientPlayer[] | null | undefined,
  myPlayerId: string | null,
  hasHeroRightClick: boolean
): string {
  if (!players) return "";

  const playerEntries = players
    .map(
      (p) =>
        `${p.id}:${p.hero}:${p.position ? `${p.position.q},${p.position.r}` : "none"}`
    )
    .join("|");

  return `${myPlayerId ?? ""}#${hasHeroRightClick ? 1 : 0}#${playerEntries}`;
}

/**
 * Compute a deterministic key for shield token rendering combining hex shield stacks
 * with player-to-hero bindings (used for shield color and hero initial).
 */
export function computeShieldRenderKey(
  mapShieldsSignature: string,
  players: readonly Pick<ClientPlayer, "id" | "hero">[] | null | undefined
): string {
  const playerHeroes = players
    ? players.map((p) => `${p.id}:${p.hero}`).join("|")
    : "";
  return `${mapShieldsSignature}#${playerHeroes}`;
}

/**
 * Determine whether the shield layer must be redrawn on this render pass.
 * Redraws when the map layer plan marks shields dirty OR when the target shield
 * key has not yet been committed (e.g. after a cancelled intro or player hero change).
 */
export function shouldRenderShieldLayer(
  lastRenderedShieldKey: string | null,
  targetShieldKey: string,
  planRenderShields: boolean
): boolean {
  return planRenderShields || lastRenderedShieldKey !== targetShieldKey;
}

/**
 * Resolve the committed shield render key after a render pass.
 * Preserves the previous key when `renderShieldTokens` did not execute so an
 * interrupted intro pass does not suppress a follow-up shield render.
 */
export function resolvePostRenderShieldKey(
  lastRenderedShieldKey: string | null,
  targetShieldKey: string,
  didRenderShields: boolean
): string | null {
  return didRenderShields ? targetShieldKey : lastRenderedShieldKey;
}

/**
 * Compute the visual key for a single hero container so position-only moves avoid rebuilding sprites/masks.
 */
export function computeHeroVisualKey(
  hero: string,
  isLocal: boolean,
  indexInHex: number,
  totalInHex: number,
  hasRightClick: boolean
): string {
  return `${hero}|${isLocal ? 1 : 0}|${indexInHex}/${totalInHex}|${hasRightClick ? 1 : 0}`;
}
