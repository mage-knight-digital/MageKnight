/**
 * PixiEnemyCard - what hangs under each enemy token: its name, how it stands,
 * and the moves you can make against it.
 *
 * Drawn on the canvas so a card lifted from the hand passes over it. The same
 * moves are listed in the page for keyboards and screen readers (CombatOverlay).
 */

import { useCallback, useEffect, useId, useRef } from "react";
import { Container, Graphics, Text, type TextStyleOptions } from "pixi.js";
import "@pixi/layout";
import type { ClientCombatEnemy } from "../../rust/types";
import { usePixiOverlay } from "../../hooks/usePixiOverlay";
import { PIXI_FONT_UI } from "../../utils/pixiFonts";
import { PIXI_Z_INDEX } from "../../utils/pixiLayers";
import { enemyCardBadgeLayout, enemyCardRootLayout } from "../../utils/pixiLayout";
import { prefersReducedMotion } from "../../utils/reducedMotion";
import { Easing } from "../GameBoard/pixi/animations";
import type { EnemyMove } from "./enemyMoves";

const COLORS = {
  PLATE: 0x1b2438,
  PLATE_EDGE: 0x7d8ba3,
  TEXT: 0xf6f4d6,
  TEXT_QUIET: 0xc8d0d6,
  ARMOR_REDUCED: 0x7dd87d,
  ARMOR_INCREASED: 0xd4a574,
  MOVE: 0xefc337,
  MOVE_HOVER: 0xffd95c,
  MOVE_QUIET: 0x3d4d6e,
  MOVE_QUIET_HOVER: 0x50638a,
  MOVE_TEXT: 0x1b2438,
  MOVE_FOCUS: 0xfffdf0,
};

const PLATE_RADIUS = 3;
const NAME_HEIGHT = 30;
const BADGE_HEIGHT = 24;
const BADGE_MIN_WIDTH = 92;
const BADGE_PADDING = 10;
const BADGE_GAP = 6;
const MOVE_HEIGHT = 34;
const TOKEN_TO_PLATE_GAP = 14;

const ENTRY_DELAY_MS = 200;
const ENTRY_DURATION_MS = 300;

export interface EnemyCardData {
  readonly enemy: ClientCombatEnemy;
  readonly position: { readonly x: number; readonly y: number };
  readonly tokenRadius: number;
  readonly width: number;
  readonly isTargeted: boolean;
  readonly moves: readonly EnemyMove[];
  /** Whether the enemy details button has keyboard focus in the page. */
  readonly isNameFocused?: boolean;
  /** The move that has keyboard focus in the page. */
  readonly focusedMoveId?: string;
}

interface PixiEnemyCardProps {
  enemies: readonly EnemyCardData[];
  onEnemyClick?: (instanceId: string) => void;
  onMove?: (enemy: ClientCombatEnemy, move: EnemyMove) => void;
}

function createText(text: string, style: TextStyleOptions): Text {
  return new Text({
    text,
    style: { fontFamily: PIXI_FONT_UI, fontSize: 15, fontWeight: "600", fill: COLORS.TEXT, ...style },
    resolution: Math.max(window.devicePixelRatio ?? 1, 2),
  });
}

function createPlate(width: number, height: number, fill: number, stroke?: number, strokeWidth = 1): Graphics {
  const plate = new Graphics();
  plate.roundRect(0, 0, width, height, PLATE_RADIUS);
  plate.fill({ color: fill });
  if (stroke !== undefined) plate.stroke({ color: stroke, width: strokeWidth });
  return plate;
}

/** Fit a badge inside its enemy card column without letting adjacent cards overlap. */
export function fitBadgeWidth(contentWidth: number, maxWidth: number): { width: number; scale: number } {
  const minWidth = Math.min(BADGE_MIN_WIDTH, maxWidth);
  const naturalWidth = Math.ceil(contentWidth + BADGE_PADDING * 2);
  const width = Math.min(maxWidth, Math.max(minWidth, naturalWidth));
  const innerBudget = Math.max(width - BADGE_PADDING, 1);
  const scale = contentWidth > innerBudget ? innerBudget / contentWidth : 1;
  return { width, scale };
}

function createNamePlate(
  enemy: ClientCombatEnemy,
  width: number,
  isFocused: boolean,
  onClick: () => void,
): Container {
  const section = new Container();
  section.label = "name-section";
  section.layout = { width, height: NAME_HEIGHT };
  section.addChild(
    createPlate(
      width,
      NAME_HEIGHT,
      COLORS.PLATE,
      isFocused ? COLORS.MOVE_FOCUS : undefined,
      isFocused ? 2 : 1,
    ),
  );

  const name = createText(enemy.name, { fontSize: 17, align: "center" });
  name.anchor.set(0.5);
  name.scale.set(Math.min(1, (width - BADGE_PADDING * 2) / Math.max(name.width, 1)));
  name.position.set(width / 2, NAME_HEIGHT / 2);
  section.addChild(name);

  section.eventMode = "static";
  section.cursor = "pointer";
  section.on("pointertap", onClick);
  return section;
}

/** Shows the printed armor struck out beside what it is worth now. */
function createArmorBadge(baseArmor: number, effectiveArmor: number, maxWidth: number): Container {
  const badge = new Container();
  badge.label = "armor-badge";
  const accent = effectiveArmor < baseArmor ? COLORS.ARMOR_REDUCED : COLORS.ARMOR_INCREASED;

  const label = createText("Armor", { fontWeight: "500", fill: COLORS.TEXT_QUIET });
  label.label = "armor-label";
  const base = createText(String(baseArmor), { fill: COLORS.TEXT_QUIET });
  base.label = "armor-base";
  const effective = createText(String(effectiveArmor), { fontSize: 17, fontWeight: "700", fill: accent });
  effective.label = "armor-effective";

  const parts = [label, base, effective];
  const contentWidth = parts.reduce((total, part) => total + part.width, 0) + BADGE_GAP * (parts.length - 1);
  const { width, scale } = fitBadgeWidth(contentWidth, maxWidth);
  badge.layout = { ...enemyCardBadgeLayout(), width, height: BADGE_HEIGHT };
  badge.addChild(createPlate(width, BADGE_HEIGHT, COLORS.PLATE, accent));

  let x = (width - contentWidth * scale) / 2;
  for (const part of parts) {
    part.anchor.set(0, 0.5);
    part.scale.set(scale);
    part.position.set(x, BADGE_HEIGHT / 2);
    x += (part.width + BADGE_GAP * scale);
    badge.addChild(part);
  }

  const strike = new Graphics();
  strike.label = "armor-strike";
  strike.moveTo(base.x - 1, BADGE_HEIGHT / 2);
  strike.lineTo(base.x + base.width + 1, BADGE_HEIGHT / 2);
  strike.stroke({ color: COLORS.TEXT_QUIET, width: 1.5 });
  badge.addChildAt(strike, badge.getChildIndex(effective));
  return badge;
}

interface EnemyStanding {
  readonly label: string;
  readonly text: string;
}

function getStanding({ enemy, isTargeted }: EnemyCardData): EnemyStanding | null {
  if (enemy.isDefeated) return { label: "defeated-badge", text: "Defeated" };
  if (isTargeted) return { label: "targeted-badge", text: "Your target" };
  return enemy.isBlocked ? { label: "blocked-badge", text: "Blocked" } : null;
}

function createStandingBadge({ label, text }: EnemyStanding, maxWidth: number): Container {
  const badge = new Container();
  badge.label = label;
  const words = createText(text, {});
  const { width, scale } = fitBadgeWidth(words.width, maxWidth);
  badge.layout = { ...enemyCardBadgeLayout(), width, height: BADGE_HEIGHT };
  badge.addChild(createPlate(width, BADGE_HEIGHT, COLORS.PLATE));
  words.anchor.set(0.5);
  words.scale.set(scale);
  words.position.set(width / 2, BADGE_HEIGHT / 2);
  badge.addChild(words);
  return badge;
}

function createMoveButton(move: EnemyMove, width: number, isFocused: boolean, onClick: () => void): Container {
  const button = new Container();
  button.label = `move-${move.id}`;
  button.layout = { width, height: MOVE_HEIGHT };

  const restColor = move.isQuiet ? COLORS.MOVE_QUIET : COLORS.MOVE;
  const rest = createPlate(width, MOVE_HEIGHT, isFocused ? COLORS.MOVE_FOCUS : restColor);
  const hover = createPlate(width, MOVE_HEIGHT, move.isQuiet ? COLORS.MOVE_QUIET_HOVER : COLORS.MOVE_HOVER);
  hover.visible = false;
  button.addChild(rest, hover);

  const text = createText(move.label, { fontSize: 16, fill: move.isQuiet && !isFocused ? COLORS.TEXT : COLORS.MOVE_TEXT });
  text.anchor.set(0.5);
  text.scale.set(Math.min(1, (width - BADGE_PADDING) / Math.max(text.width, 1)));
  text.position.set(width / 2, MOVE_HEIGHT / 2);
  button.addChild(text);

  button.eventMode = "static";
  button.cursor = "pointer";
  button.on("pointertap", (event) => {
    event.stopPropagation();
    onClick();
  });
  button.on("pointerenter", () => { hover.visible = true; });
  button.on("pointerleave", () => { hover.visible = false; });
  return button;
}

export function PixiEnemyCard({ enemies, onEnemyClick, onMove }: PixiEnemyCardProps) {
  const uniqueId = useId();
  const {
    app,
    overlayLayer,
    isReady,
    rootContainerRef,
    animManagerRef,
    isDestroyedRef,
    scheduleTimeout,
    clearScheduledTimeouts,
  } = usePixiOverlay({
    label: `enemy-cards-${uniqueId}`,
    zIndex: PIXI_Z_INDEX.ENEMY_CARDS,
  });

  // Enemies whose plate has already faded in, so later redraws don't flicker.
  const arrivedRef = useRef<Set<string>>(new Set());
  const onEnemyClickRef = useRef(onEnemyClick);
  const onMoveRef = useRef(onMove);
  useEffect(() => {
    onEnemyClickRef.current = onEnemyClick;
    onMoveRef.current = onMove;
  });

  const buildEnemyCard = useCallback((data: EnemyCardData): Container => {
    const { enemy, position, tokenRadius, width, moves, isNameFocused = false, focusedMoveId } = data;
    const card = new Container();
    card.label = `enemy-card-${enemy.instanceId}`;
    card.position.set(position.x - width / 2, position.y + tokenRadius + TOKEN_TO_PLATE_GAP);
    card.layout = { ...enemyCardRootLayout(), width };

    card.addChild(createNamePlate(enemy, width, isNameFocused, () => onEnemyClickRef.current?.(enemy.instanceId)));

    const effectiveArmor = enemy.effectiveArmor;
    if (!enemy.isDefeated && effectiveArmor !== enemy.armor) {
      card.addChild(createArmorBadge(enemy.armor, effectiveArmor, width));
    }
    const standing = getStanding(data);
    if (standing) card.addChild(createStandingBadge(standing, width));
    for (const move of moves) {
      card.addChild(createMoveButton(move, width, move.id === focusedMoveId, () => onMoveRef.current?.(enemy, move)));
    }
    return card;
  }, []);

  useEffect(() => {
    const root = rootContainerRef.current;
    const animationManager = animManagerRef.current;
    if (!isReady || !root || !animationManager) return;
    const arrived = arrivedRef.current;

    clearScheduledTimeouts();
    animationManager.cancelAll();
    if (!root.destroyed) {
      for (const child of root.removeChildren()) {
        child.destroy({ children: true });
      }
    }

    for (const data of enemies) {
      const card = buildEnemyCard(data);
      root.addChild(card);
      const id = data.enemy.instanceId;
      if (arrived.has(id) || prefersReducedMotion()) continue;

      card.alpha = 0;
      scheduleTimeout(() => {
        if (isDestroyedRef.current || card.destroyed || !card.parent) return;
        arrived.add(id);
        animationManager.animate(`card-entry-${id}`, card, {
          endAlpha: 1,
          duration: ENTRY_DURATION_MS,
          easing: Easing.easeOutQuad,
        });
      }, ENTRY_DELAY_MS);
    }

    return () => {
      clearScheduledTimeouts();
      animationManager.cancelAll();
      if (!root.destroyed) {
        for (const child of root.removeChildren()) {
          child.destroy({ children: true });
        }
      }
    };
  }, [
    app,
    overlayLayer,
    isReady,
    rootContainerRef,
    animManagerRef,
    isDestroyedRef,
    scheduleTimeout,
    clearScheduledTimeouts,
    enemies,
    buildEnemyCard,
  ]);

  return null;
}
