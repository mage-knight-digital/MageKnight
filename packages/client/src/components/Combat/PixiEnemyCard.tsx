/**
 * PixiEnemyCard - what hangs under each enemy token: its Band 1 nameplate with
 * Folio Inspect pip, Band 2 single-row Dynamic Battlefield Status Rail (Decision A1),
 * Band 3 uniform Primary CTA / Phase Status bar, and optional Band 4 secondary actions.
 *
 * Drawn on the canvas so a card lifted from the hand passes over it. The same
 * moves are listed in the page for keyboards and screen readers (CombatOverlay).
 */

import { memo, useCallback, useEffect, useId, useRef, useState, type MutableRefObject } from "react";
import {
  Assets,
  Container,
  Graphics,
  NineSliceSprite,
  Rectangle,
  Sprite,
  Text,
  Texture,
  type TextStyleOptions,
} from "pixi.js";
import "@pixi/layout";
import {
  ABILITY_FORTIFIED,
  ABILITY_UNFORTIFIED,
  COMBAT_PHASE_ASSIGN_DAMAGE,
  COMBAT_PHASE_ATTACK,
  COMBAT_PHASE_BLOCK,
  COMBAT_PHASE_RANGED_SIEGE,
  ELEMENT_COLD_FIRE,
  ELEMENT_FIRE,
  ELEMENT_ICE,
  ENEMIES,
  RESIST_FIRE,
  RESIST_ICE,
  RESIST_PHYSICAL,
  type CombatPhase,
  type Element,
  type EnemyDefinition,
} from "@mage-knight/shared";
import type { ClientCombatEnemy } from "../../rust/types";
import type { ResistanceElement } from "../../rust/generated/ResistanceElement";
import { assetUrl } from "../../assets/assetPaths";
import { UI_ART } from "../../assets/ui";
import { usePixiOverlay } from "../../hooks/usePixiOverlay";
import { playSound } from "../../utils/audioManager";
import { createCachedPixiLabelSprite } from "../../utils/cachedPixiTextTexture";
import { getEnemyAttacks } from "../../utils/enemyAttacks";
import { PIXI_FONT_UI } from "../../utils/pixiFonts";
import { PIXI_Z_INDEX } from "../../utils/pixiLayers";
import { enemyCardBadgeLayout, enemyCardRootLayout } from "../../utils/pixiLayout";
import { prefersReducedMotion } from "../../utils/reducedMotion";
import { isSoftwareWebGLRenderer } from "../../utils/webglCapabilities";
import { Easing } from "../GameBoard/pixi/animations";
import {
  computeThreeBandPlateHeight,
  ENEMY_PLATE_BAND1_HEIGHT,
  ENEMY_PLATE_BAND1_HEIGHT_COMPACT,
  ENEMY_PLATE_BAND2_HEIGHT,
  ENEMY_PLATE_BAND2_HEIGHT_COMPACT,
  ENEMY_PLATE_BAND3_HEIGHT,
  ENEMY_PLATE_BAND3_HEIGHT_COMPACT,
  ENEMY_PLATE_BAND4_HEIGHT,
  ENEMY_PLATE_BAND4_HEIGHT_COMPACT,
  ENEMY_PLATE_GAP,
  ENEMY_PLATE_GAP_COMPACT,
  ENEMY_PLATE_ROW_GAP,
  ENEMY_PLATE_ROW_GAP_COMPACT,
} from "./combatLayout";
import {
  STATUS_LABEL_NEEDS_SIEGE,
  STATUS_LABEL_NO_RANGED_SIEGE,
  type EnemyMovePreviewTone,
  type EnemyStatusReadout,
  type TargetedGroupReadout,
} from "./combatMathPreview";
import { STARTING_ENEMY_PREFIX, type EnemyMove } from "./enemyMoves";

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
  moveQuiet: 0x252e40,
  moveQuietHover: 0x35425b,
  moveQuietEdge: 0x6b7a94,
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

/** Canonical board-game stone battlement tower icon matching enemy tokens, Folio, and CombatPhaseTrack. */
export const FORTIFIED_ICON_ASSET_URL = assetUrl("icons/fortified.png");

/** Alpha bounding box of the stone tower inside `icons/fortified.png` (256x256, centered off-axis at x=152.5). */
const FORTIFIED_ICON_TRIM_FRAME = { x: 84, y: 24, width: 138, height: 206 } as const;
const trimmedFortifiedTextureCache = new WeakMap<Texture, Texture>();

function isValidIconTexture(texture: unknown): texture is Texture {
  return (
    texture instanceof Texture &&
    !texture.destroyed &&
    Boolean(texture.source) &&
    !texture.source.destroyed &&
    texture.width > 0 &&
    texture.height > 0
  );
}

function getCachedFortifiedIconTexture(): Texture | null {
  if (!Assets.cache.has(FORTIFIED_ICON_ASSET_URL)) return null;
  const cached = Assets.get(FORTIFIED_ICON_ASSET_URL);
  return isValidIconTexture(cached) ? cached : null;
}

function getTrimmedFortifiedTexture(baseTexture: Texture): Texture {
  const existing = trimmedFortifiedTextureCache.get(baseTexture);
  if (existing && !existing.destroyed && !baseTexture.source.destroyed) {
    return existing;
  }
  const { x, y, width, height } = FORTIFIED_ICON_TRIM_FRAME;
  const canTrim =
    baseTexture.source.width >= x + width &&
    baseTexture.source.height >= y + height;
  const result = canTrim
    ? new Texture({
        source: baseTexture.source,
        frame: new Rectangle(x, y, width, height),
      })
    : baseTexture;
  trimmedFortifiedTextureCache.set(baseTexture, result);
  return result;
}

/** Synchronize Pixi combat enemy plate and trim colors with Day (antique brass) vs Night (tarnished silver). */
export function getEnemyCardTheme(isNight: boolean): EnemyCardTheme {
  return isNight ? ENEMY_CARD_THEME_NIGHT : ENEMY_CARD_THEME_DAY;
}

const COLORS = {
  TEXT: ENEMY_CARD_THEME_DAY.text,
  ARMOR_REDUCED: 0x7dd87d,
  ARMOR_INCREASED: 0xe8a864,
  MOVE: 0xefc337,
  MOVE_HOVER: 0xffd95c,
  MOVE_TEXT: 0x191f2b,
  MOVE_FOCUS: 0xfffdf0,
  INSPECT_BORDER: 0xd9b86c,
  INSPECT_PIP_ACTIVE: 0xefc337,
  INSPECT_PIP_BG: 0x3a2f14,
  CHIT_HOVER_TINT: 0xfff5db,
  PREVIEW_PASS_BG: 0x163829,
  PREVIEW_PASS_EDGE: 0x67d18c,
  PREVIEW_PASS_TEXT: 0xe6fff0,
  PREVIEW_WARN_BG: 0x4d271c,
  PREVIEW_WARN_EDGE: 0xe89c54,
  PREVIEW_WARN_TEXT: 0xfff0df,
  PREVIEW_MUTED_BG: 0x222b3d,
  PREVIEW_MUTED_EDGE: 0x6b7a94,
  PREVIEW_MUTED_TEXT: 0xe8eef8,
  // Band 2 Dynamic Modifiers
  MOD_DOUBLE_FORT_BG: 0x47241e,
  MOD_DOUBLE_FORT_EDGE: 0xe0945c,
  MOD_DOUBLE_FORT_TEXT: 0xffead6,
  MOD_DEBUFF_BG: 0x173329,
  MOD_DEBUFF_EDGE: 0x67d18c,
  MOD_DEBUFF_TEXT: 0xd8ffe6,
  MOD_ARMOR_UP_BG: 0x3a2617,
  MOD_ARMOR_UP_EDGE: 0xe8a864,
  MOD_ARMOR_UP_TEXT: 0xffecd4,
  MOD_SUMMONED_BG: 0x2a233d,
  MOD_SUMMONED_EDGE: 0xb79ae6,
  MOD_SUMMONED_TEXT: 0xe3d6fa,
  MOD_TARGETED_BG: 0x3a2f14,
  MOD_TARGETED_EDGE: 0xefc337,
  MOD_TARGETED_TEXT: 0xffeaa6,
  MOD_BLOCKED_BG: 0x192a3d,
  MOD_BLOCKED_EDGE: 0x8fc4ea,
  MOD_BLOCKED_TEXT: 0xd8efff,
  // Band 3 Phase Status & CTA Palettes
  RECESSED_IRON_BG: 0x1d2433,
  RECESSED_IRON_EDGE: 0x56637a,
  RECESSED_IRON_TEXT: 0xb4c0d4,
  DEFEATED_BG: 0x181e2b,
  DEFEATED_EDGE: 0x505b70,
  DEFEATED_TEXT: 0x9aa5b8,
  NEEDS_SIEGE_BG: 0x38231b,
  NEEDS_SIEGE_EDGE: 0xd48f50,
  NEEDS_SIEGE_TEXT: 0xffe9d2,
  BLOCKED_SEAL_BG: 0x18293c,
  BLOCKED_SEAL_EDGE: 0x7bb6e0,
  BLOCKED_SEAL_TEXT: 0xdff2ff,
  QUEUED_DMG_BG: 0x4a1d22,
  QUEUED_DMG_EDGE: 0xd96c64,
  QUEUED_DMG_TEXT: 0xffe8e4,
  DAMAGE_CTA_EDGE: 0xc84c48,
  DAMAGE_CTA_HOVER_EDGE: 0xe06d58,
  TARGET_PLATE_BG: 0x26241d,
  TARGET_PLATE_EDGE: 0xd4a946,
  TARGET_PLATE_TEXT: 0xf6e6be,
  TARGET_LETHAL_BG: 0x173a2b,
  TARGET_LETHAL_TEXT: 0xf6fff8,
  // Elemental Left Accent Bars (Block Demand)
  ELEM_FIRE: 0xe87846,
  ELEM_ICE: 0x6ac2ee,
  ELEM_PHYSICAL: 0x8e9db5,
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
const TRAIT_FONT_SIZE = 12;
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
const BADGE_MIN_WIDTH = 92;
const BADGE_PADDING = 10;
const OVERFLOW_PIP_WIDTH = 28;
const MAX_VISIBLE_BAND2_CHITS = 2;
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

import {
  computeEnemyArrivalStaggerMs,
  ENEMY_CARD_ARRIVAL_DELAY_BASE_MS,
  ENEMY_CARD_ARRIVAL_DURATION_MS,
  ENEMY_CARD_ARRIVAL_LIFT_PX,
} from "./combatTransitions";

const ENTRY_DELAY_MS = ENEMY_CARD_ARRIVAL_DELAY_BASE_MS;
const ENTRY_DURATION_MS = ENEMY_CARD_ARRIVAL_DURATION_MS;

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

export interface ArmorModifierDetail {
  readonly base: number;
  readonly effective: number;
  readonly isReduced: boolean;
}

export interface EnemyTraitTag {
  readonly label: string;
  readonly icon: EnemyTraitIconKind;
  readonly fill: number;
  readonly stroke: number;
  readonly textColor: number;
  readonly armorMod?: ArmorModifierDetail;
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
  /** Cohesive pooled target group tally rendered in Band 3 when this enemy is selected as a target. */
  readonly targetedGroupReadout?: TargetedGroupReadout | null;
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
  /** Fired when pointer enters/leaves Band 1 Nameplate for bidirectional Token <-> Nameplate hover. */
  onEnemyHover?: (instanceId: string | null) => void;
  /** Optional controlled hovered enemy id (for prop-driven tests / keyboard focus sync). */
  hoveredEnemyId?: string | null;
  /** Optional imperative hover channel to update Band 1 Nameplate inspect glow with zero React re-renders. */
  hoveredCardBridgeRef?: MutableRefObject<((instanceId: string | null) => void) | null>;
  /** Stable key for the current combat encounter so mid-combat rebuilds never replay card arrivals. */
  combatSessionKey?: string;
  /** Skip arrival animation when entering via Undo, replay scrub, or mid-progress reload. */
  skipEntryAnimation?: boolean;
  /** Delay before action plates rise (sequenced after enemy tokens slam down). */
  arrivalBaseDelayMs?: number;
  /** Incremented by PlaytestTab's Replay Entry action to re-run the arrival sequence on demand. */
  entryReplaySeq?: number;
}

interface NamePlateHoverRecord {
  readonly hoverBorder: Graphics;
  readonly pipRest: Container;
  readonly pipHover: Container;
  readonly chitPlate?: NineSliceSprite;
  readonly restTint: number;
  readonly isFocused: boolean;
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

function createPlate(
  width: number,
  height: number,
  fill: number,
  stroke?: number,
  strokeWidth = 1,
  topBevelAlpha = 0.14,
): Graphics {
  const plate = new Graphics();
  traceChamferedRect(plate, 0, 1, width, height, PLATE_CHAMFER);
  plate.fill({ color: 0x050810, alpha: 0.45 });
  traceChamferedRect(plate, 0, 0, width, height, PLATE_CHAMFER);
  plate.fill({ color: fill });
  plate
    .moveTo(PLATE_CHAMFER, 1)
    .lineTo(width - PLATE_CHAMFER, 1)
    .stroke({ color: 0xfff4d6, width: 1, alpha: topBevelAlpha });
  plate
    .moveTo(PLATE_CHAMFER, height - 1)
    .lineTo(width - PLATE_CHAMFER, height - 1)
    .stroke({ color: 0x060910, width: 1, alpha: 0.5 });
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

const STRIPPED_RESISTANCE_LABELS: Record<ResistanceElement, { readonly label: string; readonly icon: EnemyTraitIconKind }> = {
  [RESIST_PHYSICAL]: { label: "No Phys Res", icon: "physical" },
  [RESIST_FIRE]: { label: "No Fire Res", icon: "fire" },
  [RESIST_ICE]: { label: "No Ice Res", icon: "ice" },
};

/**
 * Decision A1 — Dynamic Battlefield Modifiers ONLY for Band 2.
 *
 * Strips all printed-token innate traits (elemental attack tags, unmodified innate
 * resistances, unmodified innate abilities including innate-only Fortified/Unfortified)
 * and NEVER emits "No Ranged/Siege" or "Needs Siege" (owned exclusively by Band 3).
 */
export function getEnemyTraitTags(
  data: {
    readonly enemy: ClientCombatEnemy;
    readonly phase?: CombatPhase;
    readonly isAtFortifiedSite?: boolean;
    readonly isWallFortified?: boolean;
    readonly isTargeted?: boolean;
    readonly isEligibleTarget?: boolean;
    readonly statusReadout?: EnemyStatusReadout | null;
  },
  isNight = false,
): EnemyTraitTag[] {
  const {
    enemy,
    phase,
    isAtFortifiedSite = false,
    isWallFortified = false,
    isTargeted = false,
  } = data;
  if (enemy.isDefeated) return [];

  const theme = getEnemyCardTheme(isNight);
  const definition = (ENEMIES as Partial<Record<string, EnemyDefinition>>)[enemy.enemyId];
  const tags: EnemyTraitTag[] = [];
  const seenLabels = new Set<string>();
  const pushUnique = (tag: EnemyTraitTag) => {
    if (seenLabels.has(tag.label)) return;
    seenLabels.add(tag.label);
    tags.push(tag);
  };

  // Fortification modifiers only affect Ranged & Siege; omit them in Block, Assign Damage, and Attack.
  if (phase === COMBAT_PHASE_RANGED_SIEGE) {
    const hasFortifiedAbility = enemy.abilities.includes(ABILITY_FORTIFIED);
    const hasUnfortifiedAbility = enemy.abilities.includes(ABILITY_UNFORTIFIED);
    const hasSiteOrWallFort = isAtFortifiedSite || isWallFortified;

    // 1. Double Fortified (site/wall + innate Fortified)
    if (hasSiteOrWallFort && hasFortifiedAbility) {
      pushUnique({
        label: "Fortified ×2",
        icon: "fortified",
        fill: COLORS.MOD_DOUBLE_FORT_BG,
        stroke: COLORS.MOD_DOUBLE_FORT_EDGE,
        textColor: COLORS.MOD_DOUBLE_FORT_TEXT,
      });
    } else if (hasSiteOrWallFort && !hasFortifiedAbility && !hasUnfortifiedAbility) {
      // 2. Non-printed Site / Wall Fortification
      pushUnique({
        label: isAtFortifiedSite ? "Site Fortified" : "Wall Fortified",
        icon: "fortified",
        fill: theme.fortifiedBg,
        stroke: theme.fortifiedEdge,
        textColor: theme.fortifiedText,
      });
    }

    // 3. Fortification Stripped (e.g. Expose / dynamically unfortified)
    const hadInnateFortified = Boolean(definition?.abilities.includes(ABILITY_FORTIFIED));
    const hadInnateUnfortified = Boolean(definition?.abilities.includes(ABILITY_UNFORTIFIED));
    const fortificationStripped =
      (hadInnateFortified && !hasFortifiedAbility) ||
      (Boolean(definition) && !hadInnateUnfortified && hasUnfortifiedAbility);
    if (fortificationStripped) {
      pushUnique({
        label: "Unfortified",
        icon: "unfortified",
        fill: COLORS.MOD_DEBUFF_BG,
        stroke: COLORS.MOD_DEBUFF_EDGE,
        textColor: COLORS.MOD_DEBUFF_TEXT,
      });
    }
  }

  // 4. Modified Armor (reduced or increased by combat modifiers / Defend / City / Elusive / Vampiric)
  if (enemy.effectiveArmor !== enemy.armor) {
    const isReduced = enemy.effectiveArmor < enemy.armor;
    pushUnique({
      label: `Armor ${enemy.armor} → ${enemy.effectiveArmor}`,
      icon: "defend",
      fill: isReduced ? COLORS.MOD_DEBUFF_BG : COLORS.MOD_ARMOR_UP_BG,
      stroke: isReduced ? COLORS.ARMOR_REDUCED : COLORS.ARMOR_INCREASED,
      textColor: isReduced ? COLORS.MOD_DEBUFF_TEXT : COLORS.MOD_ARMOR_UP_TEXT,
      armorMod: {
        base: enemy.armor,
        effective: enemy.effectiveArmor,
        isReduced,
      },
    });
  }

  // 5. Stripped Resistance(s) (e.g. Expose / Know Your Prey)
  const activeResistances = new Set(enemy.effectiveResistances ?? enemy.resistances);
  const strippedResistances = enemy.resistances.filter((r) => !activeResistances.has(r));
  if (strippedResistances.length === 1) {
    const meta = STRIPPED_RESISTANCE_LABELS[strippedResistances[0]!];
    if (meta) {
      pushUnique({
        label: meta.label,
        icon: meta.icon,
        fill: COLORS.MOD_DEBUFF_BG,
        stroke: COLORS.MOD_DEBUFF_EDGE,
        textColor: COLORS.MOD_DEBUFF_TEXT,
      });
    }
  } else if (strippedResistances.length >= 2) {
    pushUnique({
      label: "Res Removed",
      icon: "physical",
      fill: COLORS.MOD_DEBUFF_BG,
      stroke: COLORS.MOD_DEBUFF_EDGE,
      textColor: COLORS.MOD_DEBUFF_TEXT,
    });
  }

  // 6. Reduced / Skipped Attack (e.g. Cumbersome, Chill, Attack reduction)
  if (definition && enemy.attack < definition.attack) {
    pushUnique({
      label: `Atk ${definition.attack}→${enemy.attack}`,
      icon: "brutal",
      fill: COLORS.MOD_DEBUFF_BG,
      stroke: COLORS.MOD_DEBUFF_EDGE,
      textColor: COLORS.MOD_DEBUFF_TEXT,
    });
  }

  // 7. Summoned Enemy
  if (
    !enemy.instanceId.startsWith(STARTING_ENEMY_PREFIX) &&
    !enemy.isVolkare &&
    !enemy.isFactionLeader
  ) {
    pushUnique({
      label: "Summoned",
      icon: "summon",
      fill: COLORS.MOD_SUMMONED_BG,
      stroke: COLORS.MOD_SUMMONED_EDGE,
      textColor: COLORS.MOD_SUMMONED_TEXT,
    });
  }

  // 8. Targeted (Attack / Ranged & Siege selection)
  if (isTargeted) {
    pushUnique({
      label: "Targeted",
      icon: "siege",
      fill: COLORS.MOD_TARGETED_BG,
      stroke: COLORS.MOD_TARGETED_EDGE,
      textColor: COLORS.MOD_TARGETED_TEXT,
    });
  }

  // 9. Blocked (Attack phase only — during Block & Assign Damage, Band 3 owns the ✓ Blocked seal)
  if (enemy.isBlocked && phase === COMBAT_PHASE_ATTACK) {
    pushUnique({
      label: "Blocked",
      icon: "defend",
      fill: COLORS.MOD_BLOCKED_BG,
      stroke: COLORS.MOD_BLOCKED_EDGE,
      textColor: COLORS.MOD_BLOCKED_TEXT,
    });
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
 * Partition War-Chit badges into rows (utility retained for layout tests; Band 2 strictly caps to 1 row).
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

/** Split moves into the Band 3 primary move (if any) and rare Band 4 secondary actions (Cumbersome, Atk 2, Fear). */
export function splitEnemyCardMoves(data: {
  readonly enemy: ClientCombatEnemy;
  readonly moves: readonly EnemyMove[];
  readonly phase?: CombatPhase;
}): { readonly primaryMove: EnemyMove | null; readonly secondaryMoves: readonly EnemyMove[] } {
  const { enemy, moves, phase } = data;
  if (enemy.isDefeated) return { primaryMove: null, secondaryMoves: [] };
  if (moves.length === 0) return { primaryMove: null, secondaryMoves: [] };

  if (phase === COMBAT_PHASE_BLOCK) {
    if (enemy.isBlocked) return { primaryMove: null, secondaryMoves: [] };
    const blockMove = moves.find((m) => m.id.startsWith("block-")) ?? null;
    if (!blockMove) {
      // Not yet blockable: Band 3 renders Elemental Block Demand bar, Cumbersome/Fear sit in Band 4.
      return { primaryMove: null, secondaryMoves: moves };
    }
    return {
      primaryMove: blockMove,
      secondaryMoves: moves.filter((m) => m !== blockMove),
    };
  }

  if (phase === COMBAT_PHASE_ASSIGN_DAMAGE) {
    if (enemy.isBlocked) return { primaryMove: null, secondaryMoves: [] };
    const damageMove = moves.find((m) => m.id === "damage") ?? null;
    if (!damageMove) {
      return { primaryMove: null, secondaryMoves: moves };
    }
    return {
      primaryMove: damageMove,
      secondaryMoves: moves.filter((m) => m !== damageMove),
    };
  }

  const targetMove = moves.find((m) => m.id === "target") ?? moves[0] ?? null;
  if (!targetMove) return { primaryMove: null, secondaryMoves: [] };
  return {
    primaryMove: targetMove,
    secondaryMoves: moves.filter((m) => m !== targetMove),
  };
}

/**
 * Deterministic height of an enemy card plate stack below its token rim, used by
 * combatLayout vertical budgeting. Matches the locked 3-Band skeleton (108px std / 84px compact
 * including token-to-plate gap, or 98px std / 78px compact inner stack) + rare Band 4 secondary moves.
 */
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
  /** Optional precomputed trait tags (ignored for height since Band 2 is strictly fixed 1-row). */
  readonly precomputedTraitTags?: readonly EnemyTraitTag[];
}): number {
  const { secondaryMoves } = splitEnemyCardMoves(data);
  return computeThreeBandPlateHeight(Boolean(data.isCompact), secondaryMoves.length);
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
      g.rect(ox + s * 0.08, oy + s * 0.36, s * 0.84, s * 0.56);
      g.rect(ox + s * 0.08, oy + s * 0.08, s * 0.22, s * 0.3);
      g.rect(ox + s * 0.39, oy + s * 0.08, s * 0.22, s * 0.3);
      g.rect(ox + s * 0.7, oy + s * 0.08, s * 0.22, s * 0.3);
      g.fill({ color });
      break;
    case "siege":
      g.moveTo(ox + half, oy + 0.6)
        .lineTo(ox + s - 0.6, oy + half)
        .lineTo(ox + half, oy + s - 0.6)
        .lineTo(ox + 0.6, oy + half)
        .closePath();
      g.stroke({ color, width: 1.5 });
      g.circle(ox + half, oy + half, s * 0.18).fill({ color });
      break;
    case "swift":
      g.moveTo(ox + s * 0.1, oy + s * 0.16).lineTo(ox + s * 0.5, oy + half).lineTo(ox + s * 0.1, oy + s * 0.84);
      g.moveTo(ox + s * 0.48, oy + s * 0.16).lineTo(ox + s * 0.88, oy + half).lineTo(ox + s * 0.48, oy + s * 0.84);
      g.stroke({ color, width: 1.65 });
      break;
    case "brutal":
    case "vampiric":
      g.moveTo(ox + s * 0.14, oy + s * 0.14).lineTo(ox + s * 0.36, oy + s * 0.86).lineTo(ox + half, oy + s * 0.44);
      g.moveTo(ox + s * 0.86, oy + s * 0.14).lineTo(ox + s * 0.64, oy + s * 0.86).lineTo(ox + half, oy + s * 0.44);
      g.stroke({ color, width: 1.65 });
      g.circle(ox + half, oy + s * 0.24, s * 0.12).fill({ color });
      break;
    case "poison":
      g.moveTo(ox + half, oy + s * 0.06)
        .quadraticCurveTo(ox + s * 0.94, oy + s * 0.58, ox + half, oy + s * 0.94)
        .quadraticCurveTo(ox + s * 0.06, oy + s * 0.58, ox + half, oy + s * 0.06);
      g.fill({ color });
      break;
    case "paralyze":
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
      g.circle(ox + half, oy + half, s * 0.38).stroke({ color, width: 1.4 });
      g.circle(ox + half, oy + half, s * 0.16).fill({ color });
      break;
    case "fire":
      g.moveTo(ox + half, oy + s * 0.06)
        .lineTo(ox + s * 0.86, oy + s * 0.64)
        .lineTo(ox + half, oy + s * 0.94)
        .lineTo(ox + s * 0.14, oy + s * 0.64)
        .closePath();
      g.fill({ color });
      break;
    case "ice":
      g.moveTo(ox + half, oy + s * 0.06).lineTo(ox + half, oy + s * 0.94);
      g.moveTo(ox + s * 0.1, oy + s * 0.28).lineTo(ox + s * 0.9, oy + s * 0.72);
      g.moveTo(ox + s * 0.9, oy + s * 0.28).lineTo(ox + s * 0.1, oy + s * 0.72);
      g.stroke({ color, width: 1.45 });
      break;
    case "cold_fire":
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
      g.moveTo(ox + half, oy + s * 0.1)
        .lineTo(ox + s * 0.88, oy + half)
        .lineTo(ox + half, oy + s * 0.9)
        .lineTo(ox + s * 0.12, oy + half)
        .closePath();
      g.stroke({ color, width: 1.5 });
      break;
  }
}

/** Build the crisp 14px (12px compact) right-aligned `ⓘ` Folio Inspect pip for Band 1. */
function createFolioInspectPip(
  radius: number,
  strokeColor: number,
  glyphColor: number,
  fillColor: number | null,
  alpha: number,
): Container {
  const pip = new Container();
  const g = new Graphics();
  if (fillColor !== null) {
    g.circle(0, 0, radius).fill({ color: fillColor });
  }
  g.circle(0, 0, radius).stroke({ color: strokeColor, width: 1.25 });
  // Crisp vector "i" dot + stem
  g.circle(0, -radius * 0.36, Math.max(1, radius * 0.17)).fill({ color: glyphColor });
  g.roundRect(-radius * 0.14, -radius * 0.04, radius * 0.28, radius * 0.62, 0.5).fill({ color: glyphColor });
  pip.addChild(g);
  pip.alpha = alpha;
  return pip;
}

/** Band 1: Nameplate with right-aligned `ⓘ` Folio Inspect pip and bidirectional hover bridge. */
function createNamePlate(
  enemy: ClientCombatEnemy,
  width: number,
  height: number,
  isFocused: boolean,
  theme: EnemyCardTheme,
  chitPlateTexture: Texture | null,
  onClick: () => void,
  onHoverChange: (isHovered: boolean) => void,
): { readonly section: Container; readonly hoverRecord: NamePlateHoverRecord } {
  const section = new Container();
  section.label = "name-section";
  section.layout = { width, height };

  let chitPlate: NineSliceSprite | undefined;
  const restTint = isFocused ? COLORS.MOVE_FOCUS : theme.chitPlateTint;
  if (chitPlateTexture) {
    chitPlate = new NineSliceSprite({
      texture: chitPlateTexture,
      ...COMBAT_CHIT_NINE_SLICE_INSETS,
      width: Math.round(width / COMBAT_CHIT_RENDER_SCALE),
      height: Math.round(height / COMBAT_CHIT_RENDER_SCALE),
    });
    chitPlate.label = "name-chit-plate";
    chitPlate.scale.set(COMBAT_CHIT_RENDER_SCALE);
    chitPlate.tint = restTint;
    section.addChild(chitPlate);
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

  const hoverBorder = new Graphics();
  hoverBorder.label = "name-hover-border";
  traceChamferedRect(hoverBorder, 0, 0, width, height, PLATE_CHAMFER);
  hoverBorder.stroke({ color: COLORS.INSPECT_BORDER, width: 1.5 });
  hoverBorder.visible = false;
  section.addChild(hoverBorder);

  if (isFocused) {
    const focusRing = new Graphics();
    focusRing.label = "name-focus-border";
    traceChamferedRect(focusRing, 0, 0, width, height, PLATE_CHAMFER);
    focusRing.stroke({ color: COLORS.MOVE_FOCUS, width: 2 });
    section.addChild(focusRing);
  }

  const isCompact = height <= ENEMY_PLATE_BAND1_HEIGHT_COMPACT;
  const pipRadius = isCompact ? 5.5 : 6.5;
  const pipX = width - (isCompact ? 11 : 13);
  const pipReserve = isCompact ? 20 : 24;

  const name = createText(enemy.name, {
    fontSize: isCompact ? 13 : 15,
    fill: theme.text,
    align: "center",
  });
  name.anchor.set(0.5);
  const availableTextW = Math.max(40, width - pipReserve - 10);
  const nameScale = Math.min(1, availableTextW / Math.max(name.width, 1));
  name.scale.set(nameScale);
  const renderedNameW = name.width;
  // Optically center short names under the circular token; nudge long names clear of the `ⓘ` pip.
  const centerX =
    renderedNameW <= width - pipReserve * 2
      ? width / 2
      : 8 + (width - pipReserve - 8) / 2;
  name.position.set(centerX, height / 2);
  section.addChild(name);

  const pipContainer = new Container();
  pipContainer.label = "folio-inspect-pip";
  pipContainer.position.set(pipX, height / 2);
  const pipRest = createFolioInspectPip(pipRadius, theme.plateEdge, theme.text, null, 0.55);
  pipRest.label = "folio-inspect-pip-rest";
  const pipHover = createFolioInspectPip(
    pipRadius,
    COLORS.INSPECT_PIP_ACTIVE,
    COLORS.INSPECT_PIP_ACTIVE,
    COLORS.INSPECT_PIP_BG,
    1.0,
  );
  pipHover.label = "folio-inspect-pip-hover";
  pipRest.visible = !isFocused;
  pipHover.visible = isFocused;
  pipContainer.addChild(pipRest, pipHover);
  section.addChild(pipContainer);

  section.eventMode = "static";
  section.cursor = "pointer";
  section.hitArea = new Rectangle(0, 0, width, height);
  section.on("pointertap", onClick);
  section.on("pointerenter", () => onHoverChange(true));
  section.on("pointerleave", () => onHoverChange(false));

  return {
    section,
    hoverRecord: {
      hoverBorder,
      pipRest,
      pipHover,
      chitPlate,
      restTint,
      isFocused,
    },
  };
}

/** Build the compact inline struck-through `Armor base → eff` War-Chit body inside Band 2. */
function buildArmorModifierChit(
  armorMod: ArmorModifierDetail,
  height: number,
  wellWidth: number,
  padLeft: number,
  padRight: number,
  theme: EnemyCardTheme,
): { readonly content: Container; readonly pillWidth: number } {
  const fontSize = height <= ENEMY_PLATE_BAND2_HEIGHT_COMPACT ? 12 : 12;
  const accent = armorMod.isReduced ? COLORS.ARMOR_REDUCED : COLORS.ARMOR_INCREASED;
  const content = new Container();
  content.label = "armor-badge";

  const lbl = createText("Armor", { fontSize, fontWeight: "600", fill: theme.textQuiet });
  lbl.label = "armor-label";
  const base = createText(String(armorMod.base), { fontSize, fontWeight: "600", fill: theme.textQuiet });
  base.label = "armor-base";
  const arrow = createText("→", { fontSize, fontWeight: "600", fill: theme.textQuiet });
  const eff = createText(String(armorMod.effective), { fontSize, fontWeight: "700", fill: accent });
  eff.label = "armor-effective";

  const gap = 3;
  let cx = 0;
  for (const part of [lbl, base, arrow, eff]) {
    part.anchor.set(0, 0.5);
    part.position.set(cx, height / 2);
    content.addChild(part);
    cx += part.width + gap;
  }
  const textWidth = Math.max(1, cx - gap);

  const strike = new Graphics();
  strike.label = "armor-strike";
  strike.moveTo(base.x - 1, height / 2);
  strike.lineTo(base.x + base.width + 1, height / 2);
  strike.stroke({ color: theme.textQuiet, width: 1.4 });
  content.addChildAt(strike, content.getChildIndex(eff));

  const pillWidth = Math.ceil(textWidth + wellWidth + padLeft + padRight);
  return { content, pillWidth };
}

/**
 * Band 2: Dynamic Battlefield Status Rail (24px std / 20px compact — ALWAYS RESERVED, STRICTLY 1 ROW).
 *
 * Renders at most 2 dynamic chits + compact `+N` overflow pip if 3+ stack.
 * When 0 dynamic modifiers apply, draws a whisper-quiet centered antique-brass hairline + diamond pip.
 */
function createDynamicStatusBand(
  tags: readonly EnemyTraitTag[],
  maxWidth: number,
  height: number,
  isCompact: boolean,
  theme: EnemyCardTheme,
  fortifiedIconTexture: Texture | null = null,
): Container {
  const container = new Container();
  container.label = "trait-badges";
  container.layout = { ...enemyCardBadgeLayout(), width: maxWidth, height };

  if (tags.length === 0) {
    const divider = new Graphics();
    divider.label = "band2-empty-divider";
    const lineW = Math.round(maxWidth * 0.42);
    const centerX = maxWidth / 2;
    const centerY = height / 2;
    divider
      .moveTo(centerX - lineW / 2, centerY)
      .lineTo(centerX + lineW / 2, centerY)
      .stroke({ color: theme.plateEdgeMuted, width: 1, alpha: 0.28 });
    const d = 2.5;
    divider
      .moveTo(centerX, centerY - d)
      .lineTo(centerX + d, centerY)
      .lineTo(centerX, centerY + d)
      .lineTo(centerX - d, centerY)
      .closePath();
    divider.fill({ color: theme.plateEdge, alpha: 0.42 });
    container.addChild(divider);
    return container;
  }

  const wellWidth = getTraitWellWidth(isCompact, maxWidth);
  const compactWell = wellWidth === TRAIT_WELL_WIDTH_COMPACT;
  const iconSize = compactWell ? TRAIT_ICON_SIZE_COMPACT : TRAIT_ICON_SIZE;
  const padLeft = compactWell ? TRAIT_TEXT_PAD_COMPACT : TRAIT_TEXT_PAD_LEFT;
  const padRight = compactWell ? TRAIT_TEXT_PAD_COMPACT : TRAIT_TEXT_PAD_RIGHT;
  const resolution = getPixiTextResolution();

  interface MeasuredChit {
    readonly tag: EnemyTraitTag;
    readonly labelNode: Sprite | Text | Container;
    readonly labelWidth: number;
    readonly pillWidth: number;
    readonly isArmorMod: boolean;
  }

  const measureWithWell = (tag: EnemyTraitTag, useCompactWell: boolean): MeasuredChit => {
    const ww = useCompactWell ? TRAIT_WELL_WIDTH_COMPACT : TRAIT_WELL_WIDTH;
    const pl = useCompactWell ? TRAIT_TEXT_PAD_COMPACT : TRAIT_TEXT_PAD_LEFT;
    const pr = useCompactWell ? TRAIT_TEXT_PAD_COMPACT : TRAIT_TEXT_PAD_RIGHT;
    if (tag.armorMod) {
      const { content, pillWidth } = buildArmorModifierChit(tag.armorMod, height, ww, pl, pr, theme);
      return {
        tag,
        labelNode: content,
        labelWidth: pillWidth - ww - pl - pr,
        pillWidth,
        isArmorMod: true,
      };
    }
    const cached = createCachedPixiLabelSprite({
      text: tag.label,
      fontFamily: PIXI_FONT_UI,
      fontSize: TRAIT_FONT_SIZE,
      fontWeight: "600",
      fill: tag.textColor,
      resolution,
    });
    if (cached) {
      const pillWidth = Math.ceil(cached.logicalWidth + ww + pl + pr);
      return {
        tag,
        labelNode: cached.sprite,
        labelWidth: cached.logicalWidth,
        pillWidth,
        isArmorMod: false,
      };
    }
    const label = createText(tag.label, {
      fontSize: TRAIT_FONT_SIZE,
      fontWeight: "600",
      fill: tag.textColor,
    });
    const pillWidth = Math.ceil(label.width + ww + pl + pr);
    return {
      tag,
      labelNode: label,
      labelWidth: label.width,
      pillWidth,
      isArmorMod: false,
    };
  };

  let activeCompactWell = compactWell;
  let activeWellWidth = wellWidth;
  let activeIconSize = iconSize;
  let activePadLeft = padLeft;
  let activePadRight = padRight;

  // Select up to 2 chits that fit strictly on 1 row; try compact wells before overflowing into `+N`.
  let visibleItems: MeasuredChit[] = tags
    .slice(0, MAX_VISIBLE_BAND2_CHITS)
    .map((tag) => measureWithWell(tag, activeCompactWell));
  let overflowCount = Math.max(0, tags.length - visibleItems.length);

  const computeRowWidth = (items: readonly MeasuredChit[], overflow: number): number => {
    const chitsW = items.reduce((sum, item) => sum + item.pillWidth, 0);
    const gapsW = TRAIT_GAP * Math.max(0, items.length - 1);
    const pipW = overflow > 0 ? TRAIT_GAP + OVERFLOW_PIP_WIDTH : 0;
    return chitsW + gapsW + pipW;
  };

  if (
    visibleItems.length === 2 &&
    !activeCompactWell &&
    computeRowWidth(visibleItems, overflowCount) > maxWidth
  ) {
    const savedDelta =
      (TRAIT_WELL_WIDTH - TRAIT_WELL_WIDTH_COMPACT) +
      (TRAIT_TEXT_PAD_LEFT - TRAIT_TEXT_PAD_COMPACT) +
      (TRAIT_TEXT_PAD_RIGHT - TRAIT_TEXT_PAD_COMPACT);
    activeCompactWell = true;
    activeWellWidth = TRAIT_WELL_WIDTH_COMPACT;
    activeIconSize = TRAIT_ICON_SIZE_COMPACT;
    activePadLeft = TRAIT_TEXT_PAD_COMPACT;
    activePadRight = TRAIT_TEXT_PAD_COMPACT;
    visibleItems = visibleItems.map((item) => ({
      ...item,
      pillWidth: Math.max(36, item.pillWidth - savedDelta),
    }));
  }

  if (visibleItems.length === 2 && computeRowWidth(visibleItems, overflowCount) > maxWidth) {
    const dropped = visibleItems[1]!;
    if (!(dropped.labelNode instanceof Sprite) && !dropped.labelNode.destroyed) {
      dropped.labelNode.destroy({ children: true });
    }
    visibleItems = [visibleItems[0]!];
    overflowCount = tags.length - 1;
  }

  const clampedItems = visibleItems.map((item) => {
    const availForSingle =
      visibleItems.length === 1 && overflowCount > 0
        ? Math.max(48, maxWidth - OVERFLOW_PIP_WIDTH - TRAIT_GAP)
        : maxWidth;
    return {
      ...item,
      pillWidth: Math.min(availForSingle, item.pillWidth),
    };
  });

  const totalRowWidth = computeRowWidth(clampedItems, overflowCount);
  let x = Math.max(0, (maxWidth - totalRowWidth) / 2);

  const batchGraphics = new Graphics();
  batchGraphics.context.batchMode = "batch";
  container.addChild(batchGraphics);

  for (const item of clampedItems) {
    const { tag, labelNode, labelWidth, pillWidth, isArmorMod } = item;
    const c = CHIT_CHAMFER;

    // 1. Grounding drop-shadow lip
    traceChamferedRect(batchGraphics, x, 1, pillWidth, height, c);
    batchGraphics.fill({ color: 0x050810, alpha: 0.62 });

    // 2. Deep enamel body fill
    traceChamferedRect(batchGraphics, x, 0, pillWidth, height, c);
    batchGraphics.fill({ color: tag.fill });

    // 3. Recessed left dark-iron emblem well + vertical metallic divider
    const wellRight = x + activeWellWidth;
    batchGraphics
      .moveTo(x + c, 0)
      .lineTo(wellRight, 0)
      .lineTo(wellRight, height)
      .lineTo(x + c, height)
      .lineTo(x, height - c)
      .lineTo(x, c)
      .closePath();
    batchGraphics.fill({ color: 0x0d121c, alpha: 0.58 });
    batchGraphics
      .moveTo(wellRight, 1)
      .lineTo(wellRight, height - 1)
      .stroke({ color: tag.stroke, width: 1, alpha: 0.38 });

    // 4. Sculpted inner top highlight + bottom recess
    batchGraphics
      .moveTo(x + c, 1)
      .lineTo(x + pillWidth - c, 1)
      .stroke({ color: 0xfff4d6, width: 1, alpha: 0.22 });
    batchGraphics
      .moveTo(x + c, height - 1)
      .lineTo(x + pillWidth - c, height - 1)
      .stroke({ color: 0x060910, width: 1, alpha: 0.55 });

    // 5. Outer 1.25px metallic rim
    traceChamferedRect(batchGraphics, x, 0, pillWidth, height, c);
    batchGraphics.stroke({ color: tag.stroke, width: 1.25 });

    // 6. Sculpted emblem inside the left iron well — prefer canonical board-game PNG for fortified/unfortified
    if ((tag.icon === "fortified" || tag.icon === "unfortified") && fortifiedIconTexture) {
      const trimmed = getTrimmedFortifiedTexture(fortifiedIconTexture);
      const iconSprite = new Sprite(trimmed);
      iconSprite.label = `trait-icon-${tag.icon}`;
      iconSprite.anchor.set(0.5);
      const maxW = Math.max(8, activeWellWidth - 4);
      const maxH = Math.max(10, height - 5);
      const scale = Math.min(maxW / Math.max(trimmed.width, 1), maxH / Math.max(trimmed.height, 1));
      iconSprite.scale.set(scale);
      iconSprite.position.set(x + activeWellWidth / 2, height / 2);
      if (tag.icon === "unfortified") {
        iconSprite.alpha = 0.72;
      }
      container.addChild(iconSprite);
      if (tag.icon === "unfortified") {
        const slash = new Graphics();
        slash.label = "trait-icon-unfortified-slash";
        const pad = 3.5;
        slash
          .moveTo(x + pad, height - pad)
          .lineTo(wellRight - pad, pad)
          .stroke({ color: 0xe6645a, width: 1.8 });
        container.addChild(slash);
      }
    } else {
      const glyphX = x + Math.round((activeWellWidth - activeIconSize) / 2);
      const glyphY = Math.round((height - activeIconSize) / 2);
      drawTraitGlyphAt(batchGraphics, tag.icon, tag.stroke, glyphX, glyphY, activeIconSize);
    }

    const textX = wellRight + activePadLeft;
    const textBudget = Math.max(24, pillWidth - activeWellWidth - activePadLeft - activePadRight);
    if (isArmorMod) {
      if (labelWidth > textBudget) {
        labelNode.scale.set(Math.max(MIN_TRAIT_TEXT_SCALE, textBudget / labelWidth));
      }
      labelNode.position.set(textX, 0);
      container.addChild(labelNode);
    } else if (labelNode instanceof Sprite) {
      labelNode.anchor.set(0, 0.5);
      if (labelWidth > textBudget) {
        const fitScale = Math.max(MIN_TRAIT_TEXT_SCALE, textBudget / labelWidth);
        labelNode.width = labelWidth * fitScale;
        labelNode.height = labelNode.height * fitScale;
      }
      labelNode.position.set(textX, height / 2);
      container.addChild(labelNode);
    } else if (labelNode instanceof Text) {
      labelNode.anchor.set(0, 0.5);
      if (labelWidth > textBudget) {
        labelNode.scale.set(Math.max(MIN_TRAIT_TEXT_SCALE, textBudget / labelWidth));
      }
      labelNode.position.set(textX, height / 2);
      container.addChild(labelNode);
    }

    x += pillWidth + TRAIT_GAP;
  }

  if (overflowCount > 0) {
    const pipW = OVERFLOW_PIP_WIDTH;
    const pipContainer = new Container();
    pipContainer.label = "band2-overflow-pip";
    traceChamferedRect(batchGraphics, x, 1, pipW, height, CHIT_CHAMFER);
    batchGraphics.fill({ color: 0x050810, alpha: 0.6 });
    traceChamferedRect(batchGraphics, x, 0, pipW, height, CHIT_CHAMFER);
    batchGraphics.fill({ color: theme.plate });
    traceChamferedRect(batchGraphics, x, 0, pipW, height, CHIT_CHAMFER);
    batchGraphics.stroke({ color: theme.plateEdge, width: 1.2 });

    const pipText = createText(`+${overflowCount}`, {
      fontSize: TRAIT_FONT_SIZE,
      fontWeight: "700",
      fill: theme.text,
    });
    pipText.anchor.set(0.5);
    pipText.position.set(x + pipW / 2, height / 2);
    pipContainer.addChild(pipText);
    container.addChild(pipContainer);
  }

  return container;
}

function drawElementalLeftAccent(
  g: Graphics,
  element: Element,
  height: number,
): void {
  const barW = 4;
  if (element === ELEMENT_COLD_FIRE) {
    const half = Math.floor(height / 2);
    g.rect(1, 1, barW, half - 1).fill({ color: COLORS.ELEM_FIRE });
    g.rect(1, half, barW, height - half - 1).fill({ color: COLORS.ELEM_ICE });
    return;
  }
  const color =
    element === ELEMENT_FIRE
      ? COLORS.ELEM_FIRE
      : element === ELEMENT_ICE
        ? COLORS.ELEM_ICE
        : COLORS.ELEM_PHYSICAL;
  g.rect(1, 1, barW, height - 2).fill({ color });
}

function addCenteredBandLabel(
  container: Container,
  text: string,
  width: number,
  height: number,
  fill: number,
  fontSize: number,
  leftInset = 8,
  rightInset = 8,
): void {
  const maxTextW = Math.max(24, width - leftInset - rightInset);
  const centerX = leftInset + maxTextW / 2;
  const cached = createCachedPixiLabelSprite({
    text,
    fontFamily: PIXI_FONT_UI,
    fontSize,
    fontWeight: "700",
    fill,
    resolution: getPixiTextResolution(),
  });
  if (cached) {
    const sprite = cached.sprite;
    sprite.anchor.set(0.5);
    const fitScale = Math.min(1, Math.max(MIN_TRAIT_TEXT_SCALE, maxTextW / Math.max(cached.logicalWidth, 1)));
    sprite.width = cached.logicalWidth * fitScale;
    sprite.height = cached.logicalHeight * fitScale;
    sprite.position.set(centerX, height / 2);
    container.addChild(sprite);
    return;
  }
  const label = createText(text, { fontSize, fontWeight: "700", fill });
  label.anchor.set(0.5);
  label.scale.set(Math.min(1, Math.max(MIN_TRAIT_TEXT_SCALE, maxTextW / Math.max(label.width, 1))));
  label.position.set(centerX, height / 2);
  container.addChild(label);
}

/**
 * Tactile `pointerdown` / `pointerup` press detent via `pivot.y = -1` (shifts visual
 * content +1px downward without altering the Yoga layout box, `button.y`, or child hierarchy).
 */
function attachButtonPressDetent(button: Container): void {
  const release = () => {
    if (!button.destroyed) button.pivot.y = 0;
  };
  button.on("pointerdown", () => {
    if (!prefersReducedMotion() && !button.destroyed) {
      button.pivot.y = -1;
    }
  });
  button.on("pointerup", release);
  button.on("pointerupoutside", release);
  button.on("pointerleave", release);
}

/** Band 3: Recessed Defeated or Steel-Enamel Blocked seal. */
function createPhaseSeal(
  label: string,
  text: string,
  width: number,
  height: number,
  bg: number,
  edge: number,
  textColor: number,
): Container {
  const badge = new Container();
  badge.label = label;
  badge.layout = { width, height };
  badge.addChild(createPlate(width, height, bg, edge, 1));
  const fontSize = height <= ENEMY_PLATE_BAND3_HEIGHT_COMPACT ? 12 : 13;
  addCenteredBandLabel(badge, text, width, height, textColor, fontSize);
  return badge;
}

/** Band 3: Cohesive Selected Target Group Plate (single or multi-target pooled math). */
function createTargetedGroupPlate(
  instanceId: string,
  readout: TargetedGroupReadout,
  width: number,
  height: number,
  isFocused: boolean,
  primaryMove: EnemyMove | null,
  onClick?: () => void,
  onHover?: (hovered: HoveredEnemyMove | null) => void,
): Container {
  const plate = new Container();
  plate.label = "targeted-group-plate";
  plate.layout = { width, height };

  const isLethal = readout.isLethal;
  const bg = isLethal ? COLORS.TARGET_LETHAL_BG : COLORS.TARGET_PLATE_BG;
  const edge = isLethal ? COLORS.MOVE : COLORS.TARGET_PLATE_EDGE;
  const strokeWidth = isLethal ? 2 : 1.5;
  const textColor = isLethal ? COLORS.TARGET_LETHAL_TEXT : COLORS.TARGET_PLATE_TEXT;

  plate.addChild(createPlate(width, height, bg, isFocused ? COLORS.MOVE_FOCUS : edge, strokeWidth, isLethal ? 0.28 : 0.16));

  if (isLethal) {
    // Inner emerald accent bar reinforcing lethal Active Sun readiness
    const accent = new Graphics();
    accent.rect(2, 2, 4, height - 4).fill({ color: COLORS.PREVIEW_PASS_EDGE });
    plate.addChild(accent);
  } else if (readout.progress > 0) {
    const fillW = Math.max(4, Math.round((width - 4) * Math.min(1, readout.progress)));
    const bar = new Graphics();
    traceChamferedRect(bar, 2, 2, fillW, height - 4, Math.max(1, PLATE_CHAMFER - 1));
    bar.fill({ color: COLORS.TARGET_PLATE_EDGE, alpha: 0.22 });
    plate.addChild(bar);
  }

  const fontSize = height <= ENEMY_PLATE_BAND3_HEIGHT_COMPACT ? 12 : 13;
  addCenteredBandLabel(plate, readout.label, width, height, textColor, fontSize, isLethal ? 10 : 8, 8);

  if (primaryMove && onClick) {
    const hoverRim = new Graphics();
    traceChamferedRect(hoverRim, 0, 0, width, height, PLATE_CHAMFER);
    hoverRim.stroke({ color: COLORS.MOVE, width: 2 });
    hoverRim.visible = false;
    plate.addChild(hoverRim);

    plate.eventMode = "static";
    plate.cursor = "pointer";
    plate.hitArea = new Rectangle(0, 0, width, height);
    attachButtonPressDetent(plate);
    plate.on("pointertap", (event) => {
      event.stopPropagation();
      onClick();
    });
    plate.on("pointerenter", () => {
      hoverRim.visible = true;
      onHover?.({ instanceId, moveId: primaryMove.id, tone: readout.tone });
    });
    plate.on("pointerleave", () => {
      hoverRim.visible = false;
      onHover?.(null);
    });
  }

  return plate;
}

/** Band 3: Non-interactive Phase Status bar (Ranged & Siege gates, Elemental Block Demand, Queued Damage). */
function createPhaseStatusBar(
  enemy: ClientCombatEnemy,
  phase: CombatPhase | undefined,
  readout: EnemyStatusReadout | null | undefined,
  width: number,
  height: number,
): Container {
  const badge = new Container();
  badge.label = "math-readout-badge";
  badge.layout = { width, height };
  const fontSize = height <= ENEMY_PLATE_BAND3_HEIGHT_COMPACT ? 12 : 13;

  // Assign Damage queued unblocked enemy
  if (phase === COMBAT_PHASE_ASSIGN_DAMAGE && readout) {
    badge.addChild(createPlate(width, height, COLORS.QUEUED_DMG_BG, COLORS.QUEUED_DMG_EDGE, 1));
    const stripe = new Graphics();
    stripe.rect(1, 1, 4, height - 2).fill({ color: COLORS.QUEUED_DMG_EDGE });
    badge.addChild(stripe);
    addCenteredBandLabel(badge, readout.label, width, height, COLORS.QUEUED_DMG_TEXT, fontSize, 10, 8);
    return badge;
  }

  // Block phase Elemental Demand Bar
  if (phase === COMBAT_PHASE_BLOCK && readout) {
    const palette = PREVIEW_PALETTES[readout.tone];
    badge.addChild(createPlate(width, height, palette.bg, palette.edge, 1));

    const attacks = getEnemyAttacks(enemy);
    const primaryElement = attacks[0]?.element ?? enemy.attackElement;
    const elemAccent = new Graphics();
    elemAccent.label = `block-element-accent-${primaryElement}`;
    drawElementalLeftAccent(elemAccent, primaryElement, height);
    badge.addChild(elemAccent);

    if (readout.progress > 0) {
      const fillW = Math.max(4, Math.round((width - 6) * Math.min(1, readout.progress)));
      const bar = new Graphics();
      bar.rect(5, 1, fillW, height - 2).fill({ color: palette.edge, alpha: 0.22 });
      badge.addChild(bar);
    }

    addCenteredBandLabel(badge, readout.label, width, height, palette.text, fontSize, 10, 6);
    return badge;
  }

  // Ranged & Siege ineligible / Needs Siege bars
  if (phase === COMBAT_PHASE_RANGED_SIEGE) {
    const text = readout?.label ?? STATUS_LABEL_NO_RANGED_SIEGE;
    if (text === STATUS_LABEL_NEEDS_SIEGE) {
      badge.addChild(createPlate(width, height, COLORS.NEEDS_SIEGE_BG, COLORS.NEEDS_SIEGE_EDGE, 1));
      const reticle = new Graphics();
      reticle.label = "needs-siege-reticle";
      drawTraitGlyphAt(reticle, "siege", COLORS.NEEDS_SIEGE_EDGE, 8, Math.round((height - 11) / 2), 11);
      badge.addChild(reticle);
      addCenteredBandLabel(badge, text, width, height, COLORS.NEEDS_SIEGE_TEXT, fontSize, 22, 8);
      return badge;
    }
    if (text === STATUS_LABEL_NO_RANGED_SIEGE) {
      badge.addChild(createPlate(width, height, COLORS.RECESSED_IRON_BG, COLORS.RECESSED_IRON_EDGE, 1));
      addCenteredBandLabel(badge, text, width, height, COLORS.RECESSED_IRON_TEXT, fontSize);
      return badge;
    }
  }

  // Generic / fallback status bar
  const palette = readout ? PREVIEW_PALETTES[readout.tone] : null;
  const bg = palette?.bg ?? COLORS.RECESSED_IRON_BG;
  const edge = palette?.edge ?? COLORS.RECESSED_IRON_EDGE;
  const textColor = palette?.text ?? COLORS.RECESSED_IRON_TEXT;
  badge.addChild(createPlate(width, height, bg, edge, 1));
  if (readout && readout.progress > 0) {
    const fillW = Math.max(4, Math.round((width - 2) * Math.min(1, readout.progress)));
    const bar = new Graphics();
    traceChamferedRect(bar, 1, 1, fillW, height - 2, Math.max(1, PLATE_CHAMFER - 1));
    bar.fill({ color: edge, alpha: 0.22 });
    badge.addChild(bar);
  }
  addCenteredBandLabel(badge, readout?.label ?? "Standing", width, height, textColor, fontSize);
  return badge;
}

/** Interactive CTA button for Band 3 (Attack / Block / Take Damage) and Band 4 secondary actions. */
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
  // Stable explicit hitArea prevents pointerdown/pointerup loss when pointerenter swaps restLayer/hoverLayer on fast clicks or single-frame touch taps.
  button.hitArea = new Rectangle(0, 0, width, height);

  const isDamageMove = move.id === "damage";
  const preview = move.preview;
  const labelFontSize = height <= ENEMY_PLATE_BAND3_HEIGHT_COMPACT ? 13 : 14;

  // Special Crimson-Gold Embossed CTA for active Assign Damage attacker
  if (isDamageMove) {
    const rest = createPlate(
      width,
      height,
      isFocused ? COLORS.MOVE_FOCUS : COLORS.MOVE,
      COLORS.DAMAGE_CTA_EDGE,
      2,
      0.45,
    );
    const hover = createPlate(width, height, COLORS.MOVE_HOVER, COLORS.DAMAGE_CTA_HOVER_EDGE, 2, 0.45);
    hover.visible = false;
    const dangerStripe = new Graphics();
    dangerStripe.label = "damage-cta-stripe";
    dangerStripe.rect(2, 2, 4, height - 4).fill({ color: COLORS.DAMAGE_CTA_EDGE });
    const text = createText(move.label, {
      fontSize: labelFontSize,
      fontWeight: "700",
      fill: COLORS.MOVE_TEXT,
    });
    text.anchor.set(0.5);
    text.scale.set(Math.min(1, (width - 18) / Math.max(text.width, 1)));
    text.position.set(4 + (width - 4) / 2, height / 2);
    button.addChild(rest, hover, dangerStripe, text);

    button.eventMode = "static";
    button.cursor = "pointer";
    attachButtonPressDetent(button);
    button.on("pointertap", (event) => {
      event.stopPropagation();
      onClick();
    });
    button.on("pointerenter", () => {
      hover.visible = true;
      onHover?.({ instanceId, moveId: move.id, tone: "warn" });
    });
    button.on("pointerleave", () => {
      hover.visible = false;
      onHover?.(null);
    });
    return button;
  }

  const restColor = move.isQuiet ? theme.moveQuiet : COLORS.MOVE;
  const restStroke = move.isQuiet
    ? preview?.tone === "warn"
      ? 0x8c6d4a
      : theme.moveQuietEdge
    : undefined;

  if (!preview) {
    const rest = createPlate(
      width,
      height,
      isFocused ? COLORS.MOVE_FOCUS : restColor,
      restStroke,
      1,
      move.isQuiet ? 0.14 : 0.42,
    );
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
    attachButtonPressDetent(button);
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
  const isPass = preview.tone === "pass";
  const isWarn = preview.tone === "warn";

  const restLayer = new Container();
  restLayer.addChild(
    createPlate(width, height, restColor, restStroke, 1, isPass ? 0.45 : 0.14),
  );

  // Subtle proportional progress sliver on partial attack CTAs
  if (isWarn && move.progress !== undefined && move.progress > 0) {
    const fillW = Math.max(4, Math.round((width - 6) * Math.min(1, move.progress)));
    const bar = new Graphics();
    bar.rect(5, 1, fillW, height - 2).fill({ color: previewPalette.edge, alpha: 0.16 });
    restLayer.addChild(bar);
  }

  if (isWarn) {
    const accentBar = new Graphics();
    accentBar.rect(1, 1, 4, height - 2).fill({ color: previewPalette.edge });
    restLayer.addChild(accentBar);
  }

  const textColor = move.isQuiet ? theme.text : COLORS.MOVE_TEXT;
  const restText = createText(move.label, {
    fontSize: labelFontSize,
    fontWeight: isPass ? "700" : "600",
    fill: textColor,
  });
  restText.anchor.set(0.5);

  if (width >= 140) {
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

    const textStart = isWarn ? 10 : 8;
    const textBudget = Math.max(40, badgeX - textStart - 6);
    restText.scale.set(Math.min(1, textBudget / Math.max(restText.width, 1)));
    restText.position.set(textStart + textBudget / 2, height / 2);
    restLayer.addChild(restText, badgePill, badgeLabel);
  } else {
    restText.scale.set(Math.min(1, (width - BADGE_PADDING) / Math.max(restText.width, 1)));
    restText.position.set(width / 2, height / 2);
    restLayer.addChild(restText);
  }

  let hoverLayer: Container | null = null;
  const ensureHoverLayer = (): Container => {
    if (hoverLayer) return hoverLayer;
    const layer = new Container();
    layer.addChild(createPlate(width, height, previewPalette.bg, previewPalette.edge, 2));
    const previewText = createText(preview.label, {
      fontSize: height <= ENEMY_PLATE_BAND3_HEIGHT_COMPACT ? 12 : 13,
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
  attachButtonPressDetent(button);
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
  hasFortifiedIconTexture: boolean,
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
    targetedGroupReadout,
    isNameFocused = false,
    focusedMoveId,
  } = data;
  const movesSig = moves
    .map((m) =>
      m.preview
        ? `${m.id}:${m.label}:${m.isQuiet ? 1 : 0}:${m.preview.tone}:${m.preview.shortBadge}:${m.preview.label}:${Math.round((m.progress ?? 0) * 100)}`
        : `${m.id}:${m.label}:${m.isQuiet ? 1 : 0}`,
    )
    .join(";");
  const statusSig = statusReadout
    ? `${statusReadout.tone}:${statusReadout.label}:${Math.round(statusReadout.progress * 100)}`
    : "";
  const targetSig = targetedGroupReadout
    ? `${targetedGroupReadout.tone}:${targetedGroupReadout.label}:${targetedGroupReadout.isLethal ? 1 : 0}:${Math.round(targetedGroupReadout.progress * 100)}`
    : "";
  return [
    isNight ? 1 : 0,
    hasChitPlateTexture ? 1 : 0,
    hasFortifiedIconTexture ? 1 : 0,
    enemy.instanceId,
    enemy.name,
    enemy.attack,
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
    targetSig,
    isNameFocused ? 1 : 0,
    focusedMoveId ?? "",
    movesSig,
  ].join("|");
}

export const PixiEnemyCard = memo(function PixiEnemyCard({
  enemies,
  isNight = false,
  onEnemyClick,
  onMove,
  onMoveHover,
  onEnemyHover,
  hoveredEnemyId = null,
  hoveredCardBridgeRef,
  combatSessionKey,
  skipEntryAnimation = false,
  arrivalBaseDelayMs = ENTRY_DELAY_MS,
  entryReplaySeq = 0,
}: PixiEnemyCardProps) {
  const uniqueId = useId();
  const renderedCardsRef = useRef<Map<string, RenderedCardEntry>>(new Map());
  const latestCardDataRef = useRef<Map<string, EnemyCardData>>(new Map());
  const nameplateHoverRecordsRef = useRef<Map<string, NamePlateHoverRecord>>(new Map());
  const prevBand3StateRef = useRef<
    Map<string, { readonly tone: EnemyMovePreviewTone | null; readonly isBlockedSeal: boolean }>
  >(new Map());
  const activeHoveredEnemyIdRef = useRef<string | null>(hoveredEnemyId);
  const onEnemyClickRef = useRef(onEnemyClick);
  const onMoveRef = useRef(onMove);
  const onMoveHoverRef = useRef(onMoveHover);
  const onEnemyHoverRef = useRef(onEnemyHover);
  useEffect(() => {
    onEnemyClickRef.current = onEnemyClick;
    onMoveRef.current = onMove;
    onMoveHoverRef.current = onMoveHover;
    onEnemyHoverRef.current = onEnemyHover;
  }, [onEnemyClick, onMove, onMoveHover, onEnemyHover]);

  const arrivedRef = useRef<Set<string>>(new Set());
  const arrivalDeadlinesRef = useRef<Map<string, number>>(new Map());
  const entryTimersRef = useRef<Map<string, ReturnType<typeof setTimeout>>>(new Map());

  const clearEntryTimers = useCallback(() => {
    for (const timer of entryTimersRef.current.values()) {
      clearTimeout(timer);
    }
    entryTimersRef.current.clear();
  }, []);

  const handleTeardown = useCallback(() => {
    clearEntryTimers();
    arrivalDeadlinesRef.current.clear();
    renderedCardsRef.current.clear();
    latestCardDataRef.current.clear();
    nameplateHoverRecordsRef.current.clear();
    prevBand3StateRef.current.clear();
    onMoveHoverRef.current?.(null);
  }, [clearEntryTimers]);

  const {
    app,
    overlayLayer,
    isReady,
    rootContainerRef,
    animManagerRef,
    isDestroyedRef,
    clearScheduledTimeouts,
  } = usePixiOverlay({
    label: `enemy-cards-${uniqueId}`,
    zIndex: PIXI_Z_INDEX.ENEMY_CARDS,
    onTeardown: handleTeardown,
  });

  const effectiveSessionKey = `${combatSessionKey ?? ""}#${entryReplaySeq}`;
  const seenSessionKeyRef = useRef<string>(effectiveSessionKey);
  const lastAppliedReplaySeqRef = useRef<number>(entryReplaySeq);
  useEffect(() => {
    if (seenSessionKeyRef.current !== effectiveSessionKey) {
      seenSessionKeyRef.current = effectiveSessionKey;
      clearEntryTimers();
      arrivalDeadlinesRef.current.clear();
      arrivedRef.current.clear();
    }
  }, [effectiveSessionKey, clearEntryTimers]);
  const [chitPlateTexture, setChitPlateTexture] = useState<Texture | null>(
    getCachedChitPlateTexture,
  );
  const [fortifiedIconTexture, setFortifiedIconTexture] = useState<Texture | null>(
    getCachedFortifiedIconTexture,
  );
  const needsFortifiedIcon = enemies.some((data) =>
    getEnemyTraitTags(data, isNight).some(
      (tag) => tag.icon === "fortified" || tag.icon === "unfortified",
    ),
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

  useEffect(() => {
    if (fortifiedIconTexture || !needsFortifiedIcon) return;
    let isActive = true;
    Assets.load(FORTIFIED_ICON_ASSET_URL)
      .then((loaded) => {
        if (isActive && isValidIconTexture(loaded)) {
          setFortifiedIconTexture(loaded);
        }
      })
      .catch(() => {
        // Headless/offline fallback stays on procedural battlements glyph.
      });
    return () => {
      isActive = false;
    };
  }, [fortifiedIconTexture, needsFortifiedIcon]);

  const applyNameplateHoverHighlight = useCallback((targetEnemyId: string | null, force = false) => {
    if (!force && activeHoveredEnemyIdRef.current === targetEnemyId) return;
    activeHoveredEnemyIdRef.current = targetEnemyId;
    for (const [instanceId, record] of nameplateHoverRecordsRef.current.entries()) {
      if (record.hoverBorder.destroyed || record.pipRest.destroyed || record.pipHover.destroyed) {
        continue;
      }
      const isHovered = targetEnemyId === instanceId;
      const isActive = isHovered || record.isFocused;
      record.hoverBorder.visible = isHovered && !record.isFocused;
      record.pipRest.visible = !isActive;
      record.pipHover.visible = isActive;
      if (record.chitPlate && !record.chitPlate.destroyed) {
        record.chitPlate.tint = isHovered && !record.isFocused ? COLORS.CHIT_HOVER_TINT : record.restTint;
      }
    }
  }, []);

  useEffect(() => {
    if (!hoveredCardBridgeRef) return;
    hoveredCardBridgeRef.current = applyNameplateHoverHighlight;
    return () => {
      hoveredCardBridgeRef.current = null;
    };
  }, [hoveredCardBridgeRef, applyNameplateHoverHighlight]);

  useEffect(() => {
    applyNameplateHoverHighlight(hoveredEnemyId);
  }, [hoveredEnemyId, applyNameplateHoverHighlight]);

  const buildEnemyCard = useCallback(
    (
      data: EnemyCardData,
      nightMode: boolean,
      chitTexture: Texture | null,
      fortifiedTexture: Texture | null,
    ): Container => {
      const {
        enemy,
        position,
        tokenRadius,
        width,
        isTargeted,
        phase,
        statusReadout,
        targetedGroupReadout,
        isCompact = false,
        isNameFocused = false,
        focusedMoveId,
      } = data;
      const theme = getEnemyCardTheme(nightMode);
      const plateGap = isCompact ? ENEMY_PLATE_GAP_COMPACT : ENEMY_PLATE_GAP;
      const band1H = isCompact ? ENEMY_PLATE_BAND1_HEIGHT_COMPACT : ENEMY_PLATE_BAND1_HEIGHT;
      const band2H = isCompact ? ENEMY_PLATE_BAND2_HEIGHT_COMPACT : ENEMY_PLATE_BAND2_HEIGHT;
      const band3H = isCompact ? ENEMY_PLATE_BAND3_HEIGHT_COMPACT : ENEMY_PLATE_BAND3_HEIGHT;
      const band4H = isCompact ? ENEMY_PLATE_BAND4_HEIGHT_COMPACT : ENEMY_PLATE_BAND4_HEIGHT;
      const rowGap = isCompact ? ENEMY_PLATE_ROW_GAP_COMPACT : ENEMY_PLATE_ROW_GAP;

      const card = new Container();
      card.label = `enemy-card-${enemy.instanceId}`;
      card.position.set(position.x - width / 2, position.y + tokenRadius + plateGap);
      card.layout = { ...enemyCardRootLayout(rowGap), width };

      // Band 1: Nameplate + Folio Inspect `ⓘ` pip
      const { section: nameSection, hoverRecord } = createNamePlate(
        enemy,
        width,
        band1H,
        isNameFocused,
        theme,
        chitTexture,
        () => onEnemyClickRef.current?.(enemy.instanceId),
        (hovered) => {
          if (onEnemyHoverRef.current) {
            onEnemyHoverRef.current(hovered ? enemy.instanceId : null);
          } else {
            applyNameplateHoverHighlight(hovered ? enemy.instanceId : null);
          }
        },
      );
      nameplateHoverRecordsRef.current.set(enemy.instanceId, hoverRecord);
      card.addChild(nameSection);

      // Band 2: Dynamic Battlefield Status Rail (ALWAYS RESERVED, FIXED HEIGHT, STRICTLY 1 ROW)
      const dynamicTags = getEnemyTraitTags(data, nightMode);
      card.addChild(
        createDynamicStatusBand(dynamicTags, width, band2H, isCompact, theme, fortifiedTexture),
      );

      // Band 3: Primary CTA / Phase Status Bar (EXACT IDENTICAL Y ACROSS EVERY ENEMY)
      const { primaryMove, secondaryMoves } = splitEnemyCardMoves(data);
      const dispatchMove = (move: EnemyMove) => {
        const latest = latestCardDataRef.current.get(enemy.instanceId);
        const latestMove = latest?.moves.find((candidate) => candidate.id === move.id) ?? move;
        onMoveRef.current?.(latest?.enemy ?? enemy, latestMove);
      };

      const isAttackOrRanged =
        phase === COMBAT_PHASE_ATTACK || phase === COMBAT_PHASE_RANGED_SIEGE;
      const isBlockedPhaseSeal =
        enemy.isBlocked &&
        (phase === COMBAT_PHASE_BLOCK ||
          phase === COMBAT_PHASE_ASSIGN_DAMAGE ||
          phase === undefined);

      if (enemy.isDefeated) {
        card.addChild(
          createPhaseSeal(
            "defeated-badge",
            "Defeated",
            width,
            band3H,
            COLORS.DEFEATED_BG,
            COLORS.DEFEATED_EDGE,
            COLORS.DEFEATED_TEXT,
          ),
        );
      } else if (isBlockedPhaseSeal) {
        card.addChild(
          createPhaseSeal(
            "blocked-badge",
            "✓ Blocked",
            width,
            band3H,
            COLORS.BLOCKED_SEAL_BG,
            COLORS.BLOCKED_SEAL_EDGE,
            COLORS.BLOCKED_SEAL_TEXT,
          ),
        );
      } else if (isTargeted && isAttackOrRanged) {
        const fallbackGroupReadout: TargetedGroupReadout = targetedGroupReadout ?? {
          label: statusReadout?.label ?? `0/${enemy.effectiveArmor}`,
          progress: statusReadout?.progress ?? 0,
          tone: statusReadout?.tone ?? "muted",
          targetCount: 1,
          effective: 0,
          armorNeeded: enemy.effectiveArmor,
          isLethal: statusReadout?.tone === "pass",
        };
        card.addChild(
          createTargetedGroupPlate(
            enemy.instanceId,
            fallbackGroupReadout,
            width,
            band3H,
            primaryMove !== null && primaryMove.id === focusedMoveId,
            primaryMove,
            primaryMove ? () => dispatchMove(primaryMove) : undefined,
            (hovered) => onMoveHoverRef.current?.(hovered),
          ),
        );
      } else if (primaryMove) {
        card.addChild(
          createMoveButton(
            enemy.instanceId,
            primaryMove,
            width,
            band3H,
            primaryMove.id === focusedMoveId,
            theme,
            () => dispatchMove(primaryMove),
            (hovered) => onMoveHoverRef.current?.(hovered),
          ),
        );
      } else {
        card.addChild(createPhaseStatusBar(enemy, phase, statusReadout, width, band3H));
      }

      // Band 4 (rare): Secondary Actions (e.g., Cumbersome, Attack 2, Banner of Fear)
      for (const secondaryMove of secondaryMoves) {
        card.addChild(
          createMoveButton(
            enemy.instanceId,
            secondaryMove,
            width,
            band4H,
            secondaryMove.id === focusedMoveId,
            theme,
            () => dispatchMove(secondaryMove),
            (hovered) => onMoveHoverRef.current?.(hovered),
          ),
        );
      }

      return card;
    },
    [applyNameplateHoverHighlight],
  );

  useEffect(() => {
    const root = rootContainerRef.current;
    const animationManager = animManagerRef.current;
    if (!isReady || !root || root.destroyed || !animationManager) return;
    const arrived = arrivedRef.current;
    const renderedCards = renderedCardsRef.current;
    const latestData = latestCardDataRef.current;
    if (lastAppliedReplaySeqRef.current !== entryReplaySeq) {
      lastAppliedReplaySeqRef.current = entryReplaySeq;
      clearEntryTimers();
      arrivalDeadlinesRef.current.clear();
      arrived.clear();
      clearScheduledTimeouts();
      for (const [id, entry] of renderedCards.entries()) {
        animationManager.cancel(`card-entry-${id}`);
        animationManager.cancel(`band3-snap-${id}`);
        animationManager.cancel(`band3-sheen-${id}`);
        if (!entry.container.destroyed) {
          entry.container.parent?.removeChild(entry.container);
          entry.container.destroy({ children: true });
        }
        renderedCards.delete(id);
        nameplateHoverRecordsRef.current.delete(id);
        prevBand3StateRef.current.delete(id);
      }
    }

    latestData.clear();
    const activeIds = new Set<string>();
    for (const data of enemies) {
      activeIds.add(data.enemy.instanceId);
      latestData.set(data.enemy.instanceId, data);
    }

    for (const [id, entry] of renderedCards.entries()) {
      if (activeIds.has(id)) continue;
      animationManager.cancel(`card-entry-${id}`);
      animationManager.cancel(`band3-snap-${id}`);
      animationManager.cancel(`band3-sheen-${id}`);
      if (!entry.container.destroyed) {
        entry.container.parent?.removeChild(entry.container);
        entry.container.destroy({ children: true });
      }
      renderedCards.delete(id);
      nameplateHoverRecordsRef.current.delete(id);
      prevBand3StateRef.current.delete(id);
    }

    let rebuiltAny = false;
    const activeChitTexture = isValidChitPlateTexture(chitPlateTexture) ? chitPlateTexture : null;
    const activeFortifiedTexture = isValidIconTexture(fortifiedIconTexture)
      ? fortifiedIconTexture
      : null;
    const staggerMs = computeEnemyArrivalStaggerMs(enemies.length);
    for (let cardIndex = 0; cardIndex < enemies.length; cardIndex++) {
      const data = enemies[cardIndex]!;
      const id = data.enemy.instanceId;
      const { primaryMove } = splitEnemyCardMoves(data);
      const isBlockedPhaseSeal =
        !data.enemy.isDefeated &&
        data.enemy.isBlocked &&
        (data.phase === COMBAT_PHASE_BLOCK ||
          data.phase === COMBAT_PHASE_ASSIGN_DAMAGE ||
          data.phase === undefined);
      const currentTone: EnemyMovePreviewTone | null =
        data.targetedGroupReadout?.tone ?? primaryMove?.preview?.tone ?? null;
      const prevBand3 = prevBand3StateRef.current.get(id);
      const crossedToPass =
        prevBand3 !== undefined &&
        (prevBand3.tone === "muted" || prevBand3.tone === "warn") &&
        currentTone === "pass";
      const enteredBlockedSeal =
        prevBand3 !== undefined && !prevBand3.isBlockedSeal && isBlockedPhaseSeal;
      prevBand3StateRef.current.set(id, { tone: currentTone, isBlockedSeal: isBlockedPhaseSeal });

      const signature = computeEnemyCardSignature(
        data,
        isNight,
        activeChitTexture !== null,
        activeFortifiedTexture !== null,
      );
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
        animationManager.cancel(`band3-snap-${id}`);
        animationManager.cancel(`band3-sheen-${id}`);
        if (!existing.container.destroyed) {
          existing.container.parent?.removeChild(existing.container);
          existing.container.destroy({ children: true });
        }
        renderedCards.delete(id);
        nameplateHoverRecordsRef.current.delete(id);
      }

      const card = buildEnemyCard(data, isNight, activeChitTexture, activeFortifiedTexture);
      root.addChild(card);
      renderedCards.set(id, { signature, container: card });

      // Centered Band 3 threshold snap (`✓ Defeats` / `✓ Blocks` / `✓ Blocked`) via pivot compensation (0px Yoga shift)
      if (crossedToPass || enteredBlockedSeal) {
        if (crossedToPass) playSound("tallyTick");
        const band3Node = card.children[2] as Container | undefined;
        if (band3Node && !band3Node.destroyed && !prefersReducedMotion()) {
          const band3H = data.isCompact
            ? ENEMY_PLATE_BAND3_HEIGHT_COMPACT
            : ENEMY_PLATE_BAND3_HEIGHT;
          const snapScale = enteredBlockedSeal ? 1.05 : 1.045;
          const syncCenterPivot = () => {
            if (band3Node.destroyed) return;
            const s = band3Node.scale.x || 1;
            const k = 1 - 1 / s;
            band3Node.pivot.set(data.width * 0.5 * k, band3H * 0.5 * k);
          };
          const restoreBand3 = () => {
            if (!band3Node.destroyed) {
              band3Node.scale.set(1);
              band3Node.pivot.set(0, 0);
            }
          };
          band3Node.scale.set(snapScale);
          syncCenterPivot();
          animationManager.animate(`band3-snap-${id}`, band3Node, {
            endScale: 1,
            duration: 180,
            easing: Easing.easeOutBack,
            onUpdate: syncCenterPivot,
            onComplete: restoreBand3,
            onCancel: restoreBand3,
          });

          if (crossedToPass) {
            const sheen = new Graphics();
            sheen.label = "band3-threshold-sheen";
            traceChamferedRect(sheen, 1, 1, data.width - 2, band3H - 2, PLATE_CHAMFER);
            sheen.stroke({ color: COLORS.PREVIEW_PASS_EDGE, width: 2.5, alpha: 0.95 });
            sheen.alpha = 0.85;
            band3Node.addChild(sheen);
            const cleanupSheen = () => {
              if (!sheen.destroyed) {
                sheen.parent?.removeChild(sheen);
                sheen.destroy();
              }
            };
            animationManager.animate(`band3-sheen-${id}`, sheen, {
              endAlpha: 0,
              duration: 180,
              easing: Easing.easeOutQuad,
              onComplete: cleanupSheen,
              onCancel: cleanupSheen,
            });
          }
        }
      }

      if (arrived.has(id) || skipEntryAnimation || prefersReducedMotion()) {
        const prevTimer = entryTimersRef.current.get(id);
        if (prevTimer !== undefined) {
          clearTimeout(prevTimer);
          entryTimersRef.current.delete(id);
        }
        arrivalDeadlinesRef.current.delete(id);
        arrived.add(id);
        continue;
      }

      // Track per-enemy arrival deadline so mid-delay layout/texture rebuilds keep plates
      // hidden until Beat 3 instead of popping in early behind the Clash Herald.
      const prevTimer = entryTimersRef.current.get(id);
      if (prevTimer !== undefined) {
        clearTimeout(prevTimer);
        entryTimersRef.current.delete(id);
      }
      const now = typeof performance !== "undefined" ? performance.now() : Date.now();
      let deadline = arrivalDeadlinesRef.current.get(id);
      if (deadline === undefined) {
        deadline = now + arrivalBaseDelayMs + cardIndex * staggerMs;
        arrivalDeadlinesRef.current.set(id, deadline);
      }
      const remainingMs = Math.max(0, deadline - now);
      const restY = card.y;
      card.alpha = 0;
      card.y = restY + ENEMY_CARD_ARRIVAL_LIFT_PX;
      const timer = setTimeout(() => {
        entryTimersRef.current.delete(id);
        arrivalDeadlinesRef.current.delete(id);
        arrived.add(id);
        if (isDestroyedRef.current || card.destroyed || !card.parent) return;
        animationManager.animate(`card-entry-${id}`, card, {
          endAlpha: 1,
          endY: restY,
          duration: ENTRY_DURATION_MS,
          easing: Easing.easeOutQuad,
        });
      }, remainingMs);
      entryTimersRef.current.set(id, timer);
    }

    if (rebuiltAny) {
      onMoveHoverRef.current?.(null);
      if (activeHoveredEnemyIdRef.current) {
        applyNameplateHoverHighlight(activeHoveredEnemyIdRef.current, true);
      }
    }
  }, [
    app,
    overlayLayer,
    isReady,
    rootContainerRef,
    animManagerRef,
    isDestroyedRef,
    clearEntryTimers,
    enemies,
    isNight,
    chitPlateTexture,
    fortifiedIconTexture,
    buildEnemyCard,
    applyNameplateHoverHighlight,
    skipEntryAnimation,
    arrivalBaseDelayMs,
    entryReplaySeq,
    clearScheduledTimeouts,
  ]);

  return null;
});
