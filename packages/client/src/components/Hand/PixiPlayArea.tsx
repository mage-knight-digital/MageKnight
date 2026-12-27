/**
 * PixiPlayArea - the cards played this turn, lying in front of the player.
 *
 * Drawn on the shared Pixi overlay under the hand, so a card lifted from the
 * hand passes over them. A newly played card arrives from the card stage.
 */

import { useCallback, useEffect, useRef } from "react";
import { Container, Graphics, Sprite } from "pixi.js";
import { formatEntityName, MANA_BLUE, MANA_GREEN, MANA_RED, MANA_WHITE, type BasicManaColor } from "@mage-knight/shared";
import { usePixiOverlay } from "../../hooks/usePixiOverlay";
import { useViewport } from "../../hooks/useViewport";
import type { CardFanViewMode } from "../../utils/cardFanLayout";
import { PIXI_Z_INDEX } from "../../utils/pixiLayers";
import { getCardTexture } from "../../utils/pixiTextureLoader";
import { prefersReducedMotion } from "../../utils/reducedMotion";
import { CARD_ASPECT, getCardStageRect } from "../CardInteraction/cardStageGeometry";
import { Easing } from "../GameBoard/pixi/animations";
import { getPlayedCardHeight, getPlayedCardSlots, type PlayedCard } from "./playedCards";

const LAY_DOWN_DURATION_MS = 380;
const SHIFT_DURATION_MS = 220;

const EDGE_COLOR = 0x1b212e;
const TRAY_BG_DAY = 0x151b28;
const TRAY_BG_NIGHT = 0x0e1222;
const TRAY_BORDER_DAY = 0x9a8150;
const TRAY_BORDER_NIGHT = 0x7b728e;
const TRAY_PAD_X = 12;
const TRAY_PAD_Y = 8;
const TRAY_RADIUS = 6;
const CARD_SHADOW_COLOR = 0x050810;
const TOKEN_RIM_COLOR = 0xf6f1db;
const FREE_POWER_COLOR = 0xefc337;
const MANA_TOKEN_COLORS: Record<BasicManaColor, number> = {
  [MANA_RED]: 0xb5352b,
  [MANA_BLUE]: 0x2f74b0,
  [MANA_GREEN]: 0x3c8f4c,
  [MANA_WHITE]: 0xe8e9e4,
};

function isDomNight(): boolean {
  return typeof document !== "undefined" && document.documentElement.getAttribute("data-time-of-day") === "night";
}

interface PixiPlayAreaProps {
  cards: readonly PlayedCard[];
  viewMode: CardFanViewMode;
  isVisible: boolean;
  inCombat?: boolean;
}

function describeCard(card: PlayedCard): string {
  const name = formatEntityName(card.cardId);
  if (card.isSideways) return `${name}, turned sideways`;
  return card.isPowered ? `${name}, powered` : name;
}

/** Draw a card at unit scale around its centre. A powered card keeps the mana that paid for it. */
function drawCard(card: PlayedCard, height: number, texture: Sprite["texture"]): Container {
  const width = height * CARD_ASPECT;
  const container = new Container();
  container.eventMode = "none";

  const shadow = new Graphics();
  shadow.roundRect(-width / 2 + 2, -height / 2 + 4, width + 2, height + 2, width * 0.05);
  shadow.fill({ color: CARD_SHADOW_COLOR, alpha: 0.42 });
  container.addChild(shadow);

  const edge = new Graphics();
  edge.roundRect(-width / 2 - 2, -height / 2 - 2, width + 4, height + 4, width * 0.05);
  edge.fill({ color: EDGE_COLOR });
  container.addChild(edge);

  const sprite = new Sprite(texture);
  sprite.anchor.set(0.5);
  sprite.width = width;
  sprite.height = height;
  container.addChild(sprite);

  if (card.isPowered) {
    const radius = height * 0.1;
    const token = new Graphics();
    token.circle(width / 2 - radius * 0.7, -height / 2 + radius * 0.7, radius);
    token.fill({ color: card.manaColor ? MANA_TOKEN_COLORS[card.manaColor] : FREE_POWER_COLOR });
    token.stroke({ color: TOKEN_RIM_COLOR, width: Math.max(2, radius * 0.24) });
    container.addChild(token);
  }
  return container;
}

interface DrawnPlayedCard {
  readonly container: Container;
  readonly height: number;
  readonly isPowered: boolean;
  readonly manaColor?: BasicManaColor;
}

export function PixiPlayArea({ cards, viewMode, isVisible, inCombat = false }: PixiPlayAreaProps) {
  const viewport = useViewport();

  const drawnCardsRef = useRef<Map<string, DrawnPlayedCard>>(new Map());
  const trayRef = useRef<Graphics | null>(null);
  const isFirstDrawRef = useRef(true);

  const handleTeardown = useCallback(() => {
    drawnCardsRef.current.clear();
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

  useEffect(() => {
    if (!isReady || !rowRef.current) return;
    let isStale = false;

    const layOut = async () => {
      const textures = await Promise.all(cards.map((card) => getCardTexture(card.cardId)));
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
      }

      const height = getPlayedCardHeight(viewport);
      const slots = getPlayedCardSlots(cards, viewport, viewMode);
      const stage = getCardStageRect(viewport, { inCombat });
      const skipsMotion = isFirstDrawRef.current || prefersReducedMotion();
      isFirstDrawRef.current = false;

      // Ground played cards on a recessed slate tray with tarnished brass hairline on the sibling tray layer.
      const trayRoot = trayRootRef.current;
      if (trayRoot && !trayRoot.destroyed) {
        let tray = trayRef.current;
        if (cards.length === 0 || slots.length === 0) {
          if (tray) {
            tray.parent?.removeChild(tray);
            tray.destroy();
            trayRef.current = null;
          }
        } else {
          if (!tray || tray.destroyed) {
            tray = new Graphics();
            tray.label = "play-area-tray-bg";
            tray.eventMode = "none";
            trayRef.current = tray;
            trayRoot.addChild(tray);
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
          const night = isDomNight();
          const tx = Math.max(4, minX - TRAY_PAD_X);
          const ty = Math.max(4, minY - TRAY_PAD_Y);
          const tw = Math.min(viewport.width - tx - 4, maxX - minX + TRAY_PAD_X * 2);
          const th = maxY - minY + TRAY_PAD_Y * 2;
          tray.clear();
          tray.roundRect(tx, ty, tw, th, TRAY_RADIUS);
          tray.fill({ color: night ? TRAY_BG_NIGHT : TRAY_BG_DAY, alpha: 0.78 });
          tray.stroke({ color: night ? TRAY_BORDER_NIGHT : TRAY_BORDER_DAY, width: 1, alpha: 0.62 });
          tray.roundRect(tx + 2, ty + 1, Math.max(0, tw - 4), 2, 1);
          tray.fill({ color: 0x05070e, alpha: 0.45 });
        }
      }

      cards.forEach((card, index) => {
        const slot = slots[index];
        const texture = textures[index];
        if (!slot || !texture) return;

        const existing = drawnCards.get(card.key);
        const needsRedraw =
          !existing ||
          existing.height !== height ||
          existing.isPowered !== card.isPowered ||
          existing.manaColor !== card.manaColor;
        let container: Container;
        if (needsRedraw) {
          container = drawCard(card, height, texture);
          if (existing) {
            animationManager.cancel(`played-${card.key}`);
            container.position.copyFrom(existing.container.position);
            container.rotation = existing.container.rotation;
            // Drawn at another height now, but it starts from the size it was shown at.
            container.scale.set((existing.container.scale.x * existing.height) / height);
            existing.container.parent?.removeChild(existing.container);
            existing.container.destroy({ children: true });
          } else {
            container.position.set(stage.left + stage.width / 2, stage.top + stage.height / 2);
            container.scale.set(stage.height / height);
          }
          row.addChild(container);
          drawnCards.set(card.key, {
            container,
            height,
            isPowered: card.isPowered,
            manaColor: card.manaColor,
          });
        } else {
          container = existing.container;
        }
        row.setChildIndex(container, index);

        animationManager.cancel(`played-${card.key}`);
        if (skipsMotion) {
          container.position.set(slot.x, slot.y);
          container.rotation = slot.rotation;
          container.scale.set(slot.scale);
          return;
        }
        animationManager.animate(`played-${card.key}`, container, {
          endX: slot.x,
          endY: slot.y,
          endRotation: slot.rotation,
          endScale: slot.scale,
          duration: existing ? SHIFT_DURATION_MS : LAY_DOWN_DURATION_MS,
          easing: Easing.easeOutCubic,
        });
      });
    };

    void layOut();
    return () => {
      isStale = true;
    };
  }, [cards, viewport, viewMode, inCombat, app, overlayLayer, isReady, isTrayReady, rowRef, trayRootRef, animationManagerRef, isDestroyedRef]);

  if (cards.length === 0) return null;

  return (
    <ul className="visually-hidden" aria-label="Cards played this turn">
      {cards.map((card) => (
        <li key={card.key}>{describeCard(card)}</li>
      ))}
    </ul>
  );
}
