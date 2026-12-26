import { describe, expect, it } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  ENEMY_ALTEM_GUARDSMEN,
  getSitePanelInfo,
  hexKey,
  MANA_BLUE,
  MANA_RED,
  MANA_WHITE,
  RECRUIT_SITE_CITY,
  TERRAIN_PLAINS,
  TIME_OF_DAY_NIGHT,
} from "@mage-knight/shared";
import type { ClientHexEnemy, ClientHexState } from "../../../rust";
import { HexTooltip } from "../../HexTooltip";
import { computeFortificationInfo, FortificationSummary } from "../SiteFortificationSummary";
import { resolveMegapolisAnchorHex } from "../sitePresentation";
import { SiteScoutingSections } from "../SiteScoutingSections";

const ANCHOR_COORD = { q: 2, r: 0 } as const;
const PARTNER_COORD = { q: 3, r: 0 } as const;

function makeMegapolisHexes(
  anchorEnemies: ClientHexEnemy[],
  anchorShieldTokens: string[] = [],
): Record<string, ClientHexState> {
  const anchorHex: ClientHexState = {
    coord: ANCHOR_COORD,
    terrain: TERRAIN_PLAINS,
    tileId: "core_5_green_city",
    site: {
      siteType: RECRUIT_SITE_CITY,
      owner: null,
      isConquered: false,
      isBurned: false,
      cityColor: MANA_RED,
      partnerCityColor: MANA_BLUE,
      partnerCoord: PARTNER_COORD,
      cityLevel: 12,
      mineColor: null,
    },
    rampagingEnemies: [],
    enemies: anchorEnemies,
    ruinsToken: null,
    shieldTokens: anchorShieldTokens,
  };

  const partnerHex: ClientHexState = {
    coord: PARTNER_COORD,
    terrain: TERRAIN_PLAINS,
    tileId: "core_5_green_city",
    site: {
      siteType: RECRUIT_SITE_CITY,
      owner: null,
      isConquered: false,
      isBurned: false,
      cityColor: MANA_BLUE,
      partnerCityColor: MANA_RED,
      partnerCoord: ANCHOR_COORD,
      cityLevel: 12,
      mineColor: null,
    },
    rampagingEnemies: [],
    enemies: [],
    ruinsToken: null,
    shieldTokens: [],
  };

  return {
    [hexKey(ANCHOR_COORD)]: anchorHex,
    [hexKey(PARTNER_COORD)]: partnerHex,
  };
}

describe("resolveMegapolisAnchorHex and partner hex rendering", () => {
  it("resolves both enemies and shieldTokens from the anchor hex when partner arrays are empty", () => {
    const unrevealed: ClientHexEnemy = {
      tokenId: "white_1",
      color: "white",
      isRevealed: false,
    };
    const revealedFortified: ClientHexEnemy = {
      tokenId: `${ENEMY_ALTEM_GUARDSMEN}_1`,
      color: "white",
      isRevealed: true,
    };
    const hexes = makeMegapolisHexes([revealedFortified, unrevealed], ["player_0"]);
    const partnerHex = hexes[hexKey(PARTNER_COORD)]!;

    const resolved = resolveMegapolisAnchorHex(partnerHex, hexes);
    expect(resolved.enemies).toEqual([revealedFortified, unrevealed]);
    expect(resolved.shieldTokens).toEqual(["player_0"]);
    expect(resolved.coord).toEqual(PARTNER_COORD);

    // Returns the original object when nothing needs resolving (anchor or standard city).
    const anchorHex = hexes[hexKey(ANCHOR_COORD)]!;
    expect(resolveMegapolisAnchorHex(anchorHex, hexes)).toBe(anchorHex);

    const standardCity: ClientHexState = {
      ...partnerHex,
      site: { ...partnerHex.site!, partnerCoord: undefined, partnerCityColor: undefined },
    };
    expect(resolveMegapolisAnchorHex(standardCity, hexes)).toBe(standardCity);
  });

  it("renders revealed Fortified defenders, unrevealed count, and Double Fortified warning for the partner hex at night", () => {
    const revealedFortified: ClientHexEnemy = {
      tokenId: `${ENEMY_ALTEM_GUARDSMEN}_1`,
      color: "white",
      isRevealed: true,
    };
    const unrevealed: ClientHexEnemy = {
      tokenId: "gray_1",
      color: "gray",
      isRevealed: false,
    };
    const hexes = makeMegapolisHexes([revealedFortified, unrevealed]);
    const effectivePartnerHex = resolveMegapolisAnchorHex(hexes[hexKey(PARTNER_COORD)]!, hexes);

    // Tooltip path (PixiHexGrid -> HexTooltip)
    const tooltipHtml = renderToStaticMarkup(
      <HexTooltip
        hex={effectivePartnerHex}
        coord={PARTNER_COORD}
        position={{ x: 100, y: 100 }}
        isVisible
        timeOfDay={TIME_OF_DAY_NIGHT}
      />,
    );
    expect(tooltipHtml).toContain("revealed on assault");
    expect(tooltipHtml).toContain("Altem Guardsmen");
    expect(tooltipHtml).toContain("1 unrevealed enemy");

    // SitePanel path (computeFortificationInfo + getSitePanelInfo + SiteScoutingSections)
    const fortificationInfo = computeFortificationInfo(
      effectivePartnerHex.site!.siteType,
      effectivePartnerHex.enemies,
      effectivePartnerHex.site!.isConquered,
      effectivePartnerHex.site!.isDestroyed,
    );
    expect(fortificationInfo?.summary).toBe("Double Fortified");
    const fortificationHtml = renderToStaticMarkup(<FortificationSummary info={fortificationInfo!} />);
    expect(fortificationHtml).toContain("Double Fortified");

    const panelInfo = getSitePanelInfo({
      siteType: effectivePartnerHex.site!.siteType,
      isConquered: effectivePartnerHex.site!.isConquered,
      timeOfDay: TIME_OF_DAY_NIGHT,
      hasUnrevealedEnemies: effectivePartnerHex.enemies.some((e) => !e.isRevealed),
      hasEnemies: effectivePartnerHex.enemies.length > 0,
      cityColor: effectivePartnerHex.site!.cityColor ?? undefined,
      partnerCityColor: effectivePartnerHex.site!.partnerCityColor ?? undefined,
      cityLevel: effectivePartnerHex.site!.cityLevel ?? undefined,
    })!;
    const scoutingHtml = renderToStaticMarkup(
      <SiteScoutingSections
        info={panelInfo}
        site={effectivePartnerHex.site}
        enemies={effectivePartnerHex.enemies}
        shouldShowSpecial={false}
        recruitableUnits={null}
        canHealNow={false}
        onClose={() => {}}
      />,
    );
    expect(scoutingHtml).toContain("Altem Guardsmen");
  });

  it("preserves Add Elite (2 Inf) heading for White City recruitment in SiteScoutingSections", () => {
    const info = getSitePanelInfo({
      siteType: RECRUIT_SITE_CITY,
      isConquered: true,
      cityColor: MANA_BLUE,
      partnerCityColor: MANA_WHITE,
      cityLevel: 12,
    })!;
    const html = renderToStaticMarkup(
      <SiteScoutingSections
        info={info}
        shouldShowSpecial={false}
        recruitableUnits={[]}
        canHealNow={false}
        onClose={() => {}}
      />,
    );
    expect(html).toContain("White: Recruit any unit / Add Elite (2 Inf)");
  });
});
