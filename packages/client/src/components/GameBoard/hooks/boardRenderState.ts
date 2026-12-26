import type { ClientMapState, ClientPlayer, ClientPursuingEnemy } from "../../../rust";
import { hexKey } from "@mage-knight/shared";
import { shouldRenderCityMarker } from "../pixi/rendering/cityMarkers";

export interface MapRenderSignatures {
  readonly combined: string;
  readonly tiles: string;
  readonly cityMarkers: string;
  readonly overlays: string;
  readonly walls: string;
  readonly tileSlots: string;
  readonly enemies: string;
  readonly ruins: string;
  readonly shields: string;
}

export interface BoardLayerUpdatePlan {
  readonly renderBoardShape: boolean;
  readonly renderTiles: boolean;
  readonly renderCityMarkers: boolean;
  readonly renderOverlays: boolean;
  readonly renderWalls: boolean;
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

const EMPTY_MAP_SIGNATURES: MapRenderSignatures = {
  combined: "",
  tiles: "",
  cityMarkers: "",
  overlays: "",
  walls: "",
  tileSlots: "",
  enemies: "",
  ruins: "",
  shields: "",
};

/**
 * Compute deterministic string signatures for the map slices consumed by the Pixi board renderer.
 * Used to prevent full board re-renders when unrelated game state changes across JSON updates.
 */
export function computeMapRenderSignatures(
  map: ClientMapState | null | undefined,
  pursuingEnemies: readonly ClientPursuingEnemy[] = []
): MapRenderSignatures {
  if (!map) return EMPTY_MAP_SIGNATURES;

  const tiles = map.tiles
    .map(
      (t) =>
        `${t.centerCoord.q},${t.centerCoord.r}:${t.revealed ? 1 : 0}:${t.tileId ?? ""}:${t.rotation}`
    )
    .join("|");

  const rawTileSlots = map.tileSlots;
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

  const tileCenters = new Set(map.tiles.map((t) => hexKey(t.centerCoord)));
  const cityMarkers = hexKeys
    .map((k) => {
      const hex = map.hexes[k];
      if (!hex || !shouldRenderCityMarker(hex, tileCenters)) return "";
      const partner = hex.site.partnerCoord
        ? `${hex.site.partnerCoord.q},${hex.site.partnerCoord.r}`
        : "";
      return `${k}:${hex.tileId}:${hex.site.cityColor}:${partner}`;
    })
    .filter(Boolean)
    .join("|");

  const overlays = hexKeys
    .map((k) => {
      const hex = map.hexes[k];
      if (!hex?.overlayTile) return "";
      return `${k}:${hex.overlayTile}`;
    })
    .filter(Boolean)
    .join("|");

  const walls = (map.walls ?? [])
    .map((e) => `${e.a.q},${e.a.r}:${e.b.q},${e.b.r}`)
    .sort()
    .join("|");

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

  const pursuerSig = pursuingEnemies
    .map((p) => `${p.id}:${p.coord.q},${p.coord.r}:${p.targetPlayerId}:${p.isFlipped ? 1 : 0}:${p.tokenId}`)
    .sort()
    .join("|");
  const combinedEnemies = pursuerSig ? `${enemies}::p:${pursuerSig}` : enemies;

  const ruins = hexKeys
    .map((k) => {
      const hex = map.hexes[k];
      if (!hex || hex.ruinsToken === null) return "";
      const hasEnemies = hex.enemies.length > 0 ? 1 : 0;
      return `${k}:${hex.ruinsToken.isRevealed ? 1 : 0}:${hex.ruinsToken.tokenId ?? ""}:${hasEnemies}`;
    })
    .filter(Boolean)
    .join("|");

  const shields = hexKeys
    .map((k) => {
      const hex = map.hexes[k];
      if (!hex || hex.shieldTokens.length === 0) return "";
      const siteState = hex.site
        ? `${hex.site.siteType}:${hex.site.isConquered ? 1 : 0}:${hex.site.isDestroyed ? 1 : 0}:${hex.site.owner ?? ""}`
        : "";
      return `${k}:${siteState}:${hex.shieldTokens.join(",")}`;
    })
    .filter(Boolean)
    .join("|");

  return {
    combined: `${tiles}#${cityMarkers}#${overlays}#${walls}#${tileSlots}#${combinedEnemies}#${ruins}#${shields}`,
    tiles,
    cityMarkers,
    overlays,
    walls,
    tileSlots,
    enemies: combinedEnemies,
    ruins,
    shields,
  };
}

/**
 * Determine which static map layers need re-rendering between two map signatures.
 */
export function planBoardLayerUpdates(
  prev: MapRenderSignatures | null,
  next: MapRenderSignatures
): BoardLayerUpdatePlan {
  if (!prev || prev.combined === "") {
    return {
      renderBoardShape: true,
      renderTiles: true,
      renderCityMarkers: true,
      renderOverlays: true,
      renderWalls: true,
      renderEnemies: true,
      renderRuins: true,
      renderShields: true,
    };
  }

  const renderBoardShape = prev.tileSlots !== next.tileSlots;
  const renderTiles = prev.tiles !== next.tiles;
  const renderCityMarkers = prev.cityMarkers !== next.cityMarkers;
  const renderOverlays = prev.overlays !== next.overlays;
  const renderWalls = prev.walls !== next.walls;
  const renderEnemies = prev.enemies !== next.enemies;
  // Enemies and ruins each own only their prefixed children (`enemy-*` vs `ruins-*`), so
  // unrelated enemy updates never clear ruins; shared-hex enemy presence is encoded in `ruins`.
  const renderRuins = prev.ruins !== next.ruins;
  const renderShields = prev.shields !== next.shields;

  return {
    renderBoardShape,
    renderTiles,
    renderCityMarkers,
    renderOverlays,
    renderWalls,
    renderEnemies,
    renderRuins,
    renderShields,
  };
}

export const INCOMPLETE_LAYER_SIGNATURE = "__incomplete__";

export interface PostRenderSignatureOptions {
  readonly deferEnemyCommit?: boolean;
  readonly deferWallCommit?: boolean;
  readonly cityMarkersRenderIncomplete?: boolean;
  readonly overlayRenderIncomplete?: boolean;
  readonly enemyRenderIncomplete?: boolean;
  readonly ruinsRenderIncomplete?: boolean;
}

/**
 * Resolve the signatures to commit after a render pass.
 * Preserves `prev` when enemy/ruins/cityMarker rendering was deferred (flip animation in flight or
 * tile-reveal callback pending), and marks the layer `INCOMPLETE_LAYER_SIGNATURE` when a
 * texture failed to load so any subsequent pass (retry, scrub-back, or removal) reconciles it
 * without blocking unrelated layers.
 */
export function resolvePostRenderMapSignatures(
  prev: MapRenderSignatures | null,
  next: MapRenderSignatures,
  layerPlan: BoardLayerUpdatePlan,
  options: PostRenderSignatureOptions = {}
): MapRenderSignatures {
  const deferEnemyCommit = Boolean(options.deferEnemyCommit);
  const deferWallCommit = Boolean(options.deferWallCommit);
  const cityMarkers = options.cityMarkersRenderIncomplete
    ? INCOMPLETE_LAYER_SIGNATURE
    : deferEnemyCommit && prev && layerPlan.renderCityMarkers
      ? prev.cityMarkers
      : next.cityMarkers;
  const overlays = options.overlayRenderIncomplete
    ? INCOMPLETE_LAYER_SIGNATURE
    : next.overlays;
  const walls = deferWallCommit && prev && layerPlan.renderWalls
    ? prev.walls
    : next.walls;
  const enemies = options.enemyRenderIncomplete
    ? INCOMPLETE_LAYER_SIGNATURE
    : deferEnemyCommit && prev && layerPlan.renderEnemies
      ? prev.enemies
      : next.enemies;
  const ruins = options.ruinsRenderIncomplete
    ? INCOMPLETE_LAYER_SIGNATURE
    : deferEnemyCommit && prev && layerPlan.renderRuins
      ? prev.ruins
      : next.ruins;

  if (
    cityMarkers === next.cityMarkers &&
    overlays === next.overlays &&
    walls === next.walls &&
    enemies === next.enemies &&
    ruins === next.ruins
  ) {
    return next;
  }

  return {
    ...next,
    cityMarkers,
    overlays,
    walls,
    enemies,
    ruins,
  };
}

/**
 * Determine whether enemy rendering should be deferred to the tile reveal completion callback.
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
