/**
 * PixiPlayArea - the cards played this turn, lying in front of the player.
 *
 * Drawn on the shared Pixi overlay under the hand, so a card lifted from the
 * hand passes over them. A newly played card arrives from the card stage.
 */

import { useEffect, useRef } from "react";
import { Container, Graphics, Sprite } from "pixi.js";
import { formatEntityName, MANA_BLUE, MANA_GREEN, MANA_RED, MANA_WHITE, type BasicManaColor } from "@mage-knight/shared";
import { usePixiApp } from "../../contexts/PixiAppContext";
import { useViewport } from "../../hooks/useViewport";
import type { CardFanViewMode } from "../../utils/cardFanLayout";
import { PIXI_Z_INDEX } from "../../utils/pixiLayers";
import { getCardTexture } from "../../utils/pixiTextureLoader";
import { prefersReducedMotion } from "../../utils/reducedMotion";
import { CARD_ASPECT, getCardStageRect } from "../CardInteraction/cardStageGeometry";
import { AnimationManager, Easing } from "../GameBoard/pixi/animations";
import { getPlayedCardHeight, getPlayedCardSlots, type PlayedCard } from "./playedCards";

const LAY_DOWN_DURATION_MS = 380;
const SHIFT_DURATION_MS = 220;

const EDGE_COLOR = 0x1b2438;
const TOKEN_RIM_COLOR = 0xf6f4d6;
const FREE_POWER_COLOR = 0xefc337;
const MANA_TOKEN_COLORS: Record<BasicManaColor, number> = {
  [MANA_RED]: 0xb5352b,
  [MANA_BLUE]: 0x2f74b0,
  [MANA_GREEN]: 0x3c8f4c,
  [MANA_WHITE]: 0xe8e9e4,
};

interface PixiPlayAreaProps {
  cards: readonly PlayedCard[];
  viewMode: CardFanViewMode;
  isVisible: boolean;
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
    token.stroke({ color: TOKEN_RIM_COLOR, width: Math.max(2, radius * 0.22) });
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

export function PixiPlayArea({ cards, viewMode, isVisible }: PixiPlayAreaProps) {
  const { app, overlayLayer } = usePixiApp();
  const viewport = useViewport();

  const rowRef = useRef<Container | null>(null);
  const animationManagerRef = useRef<AnimationManager | null>(null);
  const drawnCardsRef = useRef<Map<string, DrawnPlayedCard>>(new Map());
  const isFirstDrawRef = useRef(true);

  useEffect(() => {
    if (!app || !overlayLayer) return;
    const row = new Container();
    row.label = "play-area";
    row.zIndex = PIXI_Z_INDEX.PLAY_AREA;
    row.eventMode = "none";
    row.interactiveChildren = false;
    overlayLayer.addChild(row);
    overlayLayer.sortChildren();
    rowRef.current = row;

    const animationManager = new AnimationManager();
    animationManager.attach(app.ticker);
    animationManagerRef.current = animationManager;

    const drawnCards = drawnCardsRef.current;
    return () => {
      animationManager.cancelAll();
      animationManager.detach();
      animationManagerRef.current = null;
      row.parent?.removeChild(row);
      row.destroy({ children: true });
      rowRef.current = null;
      drawnCards.clear();
      isFirstDrawRef.current = true;
    };
  }, [app, overlayLayer]);

  useEffect(() => {
    if (rowRef.current) rowRef.current.visible = isVisible;
  }, [isVisible, app, overlayLayer]);

  useEffect(() => {
    if (!rowRef.current) return;
    let isStale = false;

    const layOut = async () => {
      const textures = await Promise.all(cards.map((card) => getCardTexture(card.cardId)));
      const row = rowRef.current;
      const animationManager = animationManagerRef.current;
      if (isStale || !row || row.destroyed || !animationManager) return;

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
      const stage = getCardStageRect(viewport);
      const skipsMotion = isFirstDrawRef.current || prefersReducedMotion();
      isFirstDrawRef.current = false;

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
  }, [cards, viewport, viewMode, app, overlayLayer]);

  if (cards.length === 0) return null;

  return (
    <ul className="visually-hidden" aria-label="Cards played this turn">
      {cards.map((card) => (
        <li key={card.key}>{describeCard(card)}</li>
      ))}
    </ul>
  );
}
