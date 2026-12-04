import type { SoundEvent } from "../../utils/audioManager";
import type { TrackCategory, LayerType } from "../../utils/ambientMusicManager";

export const SOUND_EVENT_LABELS: Record<SoundEvent, string> = {
  cardHover: "Card Hover",
  cardDeal: "Card Deal",
  cardPlay: "Card Play",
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
