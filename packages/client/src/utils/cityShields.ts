/**
 * Client presentation helpers for city shield stacks.
 *
 * City Leader ownership is authoritative from the Rust engine (`ClientSite.owner`
 * on conquered cities) — the client never recomputes leader tie-breaks.
 */

import type { ClientPlayer } from "@mage-knight/shared";
import { getHeroDisplayName, HERO_COLOR_PALETTE } from "../components/Setup/heroMeta";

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
  if (heroId && heroId in HERO_COLOR_PALETTE) {
    const displayName = getHeroDisplayName(heroId);
    const palette = HERO_COLOR_PALETTE[heroId];
    return {
      displayName,
      initial: displayName.charAt(0).toUpperCase(),
      fillColor: palette.shieldFill,
      colorHex: palette.shieldHex,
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
