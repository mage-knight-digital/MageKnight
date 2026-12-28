import { ALL_MANA_COLORS, type ManaColor } from "@mage-knight/shared";
import type { ManaPieceVariant } from "../ManaPiece";
import {
  TABLE_GLYPH_ATTACK,
  TABLE_GLYPH_BLOCK,
  TABLE_GLYPH_HEAL,
  TABLE_GLYPH_INFLUENCE,
  TABLE_GLYPH_MOVE,
  type TableGlyphName,
} from "../TableGlyph";

export type ChoicePicture =
  | { readonly kind: "mana"; readonly color: ManaColor }
  | { readonly kind: "glyph"; readonly name: TableGlyphName };

const GLYPH_WORDS: ReadonlyArray<readonly [RegExp, TableGlyphName]> = [
  [/\battack\b/i, TABLE_GLYPH_ATTACK],
  [/\bblock\b/i, TABLE_GLYPH_BLOCK],
  [/\bmove\b/i, TABLE_GLYPH_MOVE],
  [/\binfluence\b/i, TABLE_GLYPH_INFLUENCE],
  [/\bheal(?:ing)?\b/i, TABLE_GLYPH_HEAL],
];

/**
 * Pick the symbol to show beside an engine-written choice. Returns null when
 * the text names no single resource, so the plate shows words alone.
 */
export function getChoicePicture(text: string): ChoicePicture | null {
  const colors = ALL_MANA_COLORS.filter((color) =>
    new RegExp(`\\b${color}\\b(?= (?:mana|crystal|die))`, "i").test(text),
  );
  const color = colors[0];
  if (color && colors.length === 1) return { kind: "mana", color };

  const matches = GLYPH_WORDS.filter(([word]) => word.test(text));
  const match = matches[0];
  return match && matches.length === 1 ? { kind: "glyph", name: match[1] } : null;
}

/** Visually separate faceted crystals from carved dice and loose mana tokens on ChoicePlates. */
export function getChoiceManaVariant(text: string): ManaPieceVariant {
  if (/\bcrystal\b/i.test(text)) return "crystal";
  if (/\bdie\b/i.test(text)) return "die";
  return "token";
}
