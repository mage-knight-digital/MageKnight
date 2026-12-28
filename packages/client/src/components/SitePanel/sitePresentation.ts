import {
  getSiteTooltipInfo,
  getUnit,
  canRecruitAt,
  hexKey,
  RECRUIT_SITE_VILLAGE,
  RECRUIT_SITE_KEEP,
  RECRUIT_SITE_MAGE_TOWER,
  RECRUIT_SITE_MONASTERY,
  RECRUIT_SITE_CITY,
  RECRUIT_SITE_CAMP,
  RECRUIT_SITE_MAGICAL_GLADE,
  SITE_GRAVEYARD,
  SITE_HIDDEN_VALLEY,
  SITE_MAGICAL_GLADE,
  SITE_NECROPOLIS,
  SITE_VOLKARES_CAMP,
  type HexCoord,
  type RecruitSite,
} from "@mage-knight/shared";
import type { SiteIconType } from "../Icons";

/**
 * For Megapolis partner (`E`) hexes whose `shieldTokens` and `enemies` live on
 * the anchor (`site.partnerCoord`) hex, return a view of `hex` with any empty
 * fields resolved from the anchor hex.
 */
export function resolveMegapolisAnchorHex<
  T extends {
    readonly shieldTokens: readonly string[];
    readonly enemies: readonly unknown[];
    readonly site?: { readonly partnerCoord?: HexCoord | null } | null;
  },
>(
  hex: T,
  hexes: Readonly<Record<string, T | undefined>>,
): T {
  const partnerCoord = hex.site?.partnerCoord;
  if (!partnerCoord) return hex;
  const needsShields = hex.shieldTokens.length === 0;
  const needsEnemies = hex.enemies.length === 0;
  if (!needsShields && !needsEnemies) return hex;
  const partner = hexes[hexKey(partnerCoord)];
  if (!partner) return hex;
  const shieldTokens =
    needsShields && partner.shieldTokens.length > 0
      ? partner.shieldTokens
      : hex.shieldTokens;
  const enemies =
    needsEnemies && partner.enemies.length > 0
      ? partner.enemies
      : hex.enemies;
  if (shieldTokens === hex.shieldTokens && enemies === hex.enemies) {
    return hex;
  }
  return { ...hex, shieldTokens, enemies };
}

/**
 * Map site type string to RecruitSite constant
 */
export function getRecruitSiteFromType(siteType: string): RecruitSite | null {
  switch (siteType) {
    case "village": return RECRUIT_SITE_VILLAGE;
    case "keep": return RECRUIT_SITE_KEEP;
    case "mage_tower": return RECRUIT_SITE_MAGE_TOWER;
    case "monastery": return RECRUIT_SITE_MONASTERY;
    case "city": return RECRUIT_SITE_CITY;
    case "refugee_camp": return RECRUIT_SITE_CAMP;
    case SITE_MAGICAL_GLADE:
    case SITE_HIDDEN_VALLEY:
      return RECRUIT_SITE_MAGICAL_GLADE;
    default: return null;
  }
}

/**
 * Get units from the offer that can be recruited at the given site
 */
export function getUnitsRecruitableAtSite(
  unitOffer: readonly string[],
  recruitSite: RecruitSite,
  isConquerAndHold = false,
  isWhiteCity = false,
): Array<{ id: string; name: string }> {
  return unitOffer.flatMap((unitId) => {
    const unit = getUnit(unitId);
    if (!unit) return [];
    const eligible =
      recruitSite === RECRUIT_SITE_CAMP ||
      (recruitSite === RECRUIT_SITE_CITY && isWhiteCity) ||
      canRecruitAt(unit, recruitSite) ||
      (isConquerAndHold &&
        ((recruitSite === RECRUIT_SITE_KEEP && canRecruitAt(unit, RECRUIT_SITE_VILLAGE)) ||
          (recruitSite === RECRUIT_SITE_MAGE_TOWER &&
            canRecruitAt(unit, RECRUIT_SITE_MONASTERY))));
    return eligible ? [{ id: unit.id, name: unit.name }] : [];
  });
}

function capitalize(str: string): string {
  return str.charAt(0).toUpperCase() + str.slice(1);
}

/**
 * Format site name from type and site state when siteOptions is not available
 */
export function formatSiteName(
  siteType: string,
  site?: {
    cityColor?: string | null;
    partnerCityColor?: string | null;
    mineColor?: string | null;
    isConquered?: boolean;
    isDestroyed?: boolean;
    isBurned?: boolean;
  } | null,
): string {
  const shared = getSiteTooltipInfo({
    siteType,
    isConquered: site?.isConquered ?? false,
    isDestroyed: site?.isDestroyed,
    isBurned: site?.isBurned ?? false,
    cityColor: (site?.cityColor ?? undefined) as "white" | "green" | "red" | "blue" | undefined,
    partnerCityColor: (site?.partnerCityColor ?? undefined) as
      | "white"
      | "green"
      | "red"
      | "blue"
      | undefined,
    mineColor: (site?.mineColor ?? undefined) as "white" | "green" | "red" | "blue" | undefined,
  });
  if (shared) {
    return shared.name;
  }
  return siteType.split("_").map(capitalize).join(" ");
}

/**
 * Map site type string to SiteIconType for sprite rendering (cities use color-specific sprites)
 */
export function getSiteIconType(siteType: string, cityColor?: string | null): SiteIconType | null {
  switch (siteType) {
    case SITE_VOLKARES_CAMP:
    case "refugee_camp":
      return "camp";
    case "dungeon": return "dungeon";
    case "tomb": return "tomb";
    case "monster_den": return "monster_den";
    case "spawning_grounds": return "spawning_grounds";
    case "ancient_ruins": return "ancient_ruins";
    case "village": return "village";
    case "monastery": return "monastery";
    case "keep": return "keep";
    case "mage_tower": return "mage_tower";
    case "mine": return "mine";
    case "magical_glade": return "magical_glade";
    case "deep_mine": return "mine";
    case "maze": return "maze";
    case "labyrinth": return "labyrinth";
    case SITE_NECROPOLIS: return "necropolis";
    case SITE_GRAVEYARD: return "graveyard";
    case SITE_HIDDEN_VALLEY: return "magical_glade";
    case "city":
      if (cityColor === "blue") return "blue_city";
      if (cityColor === "green") return "green_city";
      if (cityColor === "red") return "red_city";
      if (cityColor === "white") return "white_city";
      return "blue_city";
    default:
      return null;
  }
}
