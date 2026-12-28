import { memo } from "react";

/**
 * Flat glyphs for the things a Mage Knight spends and does, drawn after the
 * symbols in the corner of every card (boot, head, crossed sword, shield).
 * They take the colour of the text beside them.
 */

export const TABLE_GLYPH_MOVE = "move" as const;
export const TABLE_GLYPH_INFLUENCE = "influence" as const;
export const TABLE_GLYPH_ATTACK = "attack" as const;
export const TABLE_GLYPH_BLOCK = "block" as const;
export const TABLE_GLYPH_RANGED = "ranged" as const;
export const TABLE_GLYPH_SIEGE = "siege" as const;
export const TABLE_GLYPH_WOUND = "wound" as const;
export const TABLE_GLYPH_HEAL = "heal" as const;
export const TABLE_GLYPH_UNDO = "undo" as const;
export const TABLE_GLYPH_REST = "rest" as const;
export const TABLE_GLYPH_FORTIFIED = "fortified" as const;
export const TABLE_GLYPH_UNFORTIFIED = "unfortified" as const;
export const TABLE_GLYPH_MANA = "mana" as const;

const GLYPH_PATHS = {
  [TABLE_GLYPH_MOVE]: "M8 2.5h6.5v9.2l5.2 2.6c1.4.7 2.3 2 2.3 3.6V21H11l-1.6-2H8v2H3.5v-4.2c0-1 .4-1.9 1.1-2.6L8 11z",
  [TABLE_GLYPH_INFLUENCE]: "M11.5 2.5c-4.6 0-8 3.2-8 7.4 0 2.6 1.1 4.6 3 6v5.6h7.8v-3h2.2c1.2 0 2-.8 2-2v-2.3h1.6c.8 0 1.2-.8.8-1.5l-2-3.3c0-4-3-6.9-7.4-6.9z",
  [TABLE_GLYPH_ATTACK]: "M21.5 2.5l-1.2 5.2-8.9 8.9 1.5 1.5-1.6 1.6-2.2-2.2-3 3.1c.2.6 0 1.3-.5 1.7-.8.8-2.1.8-2.8 0-.8-.7-.8-2 0-2.8.4-.5 1.1-.7 1.7-.5l3.1-3-2.2-2.2L7 12.2l1.5 1.5 8.9-9z",
  [TABLE_GLYPH_BLOCK]: "M12 2.2l8.2 3v6.3c0 4.9-3.3 8.4-8.2 10.3-4.9-1.9-8.2-5.4-8.2-10.3V5.2z",
  [TABLE_GLYPH_RANGED]: "M21.5 2.5l-1.8 7-2.1-2.1-9 9 .7 2.6-2.8 2.8-1.2-4.1-4.1-1.2L4 13.7l2.6.7 9-9-2.1-2.1z",
  [TABLE_GLYPH_SIEGE]: "M4 2.8h3.4v2.6h2.8V2.8h3.6v2.6h2.8V2.8H20v6.4l-2 2v10h-4v-4.4c0-1.2-.9-2-2-2s-2 .8-2 2v4.4H6v-10l-2-2z",
  [TABLE_GLYPH_WOUND]: "M12 2.2c4 5.2 6.8 9 6.8 12.6 0 3.9-3 7-6.8 7s-6.8-3.1-6.8-7C5.2 11.2 8 7.4 12 2.2z",
  [TABLE_GLYPH_HEAL]: "M12 21C6 16.6 2.8 13 2.8 9c0-2.9 2.1-5 4.8-5 1.8 0 3.5 1 4.4 2.6C12.9 5 14.6 4 16.4 4c2.7 0 4.8 2.1 4.8 5 0 4-3.2 7.6-9.2 12z",
  [TABLE_GLYPH_UNDO]: "M9.5 3.5v4.2h4.2c4 0 7.1 2.9 7.1 6.7s-3.1 6.7-7.1 6.7H6v-2.9h7.7c2.4 0 4.2-1.6 4.2-3.8s-1.8-3.8-4.2-3.8H9.5v4.2L2.8 9.1z",
  [TABLE_GLYPH_REST]: "M12 3.2L22.5 20.5h-21zm0 6.6l-4.2 8h8.4z",
  [TABLE_GLYPH_FORTIFIED]: "M4 3h3v3h2.2V3h5.6v3H17V3h3v6.2l-1.8 1.8V21H5.8V11L4 9.2zM10.5 14.5a1.5 1.5 0 0 1 3 0V21h-3z",
  [TABLE_GLYPH_UNFORTIFIED]: "M4 3h3v3h2.2V3h5.6v3H17V3h3v6.2l-1.8 1.8V21h-5.6l1.3-3.6-3-2.5 1.9-4.1L9.6 13l2.2 2-1.4 6H5.8V11L4 9.2z",
  [TABLE_GLYPH_MANA]: "M12 2.2l2.6 6.2 6.6 3.6-6.6 3.6-2.6 6.2-2.6-6.2-6.6-3.6 6.6-3.6zM12 8.2L10.3 12l1.7 3.8 1.7-3.8z",
} as const;

export type TableGlyphName = keyof typeof GLYPH_PATHS;

interface TableGlyphProps {
  readonly name: TableGlyphName;
  readonly className?: string;
}

export const TableGlyph = memo(function TableGlyph({ name, className }: TableGlyphProps) {
  return (
    <svg
      className={className ? `table-glyph ${className}` : "table-glyph"}
      viewBox="0 0 24 24"
      width="1em"
      height="1em"
      fill="currentColor"
      fillRule="evenodd"
      aria-hidden="true"
      focusable="false"
    >
      <path d={GLYPH_PATHS[name]} />
    </svg>
  );
});
