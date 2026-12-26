/**
 * Client presentation helpers for city shield stacks.
 *
 * City Leader ownership is authoritative from the Rust engine (`ClientSite.owner`
 * on conquered cities) — the client never recomputes leader tie-breaks.
 */

import { SITE_VOLKARES_CAMP } from "@mage-knight/shared";
import type { ClientPlayer, ClientSite } from "../rust";
import { getHeroDisplayName, HERO_COLOR_PALETTE } from "../components/Setup/heroMeta";

const SITE_TYPE_CITY = "city";

function isCityOrCampSiteType(siteType: string | undefined): boolean {
  return siteType === SITE_TYPE_CITY || siteType === SITE_VOLKARES_CAMP;
}

export type ShieldSiteSummaryInput = Pick<ClientSite, "siteType" | "isConquered" | "owner" | "isDestroyed">;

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
 * Single canonical rule for City / Camp Leader presentation: only conquered cities
 * or conquered Volkare's Camps expose an authoritative Leader (`site.owner`).
 */
export function getConqueredCityLeaderId(
  site: ShieldSiteSummaryInput | null | undefined
): string | null {
  return isCityOrCampSiteType(site?.siteType) && !site?.isDestroyed && site?.isConquered
    ? (site.owner ?? null)
    : null;
}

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
 * Summarize a city or Volkare's Camp hex's chronological shield stack into per-player entries
 * using `getConqueredCityLeaderId(site)`. Returns `[]` for non-city/camp sites or
 * empty stacks.
 *
 * Entries are ordered with the authoritative Leader first, then by shield
 * count descending and earliest placement ascending.
 */
export function summarizeCityShields(
  site: ShieldSiteSummaryInput | null | undefined,
  shieldTokens: readonly string[] | undefined,
  players?: readonly Pick<ClientPlayer, "id" | "hero">[]
): readonly CityShieldEntry[] {
  if (!isCityOrCampSiteType(site?.siteType) || site?.isDestroyed || !shieldTokens || shieldTokens.length === 0) {
    return [];
  }

  const leaderId = getConqueredCityLeaderId(site);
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
