import { describe, expect, it } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  ABILITY_FORTIFIED,
  COMBAT_PHASE_RANGED_SIEGE,
  ELEMENT_PHYSICAL,
  ENEMY_DIGGERS,
} from "@mage-knight/shared";
import { OverlayProvider } from "../../../../../contexts/OverlayContext";
import {
  getEnemyCardTheme,
  getEnemyTraitTags,
} from "../../../../Combat/PixiEnemyCard";
import { PiecePicker } from "../../../../PiecePicker/PiecePicker";
import { getBoardShapePalette, getExploreGhostPalette } from "../ghostHexes";
import { NON_LOCAL_HERO_LABEL_FONT_SIZE } from "../hero";

describe("Wave 1 Night Pixi sync, hero label floor, and PiecePicker header grounding", () => {
  it("switches board-shape unfilled tile outlines from warm Day parchment to cool Night silver-slate", () => {
    const day = getBoardShapePalette(false);
    const night = getBoardShapePalette(true);

    expect(day.fill).toBe(0xc9a86c);
    expect(day.stroke).toBe(0x8b7355);
    expect(night.fill).toBe(0x7e94ba);
    expect(night.stroke).toBe(0x55688c);
    expect(night.fill).not.toBe(day.fill);
    expect(night.stroke).not.toBe(day.stroke);
  });

  it("switches explore ghost outlines and cost pill styling between Day and Night", () => {
    const day = getExploreGhostPalette(false);
    const night = getExploreGhostPalette(true);

    expect(day.pillBg).toBe(0x1b212e);
    expect(night.pillBg).toBe(0x0e1222);
    expect(night.stroke).not.toBe(day.stroke);
    expect(night.pillBorder).not.toBe(day.pillBorder);
  });

  it("syncs PixiEnemyCard nameplate trim and Fortified trait border from antique brass (Day) to tarnished silver (Night)", () => {
    const dayTheme = getEnemyCardTheme(false);
    const nightTheme = getEnemyCardTheme(true);

    expect(dayTheme.plateEdge).toBe(0x9a8150);
    expect(nightTheme.plateEdge).toBe(0x96a4c2);
    expect(nightTheme.plate).toBe(0x0e1222);

    const enemy = {
      instanceId: "diggers_0",
      enemyId: ENEMY_DIGGERS,
      name: "Diggers",
      color: "gray" as const,
      attack: 3,
      attackElement: ELEMENT_PHYSICAL,
      armor: 3,
      effectiveArmor: 3,
      fame: 2,
      resistances: [],
      effectiveResistances: [],
      abilities: [ABILITY_FORTIFIED],
      attacks: null,
      isBlocked: false,
      isDefeated: false,
      isVolkare: false,
      isFactionLeader: false,
    };

    const dayFortTag = getEnemyTraitTags(
      { enemy, phase: COMBAT_PHASE_RANGED_SIEGE },
      false,
    ).find((t) => t.icon === "fortified");
    const nightFortTag = getEnemyTraitTags(
      { enemy, phase: COMBAT_PHASE_RANGED_SIEGE },
      true,
    ).find((t) => t.icon === "fortified");

    expect(dayFortTag?.stroke).toBe(0x9a8150);
    expect(nightFortTag?.stroke).toBe(0x96a4c2);
  });

  it("enforces >= 12px minimum font size for non-local hero labels on the Pixi map", () => {
    expect(NON_LOCAL_HERO_LABEL_FONT_SIZE).toBeGreaterThanOrEqual(12);
  });

  it("wraps PiecePicker question and note inside a structural .piece-picker__header container", () => {
    const html = renderToStaticMarkup(
      <OverlayProvider>
        <PiecePicker
          question="Rethink — discard up to 3 cards"
          note="Choose cards to replace before your turn begins."
          groups={[]}
          confirm={{ label: "Confirm", onClick: () => {} }}
        />
      </OverlayProvider>,
    );

    expect(html).toContain('<header class="piece-picker__header">');
    expect(html).toContain("Rethink — discard up to 3 cards");
    expect(html).toContain("Choose cards to replace before your turn begins.");
    expect(html).toContain("piece-picker__button--confirm");
  });
});
