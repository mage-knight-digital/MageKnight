/**
 * PixiPlayArea - the cards played this turn, lying in front of the player.
 *
 * Drawn on the shared Pixi overlay under the hand, so a card lifted from the
 * hand passes over them. A newly played card arrives from the card stage.
 */

import { memo, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { Assets, Container, Graphics, NineSliceSprite, Sprite, Text, type Texture } from "pixi.js";
import {
  formatEntityName,
  MANA_BLUE,
  MANA_GOLD,
  MANA_GREEN,
  MANA_RED,
  MANA_WHITE,
  type BasicManaColor,
  type ManaColor,
} from "@mage-knight/shared";
import { MANA_CRYSTAL_ART, UI_ART } from "../../assets/ui";
import { usePixiOverlay } from "../../hooks/usePixiOverlay";
import { useViewport } from "../../hooks/useViewport";
import type { CardFanViewMode } from "../../utils/cardFanLayout";
import { PIXI_FONT_UI } from "../../utils/pixiFonts";
import { PIXI_Z_INDEX } from "../../utils/pixiLayers";
import { getCachedCardTexture, getCardTexture } from "../../utils/pixiTextureLoader";
import { prefersReducedMotion } from "../../utils/reducedMotion";
import { CARD_ASPECT, getCardStageRect } from "../CardInteraction/cardStageGeometry";
import { Easing } from "../GameBoard/pixi/animations";
import {
  getPlayedCardHeight,
  getPlayedCardSlots,
  PLAYED_CARD_TRAY_PAD_Y,
  type PlayedCard,
} from "./playedCards";

/** Unified Stage -> Mat glide duration across Basic, Powered, Sideways, and Choice plays. */
export const LAY_DOWN_DURATION_MS = 320;
const SHIFT_DURATION_MS = 220;
/** Fade effect pill & powered crystal in strictly during the final 30% of flight (never 3.8x mid-air). */
export const DECORATION_REVEAL_START_PROGRESS = 0.7;

const EDGE_COLOR = 0x171d29;
const PLAYED_CARD_EDGE_WIDTH = 1.5;
const EMPTY_PLAY_AREA_ART: PlayAreaArtTextures = { matTexture: null, crystals: {} };
const TRAY_BG_DAY = 0x151b28;
const TRAY_BG_NIGHT = 0x0e1222;
const TRAY_BORDER_DAY = 0x9a8150;
const TRAY_BORDER_NIGHT = 0x7b728e;
const TRAY_MAT_TINT_DAY = 0xffffff;
const TRAY_MAT_TINT_NIGHT = 0xb4c2df;
const TRAY_MAT_SLICE_X = 44;
const TRAY_MAT_SLICE_Y = 40;
const TRAY_MAT_MIN_W = 96;
const TRAY_MAT_MIN_H = 88;
const TRAY_PAD_X = 16;
const TRAY_RADIUS = 6;
const CARD_SHADOW_COLOR = 0x050810;
const TOKEN_RIM_COLOR = 0xf6f1db;
const FREE_POWER_COLOR = 0xefc337;
const PILL_BG_DAY = 0x171e2c;
const PILL_BG_NIGHT = 0x101628;
const PILL_BORDER_DAY = 0xb59a62;
const PILL_BORDER_NIGHT = 0x8d8aa8;
const PILL_TEXT_COLOR = 0xf6f1db;

const MANA_TOKEN_COLORS: Record<BasicManaColor, number> = {
  [MANA_RED]: 0xb5352b,
  [MANA_BLUE]: 0x2f74b0,
  [MANA_GREEN]: 0x3c8f4c,
  [MANA_WHITE]: 0xe8e9e4,
};

const PLAY_AREA_CRYSTAL_COLORS: readonly ManaColor[] = [
  MANA_RED,
  MANA_BLUE,
  MANA_GREEN,
  MANA_WHITE,
  MANA_GOLD,
];

interface PlayAreaArtTextures {
  readonly matTexture: Texture | null;
  readonly crystals: Partial<Record<ManaColor, Texture>>;
}

let cachedPlayAreaArt: PlayAreaArtTextures | null = null;
let playAreaArtPromise: Promise<PlayAreaArtTextures> | null = null;

async function loadOptionalTexture(url: string): Promise<Texture | null> {
  try {
    return await Assets.load<Texture>(url);
  } catch {
    return null;
  }
}

function loadPlayAreaArt(): Promise<PlayAreaArtTextures> {
  if (cachedPlayAreaArt) return Promise.resolve(cachedPlayAreaArt);
  if (!playAreaArtPromise) {
    playAreaArtPromise = (async () => {
      const [matTexture, ...crystalTextures] = await Promise.all([
        loadOptionalTexture(UI_ART.playedCardMat),
        ...PLAY_AREA_CRYSTAL_COLORS.map((color) => loadOptionalTexture(MANA_CRYSTAL_ART[color])),
      ]);
      const crystals: Partial<Record<ManaColor, Texture>> = {};
      PLAY_AREA_CRYSTAL_COLORS.forEach((color, idx) => {
        const tex = crystalTextures[idx];
        if (tex) crystals[color] = tex;
      });
      cachedPlayAreaArt = { matTexture, crystals };
      return cachedPlayAreaArt;
    })();
  }
  return playAreaArtPromise;
}

function isDomNight(): boolean {
  return typeof document !== "undefined" && document.documentElement.getAttribute("data-time-of-day") === "night";
}

interface PixiPlayAreaProps {
  cards: readonly PlayedCard[];
  effectBadges?: ReadonlyMap<string, string>;
  viewMode: CardFanViewMode;
  isVisible: boolean;
  inCombat?: boolean;
}

function describeCard(card: PlayedCard, effectLabel?: string): string {
  const name = formatEntityName(card.cardId);
  const base = card.isSideways
    ? `${name}, turned sideways`
    : card.isPowered
      ? `${name}, powered`
      : name;
  return effectLabel ? `${base} (${effectLabel})` : base;
}

/** Draw a card at unit scale around its centre, with faceted mana gem and yielded-effect pill. */
function drawCard(
  card: PlayedCard,
  height: number,
  texture: Sprite["texture"],
  effectLabel: string | undefined,
  crystalTexture: Texture | null,
  night: boolean,
): Container {
  const width = height * CARD_ASPECT;
  const container = new Container();
  container.eventMode = "none";

  const shadow = new Graphics();
  shadow.roundRect(-width / 2 + 2, -height / 2 + 4, width + 2, height + 2, width * 0.048);
  shadow.fill({ color: CARD_SHADOW_COLOR, alpha: 0.44 });
  container.addChild(shadow);

  const edge = new Graphics();
  edge.roundRect(
    -width / 2 - PLAYED_CARD_EDGE_WIDTH,
    -height / 2 - PLAYED_CARD_EDGE_WIDTH,
    width + PLAYED_CARD_EDGE_WIDTH * 2,
    height + PLAYED_CARD_EDGE_WIDTH * 2,
    width * 0.048 + PLAYED_CARD_EDGE_WIDTH,
  );
  edge.fill({ color: EDGE_COLOR });
  container.addChild(edge);

  const sprite = new Sprite(texture);
  sprite.anchor.set(0.5);
  sprite.width = width;
  sprite.height = height;
  container.addChild(sprite);

  // Group powered crystal badge + yielded-effect pill so they fade in upon arrival (progress >= 0.7).
  const decorations = new Container();
  decorations.label = "played-card-decorations";
  container.addChild(decorations);

  if (card.isPowered) {
    const gemSize = Math.max(20, Math.round(height * 0.28));
    const badgeX = width / 2 - gemSize * 0.36;
    const badgeY = -height / 2 + gemSize * 0.36;
    if (crystalTexture) {
      const halo = new Graphics();
      halo.circle(badgeX, badgeY, gemSize * 0.56);
      halo.fill({ color: CARD_SHADOW_COLOR, alpha: 0.72 });
      halo.stroke({ color: night ? PILL_BORDER_NIGHT : PILL_BORDER_DAY, width: 1.25, alpha: 0.85 });
      decorations.addChild(halo);

      const gem = new Sprite(crystalTexture);
      gem.anchor.set(0.5);
      gem.position.set(badgeX, badgeY);
      gem.width = gemSize;
      gem.height = gemSize;
      decorations.addChild(gem);
    } else {
      const radius = height * 0.1;
      const token = new Graphics();
      token.circle(width / 2 - radius * 0.7, -height / 2 + radius * 0.7, radius);
      token.fill({ color: card.manaColor ? MANA_TOKEN_COLORS[card.manaColor] : FREE_POWER_COLOR });
      token.stroke({ color: TOKEN_RIM_COLOR, width: Math.max(2, radius * 0.24) });
      decorations.addChild(token);
    }
  }

  if (effectLabel) {
    const pill = new Container();
    pill.label = "played-card-effect-pill";
    const fontSize = Math.max(12, Math.round(height * 0.115));
    const text = new Text({
      text: effectLabel,
      style: {
        fontFamily: PIXI_FONT_UI,
        fontSize,
        fontWeight: "700",
        fill: PILL_TEXT_COLOR,
      },
    });
    text.anchor.set(0.5);

    const padX = 7;
    const padY = 2;
    const pillW = Math.ceil(text.width) + padX * 2;
    const pillH = Math.max(18, Math.ceil(text.height) + padY * 2);

    const bg = new Graphics();
    bg.roundRect(-pillW / 2, -pillH / 2, pillW, pillH, 4);
    bg.fill({ color: night ? PILL_BG_NIGHT : PILL_BG_DAY, alpha: 0.94 });
    bg.stroke({ color: night ? PILL_BORDER_NIGHT : PILL_BORDER_DAY, width: 1, alpha: 0.88 });
    pill.addChild(bg);
    pill.addChild(text);

    if (card.isSideways) {
      // Slot rotates container by +90° CW: local (+X, 0) maps to visual bottom center.
      pill.position.set(width / 2 - pillH * 0.55, 0);
      pill.rotation = -Math.PI / 2;
    } else {
      pill.position.set(0, height / 2 - pillH * 0.55);
    }
    decorations.addChild(pill);
  }

  return container;
}

interface DrawnPlayedCard {
  readonly container: Container;
  readonly height: number;
  readonly isPowered: boolean;
  readonly isSideways: boolean;
  readonly manaColor?: BasicManaColor;
  readonly effectLabel?: string;
  readonly hasCrystalTexture: boolean;
  readonly night: boolean;
}

interface TrayVisuals {
  readonly shadow: Graphics;
  readonly fallback: Graphics;
  mat: NineSliceSprite | null;
  lastKey: string;
}

export const PixiPlayArea = memo(function PixiPlayArea({
  cards,
  effectBadges,
  viewMode,
  isVisible,
  inCombat = false,
}: PixiPlayAreaProps) {
  const viewport = useViewport();

  const drawnCardsRef = useRef<Map<string, DrawnPlayedCard>>(new Map());
  const arrivingKeysRef = useRef<Set<string>>(new Set());
  const trayRef = useRef<TrayVisuals | null>(null);
  const isFirstDrawRef = useRef(true);
  const [artVersion, setArtVersion] = useState(0);

  // Pre-warm the leather mat and crystal textures once on mount so the very first card play
  // runs 100% synchronously on frame 0 with zero async microtask gap.
  useEffect(() => {
    if (cachedPlayAreaArt) return;
    let isActive = true;
    void loadPlayAreaArt().then(() => {
      if (isActive) setArtVersion((v) => v + 1);
    });
    return () => {
      isActive = false;
    };
  }, []);

  const handleTeardown = useCallback(() => {
    drawnCardsRef.current.clear();
    arrivingKeysRef.current.clear();
    isFirstDrawRef.current = true;
  }, []);

  const handleTrayTeardown = useCallback(() => {
    trayRef.current = null;
  }, []);

  const {
    app: trayApp,
    overlayLayer: trayOverlayLayer,
    isReady: isTrayReady,
    rootContainerRef: trayRootRef,
  } = usePixiOverlay({
    label: "play-area-tray",
    zIndex: PIXI_Z_INDEX.PLAY_AREA_TRAY,
    interactive: false,
    onTeardown: handleTrayTeardown,
  });

  const {
    app,
    overlayLayer,
    isReady,
    rootContainerRef: rowRef,
    animManagerRef: animationManagerRef,
    isDestroyedRef,
  } = usePixiOverlay({
    label: "play-area",
    zIndex: PIXI_Z_INDEX.PLAY_AREA,
    interactive: false,
    onTeardown: handleTeardown,
  });

  useEffect(() => {
    if (rowRef.current && !rowRef.current.destroyed) {
      rowRef.current.visible = isVisible;
    }
    if (trayRootRef.current && !trayRootRef.current.destroyed) {
      trayRootRef.current.visible = isVisible;
    }
  }, [isVisible, app, overlayLayer, isReady, rowRef, trayApp, trayOverlayLayer, isTrayReady, trayRootRef]);

  useLayoutEffect(() => {
    if (!isReady || !rowRef.current) return;
    let isStale = false;

    const applyLayout = (textures: readonly Texture[], playAreaArt: PlayAreaArtTextures) => {
      const row = rowRef.current;
      const animationManager = animationManagerRef.current;
      if (isStale || isDestroyedRef.current || !row || row.destroyed || !animationManager) return;

      const drawnCards = drawnCardsRef.current;
      const currentKeys = new Set(cards.map((card) => card.key));
      for (const [key, entry] of drawnCards) {
        if (currentKeys.has(key)) continue;
        animationManager.cancel(`played-${key}`);
        entry.container.parent?.removeChild(entry.container);
        entry.container.destroy({ children: true });
        drawnCards.delete(key);
        arrivingKeysRef.current.delete(key);
      }

      const height = getPlayedCardHeight(viewport);
      const slots = getPlayedCardSlots(cards, viewport, viewMode);
      const stage = getCardStageRect(viewport, { inCombat });
      const skipsMotion = isFirstDrawRef.current || prefersReducedMotion();
      const night = isDomNight();
      isFirstDrawRef.current = false;

      // Ground played cards on a stitched 9-slice leather mat with brass corner rivets on the sibling tray layer.
      const trayRoot = trayRootRef.current;
      if (trayRoot && !trayRoot.destroyed) {
        let tray = trayRef.current;
        if (cards.length === 0 || slots.length === 0) {
          if (tray) {
            tray.shadow.parent?.removeChild(tray.shadow);
            tray.shadow.destroy();
            tray.fallback.parent?.removeChild(tray.fallback);
            tray.fallback.destroy();
            if (tray.mat) {
              tray.mat.parent?.removeChild(tray.mat);
              // Borrowed texture from Pixi Assets cache — never destroy texture.
              tray.mat.destroy({ texture: false, textureSource: false });
            }
            trayRef.current = null;
          }
        } else {
          if (!tray || tray.shadow.destroyed || tray.fallback.destroyed) {
            const shadow = new Graphics();
            shadow.label = "play-area-tray-shadow";
            shadow.eventMode = "none";
            const fallback = new Graphics();
            fallback.label = "play-area-tray-bg";
            fallback.eventMode = "none";
            tray = { shadow, fallback, mat: null, lastKey: "" };
            trayRef.current = tray;
            trayRoot.addChild(shadow);
            trayRoot.addChild(fallback);
          }

          let minX = Infinity;
          let maxX = -Infinity;
          let minY = Infinity;
          let maxY = -Infinity;
          cards.forEach((card, index) => {
            const slot = slots[index];
            if (!slot) return;
            const cardH = height * slot.scale;
            const cardW = cardH * CARD_ASPECT;
            const halfW = (card.isSideways ? cardH : cardW) / 2;
            const halfH = (card.isSideways ? cardW : cardH) / 2;
            minX = Math.min(minX, slot.x - halfW);
            maxX = Math.max(maxX, slot.x + halfW);
            minY = Math.min(minY, slot.y - halfH);
            maxY = Math.max(maxY, slot.y + halfH);
          });

          const naturalW = maxX - minX + TRAY_PAD_X * 2;
          const naturalH = maxY - minY + PLAYED_CARD_TRAY_PAD_Y * 2;
          const tw = Math.min(viewport.width - 8, Math.max(TRAY_MAT_MIN_W, naturalW));
          const th = Math.max(TRAY_MAT_MIN_H, naturalH);
          const centerX = (minX + maxX) / 2;
          const centerY = (minY + maxY) / 2;
          const tx = Math.max(4, Math.min(viewport.width - tw - 4, centerX - tw / 2));
          const ty = Math.max(4, centerY - th / 2);

          const trayKey = `${Math.round(tx)}|${Math.round(ty)}|${Math.round(tw)}|${Math.round(th)}|${night ? 1 : 0}|${playAreaArt.matTexture ? 1 : 0}`;
          if (tray.lastKey !== trayKey) {
            tray.lastKey = trayKey;
            tray.shadow.clear();
            tray.shadow.roundRect(tx + 2, ty + 4, tw, th, TRAY_RADIUS + 2);
            tray.shadow.fill({ color: CARD_SHADOW_COLOR, alpha: 0.46 });

            if (playAreaArt.matTexture) {
              if (!tray.mat || tray.mat.destroyed) {
                tray.mat = new NineSliceSprite({
                  texture: playAreaArt.matTexture,
                  leftWidth: TRAY_MAT_SLICE_X,
                  rightWidth: TRAY_MAT_SLICE_X,
                  topHeight: TRAY_MAT_SLICE_Y,
                  bottomHeight: TRAY_MAT_SLICE_Y,
                });
                tray.mat.label = "play-area-tray-mat";
                tray.mat.eventMode = "none";
                trayRoot.addChild(tray.mat);
              }
              tray.mat.position.set(tx, ty);
              tray.mat.width = tw;
              tray.mat.height = th;
              tray.mat.tint = night ? TRAY_MAT_TINT_NIGHT : TRAY_MAT_TINT_DAY;
              tray.mat.alpha = 0.96;
              tray.mat.visible = true;
              tray.fallback.visible = false;
            } else {
              if (tray.mat && !tray.mat.destroyed) tray.mat.visible = false;
              tray.fallback.visible = true;
              tray.fallback.clear();
              tray.fallback.roundRect(tx, ty, tw, th, TRAY_RADIUS);
              tray.fallback.fill({ color: night ? TRAY_BG_NIGHT : TRAY_BG_DAY, alpha: 0.82 });
              tray.fallback.stroke({ color: night ? TRAY_BORDER_NIGHT : TRAY_BORDER_DAY, width: 1, alpha: 0.65 });
            }
          }
        }
      }

      cards.forEach((card, index) => {
        const slot = slots[index];
        const texture = textures[index];
        if (!slot || !texture) return;

        const effectLabel = effectBadges?.get(card.key);
        const crystalColor: ManaColor = card.manaColor ?? MANA_GOLD;
        const crystalTexture = card.isPowered ? (playAreaArt.crystals[crystalColor] ?? null) : null;
        const existing = drawnCards.get(card.key);
        const needsRedraw =
          !existing ||
          existing.height !== height ||
          existing.isPowered !== card.isPowered ||
          existing.isSideways !== card.isSideways ||
          existing.manaColor !== card.manaColor ||
          existing.effectLabel !== effectLabel ||
          existing.hasCrystalTexture !== Boolean(crystalTexture) ||
          existing.night !== night;
        let container: Container;
        if (needsRedraw) {
          container = drawCard(card, height, texture, effectLabel, crystalTexture, night);
          if (existing) {
            animationManager.cancel(`played-${card.key}`);
            container.position.copyFrom(existing.container.position);
            container.rotation = existing.container.rotation;
            // Drawn at another height now, but it starts from the size it was shown at.
            container.scale.set((existing.container.scale.x * existing.height) / height);
            existing.container.parent?.removeChild(existing.container);
            existing.container.destroy({ children: true });
          } else {
            // Spawn upright at exact center-stage rect so Basic, Powered, Sideways, and Choice cards
            // glide seamlessly from stage to mat (0deg -> +90deg for sideways) with zero flash.
            container.position.set(stage.left + stage.width / 2, stage.top + stage.height / 2);
            container.rotation = 0;
            container.scale.set(stage.height / height);
          }
          row.addChild(container);
          drawnCards.set(card.key, {
            container,
            height,
            isPowered: card.isPowered,
            isSideways: card.isSideways,
            manaColor: card.manaColor,
            effectLabel,
            hasCrystalTexture: Boolean(crystalTexture),
            night,
          });
        } else {
          container = existing.container;
        }
        row.setChildIndex(container, index);

        const decorations = container.getChildByLabel("played-card-decorations");
        if (!existing && !skipsMotion) {
          arrivingKeysRef.current.add(card.key);
        }
        const isNewArrival = arrivingKeysRef.current.has(card.key);
        // Skip scheduling no-op shift animations for settled played cards already at their slot.
        if (
          !isNewArrival &&
          !animationManager.isAnimating(`played-${card.key}`) &&
          Math.abs(container.x - slot.x) < 0.1 &&
          Math.abs(container.y - slot.y) < 0.1 &&
          Math.abs(container.rotation - slot.rotation) < 0.001 &&
          Math.abs(container.scale.x - slot.scale) < 0.001
        ) {
          if (decorations) decorations.alpha = 1;
          return;
        }
        animationManager.cancel(`played-${card.key}`);
        if (skipsMotion) {
          arrivingKeysRef.current.delete(card.key);
          container.position.set(slot.x, slot.y);
          container.rotation = slot.rotation;
          container.scale.set(slot.scale);
          if (decorations) decorations.alpha = 1;
          return;
        }

        if (decorations) {
          decorations.alpha = isNewArrival ? 0 : 1;
        }

        animationManager.animate(`played-${card.key}`, container, {
          endX: slot.x,
          endY: slot.y,
          endRotation: slot.rotation,
          endScale: slot.scale,
          duration: isNewArrival ? LAY_DOWN_DURATION_MS : SHIFT_DURATION_MS,
          easing: Easing.easeOutCubic,
          onUpdate:
            isNewArrival && decorations
              ? (easedProgress) => {
                  if (decorations.destroyed) return;
                  // Recover linear elapsed progress from easeOutCubic (1 - (1 - t)^3) so
                  // decorations stay strictly hidden for the first 70% of arrival flight.
                  const elapsedProgress = 1 - Math.cbrt(Math.max(0, 1 - easedProgress));
                  if (elapsedProgress < DECORATION_REVEAL_START_PROGRESS) {
                    decorations.alpha = 0;
                  } else {
                    const span = 1 - DECORATION_REVEAL_START_PROGRESS;
                    decorations.alpha = Math.min(
                      1,
                      (elapsedProgress - DECORATION_REVEAL_START_PROGRESS) / span,
                    );
                  }
                }
              : undefined,
          onComplete: () => {
            arrivingKeysRef.current.delete(card.key);
            if (decorations && !decorations.destroyed) decorations.alpha = 1;
          },
        });
      });
    };

    if (cards.length === 0) {
      applyLayout([], cachedPlayAreaArt ?? EMPTY_PLAY_AREA_ART);
      return;
    }

    // Synchronous frame-0 fast-path: every card played from PixiFloatingHand is already cached.
    const syncTextures = cards.map((card) => getCachedCardTexture(card.cardId));
    if (syncTextures.every((tex): tex is Texture => tex !== null)) {
      applyLayout(syncTextures, cachedPlayAreaArt ?? EMPTY_PLAY_AREA_ART);
      return;
    }

    // Async fallback only for uncached cards (e.g. initial mid-turn load or spectating opponent plays).
    void Promise.all([
      Promise.all(cards.map((card) => getCardTexture(card.cardId))),
      loadPlayAreaArt(),
    ]).then(([textures, playAreaArt]) => {
      applyLayout(textures, playAreaArt);
    });

    return () => {
      isStale = true;
    };
  }, [
    cards,
    effectBadges,
    viewport,
    viewMode,
    inCombat,
    artVersion,
    app,
    overlayLayer,
    isReady,
    isTrayReady,
    rowRef,
    trayRootRef,
    animationManagerRef,
    isDestroyedRef,
  ]);

  if (cards.length === 0) return null;

  return (
    <ul className="visually-hidden" aria-label="Cards played this turn">
      {cards.map((card) => (
        <li key={card.key}>{describeCard(card, effectBadges?.get(card.key))}</li>
      ))}
    </ul>
  );
});
