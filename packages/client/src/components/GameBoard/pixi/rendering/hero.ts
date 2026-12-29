/**
 * Hero token rendering for PixiJS hex grid
 *
 * Handles hero token display for all players:
 * - Hero sprite with circular mask
 * - Local player glow indicator
 * - Non-local player name labels
 * - Same-hex offset stacking for multiple heroes
 * - Portal emergence animation (intro)
 */

import { Container, Sprite, Graphics, Assets, Text, TextStyle, type Texture } from "pixi.js";
import type { HexCoord } from "@mage-knight/shared";
import { getHeroTokenUrl } from "../../../../assets/assetPaths";
import { UI_ART } from "../../../../assets/ui";
import type { WorldLayers } from "../types";
import { HEX_SIZE, HERO_TOKEN_RADIUS } from "../types";
import { PIXI_FONT_UI } from "../../../../utils/pixiFonts";
import { getCircularTokenTexture } from "../../../../utils/circularTokenTexture";

/** Minimum readable font size for non-local player name labels on the Pixi map. */
export const NON_LOCAL_HERO_LABEL_FONT_SIZE = 12;

/** Pixel-measured geometry of `hero-map-ring.webp` (256x256, hollow hole d=178px, main ring d=238px, compass lugs d=252px). */
export const HERO_RING_INNER_HOLE_RATIO = 178 / 256;
export const HERO_RING_LUG_OUTER_RATIO = 252 / 256;

const NON_LOCAL_RING_TINT = 0xcfd9eb;
const NON_LOCAL_RING_ALPHA = 0.8;

/** Compute hero token art & sculpted ring dimensions keeping compass lugs neatly inside the hex tile. */
export function computeHeroMapRingGeometry(maskRadius: number): {
  readonly artRadius: number;
  readonly ringDiameter: number;
  readonly outerRadius: number;
} {
  // Slight inset keeps the 4 cardinal compass lugs inside the hex apothem while seating the portrait flush in the hollow lip.
  const artRadius = maskRadius * 0.86;
  const ringDiameter = (artRadius * 2) / HERO_RING_INNER_HOLE_RATIO;
  const outerRadius = (ringDiameter * HERO_RING_LUG_OUTER_RATIO) / 2;
  return { artRadius, ringDiameter, outerRadius };
}

/** Offset radius when multiple heroes share a hex */
const SAME_HEX_OFFSET = HEX_SIZE * 0.35;

/** Monotonic render token per hero container to prevent stale async texture loads from duplicating sprites */
const heroRenderTokens = new WeakMap<Container, number>();

/**
 * Calculate pixel offsets for heroes sharing the same hex.
 * Heroes are evenly spaced in a circle around the hex center.
 */
function getHeroOffset(indexInHex: number, totalInHex: number): { x: number; y: number } {
  if (totalInHex <= 1) return { x: 0, y: 0 };

  const angle = (2 * Math.PI * indexInHex) / totalInHex - Math.PI / 2;
  return {
    x: Math.cos(angle) * SAME_HEX_OFFSET,
    y: Math.sin(angle) * SAME_HEX_OFFSET,
  };
}

export interface HeroRenderOptions {
  /** Whether this is the local player's hero */
  isLocal: boolean;
  /** Hero display name for tooltip (non-local players) */
  heroName?: string;
  /** Index of this hero among heroes on the same hex (for offset) */
  indexInHex: number;
  /** Total heroes on the same hex */
  totalInHex: number;
}

/**
 * Render the hero token into a container
 * Uses the actual hero sprite from assets with circular mask
 *
 * @param container - Container to render hero into
 * @param position - Hero's hex position (null to clear)
 * @param heroId - Hero identifier for sprite lookup
 * @param options - Rendering options (local indicator, stacking)
 * @param onRightClick - Optional callback when hero token is right-clicked (local only)
 */
function clearHeroContainer(container: Container): void {
  for (const child of container.removeChildren()) {
    child.destroy({ children: true });
  }
}

export async function renderHeroIntoContainer(
  container: Container,
  position: HexCoord | null,
  heroId: string | null,
  options: HeroRenderOptions,
  onRightClick?: () => void
): Promise<void> {
  const renderToken = (heroRenderTokens.get(container) ?? 0) + 1;
  heroRenderTokens.set(container, renderToken);

  if (!position || !heroId) {
    clearHeroContainer(container);
    container.eventMode = "none";
    return;
  }

  const { isLocal, heroName, indexInHex, totalInHex } = options;
  const offset = getHeroOffset(indexInHex, totalInHex);

  try {
    const tokenUrl = getHeroTokenUrl(heroId);
    const cachedToken = Assets.cache.has(tokenUrl) ? Assets.get<Texture>(tokenUrl) : null;
    const cachedRing = Assets.cache.has(UI_ART.heroMapRing) ? Assets.get<Texture>(UI_ART.heroMapRing) : null;
    const [texture, ringTexture] =
      cachedToken && cachedRing
        ? [cachedToken, cachedRing]
        : await Promise.all([
            cachedToken ? Promise.resolve(cachedToken) : Assets.load<Texture>(tokenUrl),
            cachedRing
              ? Promise.resolve(cachedRing)
              : Assets.load<Texture>(UI_ART.heroMapRing).catch(() => null),
          ]);
    if (heroRenderTokens.get(container) !== renderToken || container.destroyed) {
      return;
    }

    clearHeroContainer(container);
    const circularTexture = getCircularTokenTexture(texture);
    const sprite = new Sprite(circularTexture ?? texture);
    sprite.label = "hero-token";

    // Center the sprite and scale to appropriate size
    sprite.anchor.set(0.5);

    // Non-local heroes are slightly smaller
    const sizeMultiplier = isLocal ? 1.4 : 1.15;
    const targetSize = HEX_SIZE * sizeMultiplier;
    const maskRadius = (targetSize / 2) * 0.95;
    const { artRadius, ringDiameter, outerRadius } = computeHeroMapRingGeometry(maskRadius);

    // Scale portrait so it tucks 1.5px cleanly under the sculpted inner shadow lip
    const portraitDiameter = (artRadius + 1.5) * 2;
    const scale = portraitDiameter / Math.max(sprite.width, sprite.height);
    sprite.scale.set(scale);

    // Soft dark contact shadow grounding the hero miniature on the hex tile
    const contactShadow = new Graphics();
    contactShadow.label = "hero-contact-shadow";
    contactShadow
      .circle(offset.x, offset.y + 4, outerRadius * 0.96)
      .fill({ color: 0x060910, alpha: 0.44 });
    contactShadow
      .circle(offset.x, offset.y + 6, outerRadius * 1.04)
      .fill({ color: 0x060910, alpha: 0.2 });

    sprite.position.set(offset.x, offset.y);

    container.addChild(contactShadow);
    if (!circularTexture) {
      // Fallback stencil mask when Canvas 2D circular pre-clipping is unavailable
      const mask = new Graphics();
      mask.circle(offset.x, offset.y, artRadius + 1.5).fill({ color: 0xffffff });
      sprite.mask = mask;
      container.addChild(mask);
    }
    container.addChild(sprite);

    if (ringTexture) {
      const ringSprite = new Sprite(ringTexture);
      ringSprite.label = "hero-map-ring";
      ringSprite.anchor.set(0.5);
      ringSprite.width = ringDiameter;
      ringSprite.height = ringDiameter;
      ringSprite.position.set(offset.x, offset.y);
      if (!isLocal) {
        ringSprite.tint = NON_LOCAL_RING_TINT;
        ringSprite.alpha = NON_LOCAL_RING_ALPHA;
      }
      container.addChild(ringSprite);
    } else {
      // Graceful fallback bezel ring if texture failed to decode
      const fallbackRing = new Graphics();
      fallbackRing.circle(offset.x, offset.y, artRadius + 2).stroke({
        color: isLocal ? 0xc7a356 : NON_LOCAL_RING_TINT,
        width: isLocal ? 4 : 3,
        alpha: isLocal ? 0.95 : NON_LOCAL_RING_ALPHA,
      });
      container.addChild(fallbackRing);
    }

    // Non-local players: add name label safely clear of the south compass lug
    if (!isLocal && heroName) {
      const style = new TextStyle({
        fontFamily: PIXI_FONT_UI,
        fontSize: NON_LOCAL_HERO_LABEL_FONT_SIZE,
        fill: 0xffffff,
        stroke: { color: 0x000000, width: 3 },
        align: "center",
      });
      const label = new Text({ text: heroName, style });
      label.anchor.set(0.5, 0);
      label.position.set(offset.x, offset.y + outerRadius + 4);
      container.addChild(label);
    }

    // Make container interactive for right-click (local hero only)
    if (onRightClick) {
      container.eventMode = "static";
      container.cursor = "pointer";
      const hitArea = new Graphics();
      hitArea.circle(offset.x, offset.y, outerRadius).fill({ color: 0xffffff, alpha: 0.001 });
      hitArea.eventMode = "static";
      hitArea.cursor = "pointer";
      hitArea.on("rightclick", (e) => {
        e.preventDefault?.();
        onRightClick();
      });
      container.addChild(hitArea);
    } else {
      // Non-local heroes: no interaction
      container.eventMode = "none";
    }
  } catch (error) {
    if (heroRenderTokens.get(container) !== renderToken || container.destroyed) {
      return;
    }
    clearHeroContainer(container);
    // Fallback to simple circle if sprite fails to load
    console.error(`Failed to load hero token for ${heroId}:`, error);
    const heroGraphics = new Graphics();
    heroGraphics.label = "hero-token";
    const fallbackColor = isLocal ? 0xff4444 : 0x4488ff;
    heroGraphics
      .circle(offset.x, offset.y, HERO_TOKEN_RADIUS)
      .fill({ color: fallbackColor })
      .stroke({ color: 0xffffff, width: 2 });

    if (onRightClick) {
      container.eventMode = "static";
      container.cursor = "pointer";
      heroGraphics.eventMode = "static";
      heroGraphics.on("rightclick", (e) => {
        e.preventDefault?.();
        onRightClick();
      });
    }

    container.addChild(heroGraphics);
  }
}

/**
 * Get or create a hero container for a specific player.
 * Each player gets their own container in the hero layer.
 *
 * @param layers - World layer containers
 * @param heroContainersRef - Map of playerId -> Container
 * @param playerId - The player's ID
 * @returns The hero container for this player
 */
export function getOrCreateHeroContainer(
  layers: WorldLayers,
  heroContainersRef: React.MutableRefObject<Map<string, Container>>,
  playerId: string
): Container {
  const existing = heroContainersRef.current.get(playerId);
  if (existing) return existing;

  const container = new Container();
  container.label = `hero-container-${playerId}`;
  layers.hero.eventMode = "passive";
  layers.hero.addChild(container);
  heroContainersRef.current.set(playerId, container);
  return container;
}

/**
 * Remove hero containers for players that are no longer in the game.
 *
 * @param heroContainersRef - Map of playerId -> Container
 * @param activePlayerIds - Set of currently active player IDs
 */
export function cleanupStaleHeroContainers(
  heroContainersRef: React.MutableRefObject<Map<string, Container>>,
  activePlayerIds: Set<string>
): void {
  for (const [playerId, container] of heroContainersRef.current) {
    if (!activePlayerIds.has(playerId)) {
      container.destroy({ children: true });
      heroContainersRef.current.delete(playerId);
    }
  }
}
