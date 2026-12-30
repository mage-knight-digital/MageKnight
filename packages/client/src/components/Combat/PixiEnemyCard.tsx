/**
 * PixiEnemyCard - what hangs under each enemy token: its name, how it stands,
 * and the moves you can make against it.
 *
 * Drawn on the canvas so a card lifted from the hand passes over it. The same
 * moves are listed in the page for keyboards and screen readers (CombatOverlay).
 */

import { memo, useCallback, useEffect, useId, useRef, useState } from "react";
import { Assets, Container, Graphics, NineSliceSprite, Sprite, Text, Texture, type TextStyleOptions } from "pixi.js";
import "@pixi/layout";
import {
  ABILITY_AMBUSH,
  ABILITY_ARCANE_IMMUNITY,
  ABILITY_ASSASSINATION,
  ABILITY_BRUTAL,
  ABILITY_CUMBERSOME,
  ABILITY_DEFEND,
  ABILITY_ELUSIVE,
  ABILITY_FORTIFIED,
  ABILITY_PARALYZE,
  ABILITY_POISON,
  ABILITY_SUMMON,
  ABILITY_SUMMON_GREEN,
  ABILITY_SWIFT,
  ABILITY_UNFORTIFIED,
  ABILITY_VAMPIRIC,
  COMBAT_PHASE_RANGED_SIEGE,
  ELEMENT_COLD_FIRE,
  ELEMENT_FIRE,
  ELEMENT_ICE,
  ELEMENT_PHYSICAL,
  RESIST_FIRE,
  RESIST_ICE,
  RESIST_PHYSICAL,
  type CombatPhase,
  type EnemyAbilityType,
} from "@mage-knight/shared";
import type { ClientCombatEnemy } from "../../rust/types";
import type { ResistanceElement } from "../../rust/generated/ResistanceElement";
import { UI_ART } from "../../assets/ui";
import { usePixiOverlay } from "../../hooks/usePixiOverlay";
import { createCachedPixiLabelSprite } from "../../utils/cachedPixiTextTexture";
import { PIXI_FONT_UI } from "../../utils/pixiFonts";
import { PIXI_Z_INDEX } from "../../utils/pixiLayers";
import { enemyCardBadgeLayout, enemyCardRootLayout } from "../../utils/pixiLayout";
import { prefersReducedMotion } from "../../utils/reducedMotion";
import { isSoftwareWebGLRenderer } from "../../utils/webglCapabilities";
import { Easing } from "../GameBoard/pixi/animations";
import {
  STATUS_LABEL_NEEDS_SIEGE,
  STATUS_LABEL_NO_RANGED_SIEGE,
  type EnemyMovePreviewTone,
  type EnemyStatusReadout,
} from "./combatMathPreview";
import type { EnemyMove } from "./enemyMoves";

export interface EnemyCardTheme {
  readonly plate: number;
  readonly plateEdge: number;
  readonly plateEdgeMuted: number;
  readonly chitPlateTint: number;
  readonly text: number;
  readonly textQuiet: number;
  readonly moveQuiet: number;
  readonly moveQuietHover: number;
  readonly moveQuietEdge: number;
  readonly fortifiedBg: number;
  readonly fortifiedEdge: number;
  readonly fortifiedText: number;
}

const ENEMY_CARD_THEME_DAY: EnemyCardTheme = {
  plate: 0x1b212e,
  plateEdge: 0x9a8150,
  plateEdgeMuted: 0x5c687c,
  chitPlateTint: 0xfaf0dc,
  text: 0xf6f1db,
  textQuiet: 0xc8d0d6,
  moveQuiet: 0x2a3346,
  moveQuietHover: 0x3b4861,
  moveQuietEdge: 0x7a88a0,
  fortifiedBg: 0x2d2821,
  fortifiedEdge: 0x9a8150,
  fortifiedText: 0xf6e6be,
};

const ENEMY_CARD_THEME_NIGHT: EnemyCardTheme = {
  plate: 0x0e1222,
  plateEdge: 0x96a4c2,
  plateEdgeMuted: 0x5a688c,
  chitPlateTint: 0xcad8f5,
  text: 0xeef1f8,
  textQuiet: 0xcfd6e6,
  moveQuiet: 0x1d2540,
  moveQuietHover: 0x2a3559,
  moveQuietEdge: 0x7b8db3,
  fortifiedBg: 0x1b1f2e,
  fortifiedEdge: 0x96a4c2,
  fortifiedText: 0xeef1f8,
};

/** Safe 9-slice insets for `combat-trait-chit-plate.webp` (256x64; TL rivet at (13, 11)). */
export const COMBAT_CHIT_NINE_SLICE_INSETS = {
  leftWidth: 18,
  rightWidth: 18,
  topHeight: 15,
  bottomHeight: 15,
} as const;

/** Render the 64px-tall chit texture at 2x resolution so 22-28px nameplates keep crisp, undistorted caps. */
export const COMBAT_CHIT_RENDER_SCALE = 0.5;

function isValidChitPlateTexture(texture: unknown): texture is Texture {
  if (!(texture instanceof Texture)) return false;
  const minW = COMBAT_CHIT_NINE_SLICE_INSETS.leftWidth + COMBAT_CHIT_NINE_SLICE_INSETS.rightWidth;
  const minH = COMBAT_CHIT_NINE_SLICE_INSETS.topHeight + COMBAT_CHIT_NINE_SLICE_INSETS.bottomHeight;
  return texture.width >= minW && texture.height >= minH;
}

function getCachedChitPlateTexture(): Texture | null {
  if (!Assets.cache.has(UI_ART.combatTraitChitPlate)) return null;
  const cached = Assets.get(UI_ART.combatTraitChitPlate);
  return isValidChitPlateTexture(cached) ? cached : null;
}

/** Synchronize Pixi combat enemy plate and trim colors with Day (antique brass) vs Night (tarnished silver). */
export function getEnemyCardTheme(isNight: boolean): EnemyCardTheme {
  return isNight ? ENEMY_CARD_THEME_NIGHT : ENEMY_CARD_THEME_DAY;
}

const COLORS = {
  TEXT: ENEMY_CARD_THEME_DAY.text,
  ARMOR_REDUCED: 0x7dd87d,
  ARMOR_INCREASED: 0xd4a574,
  MOVE: 0xefc337,
  MOVE_HOVER: 0xffd95c,
  MOVE_TEXT: 0x191f2b,
  MOVE_FOCUS: 0xfffdf0,
  PREVIEW_PASS_BG: 0x163829,
  PREVIEW_PASS_EDGE: 0x67d18c,
  PREVIEW_PASS_TEXT: 0xe6fff0,
  PREVIEW_WARN_BG: 0x4d271c,
  PREVIEW_WARN_EDGE: 0xe89c54,
  PREVIEW_WARN_TEXT: 0xfff0df,
  PREVIEW_MUTED_BG: 0x222b3d,
  PREVIEW_MUTED_EDGE: 0x8697b5,
  PREVIEW_MUTED_TEXT: 0xe8eef8,
  TAG_SIEGE_BG: 0x5a2228,
  TAG_SIEGE_EDGE: 0xd98070,
  TAG_LETHAL_BG: 0x4b1d24,
  TAG_LETHAL_EDGE: 0xe07878,
  TAG_POISON_BG: 0x1d3625,
  TAG_POISON_EDGE: 0x7bd18c,
  TAG_SWIFT_BG: 0x352b18,
  TAG_SWIFT_EDGE: 0xe5be64,
  TAG_ARCANE_BG: 0x2a233d,
  TAG_ARCANE_EDGE: 0xb79ae6,
  TAG_FIRE_BG: 0x3d221c,
  TAG_FIRE_EDGE: 0xf0a78f,
  TAG_ICE_BG: 0x1c2f3f,
  TAG_ICE_EDGE: 0x9fd2ee,
  TAG_COLD_FIRE_BG: 0x2c243a,
  TAG_COLD_FIRE_EDGE: 0xc9b2f0,
  TAG_PHYS_BG: 0x252b36,
  TAG_PHYS_EDGE: 0x8d97a8,
  TAG_TACTICAL_BG: 0x222c3d,
  TAG_TACTICAL_EDGE: 0x9ab0cf,
};

const PREVIEW_PALETTES: Record<
  EnemyMovePreviewTone,
  { readonly bg: number; readonly edge: number; readonly text: number }
> = {
  pass: { bg: COLORS.PREVIEW_PASS_BG, edge: COLORS.PREVIEW_PASS_EDGE, text: COLORS.PREVIEW_PASS_TEXT },
  warn: { bg: COLORS.PREVIEW_WARN_BG, edge: COLORS.PREVIEW_WARN_EDGE, text: COLORS.PREVIEW_WARN_TEXT },
  muted: { bg: COLORS.PREVIEW_MUTED_BG, edge: COLORS.PREVIEW_MUTED_EDGE, text: COLORS.PREVIEW_MUTED_TEXT },
};

const PLATE_CHAMFER = 4;
const CHIT_CHAMFER = 4;
const NAME_HEIGHT = 28;
const NAME_HEIGHT_COMPACT = 22;
const BADGE_HEIGHT = 22;
const BADGE_HEIGHT_COMPACT = 18;
const TRAIT_FONT_SIZE = 12;
const TRAIT_HEIGHT = 23;
const TRAIT_HEIGHT_COMPACT = 21;
const TRAIT_WELL_WIDTH = 18;
const TRAIT_WELL_WIDTH_COMPACT = 14;
const TRAIT_COMPACT_PLATE_WIDTH_THRESHOLD = 190;
const TRAIT_ICON_SIZE = 11;
const TRAIT_ICON_SIZE_COMPACT = 9;
const TRAIT_TEXT_PAD_LEFT = 5;
const TRAIT_TEXT_PAD_RIGHT = 6;
const TRAIT_TEXT_PAD_COMPACT = 4;
const TRAIT_CHAR_WIDTH_ESTIMATE = 6.1;
const TRAIT_GAP = 4;
const TRAIT_ROW_GAP = 4;
const ROW_GAP = 6;
const ROW_GAP_COMPACT = 4;
const BADGE_MIN_WIDTH = 92;
const BADGE_PADDING = 10;
const BADGE_GAP = 6;
const MOVE_HEIGHT = 32;
const MOVE_HEIGHT_COMPACT = 28;
const TOKEN_TO_PLATE_GAP = 10;
const TOKEN_TO_PLATE_GAP_COMPACT = 5;
/** Floor for Pixi 12px label horizontal compression (12 * 0.96 = 11.52px effective height). */
const MIN_TRAIT_TEXT_SCALE = 0.96;

/** Resolve War-Chit left emblem well width (14px compact on tight/5-enemy plates, 18px standard). */
export function getTraitWellWidth(isCompact: boolean, plateWidth: number): number {
  return isCompact || plateWidth < TRAIT_COMPACT_PLATE_WIDTH_THRESHOLD
    ? TRAIT_WELL_WIDTH_COMPACT
    : TRAIT_WELL_WIDTH;
}

/** Trace a crisp 8-point chamfered octagon path (Mage Knight forged iron/hex hardware silhouette). */
function traceChamferedRect(
  g: Graphics,
  x: number,
  y: number,
  w: number,
  h: number,
  chamfer: number,
): void {
  const c = Math.max(0, Math.min(chamfer, w / 2, h / 2));
  g.moveTo(x + c, y)
    .lineTo(x + w - c, y)
    .lineTo(x + w, y + c)
    .lineTo(x + w, y + h - c)
    .lineTo(x + w - c, y + h)
    .lineTo(x + c, y + h)
    .lineTo(x, y + h - c)
    .lineTo(x, y + c)
    .closePath();
}

const ENTRY_DELAY_MS = 200;
const ENTRY_DURATION_MS = 300;

export type EnemyTraitIconKind =
  | "fortified"
  | "siege"
  | "swift"
  | "brutal"
  | "poison"
  | "paralyze"
  | "assassination"
  | "arcane"
  | "fire"
  | "ice"
  | "cold_fire"
  | "physical"
  | "defend"
  | "summon"
  | "elusive"
  | "cumbersome"
  | "vampiric"
  | "ambush"
  | "unfortified";

export interface EnemyTraitTag {
  readonly label: string;
  readonly icon: EnemyTraitIconKind;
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
  /** Always-visible live effective math readout when no interactive move button displays it. */
  readonly statusReadout?: EnemyStatusReadout | null;
  /** Whether the enemy details button has keyboard focus in the page. */
  readonly isNameFocused?: boolean;
  /** The move that has keyboard focus in the page. */
  readonly focusedMoveId?: string;
}

interface PixiEnemyCardProps {
  enemies: readonly EnemyCardData[];
  isNight?: boolean;
  onEnemyClick?: (instanceId: string) => void;
  onMove?: (enemy: ClientCombatEnemy, move: EnemyMove) => void;
  onMoveHover?: (hovered: HoveredEnemyMove | null) => void;
}

function getPixiTextResolution(): number {
  const dpr = typeof window !== "undefined" ? window.devicePixelRatio ?? 1 : 1;
  return isSoftwareWebGLRenderer() ? dpr : Math.max(dpr, 2);
}

function createText(text: string, style: TextStyleOptions): Text {
  return new Text({
    text,
    style: { fontFamily: PIXI_FONT_UI, fontSize: 15, fontWeight: "600", fill: COLORS.TEXT, ...style },
    resolution: getPixiTextResolution(),
  });
}

function createPlate(width: number, height: number, fill: number, stroke?: number, strokeWidth = 1): Graphics {
  const plate = new Graphics();
  // Grounding lip + chamfered forged-iron plaque matching combat-trait-chit-plate.webp hardware.
  traceChamferedRect(plate, 0, 1, width, height, PLATE_CHAMFER);
  plate.fill({ color: 0x050810, alpha: 0.45 });
  traceChamferedRect(plate, 0, 0, width, height, PLATE_CHAMFER);
  plate.fill({ color: fill });
  // Subtle top specular bevel + bottom recess bevel
  plate.moveTo(PLATE_CHAMFER, 1).lineTo(width - PLATE_CHAMFER, 1).stroke({ color: 0xfff4d6, width: 1, alpha: 0.14 });
  plate.moveTo(PLATE_CHAMFER, height - 1).lineTo(width - PLATE_CHAMFER, height - 1).stroke({ color: 0x060910, width: 1, alpha: 0.5 });
  if (stroke !== undefined) {
    traceChamferedRect(plate, 0, 0, width, height, PLATE_CHAMFER);
    plate.stroke({ color: stroke, width: strokeWidth });
  }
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
  [RESIST_FIRE]: {
    label: "Fire Res",
    icon: "fire",
    fill: COLORS.TAG_FIRE_BG,
    stroke: COLORS.TAG_FIRE_EDGE,
    textColor: 0xf4c2b2,
  },
  [RESIST_ICE]: {
    label: "Ice Res",
    icon: "ice",
    fill: COLORS.TAG_ICE_BG,
    stroke: COLORS.TAG_ICE_EDGE,
    textColor: 0xbfe2f5,
  },
  [RESIST_PHYSICAL]: {
    label: "Phys Res",
    icon: "physical",
    fill: COLORS.TAG_PHYS_BG,
    stroke: COLORS.TAG_PHYS_EDGE,
    textColor: 0xd0d6df,
  },
};

/** Priority-ordered lethality & combat-modifier abilities shown directly on enemy plates. */
const LETHAL_PRIORITY_ABILITIES: ReadonlyArray<readonly [EnemyAbilityType, EnemyTraitTag]> = [
  [
    ABILITY_SWIFT,
    { label: "Swift", icon: "swift", fill: COLORS.TAG_SWIFT_BG, stroke: COLORS.TAG_SWIFT_EDGE, textColor: 0xfae3a2 },
  ],
  [
    ABILITY_BRUTAL,
    { label: "Brutal", icon: "brutal", fill: COLORS.TAG_LETHAL_BG, stroke: COLORS.TAG_LETHAL_EDGE, textColor: 0xffd6d6 },
  ],
  [
    ABILITY_POISON,
    { label: "Poison", icon: "poison", fill: COLORS.TAG_POISON_BG, stroke: COLORS.TAG_POISON_EDGE, textColor: 0xc8f5d2 },
  ],
  [
    ABILITY_PARALYZE,
    { label: "Paralyze", icon: "paralyze", fill: COLORS.TAG_LETHAL_BG, stroke: COLORS.TAG_LETHAL_EDGE, textColor: 0xffd6d6 },
  ],
  [
    ABILITY_ASSASSINATION,
    { label: "Assassination", icon: "assassination", fill: COLORS.TAG_LETHAL_BG, stroke: COLORS.TAG_LETHAL_EDGE, textColor: 0xffd6d6 },
  ],
  [
    ABILITY_ARCANE_IMMUNITY,
    { label: "Arcane Immune", icon: "arcane", fill: COLORS.TAG_ARCANE_BG, stroke: COLORS.TAG_ARCANE_EDGE, textColor: 0xe3d6fa },
  ],
];

const SECONDARY_TACTICAL_ABILITIES: ReadonlyArray<readonly [EnemyAbilityType, EnemyTraitTag]> = [
  [
    ABILITY_DEFEND,
    { label: "Defend", icon: "defend", fill: COLORS.TAG_TACTICAL_BG, stroke: COLORS.TAG_TACTICAL_EDGE, textColor: 0xdbe6f8 },
  ],
  [
    ABILITY_SUMMON,
    { label: "Summoner", icon: "summon", fill: COLORS.TAG_ARCANE_BG, stroke: COLORS.TAG_ARCANE_EDGE, textColor: 0xe3d6fa },
  ],
  [
    ABILITY_SUMMON_GREEN,
    { label: "Summoner", icon: "summon", fill: COLORS.TAG_POISON_BG, stroke: COLORS.TAG_POISON_EDGE, textColor: 0xc8f5d2 },
  ],
  [
    ABILITY_ELUSIVE,
    { label: "Elusive", icon: "elusive", fill: COLORS.TAG_TACTICAL_BG, stroke: COLORS.TAG_TACTICAL_EDGE, textColor: 0xdbe6f8 },
  ],
  [
    ABILITY_CUMBERSOME,
    { label: "Cumbersome", icon: "cumbersome", fill: COLORS.TAG_TACTICAL_BG, stroke: COLORS.TAG_TACTICAL_EDGE, textColor: 0xdbe6f8 },
  ],
  [
    ABILITY_VAMPIRIC,
    { label: "Vampiric", icon: "vampiric", fill: COLORS.TAG_LETHAL_BG, stroke: COLORS.TAG_LETHAL_EDGE, textColor: 0xffd6d6 },
  ],
  [
    ABILITY_AMBUSH,
    { label: "Ambush", icon: "ambush", fill: COLORS.TAG_SWIFT_BG, stroke: COLORS.TAG_SWIFT_EDGE, textColor: 0xfae3a2 },
  ],
];

/**
 * All gameplay-critical status pills rendered beneath an enemy's nameplate in priority order
 * (zero `.slice(0, 3)` truncation so lethal traits like Poison, Brutal, Swift, Paralyze,
 * Assassination, and Arcane Immune are never hidden).
 */
export function getEnemyTraitTags(
  data: Pick<
    EnemyCardData,
    "enemy" | "phase" | "isAtFortifiedSite" | "isWallFortified" | "isEligibleTarget" | "statusReadout"
  >,
  isNight = false,
): EnemyTraitTag[] {
  const {
    enemy,
    phase,
    isAtFortifiedSite = false,
    isWallFortified = false,
    isEligibleTarget,
    statusReadout,
  } = data;
  if (enemy.isDefeated) return [];
  const theme = getEnemyCardTheme(isNight);
  const tags: EnemyTraitTag[] = [];
  const seenLabels = new Set<string>();
  const pushUnique = (tag: EnemyTraitTag) => {
    if (seenLabels.has(tag.label)) return;
    seenLabels.add(tag.label);
    tags.push(tag);
  };

  const hasFortifiedAbility = enemy.abilities.includes(ABILITY_FORTIFIED);
  const hasSiteOrWallFort = isAtFortifiedSite || isWallFortified;
  const isDoubleFortified = hasFortifiedAbility && hasSiteOrWallFort;
  const isFortified = hasFortifiedAbility || hasSiteOrWallFort;
  if (isFortified) {
    pushUnique({
      label: isDoubleFortified ? "Fortified ×2" : "Fortified",
      icon: "fortified",
      fill: theme.fortifiedBg,
      stroke: theme.fortifiedEdge,
      textColor: theme.fortifiedText,
    });
  } else if (enemy.abilities.includes(ABILITY_UNFORTIFIED)) {
    pushUnique({
      label: "Unfortified",
      icon: "unfortified",
      fill: COLORS.TAG_TACTICAL_BG,
      stroke: COLORS.TAG_TACTICAL_EDGE,
      textColor: 0xdbe6f8,
    });
  }
  // In Ranged & Siege, flag living fortified enemies that Rust marks ineligible (Siege required, or blocked if double-fortified).
  // Omit the duplicate War-Chit whenever the bottom status readout plate already owns that exact message.
  const siegeTagLabel = isDoubleFortified ? STATUS_LABEL_NO_RANGED_SIEGE : STATUS_LABEL_NEEDS_SIEGE;
  if (
    phase === COMBAT_PHASE_RANGED_SIEGE &&
    isFortified &&
    isEligibleTarget === false &&
    statusReadout?.label !== siegeTagLabel
  ) {
    pushUnique({
      label: siegeTagLabel,
      icon: "siege",
      fill: COLORS.TAG_SIEGE_BG,
      stroke: COLORS.TAG_SIEGE_EDGE,
      textColor: 0xffe6df,
    });
  }

  for (const [ability, tag] of LETHAL_PRIORITY_ABILITIES) {
    if (enemy.abilities.includes(ability)) pushUnique(tag);
  }

  const resistances = enemy.effectiveResistances ?? enemy.resistances;
  for (const res of resistances) {
    const tag = RESISTANCE_TAGS[res];
    if (tag) pushUnique(tag);
  }

  if (enemy.attackElement !== ELEMENT_PHYSICAL) {
    if (enemy.attackElement === ELEMENT_FIRE) {
      pushUnique({ label: "Fire Atk", icon: "fire", fill: COLORS.TAG_FIRE_BG, stroke: COLORS.TAG_FIRE_EDGE, textColor: 0xf4c2b2 });
    } else if (enemy.attackElement === ELEMENT_ICE) {
      pushUnique({ label: "Ice Atk", icon: "ice", fill: COLORS.TAG_ICE_BG, stroke: COLORS.TAG_ICE_EDGE, textColor: 0xbfe2f5 });
    } else if (enemy.attackElement === ELEMENT_COLD_FIRE) {
      pushUnique({ label: "Cold Fire", icon: "cold_fire", fill: COLORS.TAG_COLD_FIRE_BG, stroke: COLORS.TAG_COLD_FIRE_EDGE, textColor: 0xdfd0f8 });
    }
  }

  for (const [ability, tag] of SECONDARY_TACTICAL_ABILITIES) {
    if (enemy.abilities.includes(ability)) pushUnique(tag);
  }

  return tags;
}

/** Real measured width estimate for a chamfered War-Chit (12px Spectral bold + recessed emblem well). */
export function estimateTraitPillWidth(
  label: string,
  isCompact = false,
  plateWidth = 216,
): number {
  const wellWidth = getTraitWellWidth(isCompact, plateWidth);
  const compactPad = wellWidth === TRAIT_WELL_WIDTH_COMPACT;
  const padLeft = compactPad ? TRAIT_TEXT_PAD_COMPACT : TRAIT_TEXT_PAD_LEFT;
  const padRight = compactPad ? TRAIT_TEXT_PAD_COMPACT : TRAIT_TEXT_PAD_RIGHT;
  return Math.ceil(label.length * TRAIT_CHAR_WIDTH_ESTIMATE) + wellWidth + padLeft + padRight;
}

/**
 * Group War-Chit trait badges into legible >= 12px rows without silently dropping lethal traits.
 */
export function partitionTraitRows(
  tags: readonly EnemyTraitTag[],
  maxWidth: number,
  measureWidth: (tag: EnemyTraitTag) => number = (tag) => estimateTraitPillWidth(tag.label, false, maxWidth),
): EnemyTraitTag[][] {
  if (tags.length === 0) return [];
  const budget = Math.max(120, maxWidth);
  const rows: EnemyTraitTag[][] = [];
  let current: EnemyTraitTag[] = [];
  let currentWidth = 0;

  for (const tag of tags) {
    const w = measureWidth(tag);
    const nextWidth = current.length === 0 ? w : currentWidth + TRAIT_GAP + w;
    if (current.length > 0 && nextWidth > budget) {
      rows.push(current);
      current = [tag];
      currentWidth = w;
    } else {
      current.push(tag);
      currentWidth = nextWidth;
    }
  }
  if (current.length > 0) rows.push(current);
  return rows;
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
  readonly statusReadout?: EnemyStatusReadout | null;
  readonly plateWidth?: number;
  readonly isCompact?: boolean;
  /** Optional precomputed trait tags (avoids redundant `getEnemyTraitTags` calls across layout passes). */
  readonly precomputedTraitTags?: readonly EnemyTraitTag[];
}): number {
  const compact = Boolean(data.isCompact);
  const plateWidth = data.plateWidth ?? 216;
  const gap = compact ? TOKEN_TO_PLATE_GAP_COMPACT : TOKEN_TO_PLATE_GAP;
  const nameH = compact ? NAME_HEIGHT_COMPACT : NAME_HEIGHT;
  const badgeH = compact ? BADGE_HEIGHT_COMPACT : BADGE_HEIGHT;
  const traitH = compact ? TRAIT_HEIGHT_COMPACT : TRAIT_HEIGHT;
  const moveH = compact ? MOVE_HEIGHT_COMPACT : MOVE_HEIGHT;
  const rowGap = compact ? ROW_GAP_COMPACT : ROW_GAP;
  let total = gap + nameH;
  const traitTags = data.precomputedTraitTags ?? getEnemyTraitTags(data);
  if (traitTags.length > 0) {
    const traitRowCount = Math.max(
      1,
      partitionTraitRows(traitTags, plateWidth, (tag) =>
        estimateTraitPillWidth(tag.label, compact, plateWidth),
      ).length,
    );
    total += rowGap + traitRowCount * traitH + Math.max(0, traitRowCount - 1) * TRAIT_ROW_GAP;
  }
  if (!data.enemy.isDefeated && data.enemy.effectiveArmor !== data.enemy.armor) total += rowGap + badgeH;
  if (data.enemy.isDefeated || data.isTargeted || data.enemy.isBlocked) total += rowGap + badgeH;
  if (data.statusReadout) total += rowGap + badgeH;
  for (let i = 0; i < data.moves.length; i++) total += rowGap + moveH;
  return total;
}

function drawTraitGlyphAt(
  g: Graphics,
  icon: EnemyTraitIconKind,
  color: number,
  ox: number,
  oy: number,
  size: number,
): void {
  const s = size;
  const half = s / 2;
  switch (icon) {
    case "fortified":
    case "unfortified":
      // Riveted 3-merlon stone turret battlement
      g.rect(ox + s * 0.08, oy + s * 0.36, s * 0.84, s * 0.56);
      g.rect(ox + s * 0.08, oy + s * 0.08, s * 0.22, s * 0.3);
      g.rect(ox + s * 0.39, oy + s * 0.08, s * 0.22, s * 0.3);
      g.rect(ox + s * 0.7, oy + s * 0.08, s * 0.22, s * 0.3);
      g.fill({ color });
      break;
    case "siege":
      // Aimed diamond siege reticle
      g.moveTo(ox + half, oy + 0.6)
        .lineTo(ox + s - 0.6, oy + half)
        .lineTo(ox + half, oy + s - 0.6)
        .lineTo(ox + 0.6, oy + half)
        .closePath();
      g.stroke({ color, width: 1.5 });
      g.circle(ox + half, oy + half, s * 0.18).fill({ color });
      break;
    case "swift":
      // Twin forward-swept blade chevrons
      g.moveTo(ox + s * 0.1, oy + s * 0.16).lineTo(ox + s * 0.5, oy + half).lineTo(ox + s * 0.1, oy + s * 0.84);
      g.moveTo(ox + s * 0.48, oy + s * 0.16).lineTo(ox + s * 0.88, oy + half).lineTo(ox + s * 0.48, oy + s * 0.84);
      g.stroke({ color, width: 1.65 });
      break;
    case "brutal":
    case "vampiric":
      // Bold twin-fang axe / lethal crest
      g.moveTo(ox + s * 0.14, oy + s * 0.14).lineTo(ox + s * 0.36, oy + s * 0.86).lineTo(ox + half, oy + s * 0.44);
      g.moveTo(ox + s * 0.86, oy + s * 0.14).lineTo(ox + s * 0.64, oy + s * 0.86).lineTo(ox + half, oy + s * 0.44);
      g.stroke({ color, width: 1.65 });
      g.circle(ox + half, oy + s * 0.24, s * 0.12).fill({ color });
      break;
    case "poison":
      // Glowing venom droplet
      g.moveTo(ox + half, oy + s * 0.06)
        .quadraticCurveTo(ox + s * 0.94, oy + s * 0.58, ox + half, oy + s * 0.94)
        .quadraticCurveTo(ox + s * 0.06, oy + s * 0.58, ox + half, oy + s * 0.06);
      g.fill({ color });
      break;
    case "paralyze":
      // High-voltage jagged arc bolt
      g.moveTo(ox + s * 0.62, oy + s * 0.06)
        .lineTo(ox + s * 0.16, oy + s * 0.54)
        .lineTo(ox + s * 0.48, oy + s * 0.54)
        .lineTo(ox + s * 0.36, oy + s * 0.94)
        .lineTo(ox + s * 0.84, oy + s * 0.44)
        .lineTo(ox + s * 0.52, oy + s * 0.44)
        .closePath();
      g.fill({ color });
      break;
    case "assassination":
      // Crossed curved dagger with guard
      g.moveTo(ox + s * 0.84, oy + s * 0.12)
        .lineTo(ox + s * 0.22, oy + s * 0.74)
        .lineTo(ox + s * 0.1, oy + s * 0.9)
        .lineTo(ox + s * 0.28, oy + s * 0.78)
        .lineTo(ox + s * 0.9, oy + s * 0.18);
      g.stroke({ color, width: 1.65 });
      g.moveTo(ox + s * 0.18, oy + s * 0.56).lineTo(ox + s * 0.44, oy + s * 0.82).stroke({ color, width: 1.5 });
      break;
    case "arcane":
    case "summon":
      // Hexagram rune star ring
      g.circle(ox + half, oy + half, s * 0.38).stroke({ color, width: 1.4 });
      g.circle(ox + half, oy + half, s * 0.16).fill({ color });
      break;
    case "fire":
      // Bold flame tongue
      g.moveTo(ox + half, oy + s * 0.06)
        .lineTo(ox + s * 0.86, oy + s * 0.64)
        .lineTo(ox + half, oy + s * 0.94)
        .lineTo(ox + s * 0.14, oy + s * 0.64)
        .closePath();
      g.fill({ color });
      break;
    case "ice":
      // Six-spoke glacial crystal star
      g.moveTo(ox + half, oy + s * 0.06).lineTo(ox + half, oy + s * 0.94);
      g.moveTo(ox + s * 0.1, oy + s * 0.28).lineTo(ox + s * 0.9, oy + s * 0.72);
      g.moveTo(ox + s * 0.9, oy + s * 0.28).lineTo(ox + s * 0.1, oy + s * 0.72);
      g.stroke({ color, width: 1.45 });
      break;
    case "cold_fire":
      // Dual Ember-top + Frost-bottom faceted crystal diamond
      g.moveTo(ox + half, oy + s * 0.06)
        .lineTo(ox + s * 0.92, oy + half)
        .lineTo(ox + s * 0.08, oy + half)
        .closePath();
      g.fill({ color: 0xf4a261 });
      g.moveTo(ox + s * 0.08, oy + half)
        .lineTo(ox + s * 0.92, oy + half)
        .lineTo(ox + half, oy + s * 0.94)
        .closePath();
      g.fill({ color: 0x8ad8f8 });
      break;
    case "physical":
    case "defend":
      // Riveted heater bastion shield with raised ridge
      g.moveTo(ox + s * 0.14, oy + s * 0.1)
        .lineTo(ox + s * 0.86, oy + s * 0.1)
        .lineTo(ox + s * 0.86, oy + s * 0.56)
        .lineTo(ox + half, oy + s * 0.92)
        .lineTo(ox + s * 0.14, oy + s * 0.56)
        .closePath();
      g.stroke({ color, width: 1.55 });
      g.moveTo(ox + half, oy + s * 0.2).lineTo(ox + half, oy + s * 0.78).stroke({ color, width: 1.25 });
      break;
    case "elusive":
    case "cumbersome":
    case "ambush":
      // Faceted diamond pip
      g.moveTo(ox + half, oy + s * 0.1)
        .lineTo(ox + s * 0.88, oy + half)
        .lineTo(ox + half, oy + s * 0.9)
        .lineTo(ox + s * 0.12, oy + half)
        .closePath();
      g.stroke({ color, width: 1.5 });
      break;
  }
}

function createNamePlate(
  enemy: ClientCombatEnemy,
  width: number,
  height: number,
  isFocused: boolean,
  theme: EnemyCardTheme,
  chitPlateTexture: Texture | null,
  onClick: () => void,
): Container {
  const section = new Container();
  section.label = "name-section";
  section.layout = { width, height };
  if (chitPlateTexture) {
    const chitPlate = new NineSliceSprite({
      texture: chitPlateTexture,
      ...COMBAT_CHIT_NINE_SLICE_INSETS,
      width: Math.round(width / COMBAT_CHIT_RENDER_SCALE),
      height: Math.round(height / COMBAT_CHIT_RENDER_SCALE),
    });
    chitPlate.label = "name-chit-plate";
    chitPlate.scale.set(COMBAT_CHIT_RENDER_SCALE);
    chitPlate.tint = isFocused ? COLORS.MOVE_FOCUS : theme.chitPlateTint;
    section.addChild(chitPlate);
    if (isFocused) {
      const focusRing = new Graphics();
      traceChamferedRect(focusRing, 0, 0, width, height, PLATE_CHAMFER);
      focusRing.stroke({ color: COLORS.MOVE_FOCUS, width: 2 });
      section.addChild(focusRing);
    }
  } else {
    section.addChild(
      createPlate(
        width,
        height,
        theme.plate,
        isFocused ? COLORS.MOVE_FOCUS : theme.plateEdge,
        isFocused ? 2 : 1,
      ),
    );
  }

  const name = createText(enemy.name, {
    fontSize: height <= NAME_HEIGHT_COMPACT ? 14 : 16,
    fill: theme.text,
    align: "center",
  });
  name.anchor.set(0.5);
  name.scale.set(Math.min(1, (width - BADGE_PADDING * 2) / Math.max(name.width, 1)));
  name.position.set(width / 2, height / 2);
  section.addChild(name);

  section.eventMode = "static";
  section.cursor = "pointer";
  section.on("pointertap", onClick);
  return section;
}

function createTraitRows(
  tags: readonly EnemyTraitTag[],
  maxWidth: number,
  traitHeight: number = TRAIT_HEIGHT,
  isCompact = false,
): Container {
  const wellWidth = getTraitWellWidth(isCompact, maxWidth);
  const compactWell = wellWidth === TRAIT_WELL_WIDTH_COMPACT;
  const iconSize = compactWell ? TRAIT_ICON_SIZE_COMPACT : TRAIT_ICON_SIZE;
  const padLeft = compactWell ? TRAIT_TEXT_PAD_COMPACT : TRAIT_TEXT_PAD_LEFT;
  const padRight = compactWell ? TRAIT_TEXT_PAD_COMPACT : TRAIT_TEXT_PAD_RIGHT;

  const measured = new Map<EnemyTraitTag, { label: Sprite | Text; labelWidth: number; pillWidth: number }>();
  const resolution = getPixiTextResolution();
  for (const tag of tags) {
    const cached = createCachedPixiLabelSprite({
      text: tag.label,
      fontFamily: PIXI_FONT_UI,
      fontSize: TRAIT_FONT_SIZE,
      fontWeight: "600",
      fill: tag.textColor,
      resolution,
    });
    if (cached) {
      const pillWidth = Math.ceil(cached.logicalWidth + wellWidth + padLeft + padRight);
      measured.set(tag, { label: cached.sprite, labelWidth: cached.logicalWidth, pillWidth });
    } else {
      const label = createText(tag.label, {
        fontSize: TRAIT_FONT_SIZE,
        fontWeight: "600",
        fill: tag.textColor,
      });
      const pillWidth = Math.ceil(label.width + wellWidth + padLeft + padRight);
      measured.set(tag, { label, labelWidth: label.width, pillWidth });
    }
  }

  const rows = partitionTraitRows(
    tags,
    maxWidth,
    (tag) => measured.get(tag)?.pillWidth ?? estimateTraitPillWidth(tag.label, isCompact, maxWidth),
  );
  const totalHeight = rows.length * traitHeight + Math.max(0, rows.length - 1) * TRAIT_ROW_GAP;

  const container = new Container();
  container.label = "trait-badges";
  container.layout = { ...enemyCardBadgeLayout(), width: maxWidth, height: totalHeight };

  // Merge all chamfered octagonal War-Chit bodies, emblem wells, bevels, and glyphs into
  // a single Graphics object per enemy card for 60fps batching.
  const batchGraphics = new Graphics();
  batchGraphics.context.batchMode = "batch";
  container.addChild(batchGraphics);

  rows.forEach((rowTags, rowIndex) => {
    const rowY = rowIndex * (traitHeight + TRAIT_ROW_GAP);
    const items = rowTags.map((tag) => {
      const entry = measured.get(tag)!;
      const clampedW = Math.min(maxWidth, entry.pillWidth);
      return { tag, label: entry.label, labelWidth: entry.labelWidth, pillWidth: clampedW };
    });
    const rowWidth =
      items.reduce((sum, item) => sum + item.pillWidth, 0) + TRAIT_GAP * Math.max(0, items.length - 1);
    let x = Math.max(0, (maxWidth - rowWidth) / 2);

    for (const { tag, label, labelWidth, pillWidth } of items) {
      const c = CHIT_CHAMFER;
      // 1. Grounding drop-shadow lip (+1px Y)
      traceChamferedRect(batchGraphics, x, rowY + 1, pillWidth, traitHeight, c);
      batchGraphics.fill({ color: 0x050810, alpha: 0.65 });

      // 2. Deep enamel body fill (dual diagonal Ember + Frost split for Cold Fire!)
      if (tag.icon === "cold_fire") {
        // Upper-left Ember half
        batchGraphics
          .moveTo(x + c, rowY)
          .lineTo(x + pillWidth - c, rowY)
          .lineTo(x + pillWidth, rowY + c)
          .lineTo(x, rowY + traitHeight - c)
          .lineTo(x, rowY + c)
          .closePath();
        batchGraphics.fill({ color: 0x462119 });
        // Lower-right Glacial Frost half
        batchGraphics
          .moveTo(x + pillWidth, rowY + c)
          .lineTo(x + pillWidth, rowY + traitHeight - c)
          .lineTo(x + pillWidth - c, rowY + traitHeight)
          .lineTo(x + c, rowY + traitHeight)
          .lineTo(x, rowY + traitHeight - c)
          .closePath();
        batchGraphics.fill({ color: 0x183044 });
        // Subtle diagonal frost-ember sheen
        batchGraphics
          .moveTo(x + wellWidth, rowY + traitHeight - 2)
          .lineTo(x + pillWidth - c, rowY + 2)
          .stroke({ color: 0xc9b2f0, width: 1, alpha: 0.35 });
      } else {
        traceChamferedRect(batchGraphics, x, rowY, pillWidth, traitHeight, c);
        batchGraphics.fill({ color: tag.fill });
      }

      // 3. Recessed left dark-iron emblem well + vertical metallic divider
      const wellRight = x + wellWidth;
      batchGraphics
        .moveTo(x + c, rowY)
        .lineTo(wellRight, rowY)
        .lineTo(wellRight, rowY + traitHeight)
        .lineTo(x + c, rowY + traitHeight)
        .lineTo(x, rowY + traitHeight - c)
        .lineTo(x, rowY + c)
        .closePath();
      batchGraphics.fill({ color: 0x0d121c, alpha: 0.58 });
      batchGraphics
        .moveTo(wellRight, rowY + 1)
        .lineTo(wellRight, rowY + traitHeight - 1)
        .stroke({ color: tag.stroke, width: 1, alpha: 0.38 });

      // 4. Sculpted inner top highlight + bottom shadow bevel
      batchGraphics
        .moveTo(x + c, rowY + 1)
        .lineTo(x + pillWidth - c, rowY + 1)
        .stroke({ color: 0xfff4d6, width: 1, alpha: 0.22 });
      batchGraphics
        .moveTo(x + c, rowY + traitHeight - 1)
        .lineTo(x + pillWidth - c, rowY + traitHeight - 1)
        .stroke({ color: 0x060910, width: 1, alpha: 0.55 });

      // 5. Outer 1.25px threat-tier metallic rim
      traceChamferedRect(batchGraphics, x, rowY, pillWidth, traitHeight, c);
      batchGraphics.stroke({ color: tag.stroke, width: 1.25 });

      // 6. Bold sculpted emblem centered inside the left iron well
      const glyphX = x + Math.round((wellWidth - iconSize) / 2);
      const glyphY = rowY + Math.round((traitHeight - iconSize) / 2);
      drawTraitGlyphAt(batchGraphics, tag.icon, tag.stroke, glyphX, glyphY, iconSize);

      const textX = wellRight + padLeft;
      const textBudget = Math.max(24, pillWidth - wellWidth - padLeft - padRight);
      label.anchor.set(0, 0.5);
      // Guardrail S1-6: keep >= 11.5px effective Pixi text floor (scale >= 0.96 on 12px text).
      if (labelWidth > textBudget) {
        const fitScale = Math.max(MIN_TRAIT_TEXT_SCALE, textBudget / labelWidth);
        if (label instanceof Sprite) {
          label.width = labelWidth * fitScale;
          label.height = label.height * fitScale;
        } else {
          label.scale.set(fitScale);
        }
      }
      label.position.set(textX, rowY + traitHeight / 2);
      container.addChild(label);

      x += pillWidth + TRAIT_GAP;
    }
  });

  return container;
}

/** Live effective Block / Attack progress pill shown when no interactive button carries the math. */
function createStatusReadoutBadge(
  readout: EnemyStatusReadout,
  width: number,
  height: number,
): Container {
  const palette = PREVIEW_PALETTES[readout.tone];
  const badge = new Container();
  badge.label = "math-readout-badge";
  badge.layout = { ...enemyCardBadgeLayout(), width, height };
  badge.addChild(createPlate(width, height, palette.bg, palette.edge, 1));

  if (readout.progress > 0) {
    const fillW = Math.max(4, Math.round((width - 2) * Math.min(1, readout.progress)));
    const bar = new Graphics();
    traceChamferedRect(bar, 1, 1, fillW, height - 2, Math.max(1, PLATE_CHAMFER - 1));
    bar.fill({ color: palette.edge, alpha: 0.24 });
    badge.addChild(bar);
  }

  const cachedLabel = createCachedPixiLabelSprite({
    text: readout.label,
    fontFamily: PIXI_FONT_UI,
    fontSize: 12,
    fontWeight: "700",
    fill: palette.text,
    resolution: getPixiTextResolution(),
  });
  if (cachedLabel) {
    const label = cachedLabel.sprite;
    label.anchor.set(0.5);
    const fitScale = Math.min(1, Math.max(MIN_TRAIT_TEXT_SCALE, (width - 12) / Math.max(cachedLabel.logicalWidth, 1)));
    label.width = cachedLabel.logicalWidth * fitScale;
    label.height = cachedLabel.logicalHeight * fitScale;
    label.position.set(width / 2, height / 2);
    badge.addChild(label);
  } else {
    const label = createText(readout.label, {
      fontSize: 12,
      fontWeight: "700",
      fill: palette.text,
    });
    label.anchor.set(0.5);
    label.scale.set(Math.min(1, Math.max(MIN_TRAIT_TEXT_SCALE, (width - 12) / Math.max(label.width, 1))));
    label.position.set(width / 2, height / 2);
    badge.addChild(label);
  }
  return badge;
}

/** Shows the printed armor struck out beside what it is worth now. */
function createArmorBadge(
  baseArmor: number,
  effectiveArmor: number,
  maxWidth: number,
  height: number,
  theme: EnemyCardTheme,
): Container {
  const badge = new Container();
  badge.label = "armor-badge";
  const accent = effectiveArmor < baseArmor ? COLORS.ARMOR_REDUCED : COLORS.ARMOR_INCREASED;

  const label = createText("Armor", { fontWeight: "500", fill: theme.textQuiet });
  label.label = "armor-label";
  const base = createText(String(baseArmor), { fill: theme.textQuiet });
  base.label = "armor-base";
  const effective = createText(String(effectiveArmor), { fontSize: 16, fontWeight: "700", fill: accent });
  effective.label = "armor-effective";

  const parts = [label, base, effective];
  const contentWidth = parts.reduce((total, part) => total + part.width, 0) + BADGE_GAP * (parts.length - 1);
  const { width, scale } = fitBadgeWidth(contentWidth, maxWidth);
  badge.layout = { ...enemyCardBadgeLayout(), width, height };
  badge.addChild(createPlate(width, height, theme.plate, accent));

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
  strike.stroke({ color: theme.textQuiet, width: 1.5 });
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

function createStandingBadge(
  { label, text }: EnemyStanding,
  maxWidth: number,
  height: number,
  theme: EnemyCardTheme,
): Container {
  const badge = new Container();
  badge.label = label;
  const words = createText(text, { fontSize: height <= BADGE_HEIGHT_COMPACT ? 12 : 13, fill: theme.text });
  const { width, scale } = fitBadgeWidth(words.width, maxWidth);
  badge.layout = { ...enemyCardBadgeLayout(), width, height };
  badge.addChild(createPlate(width, height, theme.plate, theme.plateEdgeMuted));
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
  theme: EnemyCardTheme,
  onClick: () => void,
  onHover?: (hovered: HoveredEnemyMove | null) => void,
): Container {
  const button = new Container();
  button.label = `move-${move.id}`;
  button.layout = { width, height };

  const preview = move.preview;
  const labelFontSize = height <= MOVE_HEIGHT_COMPACT ? 13 : 15;
  const restColor = move.isQuiet ? theme.moveQuiet : COLORS.MOVE;
  const restStroke = move.isQuiet ? theme.moveQuietEdge : undefined;

  if (!preview) {
    const rest = createPlate(width, height, isFocused ? COLORS.MOVE_FOCUS : restColor, restStroke);
    const hover = createPlate(width, height, move.isQuiet ? theme.moveQuietHover : COLORS.MOVE_HOVER, restStroke);
    hover.visible = false;
    const text = createText(move.label, {
      fontSize: labelFontSize,
      fill: move.isQuiet && !isFocused ? theme.text : COLORS.MOVE_TEXT,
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
  const showRestBadge = true;

  const restLayer = new Container();
  restLayer.addChild(createPlate(width, height, restColor, restStroke));
  if (preview.tone === "pass" || preview.tone === "warn") {
    const accentBar = new Graphics();
    accentBar.roundRect(0, 0, 4, height, 2);
    accentBar.fill({ color: previewPalette.edge });
    restLayer.addChild(accentBar);
  }

  const textColor = move.isQuiet ? theme.text : COLORS.MOVE_TEXT;
  const restText = createText(move.label, { fontSize: labelFontSize, fill: textColor });
  restText.anchor.set(0.5);

  if (showRestBadge && width >= 140) {
    const badgeLabel = createText(preview.shortBadge, {
      fontSize: 12,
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

  // Lazily construct the hover preview plate & Text texture on first hover (or immediately
  // when keyboard-focused) so combat phase transitions don't rasterize hidden preview texts.
  let hoverLayer: Container | null = null;
  const ensureHoverLayer = (): Container => {
    if (hoverLayer) return hoverLayer;
    const layer = new Container();
    layer.addChild(createPlate(width, height, previewPalette.bg, previewPalette.edge, 2));
    const previewText = createText(preview.label, {
      fontSize: height <= MOVE_HEIGHT_COMPACT ? 12 : 13,
      fontWeight: "700",
      fill: previewPalette.text,
    });
    previewText.anchor.set(0.5);
    previewText.scale.set(Math.min(1, (width - 14) / Math.max(previewText.width, 1)));
    previewText.position.set(width / 2, height / 2);
    layer.addChild(previewText);
    button.addChild(layer);
    hoverLayer = layer;
    return layer;
  };

  restLayer.visible = !isFocused;
  button.addChild(restLayer);
  if (isFocused) {
    ensureHoverLayer().visible = true;
  }

  button.eventMode = "static";
  button.cursor = "pointer";
  button.on("pointertap", (event) => {
    event.stopPropagation();
    onClick();
  });
  button.on("pointerenter", () => {
    restLayer.visible = false;
    ensureHoverLayer().visible = true;
    onHover?.({ instanceId, moveId: move.id, tone: preview.tone });
  });
  button.on("pointerleave", () => {
    if (!isFocused) {
      restLayer.visible = true;
      if (hoverLayer) hoverLayer.visible = false;
    }
    onHover?.(null);
  });
  return button;
}

interface RenderedCardEntry {
  readonly signature: string;
  readonly container: Container;
}

function computeEnemyCardSignature(
  data: EnemyCardData,
  isNight: boolean,
  hasChitPlateTexture: boolean,
): string {
  const {
    enemy,
    position,
    tokenRadius,
    width,
    isTargeted,
    isCompact = false,
    phase,
    isAtFortifiedSite = false,
    isWallFortified = false,
    isEligibleTarget,
    moves,
    statusReadout,
    isNameFocused = false,
    focusedMoveId,
  } = data;
  const movesSig = moves
    .map((m) =>
      m.preview
        ? `${m.id}:${m.label}:${m.isQuiet ? 1 : 0}:${m.preview.tone}:${m.preview.shortBadge}:${m.preview.label}`
        : `${m.id}:${m.label}:${m.isQuiet ? 1 : 0}`,
    )
    .join(";");
  const statusSig = statusReadout
    ? `${statusReadout.tone}:${statusReadout.label}:${Math.round(statusReadout.progress * 100)}`
    : "";
  return [
    isNight ? 1 : 0,
    hasChitPlateTexture ? 1 : 0,
    enemy.instanceId,
    enemy.name,
    enemy.armor,
    enemy.effectiveArmor,
    enemy.attackElement,
    enemy.abilities.join(","),
    (enemy.effectiveResistances ?? enemy.resistances).join(","),
    enemy.isDefeated ? 1 : 0,
    enemy.isBlocked ? 1 : 0,
    isTargeted ? 1 : 0,
    Math.round(position.x * 10),
    Math.round(position.y * 10),
    Math.round(tokenRadius * 10),
    Math.round(width * 10),
    isCompact ? 1 : 0,
    phase ?? "",
    isAtFortifiedSite ? 1 : 0,
    isWallFortified ? 1 : 0,
    isEligibleTarget === undefined ? "" : isEligibleTarget ? 1 : 0,
    statusSig,
    isNameFocused ? 1 : 0,
    focusedMoveId ?? "",
    movesSig,
  ].join("|");
}

export const PixiEnemyCard = memo(function PixiEnemyCard({ enemies, isNight = false, onEnemyClick, onMove, onMoveHover }: PixiEnemyCardProps) {
  const uniqueId = useId();
  const renderedCardsRef = useRef<Map<string, RenderedCardEntry>>(new Map());
  const latestCardDataRef = useRef<Map<string, EnemyCardData>>(new Map());
  const onEnemyClickRef = useRef(onEnemyClick);
  const onMoveRef = useRef(onMove);
  const onMoveHoverRef = useRef(onMoveHover);
  useEffect(() => {
    onEnemyClickRef.current = onEnemyClick;
    onMoveRef.current = onMove;
    onMoveHoverRef.current = onMoveHover;
  }, [onEnemyClick, onMove, onMoveHover]);

  const handleTeardown = useCallback(() => {
    renderedCardsRef.current.clear();
    latestCardDataRef.current.clear();
    onMoveHoverRef.current?.(null);
  }, []);

  const {
    app,
    overlayLayer,
    isReady,
    rootContainerRef,
    animManagerRef,
    isDestroyedRef,
    scheduleTimeout,
  } = usePixiOverlay({
    label: `enemy-cards-${uniqueId}`,
    zIndex: PIXI_Z_INDEX.ENEMY_CARDS,
    onTeardown: handleTeardown,
  });

  // Enemies whose plate has already faded in, so later redraws don't flicker.
  const arrivedRef = useRef<Set<string>>(new Set());
  const [chitPlateTexture, setChitPlateTexture] = useState<Texture | null>(
    getCachedChitPlateTexture,
  );

  useEffect(() => {
    if (chitPlateTexture) return;
    let isActive = true;
    Assets.load(UI_ART.combatTraitChitPlate)
      .then((loaded) => {
        if (isActive && isValidChitPlateTexture(loaded)) {
          setChitPlateTexture(loaded);
        }
      })
      .catch(() => {
        // Headless/offline fallback stays on crisp procedural createPlate.
      });
    return () => {
      isActive = false;
    };
  }, [chitPlateTexture]);

  const buildEnemyCard = useCallback((data: EnemyCardData, nightMode: boolean, chitTexture: Texture | null): Container => {
    const {
      enemy,
      position,
      tokenRadius,
      width,
      moves,
      statusReadout,
      isCompact = false,
      isNameFocused = false,
      focusedMoveId,
    } = data;
    const theme = getEnemyCardTheme(nightMode);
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

    card.addChild(
      createNamePlate(enemy, width, nameHeight, isNameFocused, theme, chitTexture, () =>
        onEnemyClickRef.current?.(enemy.instanceId),
      ),
    );

    const traitTags = getEnemyTraitTags(data, nightMode);
    if (traitTags.length > 0) {
      card.addChild(createTraitRows(traitTags, width, traitHeight, isCompact));
    }
    const effectiveArmor = enemy.effectiveArmor;
    if (!enemy.isDefeated && effectiveArmor !== enemy.armor) {
      card.addChild(createArmorBadge(enemy.armor, effectiveArmor, width, badgeHeight, theme));
    }
    const standing = getStanding(data);
    if (standing) card.addChild(createStandingBadge(standing, width, badgeHeight, theme));
    if (statusReadout) {
      card.addChild(createStatusReadoutBadge(statusReadout, width, badgeHeight));
    }
    for (const move of moves) {
      const moveId = move.id;
      card.addChild(
        createMoveButton(
          enemy.instanceId,
          move,
          width,
          moveHeight,
          moveId === focusedMoveId,
          theme,
          () => {
            // Always dispatch the latest move/enemy snapshot so reused cards never fire stale actions.
            const latest = latestCardDataRef.current.get(enemy.instanceId);
            const latestMove = latest?.moves.find((candidate) => candidate.id === moveId) ?? move;
            onMoveRef.current?.(latest?.enemy ?? enemy, latestMove);
          },
          (hovered) => onMoveHoverRef.current?.(hovered),
        ),
      );
    }
    return card;
  }, []);

  // Diff and reconcile per-enemy cards in place: unchanged enemies keep their rendered
  // Pixi Text textures, trait pills, and Yoga layout with zero re-rasterization churn.
  useEffect(() => {
    const root = rootContainerRef.current;
    const animationManager = animManagerRef.current;
    if (!isReady || !root || root.destroyed || !animationManager) return;
    const arrived = arrivedRef.current;
    const renderedCards = renderedCardsRef.current;
    const latestData = latestCardDataRef.current;

    latestData.clear();
    const activeIds = new Set<string>();
    for (const data of enemies) {
      activeIds.add(data.enemy.instanceId);
      latestData.set(data.enemy.instanceId, data);
    }

    for (const [id, entry] of renderedCards.entries()) {
      if (activeIds.has(id)) continue;
      animationManager.cancel(`card-entry-${id}`);
      if (!entry.container.destroyed) {
        entry.container.parent?.removeChild(entry.container);
        entry.container.destroy({ children: true });
      }
      renderedCards.delete(id);
    }

    let rebuiltAny = false;
    const activeChitTexture = isValidChitPlateTexture(chitPlateTexture) ? chitPlateTexture : null;
    for (const data of enemies) {
      const id = data.enemy.instanceId;
      const signature = computeEnemyCardSignature(data, isNight, activeChitTexture !== null);
      const existing = renderedCards.get(id);
      if (
        existing &&
        !existing.container.destroyed &&
        existing.container.parent === root &&
        existing.signature === signature
      ) {
        continue;
      }

      rebuiltAny = true;
      if (existing) {
        animationManager.cancel(`card-entry-${id}`);
        if (!existing.container.destroyed) {
          existing.container.parent?.removeChild(existing.container);
          existing.container.destroy({ children: true });
        }
        renderedCards.delete(id);
      }

      const card = buildEnemyCard(data, isNight, activeChitTexture);
      root.addChild(card);
      renderedCards.set(id, { signature, container: card });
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

    if (rebuiltAny) {
      onMoveHoverRef.current?.(null);
    }
  }, [
    app,
    overlayLayer,
    isReady,
    rootContainerRef,
    animManagerRef,
    isDestroyedRef,
    scheduleTimeout,
    enemies,
    isNight,
    chitPlateTexture,
    buildEnemyCard,
  ]);

  return null;
});
