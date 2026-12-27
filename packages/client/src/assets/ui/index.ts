/**
 * Static ES imports for Wave 2 generated war-table UI assets.
 *
 * Kept out of CSS `url(...)` rules so Bun emits standalone hashed `.webp` files
 * instead of base64-inlining textures into render-blocking CSS bundles.
 */
import tableSurfaceDay from "./table-surface-day.webp";
import tableSurfaceNight from "./table-surface-night.webp";
import plateSlateTexture from "./plate-slate-texture.webp";
import parchmentNoteStrip from "./parchment-note-strip.webp";
import brassCornerFiligree from "./brass-corner-filigree.webp";
import manaSourceAltar from "./mana-source-altar.webp";
import endTurnSealFrame from "./end-turn-seal-frame.webp";
import heroHexBezel from "./hero-hex-bezel.webp";
import crestSunDay from "./crest-sun-day.webp";
import crestMoonNight from "./crest-moon-night.webp";
import combatVignette from "./combat-vignette.webp";
import cardTrayDivider from "./card-tray-divider.webp";

export const UI_ART = {
  tableSurfaceDay,
  tableSurfaceNight,
  plateSlateTexture,
  parchmentNoteStrip,
  brassCornerFiligree,
  manaSourceAltar,
  endTurnSealFrame,
  heroHexBezel,
  crestSunDay,
  crestMoonNight,
  combatVignette,
  cardTrayDivider,
} as const;

const CSS_ASSET_VARS: readonly (readonly [string, string])[] = [
  ["--ui-table-day", tableSurfaceDay],
  ["--ui-table-night", tableSurfaceNight],
  ["--ui-plate-slate", plateSlateTexture],
  ["--ui-parchment-strip", parchmentNoteStrip],
  ["--ui-brass-corner", brassCornerFiligree],
  ["--ui-mana-altar", manaSourceAltar],
  ["--ui-end-turn-seal", endTurnSealFrame],
  ["--ui-hero-bezel", heroHexBezel],
  ["--ui-crest-sun", crestSunDay],
  ["--ui-crest-moon", crestMoonNight],
  ["--ui-combat-vignette", combatVignette],
  ["--ui-card-divider", cardTrayDivider],
];

let installed = false;

/** Publish generated UI art URLs as root CSS custom properties (no CSS base64 bloat). */
export function installUiArtCssVars(): void {
  if (installed || typeof document === "undefined") return;
  installed = true;
  const style = document.documentElement.style;
  for (const [name, url] of CSS_ASSET_VARS) {
    style.setProperty(name, `url("${url}")`);
  }
}
