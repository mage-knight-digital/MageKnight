/**
 * Client presentation helpers for city shield stacks.
 *
 * City Leader ownership is authoritative from the Rust engine (`ClientSite.owner`
 * on conquered cities) — the client never recomputes leader tie-breaks.
 */

import {
  HERO_ARYTHEA,
  HERO_BRAEVALAR,
  HERO_GOLDYX,
  HERO_KRANG,
  HERO_NOROWAS,
  HERO_TOVAK,
  HERO_WOLFHAWK,
  type ClientPlayer,
  type HeroId,
} from "@mage-knight/shared";
import { getHeroDisplayName } from "../components/Setup/heroMeta";

export interface ShieldAppearance {
  readonly displayName: string;
  readonly initial: string;
  readonly fillColor: number;
  readonly colorHex: string;
}

export interface CityShieldEntry extends ShieldAppearance {
  readonly playerId: string;
  readonly count: number;
  readonly isLeader: boolean;
  readonly firstIndex: number;
}

/**
 * Flat heraldic fill colors + CSS swatch hex strings for all 7 playable heroes.
 * Separate from `PortalEffect.HERO_COLORS`, which stores 3-stop particle glow
 * tuples and omits expansion heroes like Krang.
 */
const HERO_SHIELD_PALETTE: Record<HeroId, { fillColor: number; colorHex: string }> = {
  [HERO_ARYTHEA]: { fillColor: 0xb52b2b, colorHex: "#c93b3b" },
  [HERO_TOVAK]: { fillColor: 0x3b6fa8, colorHex: "#4d86c4" },
  [HERO_GOLDYX]: { fillColor: 0x2f8a5b, colorHex: "#3ca670" },
  [HERO_NOROWAS]: { fillColor: 0xb89a3d, colorHex: "#d1b34f" },
  [HERO_WOLFHAWK]: { fillColor: 0x8e59b5, colorHex: "#a56fd1" },
  [HERO_KRANG]: { fillColor: 0xc26a2b, colorHex: "#d97e3b" },
  [HERO_BRAEVALAR]: { fillColor: 0x2c8a8a, colorHex: "#3aa6a6" },
};

const FALLBACK_SHIELD_COLOR = { fillColor: 0x6b7280, colorHex: "#8b95a5" };

/**
 * Resolve hero display metadata and heraldic color for a shield owner.
 */
export function getShieldAppearance(
  playerId: string,
  players?: readonly Pick<ClientPlayer, "id" | "hero">[]
): ShieldAppearance {
  const player = players?.find((p) => p.id === playerId);
  const heroId = player?.hero ?? null;
  if (heroId && heroId in HERO_SHIELD_PALETTE) {
    const displayName = getHeroDisplayName(heroId);
    const palette = HERO_SHIELD_PALETTE[heroId];
    return {
      displayName,
      initial: displayName.charAt(0).toUpperCase(),
      fillColor: palette.fillColor,
      colorHex: palette.colorHex,
    };
  }

  const trimmed = playerId.trim();
  return {
    displayName: playerId,
    initial: trimmed.length > 0 ? trimmed.charAt(0).toUpperCase() : "?",
    fillColor: FALLBACK_SHIELD_COLOR.fillColor,
    colorHex: FALLBACK_SHIELD_COLOR.colorHex,
  };
}

/**
 * Summarize a hex's chronological shield stack into per-player entries using the
 * engine-provided `leaderId` (`site.owner` on conquered cities, `null` otherwise).
 *
 * Entries are ordered with the authoritative City Leader first, then by shield
 * count descending and earliest placement ascending.
 */
export function summarizeCityShields(
  shieldTokens: readonly string[] | undefined,
  players: readonly Pick<ClientPlayer, "id" | "hero">[] | undefined,
  leaderId: string | null
): readonly CityShieldEntry[] {
  if (!shieldTokens || shieldTokens.length === 0) {
    return [];
  }

  const byPlayer = new Map<string, { count: number; firstIndex: number }>();

  for (let i = 0; i < shieldTokens.length; i++) {
    const playerId = shieldTokens[i];
    if (!playerId) continue;
    const existing = byPlayer.get(playerId);
    if (existing) {
      existing.count += 1;
    } else {
      byPlayer.set(playerId, { count: 1, firstIndex: i });
    }
  }

  if (byPlayer.size === 0) {
    return [];
  }

  return Array.from(byPlayer.entries())
    .map(([playerId, { count, firstIndex }]) => ({
      playerId,
      count,
      firstIndex,
      isLeader: leaderId !== null && playerId === leaderId,
      ...getShieldAppearance(playerId, players),
    }))
    .sort((a, b) => {
      if (a.isLeader !== b.isLeader) return a.isLeader ? -1 : 1;
      return b.count - a.count || a.firstIndex - b.firstIndex;
    });
}
