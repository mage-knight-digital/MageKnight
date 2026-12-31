import {
  CARD_MARCH,
  CARD_RAGE,
  MANA_BLUE,
  MANA_GREEN,
  MANA_RED,
  MANA_WHITE,
  type BasicManaColor,
} from "@mage-knight/shared";
import type { CardId, UnitId, TacticId } from "../rust/types";
import { assetUrl } from "../assets/assetPaths";

// Atlas data — layout matches bundled atlas.json (served from the static game asset root)
interface SheetPartInfo {
  file: string;
  width: number;
  height: number;
  cols: number;
  rows: number;
  rowStart: number;
}

interface SheetInfo {
  file: string;
  width: number;
  height: number;
  cols: number;
  rows: number;
  cardWidth: number;
  cardHeight: number;
  hasEvenOddLayout?: boolean;
  parts?: SheetPartInfo[];
}

interface ResolvedCardSheet {
  file: string;
  width: number;
  height: number;
  physicalRow: number;
}

interface IconSheetInfo {
  file: string;
  width: number;
  height: number;
  cols: number;
  rows: number;
  iconWidth: number;
  iconHeight: number;
}

interface CardPosition {
  col: number;
  row: number;
  color: string;
  colors?: string[];
}

interface UnitPosition {
  sheet: string;
  col: number;
  row: number;
}

interface IconPosition {
  col: number;
  row: number;
}

interface AtlasData {
  sheets: Record<string, SheetInfo>;
  cards: {
    basic_actions: Record<string, CardPosition>;
    advanced_actions: Record<string, CardPosition>;
    spells: Record<string, CardPosition>;
    artifacts: Record<string, CardPosition>;
    wound: Record<string, CardPosition>;
    tactics: Record<string, CardPosition>;
  };
  units: {
    elite: Record<string, UnitPosition>;
    regular: Record<string, UnitPosition>;
  };
  icons: {
    crystals: Record<string, IconPosition>;
  };
}

// Separate type for raw JSON which may have icon sheets mixed in
interface RawAtlasData extends Omit<AtlasData, "sheets"> {
  sheets: Record<string, SheetInfo | IconSheetInfo>;
}

export interface CardSpriteStyle {
  backgroundImage: string;
  backgroundPosition: string;
  backgroundSize: string;
  width: string;
  height: string;
}

export const CARD_CATEGORY_SPELLS = "spells" as const;
export const CARD_CATEGORY_WOUND = "wound" as const;

export type CardCategory =
  | "basic_actions"
  | "advanced_actions"
  | typeof CARD_CATEGORY_SPELLS
  | "artifacts"
  | typeof CARD_CATEGORY_WOUND
  | "tactics";

// Precomputed caches - populated once at load time
// Using Maps for fast, consistent O(1) lookup during renders
const spriteStyleCache = new Map<string, CardSpriteStyle>();
const unitSpriteStyleCache = new Map<string, CardSpriteStyle>();
const tacticSpriteStyleCache = new Map<string, CardSpriteStyle>();
const crystalSpriteStyleCache = new Map<string, CardSpriteStyle>();

// Default display height for crystals
const CRYSTAL_DEFAULT_HEIGHT = 24;

// Track if atlas has been loaded and processed, and invalidate stale in-flight loads on reset
let atlasLoaded = false;
let atlasLoadGeneration = 0;
let atlasLoadPromise: Promise<void> | null = null;
const atlasLoadedListeners = new Set<() => void>();

function notifyAtlasListeners(): void {
  for (const listener of atlasLoadedListeners) {
    listener();
  }
}

export function isAtlasLoaded(): boolean {
  return atlasLoaded;
}

export function subscribeAtlasLoaded(listener: () => void): () => void {
  atlasLoadedListeners.add(listener);
  return () => {
    atlasLoadedListeners.delete(listener);
  };
}

// Store raw atlas data for sprite info lookups (used by SpriteImage component)
let storedAtlasData: AtlasData | null = null;

/**
 * Raw sprite data for use with <img> elements instead of CSS background
 */
export interface SpriteData {
  /** URL to the sprite sheet */
  src: string;
  /** Width of individual sprite in the sheet */
  spriteWidth: number;
  /** Height of individual sprite in the sheet */
  spriteHeight: number;
  /** Column position (0-indexed) */
  col: number;
  /** Row position (0-indexed) - NOTE: For even/odd layout, this is already the physical row */
  row: number;
  /** Height of one row in the sheet (for Y position calculation) */
  rowHeight: number;
  /** Total sheet width */
  sheetWidth: number;
  /** Total sheet height */
  sheetHeight: number;
}

// Hero prefixes used for hero-specific cards
const HERO_PREFIXES = [
  "arythea_",
  "goldyx_",
  "norowas_",
  "tovak_",
  "wolfhawk_",
  "krang_",
  "braevalar_",
  "ymirgh_",
];

/**
 * Strip hero prefix from card ID if present.
 * e.g., "arythea_battle_versatility" -> "battle_versatility"
 */
function stripHeroPrefix(cardId: string): string {
  for (const prefix of HERO_PREFIXES) {
    if (cardId.startsWith(prefix)) {
      return cardId.slice(prefix.length);
    }
  }
  return cardId;
}

/**
 * Inset fraction for sprite extraction.
 * Official 1000x1400 spritesheets have rounded cards with dark fill between them
 * (up to 18px diagonal dark corner on tactics.png = 1.8% of width).
 * 2.0% on each edge clips cleanly past all dark scan corners while preserving full art.
 */
export const SPRITE_INSET_FRACTION = 0.02;

/**
 * Validate split sheet part metadata: non-empty file, positive dimensions/grid bounds,
 * non-negative rowStart, and non-overlapping row spans.
 */
function areSheetPartsValid(parts: SheetPartInfo[]): boolean {
  for (const part of parts) {
    if (
      typeof part.file !== "string" ||
      part.file.trim().length === 0 ||
      !Number.isFinite(part.width) ||
      part.width <= 0 ||
      !Number.isFinite(part.height) ||
      part.height <= 0 ||
      !Number.isInteger(part.cols) ||
      part.cols <= 0 ||
      !Number.isInteger(part.rows) ||
      part.rows <= 0 ||
      !Number.isInteger(part.rowStart) ||
      part.rowStart < 0
    ) {
      return false;
    }
  }

  const ordered = [...parts].sort((a, b) => a.rowStart - b.rowStart);
  for (let i = 1; i < ordered.length; i++) {
    const previous = ordered[i - 1]!;
    const current = ordered[i]!;
    if (previous.rowStart + previous.rows > current.rowStart) {
      return false;
    }
  }

  return true;
}

/**
 * Resolve a card's logical row and column to its backing sheet file, dimensions, and physical row.
 * Falls back to the parent sheet when `parts` is absent or empty for legacy atlas compatibility.
 */
function resolveCardSheetAndRow(
  sheet: SheetInfo,
  logicalRow: number,
  col: number
): ResolvedCardSheet | null {
  const rowSpan = sheet.hasEvenOddLayout ? 2 : 1;
  const physicalRow = sheet.hasEvenOddLayout ? logicalRow * 2 : logicalRow;

  if (!sheet.parts || sheet.parts.length === 0) {
    if (
      physicalRow < 0 ||
      physicalRow + rowSpan > sheet.rows ||
      col < 0 ||
      col >= sheet.cols
    ) {
      return null;
    }
    return {
      file: sheet.file,
      width: sheet.width,
      height: sheet.height,
      physicalRow,
    };
  }

  if (!areSheetPartsValid(sheet.parts)) return null;

  const part = sheet.parts.find(
    (candidate) =>
      physicalRow >= candidate.rowStart &&
      physicalRow + rowSpan <= candidate.rowStart + candidate.rows
  );
  if (!part || col < 0 || col >= part.cols) return null;

  return {
    file: part.file,
    width: part.width,
    height: part.height,
    physicalRow: physicalRow - part.rowStart,
  };
}

/**
 * Source-pixel crop rectangle for a sprite after applying corner-clipping inset.
 */
export interface InsetSpriteSourceRect {
  sx: number;
  sy: number;
  sw: number;
  sh: number;
  aspectRatio: number;
}

/**
 * Compute the inset source rectangle shared by CSS background-position and Canvas drawImage.
 */
export function getInsetSpriteSourceRect(spriteData: SpriteData): InsetSpriteSourceRect {
  const insetX = spriteData.spriteWidth * SPRITE_INSET_FRACTION;
  const insetY = spriteData.spriteHeight * SPRITE_INSET_FRACTION;
  const sw = spriteData.spriteWidth - 2 * insetX;
  const sh = spriteData.spriteHeight - 2 * insetY;

  return {
    sx: spriteData.col * spriteData.spriteWidth + insetX,
    sy: spriteData.row * spriteData.rowHeight + insetY,
    sw,
    sh,
    aspectRatio: sw / sh,
  };
}

/**
 * Build raw sprite metadata for a resolved card or unit sheet entry.
 */
function buildSpriteData(
  sheet: SheetInfo,
  resolved: ResolvedCardSheet,
  col: number
): SpriteData {
  // For sheets with even/odd layout, a full card spans 2 rows (artwork + text)
  const fullCardHeight = sheet.hasEvenOddLayout ? sheet.cardHeight * 2 : sheet.cardHeight;

  return {
    src: assetUrl(resolved.file),
    spriteWidth: sheet.cardWidth,
    spriteHeight: fullCardHeight,
    col,
    row: resolved.physicalRow,
    rowHeight: sheet.cardHeight, // Base row height for Y calculation
    sheetWidth: resolved.width,
    sheetHeight: resolved.height,
  };
}

/**
 * Compute sprite style for a single card (internal helper, called at load time)
 * Applies a small inset to clip past the dark corners in spritesheets.
 */
function computeSpriteStyle(
  sheet: SheetInfo,
  position: CardPosition,
  displayHeight: number
): CardSpriteStyle | null {
  const resolved = resolveCardSheetAndRow(sheet, position.row, position.col);
  if (!resolved) return null;

  const rect = getInsetSpriteSourceRect(buildSpriteData(sheet, resolved, position.col));
  const displayWidth = displayHeight * rect.aspectRatio;

  // Scale factor based on visible area
  const scale = displayHeight / rect.sh;

  // Calculate background position (negative because CSS background-position)
  const bgX = rect.sx * scale;
  const bgY = rect.sy * scale;

  // Calculate scaled background size
  const bgWidth = resolved.width * scale;
  const bgHeight = resolved.height * scale;

  return {
    backgroundImage: `url(${assetUrl(resolved.file)})`,
    backgroundPosition: `-${bgX}px -${bgY}px`,
    backgroundSize: `${bgWidth}px ${bgHeight}px`,
    width: `${displayWidth}px`,
    height: `${displayHeight}px`,
  };
}

/**
 * Precompute all sprite styles for every card in the atlas.
 * Called once at load time to populate the caches.
 */
function precomputeAllStyles(atlasData: AtlasData, displayHeight: number): void {
  const categories: CardCategory[] = ["basic_actions", "advanced_actions", "spells", "artifacts", "wound"];

  for (const category of categories) {
    const sheet = atlasData.sheets[category];
    const cards = atlasData.cards[category];

    if (!sheet || !cards) continue;

    for (const [cardId, position] of Object.entries(cards)) {
      // Skip description entries (start with _)
      if (cardId.startsWith("_")) continue;
      if (!position || typeof position !== "object" || !("col" in position)) continue;

      // Compute and cache sprite style
      const style = computeSpriteStyle(sheet, position, displayHeight);
      if (style) spriteStyleCache.set(cardId, style);
    }
  }
  // Hero-prefixed cards (e.g., "arythea_march") are handled at lookup time
  // via stripHeroPrefix() - no need to precompute all combinations
}

// Default display height for units (shorter than deed cards)
const UNIT_DEFAULT_HEIGHT = 140;

// Default display height for tactics (same as deed cards)
const TACTIC_DEFAULT_HEIGHT = 180;

const UNIT_SHEET_TYPES = ["elite", "regular"] as const;

/**
 * Precompute all unit sprite styles.
 * Units have a different structure in atlas.json (nested by type with sheet reference).
 */
function precomputeUnitStyles(atlasData: AtlasData, displayHeight: number): void {
  for (const unitType of UNIT_SHEET_TYPES) {
    const units = atlasData.units[unitType];
    if (!units) continue;

    for (const [unitId, position] of Object.entries(units)) {
      // Skip description entries
      if (unitId.startsWith("_")) continue;
      if (!position || typeof position !== "object" || !("sheet" in position)) continue;

      const sheet = atlasData.sheets[position.sheet];
      if (!sheet) continue;

      // Create a CardPosition-compatible object for computeSpriteStyle
      const cardPosition: CardPosition = {
        col: position.col,
        row: position.row,
        color: unitType === "elite" ? "gold" : "silver",
      };

      const style = computeSpriteStyle(sheet, cardPosition, displayHeight);
      if (style) unitSpriteStyleCache.set(unitId, style);
    }
  }
}

/**
 * Precompute all tactic sprite styles.
 */
function precomputeTacticStyles(atlasData: AtlasData, displayHeight: number): void {
  const sheet = atlasData.sheets["tactics"];
  const tactics = atlasData.cards["tactics"];

  if (!sheet || !tactics) return;

  for (const [tacticId, position] of Object.entries(tactics)) {
    // Skip description entries
    if (tacticId.startsWith("_")) continue;
    if (!position || typeof position !== "object" || !("col" in position)) continue;

    const style = computeSpriteStyle(sheet, position, displayHeight);
    if (style) tacticSpriteStyleCache.set(tacticId, style);
  }
}

/**
 * Compute sprite style for an icon (not a card - uses iconWidth/iconHeight)
 */
function computeIconSpriteStyle(
  sheet: IconSheetInfo,
  position: IconPosition,
  displayHeight: number
): CardSpriteStyle {
  // Calculate aspect ratio and display width
  const aspectRatio = sheet.iconWidth / sheet.iconHeight;
  const displayWidth = displayHeight * aspectRatio;

  // Calculate scale factor
  const scale = displayHeight / sheet.iconHeight;

  // Calculate background position (negative because CSS background-position)
  const bgX = position.col * sheet.iconWidth * scale;
  const bgY = position.row * sheet.iconHeight * scale;

  // Calculate scaled background size
  const bgWidth = sheet.width * scale;
  const bgHeight = sheet.height * scale;

  return {
    backgroundImage: `url(${assetUrl(sheet.file)})`,
    backgroundPosition: `-${bgX}px -${bgY}px`,
    backgroundSize: `${bgWidth}px ${bgHeight}px`,
    width: `${displayWidth}px`,
    height: `${displayHeight}px`,
  };
}

/**
 * Precompute all crystal icon sprite styles.
 */
function precomputeCrystalStyles(atlasData: RawAtlasData, displayHeight: number): void {
  const sheet = atlasData.sheets["crystals"] as IconSheetInfo | undefined;
  const crystals = atlasData.icons?.crystals;

  if (!sheet || !crystals) return;

  for (const [crystalColor, position] of Object.entries(crystals)) {
    // Skip description entries
    if (crystalColor.startsWith("_")) continue;
    if (!position || typeof position !== "object" || !("col" in position)) continue;

    const style = computeIconSpriteStyle(sheet, position, displayHeight);
    crystalSpriteStyleCache.set(crystalColor, style);
  }
}

/**
 * Load the atlas and precompute all sprite styles.
 * This is the only function that accesses the raw JSON data.
 */
export async function loadAtlas(): Promise<void> {
  if (atlasLoaded) return;
  if (atlasLoadPromise) return atlasLoadPromise;
  const generation = atlasLoadGeneration;

  atlasLoadPromise = (async () => {
    try {
      const response = await fetch(assetUrl("atlas.json"));
      const rawData = (await response.json()) as RawAtlasData;

      if (generation !== atlasLoadGeneration || atlasLoaded) return;

      // Cast to AtlasData for card/unit/tactic functions (they only access SheetInfo sheets)
      const atlasData = rawData as unknown as AtlasData;

      // Precompute all styles at the default display height used by FloatingHand
      // Additional heights can be computed on-demand if needed
      precomputeAllStyles(atlasData, 180);

      // Precompute unit styles at their default height
      precomputeUnitStyles(atlasData, UNIT_DEFAULT_HEIGHT);

      // Precompute tactic styles at their default height
      precomputeTacticStyles(atlasData, TACTIC_DEFAULT_HEIGHT);

      // Precompute crystal icon styles at their default height (uses raw data for icon sheets)
      precomputeCrystalStyles(rawData, CRYSTAL_DEFAULT_HEIGHT);

      // Store the atlas data for sprite info lookups
      storedAtlasData = atlasData;

      atlasLoaded = true;
      notifyAtlasListeners();
    } finally {
      if (generation === atlasLoadGeneration) {
        atlasLoadPromise = null;
      }
    }
  })();

  return atlasLoadPromise;
}

/**
 * Clear loaded atlas metadata and precomputed sprite caches (used by tests to
 * isolate sequential atlas fixture loads within the same process, mirroring `disposeAllTextures`).
 */
export function resetAtlasCache(): void {
  atlasLoadGeneration += 1;
  atlasLoadPromise = null;
  spriteStyleCache.clear();
  unitSpriteStyleCache.clear();
  tacticSpriteStyleCache.clear();
  crystalSpriteStyleCache.clear();
  storedAtlasData = null;
  atlasLoaded = false;
  notifyAtlasListeners();
}

function collectAtlasSheetFiles(includeSheet?: (sheetKey: string) => boolean): string[] {
  if (!atlasLoaded || !storedAtlasData) return [];

  const sheetFiles = Object.entries(storedAtlasData.sheets)
    .filter(([sheetKey]) => includeSheet?.(sheetKey) ?? true)
    .flatMap(([, sheet]) => {
      if (sheet.parts && sheet.parts.length > 0) {
        return areSheetPartsValid(sheet.parts) ? sheet.parts.map((part) => part.file) : [];
      }
      return [sheet.file];
    });
  return [...new Set(sheetFiles)];
}

/**
 * Return every atlas sheet file after atlas metadata has been loaded.
 * Sheets with non-empty valid `parts` emit their part files instead of the parent sheet.
 */
export function getAtlasSheetFiles(): string[] {
  return collectAtlasSheetFiles();
}

/**
 * Return atlas sheet files worth warming into PixiJS's texture cache after the
 * board intro finishes. Excludes `tactics`, which is pure-DOM (rendered by
 * `TacticRow`/`HeroMat` before `phase === "complete"`) and never drawn by Pixi;
 * warming it into Pixi afterwards would redundantly decode a 38MB PNG.
 */
export function getBackgroundWarmSheetFiles(): string[] {
  return collectAtlasSheetFiles((sheetKey) => sheetKey !== "tactics");
}

/**
 * Get CSS styles to display a card from the sprite sheet.
 * Returns precomputed styles from cache - O(1) Map lookup.
 */
export function getCardSpriteStyle(cardId: CardId, displayHeight: number = 180): CardSpriteStyle | null {
  if (!atlasLoaded) return null;

  const id = cardId as string;

  // Try exact match first
  let style = spriteStyleCache.get(id);
  if (style) {
    // If requested height matches cached height (180), return directly
    if (displayHeight === 180) {
      return style;
    }
    // Otherwise scale the cached style to the requested height
    return scaleStyle(style, 180, displayHeight);
  }

  // Try without hero prefix
  const baseId = stripHeroPrefix(id);
  style = spriteStyleCache.get(baseId);
  if (style) {
    if (displayHeight === 180) {
      return style;
    }
    return scaleStyle(style, 180, displayHeight);
  }

  return null;
}

/**
 * Scale a precomputed style to a different display height
 */
function scaleStyle(style: CardSpriteStyle, fromHeight: number, toHeight: number): CardSpriteStyle {
  const scaleFactor = toHeight / fromHeight;

  // Parse the numeric values from the style strings
  const parsePixels = (s: string) => parseFloat(s.replace("px", ""));

  const oldWidth = parsePixels(style.width);
  const oldBgSize = style.backgroundSize.split(" ").map(parsePixels);
  const oldBgPos = style.backgroundPosition.split(" ").map(s => parseFloat(s.replace("px", "")));

  const bgPosX = oldBgPos[0] ?? 0;
  const bgPosY = oldBgPos[1] ?? 0;
  const bgSizeW = oldBgSize[0] ?? 0;
  const bgSizeH = oldBgSize[1] ?? 0;

  return {
    backgroundImage: style.backgroundImage,
    backgroundPosition: `${bgPosX * scaleFactor}px ${bgPosY * scaleFactor}px`,
    backgroundSize: `${bgSizeW * scaleFactor}px ${bgSizeH * scaleFactor}px`,
    width: `${oldWidth * scaleFactor}px`,
    height: `${toHeight}px`,
  };
}

/**
 * Which kind of card this is, or null before the atlas loads.
 */
export function getCardCategory(cardId: CardId): CardCategory | null {
  if (!storedAtlasData) return null;
  const cards = storedAtlasData.cards;
  const ids = [cardId as string, stripHeroPrefix(cardId)];
  const categories = Object.keys(cards) as CardCategory[];
  return categories.find((category) => ids.some((id) => id in cards[category])) ?? null;
}

/**
 * Get CSS styles to display a unit from the sprite sheet.
 * Returns precomputed styles from cache - O(1) Map lookup.
 *
 * Note: For "heroes" unit, the atlas has heroes_1, heroes_2, heroes_3, heroes_4.
 * Pass the specific variant ID (e.g., "heroes_1") or just "heroes" for the first variant.
 */
export function getUnitSpriteStyle(unitId: UnitId, displayHeight: number = UNIT_DEFAULT_HEIGHT): CardSpriteStyle | null {
  if (!atlasLoaded) return null;

  const id = unitId as string;

  // Try exact match first
  let style = unitSpriteStyleCache.get(id);

  // For "heroes" unit type, try heroes_1 as fallback
  if (!style && id === "heroes") {
    style = unitSpriteStyleCache.get("heroes_1");
  }

  if (!style) return null;

  // If requested height matches cached height, return directly
  if (displayHeight === UNIT_DEFAULT_HEIGHT) {
    return style;
  }

  // Otherwise scale the cached style to the requested height
  return scaleStyle(style, UNIT_DEFAULT_HEIGHT, displayHeight);
}

/**
 * Get CSS styles to display a tactic from the sprite sheet.
 * Returns precomputed styles from cache - O(1) Map lookup.
 */
export function getTacticSpriteStyle(tacticId: TacticId, displayHeight: number = TACTIC_DEFAULT_HEIGHT): CardSpriteStyle | null {
  if (!atlasLoaded) return null;

  const id = tacticId as string;
  const style = tacticSpriteStyleCache.get(id);

  if (!style) return null;

  // If requested height matches cached height, return directly
  if (displayHeight === TACTIC_DEFAULT_HEIGHT) {
    return style;
  }

  // Otherwise scale the cached style to the requested height
  return scaleStyle(style, TACTIC_DEFAULT_HEIGHT, displayHeight);
}

/** Valid crystal colors for getCrystalSpriteStyle */
export type CrystalColor = "white" | "green" | "red" | "blue";

/**
 * Get CSS styles to display a crystal icon from the sprite sheet.
 * Returns precomputed styles from cache - O(1) Map lookup.
 */
export function getCrystalSpriteStyle(color: CrystalColor, displayHeight: number = CRYSTAL_DEFAULT_HEIGHT): CardSpriteStyle | null {
  if (!atlasLoaded) return null;

  const style = crystalSpriteStyleCache.get(color);
  if (!style) return null;

  // If requested height matches cached height, return directly
  if (displayHeight === CRYSTAL_DEFAULT_HEIGHT) {
    return style;
  }

  // Otherwise scale the cached style to the requested height
  return scaleStyle(style, CRYSTAL_DEFAULT_HEIGHT, displayHeight);
}

/**
 * Get raw sprite data for a card (spell, AA, etc) for use with SpriteImage component.
 */
export function getCardSpriteData(cardId: CardId): SpriteData | null {
  if (!atlasLoaded || !storedAtlasData) return null;

  const id = cardId as string;
  const baseId = stripHeroPrefix(id);

  // Search through card categories
  const categories: CardCategory[] = ["basic_actions", "advanced_actions", "spells", "artifacts", "wound"];

  for (const category of categories) {
    const cards = storedAtlasData.cards[category];
    const position = cards?.[id] || cards?.[baseId];

    if (position && typeof position === "object" && "col" in position) {
      const sheet = storedAtlasData.sheets[category];
      if (!sheet) continue;

      const resolved = resolveCardSheetAndRow(sheet, position.row, position.col);
      if (!resolved) return null;

      return buildSpriteData(sheet, resolved, position.col);
    }
  }

  return null;
}

function findUnitPosition(unitId: string): UnitPosition | null {
  if (!storedAtlasData || unitId.startsWith("_")) return null;
  // Match precomputeUnitStyles' iteration order so the last entry wins on duplicate IDs.
  let match: UnitPosition | null = null;

  for (const unitType of UNIT_SHEET_TYPES) {
    const units = storedAtlasData.units[unitType];
    const position = units?.[unitId];
    if (position && typeof position === "object" && "sheet" in position) {
      match = position;
    }
  }

  return match;
}

/**
 * Get raw sprite data for a unit for canvas or image rendering.
 * Falls back from `"heroes"` to `"heroes_1"` to match `getUnitSpriteStyle`.
 */
export function getUnitSpriteData(unitId: UnitId): SpriteData | null {
  if (!atlasLoaded || !storedAtlasData) return null;

  const id = unitId as string;
  let position = findUnitPosition(id);
  if (!position && id === "heroes") {
    position = findUnitPosition("heroes_1");
  }
  if (!position) return null;

  const sheet = storedAtlasData.sheets[position.sheet];
  if (!sheet) return null;

  const resolved = resolveCardSheetAndRow(sheet, position.row, position.col);
  if (!resolved) return null;

  return buildSpriteData(sheet, resolved, position.col);
}

const BASIC_MANA_COLOR_SET: ReadonlySet<string> = new Set<BasicManaColor>([
  MANA_RED,
  MANA_BLUE,
  MANA_GREEN,
  MANA_WHITE,
]);

/** Static fallback colors for standard basic actions before atlas.json finishes loading (or in headless tests). */
const FALLBACK_CARD_MANA_COLORS: Readonly<Record<string, BasicManaColor>> = {
  [CARD_MARCH]: MANA_GREEN,
  tranquility: MANA_GREEN,
  concentration: MANA_GREEN,
  swiftness: MANA_WHITE,
  promise: MANA_WHITE,
  mana_draw: MANA_WHITE,
  stamina: MANA_BLUE,
  crystallize: MANA_BLUE,
  determination: MANA_BLUE,
  [CARD_RAGE]: MANA_RED,
  threaten: MANA_RED,
  improvisation: MANA_RED,
};

/** Static fallback dual-color powering metadata for UE advanced actions (atlas.json is gitignored). */
const FALLBACK_DUAL_CARD_MANA_COLORS: Readonly<Record<string, readonly BasicManaColor[]>> = {
  power_of_crystals: [MANA_GREEN, MANA_BLUE],
  explosive_bolt: [MANA_WHITE, MANA_RED],
  rush_of_adrenaline: [MANA_RED, MANA_GREEN],
  chilling_stare: [MANA_BLUE, MANA_WHITE],
};

function findCardPosition(id: string, baseId: string): CardPosition | null {
  if (!atlasLoaded || !storedAtlasData) return null;
  const coloredCategories = ["basic_actions", "advanced_actions", "spells"] as const;
  for (const category of coloredCategories) {
    const cards = storedAtlasData.cards[category];
    const position = cards?.[id] || cards?.[baseId];
    if (position && typeof position === "object" && "color" in position) {
      return position;
    }
  }
  return null;
}

/**
 * Look up all printed basic mana colors that can power a card (1 color for standard cards,
 * 2 colors in printed order for Ultimate Edition dual-color advanced actions).
 * Returns an empty array for artifacts, wounds, or unknown cards.
 */
export function getCardManaColors(cardId: CardId): readonly BasicManaColor[] {
  const id = cardId as string;
  const baseId = stripHeroPrefix(id);
  const position = findCardPosition(id, baseId);

  if (position && Array.isArray(position.colors)) {
    const parsed: BasicManaColor[] = [];
    for (const raw of position.colors) {
      const normalized = raw.toLowerCase();
      if (BASIC_MANA_COLOR_SET.has(normalized)) {
        const color = normalized as BasicManaColor;
        if (!parsed.includes(color)) parsed.push(color);
      }
    }
    if (parsed.length > 0) return parsed;
  }

  // Prefer tracked dual-color metadata over legacy single-color atlas.json entries.
  const dualFallback = FALLBACK_DUAL_CARD_MANA_COLORS[id] ?? FALLBACK_DUAL_CARD_MANA_COLORS[baseId];
  if (dualFallback) return dualFallback;

  if (position) {
    const rawColor = position.color.toLowerCase();
    if (BASIC_MANA_COLOR_SET.has(rawColor)) {
      return [rawColor as BasicManaColor];
    }
  }

  const singleFallback = FALLBACK_CARD_MANA_COLORS[id] ?? FALLBACK_CARD_MANA_COLORS[baseId];
  return singleFallback ? [singleFallback] : [];
}

/**
 * Look up the printed mana color required to power a card (basic action, advanced action, or spell).
 * Returns null for dual-color cards, artifacts, wounds, or unknown cards without a single basic mana color.
 */
export function getCardManaColor(cardId: CardId): BasicManaColor | null {
  const colors = getCardManaColors(cardId);
  const [only] = colors;
  return colors.length === 1 && only ? only : null;
}

/**
 * Get raw sprite data for a tactic card for canvas or image rendering.
 */
export function getTacticSpriteData(tacticId: TacticId): SpriteData | null {
  if (!atlasLoaded || !storedAtlasData) return null;

  const id = tacticId as string;
  if (id.startsWith("_")) return null;

  const sheet = storedAtlasData.sheets["tactics"];
  const position = storedAtlasData.cards["tactics"]?.[id];
  if (!sheet || !position || typeof position !== "object" || !("col" in position)) {
    return null;
  }

  const resolved = resolveCardSheetAndRow(sheet, position.row, position.col);
  if (!resolved) return null;

  return buildSpriteData(sheet, resolved, position.col);
}
