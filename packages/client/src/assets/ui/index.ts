/**
 * Static ES imports for generated war-table UI assets.
 *
 * Kept out of CSS `url(...)` rules so Bun emits standalone hashed `.webp` files
 * instead of base64-inlining textures into render-blocking CSS bundles.
 */
import {
  MANA_BLACK,
  MANA_BLUE,
  MANA_GOLD,
  MANA_GREEN,
  MANA_RED,
  MANA_WHITE,
  type ManaColor,
} from "@mage-knight/shared";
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
import menuCitadelVista from "./menu-citadel-vista.webp";
import crystalSocketHex from "./crystal-socket-hex.webp";
import manaCrystalRed from "./mana-crystal-red.webp";
import manaCrystalBlue from "./mana-crystal-blue.webp";
import manaCrystalGreen from "./mana-crystal-green.webp";
import manaCrystalWhite from "./mana-crystal-white.webp";
import manaCrystalGold from "./mana-crystal-gold.webp";
import manaCrystalBlack from "./mana-crystal-black.webp";
import manaDieBezel from "./mana-die-bezel.webp";
import brassCompassRose from "./brass-compass-rose.webp";
import playedCardMat from "./played-card-mat.webp";
import sitePedestalFrame from "./site-pedestal-frame.webp";
import woundSealMedallion from "./wound-seal-medallion.webp";
import setupPlaqueFrame from "./setup-plaque-frame.webp";
import combatEnemyRing from "./combat-enemy-ring.webp";
import combatDefeatedSeal from "./combat-defeated-seal.webp";
import heroMapRing from "./hero-map-ring.webp";
import overlayBannerPlaque from "./overlay-banner-plaque.webp";
import ctaBrassPlate from "./cta-brass-plate.webp";
import offerCardSocket from "./offer-card-socket.webp";
import victoryCrestEmblem from "./victory-crest-emblem.webp";
import replayChronicleHeader from "./replay-chronicle-header.webp";
import manaSourceTrayFrame from "./mana-source-tray-frame.webp";
import manaDieBezelSlim from "./mana-die-bezel-slim.webp";
import combatTraitChitPlate from "./combat-trait-chit-plate.webp";
import emblemArmor from "./emblem-armor.webp";
import emblemAttackPhysical from "./emblem-attack-physical.webp";
import emblemColdFire from "./emblem-cold-fire.webp";
import emblemDefend from "./emblem-defend.webp";
import emblemFame from "./emblem-fame.webp";
import emblemFire from "./emblem-fire.webp";
import emblemFortified from "./emblem-fortified.webp";
import emblemIce from "./emblem-ice.webp";
import mapCartographyCorner from "./map-cartography-corner.webp";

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
  menuCitadelVista,
  crystalSocketHex,
  manaCrystalRed,
  manaCrystalBlue,
  manaCrystalGreen,
  manaCrystalWhite,
  manaCrystalGold,
  manaCrystalBlack,
  manaDieBezel,
  brassCompassRose,
  playedCardMat,
  sitePedestalFrame,
  woundSealMedallion,
  setupPlaqueFrame,
  combatEnemyRing,
  combatDefeatedSeal,
  heroMapRing,
  overlayBannerPlaque,
  ctaBrassPlate,
  offerCardSocket,
  victoryCrestEmblem,
  replayChronicleHeader,
  manaSourceTrayFrame,
  manaDieBezelSlim,
  combatTraitChitPlate,
  emblemArmor,
  emblemAttackPhysical,
  emblemColdFire,
  emblemDefend,
  emblemFame,
  emblemFire,
  emblemFortified,
  emblemIce,
  mapCartographyCorner,
} as const;

export const MANA_CRYSTAL_ART: Readonly<Record<ManaColor, string>> = {
  [MANA_RED]: manaCrystalRed,
  [MANA_BLUE]: manaCrystalBlue,
  [MANA_GREEN]: manaCrystalGreen,
  [MANA_WHITE]: manaCrystalWhite,
  [MANA_GOLD]: manaCrystalGold,
  [MANA_BLACK]: manaCrystalBlack,
};

export const UI_CSS_ASSET_VARS: readonly (readonly [string, string])[] = [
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
  ["--ui-menu-vista", menuCitadelVista],
  ["--ui-crystal-socket", crystalSocketHex],
  ["--ui-mana-die-bezel", manaDieBezel],
  ["--ui-brass-compass", brassCompassRose],
  ["--ui-played-card-mat", playedCardMat],
  ["--ui-site-pedestal", sitePedestalFrame],
  ["--ui-wound-seal", woundSealMedallion],
  ["--ui-setup-plaque", setupPlaqueFrame],
  ["--ui-overlay-banner", overlayBannerPlaque],
  ["--ui-cta-brass", ctaBrassPlate],
  ["--ui-offer-socket", offerCardSocket],
  ["--ui-replay-header", replayChronicleHeader],
  ["--ui-mana-tray-frame", manaSourceTrayFrame],
  ["--ui-mana-die-bezel-slim", manaDieBezelSlim],
  ["--ui-combat-chit-plate", combatTraitChitPlate],
  ["--ui-map-cartography-corner", mapCartographyCorner],
];

let installed = false;

/** Publish generated UI art URLs as root CSS custom properties (no CSS base64 bloat). */
export function installUiArtCssVars(): void {
  if (installed || typeof document === "undefined") return;
  installed = true;
  const style = document.documentElement.style;
  for (const [name, url] of UI_CSS_ASSET_VARS) {
    style.setProperty(name, `url("${url}")`);
  }
}
