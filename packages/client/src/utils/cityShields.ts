/**
 * Canonical City Leader & Shield Stack helpers mirroring Rust `end_turn::resolve_city_leader`.
 */

import {
  HERO_ARYTHEA,
  HERO_BRAEVALAR,
  HERO_GOLDYX,
  HERO_KRANG,
  HERO_NAMES,
  HERO_NOROWAS,
  HERO_TOVAK,
  HERO_WOLFHAWK,
  type ClientPlayer,
  type HeroId,
} from "@mage-knight/shared";

export interface ShieldAppearance {
  readonly heroId: HeroId | null;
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

export interface CityShieldSummary {
  readonly leaderId: string | null;
  readonly total: number;
  readonly entries: readonly CityShieldEntry[];
}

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
 * Resolve the City Leader from chronological `shieldTokens`.
 *
 * The player with the most shields leads; ties are broken by earliest first
 * appearance in `shieldTokens` (matching rulebook p.10 and Rust `resolve_city_leader`).
 */
export function resolveCityLeader(
  shieldTokens: readonly string[] | undefined
): string | null {
  if (!shieldTokens || shieldTokens.length === 0) {
    return null;
  }

  // JS Map preserves first-insertion order, which is chronological first-shield order.
  const counts = new Map<string, number>();
  let maxCount = 0;
  for (const playerId of shieldTokens) {
    const next = (counts.get(playerId) ?? 0) + 1;
    counts.set(playerId, next);
    if (next > maxCount) {
      maxCount = next;
    }
  }

  for (const [playerId, count] of counts) {
    if (count === maxCount) {
      return playerId;
    }
  }
  return null;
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
  if (heroId && heroId in HERO_NAMES) {
    const displayName = HERO_NAMES[heroId];
    const palette = HERO_SHIELD_PALETTE[heroId];
    return {
      heroId,
      displayName,
      initial: displayName.charAt(0).toUpperCase(),
      fillColor: palette.fillColor,
      colorHex: palette.colorHex,
    };
  }

  const trimmed = playerId.trim();
  return {
    heroId: null,
    displayName: playerId,
    initial: trimmed.length > 0 ? trimmed.charAt(0).toUpperCase() : "?",
    fillColor: FALLBACK_SHIELD_COLOR.fillColor,
    colorHex: FALLBACK_SHIELD_COLOR.colorHex,
  };
}

/**
 * Summarize a hex's chronological shield stack into per-player counts and leader status.
 *
 * Entries are ordered by shield count descending, then earliest placement ascending
 * so the City Leader always appears first.
 */
export function summarizeCityShields(
  shieldTokens: readonly string[] | undefined,
  players?: readonly Pick<ClientPlayer, "id" | "hero">[]
): CityShieldSummary | null {
  if (!shieldTokens || shieldTokens.length === 0) {
    return null;
  }

  const leaderId = resolveCityLeader(shieldTokens);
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
    return null;
  }

  const entries: CityShieldEntry[] = Array.from(byPlayer.entries())
    .map(([playerId, { count, firstIndex }]) => ({
      playerId,
      count,
      firstIndex,
      isLeader: playerId === leaderId,
      ...getShieldAppearance(playerId, players),
    }))
    .sort((a, b) => b.count - a.count || a.firstIndex - b.firstIndex);

  return {
    leaderId,
    total: shieldTokens.length,
    entries,
  };
}
