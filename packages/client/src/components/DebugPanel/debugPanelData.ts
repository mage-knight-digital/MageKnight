import type { SoundEvent } from "../../utils/audioManager";
import type { TrackCategory, LayerType } from "../../utils/ambientMusicManager";

export const SOUND_EVENT_LABELS: Record<SoundEvent, string> = {
  cardHover: "Card Hover",
  cardDeal: "Card Deal",
  cardPlay: "Card Play",
  cardStage: "Card Stage",
  cardCancel: "Card Cancel",
  manaInfuse: "Mana Infuse",
  manaDiceRoll: "Mana Dice Roll",
  tallyTick: "Tally Tick",
  uiClick: "UI Click",
  uiUndo: "UI Undo",
  turnSeal: "Turn Seal",
  combatHitPhysical: "Combat Hit (Physical)",
  combatHitFire: "Combat Hit (Fire)",
  combatHitIce: "Combat Hit (Ice)",
  combatHitColdFire: "Combat Hit (Cold Fire)",
  combatHitSiege: "Combat Hit (Siege)",
  combatBlock: "Combat Block",
  combatWound: "Combat Wound",
  combatDefeat: "Combat Defeat",
  combatVictory: "Combat Victory",
  heroStep: "Hero Step",
  tileReveal: "Tile Reveal",
  conquestStamp: "Conquest Stamp",
  dayNightShift: "Day / Night Shift",
  levelUp: "Level Up",
  offerAcquire: "Offer Acquire",
  marchLaunch: "March Launch",
  pageTurn: "Page Turn",
  combatEnter: "Combat Enter",
  combatPhaseShift: "Combat Phase Shift",
  enemySlam: "Enemy Slam",
  drawerOpen: "Drawer Open",
  drawerClose: "Drawer Close",
  roundAdvance: "Round Advance",
};

export const CATEGORY_LABELS: Record<TrackCategory, string> = {
  pad: "Pads",
  strings: "Strings",
  piano: "Piano",
  guitar: "Guitar",
  mallets: "Mallets",
  nature: "Nature",
};

export const LAYER_LABELS: Record<LayerType, string> = {
  music: "Music",
  nature: "Nature",
};
