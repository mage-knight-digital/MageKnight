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
import {
  ABILITY_FORTIFIED,
  COMBAT_PHASE_RANGED_SIEGE,
  ELEMENT_COLD_FIRE,
  ELEMENT_FIRE,
  ELEMENT_ICE,
  ELEMENT_PHYSICAL,
  RESIST_FIRE,
  RESIST_ICE,
  RESIST_PHYSICAL,
  type CombatPhase,
} from "@mage-knight/shared";
import type { ClientCombatEnemy } from "../../rust/types";
import type { ResistanceElement } from "../../rust/generated/ResistanceElement";
import { usePixiOverlay } from "../../hooks/usePixiOverlay";
import { PIXI_FONT_UI } from "../../utils/pixiFonts";
import { PIXI_Z_INDEX } from "../../utils/pixiLayers";
import { enemyCardBadgeLayout, enemyCardRootLayout } from "../../utils/pixiLayout";
import { prefersReducedMotion } from "../../utils/reducedMotion";
import { Easing } from "../GameBoard/pixi/animations";
import type { EnemyMovePreviewTone } from "./combatMathPreview";
import type { EnemyMove } from "./enemyMoves";

const COLORS = {
  PLATE: 0x1b212e,
  PLATE_EDGE: 0x9a8150,
  PLATE_EDGE_MUTED: 0x5c687c,
  TEXT: 0xf6f1db,
  TEXT_QUIET: 0xc8d0d6,
  ARMOR_REDUCED: 0x7dd87d,
  ARMOR_INCREASED: 0xd4a574,
  MOVE: 0xefc337,
  MOVE_HOVER: 0xffd95c,
  MOVE_QUIET: 0x323c4e,
  MOVE_QUIET_HOVER: 0x45536b,
  MOVE_TEXT: 0x191f2b,
  MOVE_FOCUS: 0xfffdf0,
  PREVIEW_PASS_BG: 0x163829,
  PREVIEW_PASS_EDGE: 0x67d18c,
  PREVIEW_PASS_TEXT: 0xe6fff0,
  PREVIEW_WARN_BG: 0x4d271c,
  PREVIEW_WARN_EDGE: 0xe89c54,
  PREVIEW_WARN_TEXT: 0xfff0df,
  PREVIEW_MUTED_BG: 0x273144,
  PREVIEW_MUTED_EDGE: 0x8c9cb8,
  PREVIEW_MUTED_TEXT: 0xeaf0fa,
  TAG_FORTIFIED_BG: 0x2d2821,
  TAG_FORTIFIED_EDGE: 0x9a8150,
  TAG_SIEGE_BG: 0x5a2228,
  TAG_SIEGE_EDGE: 0xd98070,
  TAG_FIRE_BG: 0x3d221c,
  TAG_FIRE_EDGE: 0xf0a78f,
  TAG_ICE_BG: 0x1c2f3f,
  TAG_ICE_EDGE: 0x9fd2ee,
  TAG_COLD_FIRE_BG: 0x2c243a,
  TAG_COLD_FIRE_EDGE: 0xc9b2f0,
  TAG_PHYS_BG: 0x252b36,
  TAG_PHYS_EDGE: 0x8d97a8,
};

const PREVIEW_PALETTES: Record<
  EnemyMovePreviewTone,
  { readonly bg: number; readonly edge: number; readonly text: number }
> = {
  pass: { bg: COLORS.PREVIEW_PASS_BG, edge: COLORS.PREVIEW_PASS_EDGE, text: COLORS.PREVIEW_PASS_TEXT },
  warn: { bg: COLORS.PREVIEW_WARN_BG, edge: COLORS.PREVIEW_WARN_EDGE, text: COLORS.PREVIEW_WARN_TEXT },
  muted: { bg: COLORS.PREVIEW_MUTED_BG, edge: COLORS.PREVIEW_MUTED_EDGE, text: COLORS.PREVIEW_MUTED_TEXT },
};

const PLATE_RADIUS = 3;
const NAME_HEIGHT = 28;
const NAME_HEIGHT_COMPACT = 22;
const BADGE_HEIGHT = 22;
const BADGE_HEIGHT_COMPACT = 18;
const TRAIT_HEIGHT = 20;
const TRAIT_HEIGHT_COMPACT = 18;
const TRAIT_GAP = 4;
const ROW_GAP = 6;
const ROW_GAP_COMPACT = 4;
const BADGE_MIN_WIDTH = 92;
const BADGE_PADDING = 10;
const BADGE_GAP = 6;
const MOVE_HEIGHT = 32;
const MOVE_HEIGHT_COMPACT = 28;
const TOKEN_TO_PLATE_GAP = 10;
const TOKEN_TO_PLATE_GAP_COMPACT = 5;

const ENTRY_DELAY_MS = 200;
const ENTRY_DURATION_MS = 300;

export interface EnemyTraitTag {
  readonly label: string;
  readonly fill: number;
  readonly stroke: number;
  readonly textColor: number;
}

export interface HoveredEnemyMove {
  readonly instanceId: string;
  readonly moveId: string;
  readonly tone?: EnemyMovePreviewTone;
}

export interface EnemyCardData {
  readonly enemy: ClientCombatEnemy;
  readonly position: { readonly x: number; readonly y: number };
  readonly tokenRadius: number;
  readonly width: number;
  readonly isTargeted: boolean;
  readonly isCompact?: boolean;
  readonly phase?: CombatPhase;
  readonly isAtFortifiedSite?: boolean;
  readonly isWallFortified?: boolean;
  readonly isEligibleTarget?: boolean;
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
  onMoveHover?: (hovered: HoveredEnemyMove | null) => void;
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

const RESISTANCE_TAGS: Record<ResistanceElement, EnemyTraitTag> = {
  [RESIST_FIRE]: { label: "Fire Res", fill: COLORS.TAG_FIRE_BG, stroke: COLORS.TAG_FIRE_EDGE, textColor: 0xf4c2b2 },
  [RESIST_ICE]: { label: "Ice Res", fill: COLORS.TAG_ICE_BG, stroke: COLORS.TAG_ICE_EDGE, textColor: 0xbfe2f5 },
  [RESIST_PHYSICAL]: { label: "Phys Res", fill: COLORS.TAG_PHYS_BG, stroke: COLORS.TAG_PHYS_EDGE, textColor: 0xd0d6df },
};

/** Compact status pills rendered beneath an enemy's nameplate so players see walls, siege gates, and resistances at a glance. */
export function getEnemyTraitTags(data: Pick<EnemyCardData, "enemy" | "phase" | "isAtFortifiedSite" | "isWallFortified" | "isEligibleTarget">): EnemyTraitTag[] {
  const { enemy, phase, isAtFortifiedSite = false, isWallFortified = false, isEligibleTarget } = data;
  if (enemy.isDefeated) return [];
  const tags: EnemyTraitTag[] = [];
  const hasFortifiedAbility = enemy.abilities.includes(ABILITY_FORTIFIED);
  const hasSiteOrWallFort = isAtFortifiedSite || isWallFortified;
  const isDoubleFortified = hasFortifiedAbility && hasSiteOrWallFort;
  const isFortified = hasFortifiedAbility || hasSiteOrWallFort;
  if (isFortified) {
    tags.push({
      label: isDoubleFortified ? "Fortified ×2" : "Fortified",
      fill: COLORS.TAG_FORTIFIED_BG,
      stroke: COLORS.TAG_FORTIFIED_EDGE,
      textColor: 0xf6e6be,
    });
  }
  // In Ranged & Siege, flag living fortified enemies that Rust marks ineligible (Siege required, or blocked if double-fortified).
  if (phase === COMBAT_PHASE_RANGED_SIEGE && isFortified && isEligibleTarget === false) {
    tags.push({
      label: isDoubleFortified ? "No Ranged/Siege" : "Needs Siege",
      fill: COLORS.TAG_SIEGE_BG,
      stroke: COLORS.TAG_SIEGE_EDGE,
      textColor: 0xffe6df,
    });
  }
  const resistances = enemy.effectiveResistances ?? enemy.resistances;
  for (const res of resistances) {
    const tag = RESISTANCE_TAGS[res];
    if (tag) tags.push(tag);
  }
  if (enemy.attackElement !== ELEMENT_PHYSICAL) {
    if (enemy.attackElement === ELEMENT_FIRE) {
      tags.push({ label: "Fire Atk", fill: COLORS.TAG_FIRE_BG, stroke: COLORS.TAG_FIRE_EDGE, textColor: 0xf4c2b2 });
    } else if (enemy.attackElement === ELEMENT_ICE) {
      tags.push({ label: "Ice Atk", fill: COLORS.TAG_ICE_BG, stroke: COLORS.TAG_ICE_EDGE, textColor: 0xbfe2f5 });
    } else if (enemy.attackElement === ELEMENT_COLD_FIRE) {
      tags.push({ label: "Cold Fire", fill: COLORS.TAG_COLD_FIRE_BG, stroke: COLORS.TAG_COLD_FIRE_EDGE, textColor: 0xdfd0f8 });
    }
  }
  return tags.slice(0, 3);
}

/** Exact maximum height of an enemy card plate stack below its token rim, used by combatLayout vertical budgeting. */
export function estimateEnemyPlateHeight(data: {
  readonly enemy: ClientCombatEnemy;
  readonly moves: readonly EnemyMove[];
  readonly isTargeted: boolean;
  readonly phase?: CombatPhase;
  readonly isAtFortifiedSite?: boolean;
  readonly isWallFortified?: boolean;
  readonly isEligibleTarget?: boolean;
  readonly isCompact?: boolean;
}): number {
  const compact = Boolean(data.isCompact);
  const gap = compact ? TOKEN_TO_PLATE_GAP_COMPACT : TOKEN_TO_PLATE_GAP;
  const nameH = compact ? NAME_HEIGHT_COMPACT : NAME_HEIGHT;
  const badgeH = compact ? BADGE_HEIGHT_COMPACT : BADGE_HEIGHT;
  const traitH = compact ? TRAIT_HEIGHT_COMPACT : TRAIT_HEIGHT;
  const moveH = compact ? MOVE_HEIGHT_COMPACT : MOVE_HEIGHT;
  const rowGap = compact ? ROW_GAP_COMPACT : ROW_GAP;
  let total = gap + nameH;
  if (getEnemyTraitTags(data).length > 0) total += rowGap + traitH;
  if (!data.enemy.isDefeated && data.enemy.effectiveArmor !== data.enemy.armor) total += rowGap + badgeH;
  if (data.enemy.isDefeated || data.isTargeted || data.enemy.isBlocked) total += rowGap + badgeH;
  for (let i = 0; i < data.moves.length; i++) total += rowGap + moveH;
  return total;
}

function createNamePlate(
  enemy: ClientCombatEnemy,
  width: number,
  height: number,
  isFocused: boolean,
  onClick: () => void,
): Container {
  const section = new Container();
  section.label = "name-section";
  section.layout = { width, height };
  section.addChild(
    createPlate(
      width,
      height,
      COLORS.PLATE,
      isFocused ? COLORS.MOVE_FOCUS : COLORS.PLATE_EDGE,
      isFocused ? 2 : 1,
    ),
  );

  const name = createText(enemy.name, { fontSize: height <= NAME_HEIGHT_COMPACT ? 14 : 16, align: "center" });
  name.anchor.set(0.5);
  name.scale.set(Math.min(1, (width - BADGE_PADDING * 2) / Math.max(name.width, 1)));
  name.position.set(width / 2, height / 2);
  section.addChild(name);

  section.eventMode = "static";
  section.cursor = "pointer";
  section.on("pointertap", onClick);
  return section;
}

function createTraitRow(tags: readonly EnemyTraitTag[], maxWidth: number, traitHeight: number = TRAIT_HEIGHT): Container {
  const row = new Container();
  row.label = "trait-badges";
  row.layout = { ...enemyCardBadgeLayout(), width: maxWidth, height: traitHeight };

  const pills = tags.map((tag) => {
    const label = createText(tag.label, { fontSize: 11, fontWeight: "600", fill: tag.textColor });
    const pillWidth = Math.ceil(label.width + 12);
    return { tag, label, pillWidth };
  });
  const naturalWidth = pills.reduce((sum, pill) => sum + pill.pillWidth, 0) + TRAIT_GAP * Math.max(0, pills.length - 1);
  const scale = naturalWidth > maxWidth ? Math.max(0.5, maxWidth / naturalWidth) : 1;
  const totalWidth = naturalWidth * scale;
  let x = (maxWidth - totalWidth) / 2;
  for (const { tag, label, pillWidth } of pills) {
    const w = pillWidth * scale;
    const pill = new Graphics();
    pill.roundRect(x, 0, w, traitHeight, traitHeight / 2);
    pill.fill({ color: tag.fill });
    pill.stroke({ color: tag.stroke, width: 1 });
    row.addChild(pill);
    label.anchor.set(0.5);
    label.scale.set(scale);
    label.position.set(x + w / 2, traitHeight / 2);
    row.addChild(label);
    x += w + TRAIT_GAP * scale;
  }
  return row;
}

/** Shows the printed armor struck out beside what it is worth now. */
function createArmorBadge(baseArmor: number, effectiveArmor: number, maxWidth: number, height: number): Container {
  const badge = new Container();
  badge.label = "armor-badge";
  const accent = effectiveArmor < baseArmor ? COLORS.ARMOR_REDUCED : COLORS.ARMOR_INCREASED;

  const label = createText("Armor", { fontWeight: "500", fill: COLORS.TEXT_QUIET });
  label.label = "armor-label";
  const base = createText(String(baseArmor), { fill: COLORS.TEXT_QUIET });
  base.label = "armor-base";
  const effective = createText(String(effectiveArmor), { fontSize: 16, fontWeight: "700", fill: accent });
  effective.label = "armor-effective";

  const parts = [label, base, effective];
  const contentWidth = parts.reduce((total, part) => total + part.width, 0) + BADGE_GAP * (parts.length - 1);
  const { width, scale } = fitBadgeWidth(contentWidth, maxWidth);
  badge.layout = { ...enemyCardBadgeLayout(), width, height };
  badge.addChild(createPlate(width, height, COLORS.PLATE, accent));

  let x = (width - contentWidth * scale) / 2;
  for (const part of parts) {
    part.anchor.set(0, 0.5);
    part.scale.set(scale);
    part.position.set(x, height / 2);
    x += (part.width + BADGE_GAP * scale);
    badge.addChild(part);
  }

  const strike = new Graphics();
  strike.label = "armor-strike";
  strike.moveTo(base.x - 1, height / 2);
  strike.lineTo(base.x + base.width + 1, height / 2);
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

function createStandingBadge({ label, text }: EnemyStanding, maxWidth: number, height: number): Container {
  const badge = new Container();
  badge.label = label;
  const words = createText(text, { fontSize: height <= BADGE_HEIGHT_COMPACT ? 12 : 13 });
  const { width, scale } = fitBadgeWidth(words.width, maxWidth);
  badge.layout = { ...enemyCardBadgeLayout(), width, height };
  badge.addChild(createPlate(width, height, COLORS.PLATE, COLORS.PLATE_EDGE_MUTED));
  words.anchor.set(0.5);
  words.scale.set(scale);
  words.position.set(width / 2, height / 2);
  badge.addChild(words);
  return badge;
}

function createMoveButton(
  instanceId: string,
  move: EnemyMove,
  width: number,
  height: number,
  isFocused: boolean,
  onClick: () => void,
  onHover?: (hovered: HoveredEnemyMove | null) => void,
): Container {
  const button = new Container();
  button.label = `move-${move.id}`;
  button.layout = { width, height };

  const preview = move.preview;
  const labelFontSize = height <= MOVE_HEIGHT_COMPACT ? 13 : 15;
  const restColor = move.isQuiet ? COLORS.MOVE_QUIET : COLORS.MOVE;

  if (!preview) {
    const rest = createPlate(width, height, isFocused ? COLORS.MOVE_FOCUS : restColor);
    const hover = createPlate(width, height, move.isQuiet ? COLORS.MOVE_QUIET_HOVER : COLORS.MOVE_HOVER);
    hover.visible = false;
    const text = createText(move.label, {
      fontSize: labelFontSize,
      fill: move.isQuiet && !isFocused ? COLORS.TEXT : COLORS.MOVE_TEXT,
    });
    text.anchor.set(0.5);
    text.scale.set(Math.min(1, (width - BADGE_PADDING) / Math.max(text.width, 1)));
    text.position.set(width / 2, height / 2);
    button.addChild(rest, hover, text);

    button.eventMode = "static";
    button.cursor = "pointer";
    button.on("pointertap", (event) => {
      event.stopPropagation();
      onClick();
    });
    button.on("pointerenter", () => {
      hover.visible = true;
      onHover?.({ instanceId, moveId: move.id });
    });
    button.on("pointerleave", () => {
      hover.visible = false;
      onHover?.(null);
    });
    return button;
  }

  const previewPalette = PREVIEW_PALETTES[preview.tone];
  const showRestBadge = preview.tone === "pass" || preview.tone === "warn";

  const restLayer = new Container();
  restLayer.addChild(createPlate(width, height, restColor));
  if (showRestBadge) {
    const accentBar = new Graphics();
    accentBar.roundRect(0, 0, 4, height, 2);
    accentBar.fill({ color: previewPalette.edge });
    restLayer.addChild(accentBar);
  }

  const textColor = move.isQuiet ? COLORS.TEXT : COLORS.MOVE_TEXT;
  const restText = createText(move.label, { fontSize: labelFontSize, fill: textColor });
  restText.anchor.set(0.5);

  if (showRestBadge && width >= 156) {
    const badgeLabel = createText(preview.shortBadge, {
      fontSize: 11,
      fontWeight: "700",
      fill: previewPalette.text,
    });
    const badgeWidth = Math.min(Math.round(width * 0.44), Math.ceil(badgeLabel.width + 12));
    const badgeHeight = Math.max(18, height - 10);
    const badgeX = width - badgeWidth - 6;
    const badgeY = (height - badgeHeight) / 2;
    const badgePill = createPlate(badgeWidth, badgeHeight, previewPalette.bg, previewPalette.edge, 1);
    badgePill.position.set(badgeX, badgeY);
    badgeLabel.anchor.set(0.5);
    badgeLabel.scale.set(Math.min(1, (badgeWidth - 8) / Math.max(badgeLabel.width, 1)));
    badgeLabel.position.set(badgeX + badgeWidth / 2, badgeY + badgeHeight / 2);

    const textBudget = Math.max(40, badgeX - 16);
    restText.scale.set(Math.min(1, textBudget / Math.max(restText.width, 1)));
    restText.position.set(10 + textBudget / 2, height / 2);
    restLayer.addChild(restText, badgePill, badgeLabel);
  } else {
    restText.scale.set(Math.min(1, (width - BADGE_PADDING) / Math.max(restText.width, 1)));
    restText.position.set(width / 2, height / 2);
    restLayer.addChild(restText);
  }

  const hoverLayer = new Container();
  hoverLayer.addChild(createPlate(width, height, previewPalette.bg, previewPalette.edge, 2));
  const previewText = createText(preview.label, {
    fontSize: height <= MOVE_HEIGHT_COMPACT ? 12 : 13,
    fontWeight: "700",
    fill: previewPalette.text,
  });
  previewText.anchor.set(0.5);
  previewText.scale.set(Math.min(1, (width - 14) / Math.max(previewText.width, 1)));
  previewText.position.set(width / 2, height / 2);
  hoverLayer.addChild(previewText);

  restLayer.visible = !isFocused;
  hoverLayer.visible = isFocused;
  button.addChild(restLayer, hoverLayer);

  button.eventMode = "static";
  button.cursor = "pointer";
  button.on("pointertap", (event) => {
    event.stopPropagation();
    onClick();
  });
  button.on("pointerenter", () => {
    restLayer.visible = false;
    hoverLayer.visible = true;
    onHover?.({ instanceId, moveId: move.id, tone: preview.tone });
  });
  button.on("pointerleave", () => {
    if (!isFocused) {
      restLayer.visible = true;
      hoverLayer.visible = false;
    }
    onHover?.(null);
  });
  return button;
}

export function PixiEnemyCard({ enemies, onEnemyClick, onMove, onMoveHover }: PixiEnemyCardProps) {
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
  const onMoveHoverRef = useRef(onMoveHover);
  useEffect(() => {
    onEnemyClickRef.current = onEnemyClick;
    onMoveRef.current = onMove;
    onMoveHoverRef.current = onMoveHover;
  });

  const buildEnemyCard = useCallback((data: EnemyCardData): Container => {
    const { enemy, position, tokenRadius, width, moves, isCompact = false, isNameFocused = false, focusedMoveId } = data;
    const plateGap = isCompact ? TOKEN_TO_PLATE_GAP_COMPACT : TOKEN_TO_PLATE_GAP;
    const nameHeight = isCompact ? NAME_HEIGHT_COMPACT : NAME_HEIGHT;
    const badgeHeight = isCompact ? BADGE_HEIGHT_COMPACT : BADGE_HEIGHT;
    const traitHeight = isCompact ? TRAIT_HEIGHT_COMPACT : TRAIT_HEIGHT;
    const moveHeight = isCompact ? MOVE_HEIGHT_COMPACT : MOVE_HEIGHT;
    const rowGap = isCompact ? ROW_GAP_COMPACT : ROW_GAP;
    const card = new Container();
    card.label = `enemy-card-${enemy.instanceId}`;
    card.position.set(position.x - width / 2, position.y + tokenRadius + plateGap);
    card.layout = { ...enemyCardRootLayout(rowGap), width };

    card.addChild(createNamePlate(enemy, width, nameHeight, isNameFocused, () => onEnemyClickRef.current?.(enemy.instanceId)));

    const traitTags = getEnemyTraitTags(data);
    if (traitTags.length > 0) {
      card.addChild(createTraitRow(traitTags, width, traitHeight));
    }
    const effectiveArmor = enemy.effectiveArmor;
    if (!enemy.isDefeated && effectiveArmor !== enemy.armor) {
      card.addChild(createArmorBadge(enemy.armor, effectiveArmor, width, badgeHeight));
    }
    const standing = getStanding(data);
    if (standing) card.addChild(createStandingBadge(standing, width, badgeHeight));
    for (const move of moves) {
      card.addChild(
        createMoveButton(
          enemy.instanceId,
          move,
          width,
          moveHeight,
          move.id === focusedMoveId,
          () => onMoveRef.current?.(enemy, move),
          (hovered) => onMoveHoverRef.current?.(hovered),
        ),
      );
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
      onMoveHoverRef.current?.(null);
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
