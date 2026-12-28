/**
 * GameIcon - Renders game icons from individual PNG files
 *
 * These are the core game icons used throughout the UI:
 * - attack (fist)
 * - block (shield)
 * - fortified (tower)
 * - fame (red banner)
 * - heal (heart)
 * - spell (scroll)
 * - influence (speech bubble)
 * - Enemy abilities: swift, brutal, poison, paralyze, summon, cumbersome, unfortified
 * - Resistances: fire_resist, ice_resist, physical_resist
 */

import { assetUrl } from "../../assets/assetPaths";
import {
  TableGlyph,
  TABLE_GLYPH_ATTACK,
  TABLE_GLYPH_BLOCK,
  TABLE_GLYPH_FORTIFIED,
  TABLE_GLYPH_HEAL,
  TABLE_GLYPH_INFLUENCE,
  TABLE_GLYPH_MANA,
  TABLE_GLYPH_UNFORTIFIED,
  type TableGlyphName,
} from "../TableGlyph";
import "./GameIcon.css";

export type GameIconType =
  | "attack"
  | "combat"
  | "block"
  | "fortified"
  | "fame"
  | "heal"
  | "spell"
  | "influence"
  | "mana"
  | "end_turn"
  // Enemy abilities
  | "swift"
  | "brutal"
  | "poison"
  | "paralyze"
  | "summon"
  | "cumbersome"
  | "unfortified"
  | "vampiric"
  | "armor"
  | "arcane_immune"
  // Attack elements
  | "fire"
  | "ice"
  | "cold_fire"
  // Resistances
  | "fire_resist"
  | "ice_resist"
  | "physical_resist";

const icon = (file: string): string => assetUrl(`icons/${file}`);

const GLYPH_TYPES: Partial<Record<GameIconType, TableGlyphName>> = {
  attack: TABLE_GLYPH_ATTACK,
  block: TABLE_GLYPH_BLOCK,
  fortified: TABLE_GLYPH_FORTIFIED,
  heal: TABLE_GLYPH_HEAL,
  influence: TABLE_GLYPH_INFLUENCE,
  mana: TABLE_GLYPH_MANA,
  unfortified: TABLE_GLYPH_UNFORTIFIED,
  vampiric: TABLE_GLYPH_HEAL, // TODO: Add dedicated vampiric icon
};

const ICON_PATHS: Partial<Record<GameIconType, string>> = {
  combat: icon("combat.png"),
  fame: icon("fame.png"),
  spell: icon("spell.png"),
  end_turn: icon("end_turn.png"),
  // Enemy abilities
  swift: icon("swift.png"),
  brutal: icon("brutal.png"),
  poison: icon("poison.png"),
  paralyze: icon("paralyze.png"),
  summon: icon("summon.png"),
  cumbersome: icon("cumbersome.png"),
  armor: icon("armor.png"),
  arcane_immune: icon("arcane_immune.png"),
  // Attack elements
  fire: icon("fire_attack.png"),
  ice: icon("ice_attack.png"),
  cold_fire: icon("cold_fire_attack.png"),
  // Resistances
  fire_resist: icon("fire_resist.png"),
  ice_resist: icon("ice_resist.png"),
  physical_resist: icon("physical_resist.png"),
};

/** Preset sizes for responsive icons */
export type GameIconSize = "xs" | "sm" | "md" | "lg" | "xl";

export interface GameIconProps {
  /** The icon type to display */
  type: GameIconType;
  /** Display size - number for pixels, or preset name for responsive em-based sizing */
  size?: number | GameIconSize;
  /** Additional CSS class */
  className?: string;
  /** Title for tooltip */
  title?: string;
}

export function GameIcon({ type, size = "md", className, title }: GameIconProps) {
  // If size is a number, use pixels; otherwise use CSS class for responsive sizing
  const isPixelSize = typeof size === "number";
  const sizeClass = isPixelSize ? "" : `game-icon--size-${size}`;

  const glyph = GLYPH_TYPES[type];
  if (glyph) {
    return (
      <span
        className={`game-icon game-icon--${type} ${sizeClass} ${className ?? ""}`}
        style={isPixelSize ? { width: size, height: size } : undefined}
        title={title ?? type}
      >
        <TableGlyph name={glyph} />
      </span>
    );
  }

  const path = ICON_PATHS[type];

  if (!path) {
    return <span className={`game-icon game-icon--fallback ${className ?? ""}`}>?</span>;
  }

  const style: React.CSSProperties = {
    ...(isPixelSize ? { width: size, height: size } : {}),
    backgroundImage: `url('${path}')`,
    backgroundSize: "contain",
    backgroundPosition: "center",
    backgroundRepeat: "no-repeat",
  };

  return (
    <span
      className={`game-icon game-icon--${type} ${sizeClass} ${className ?? ""}`}
      style={style}
      title={title ?? type}
    />
  );
}
