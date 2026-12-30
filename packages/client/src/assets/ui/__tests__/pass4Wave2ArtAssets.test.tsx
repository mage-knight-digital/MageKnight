import { beforeAll, describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { act } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { getYoga, LayoutSystem } from "@pixi/layout";
import { Assets, Container, NineSliceSprite, Rectangle, Texture } from "pixi.js";
import {
  ABILITY_COLD_FIRE_ATTACK,
  ABILITY_DEFEND,
  ABILITY_FORTIFIED,
  COMBAT_PHASE_RANGED_SIEGE,
  ELEMENT_COLD_FIRE,
  ENEMY_DIGGERS,
  ENEMY_ELVEN_PROTECTORS,
  ENEMY_SHADOW,
  MANA_RED,
  MAP_SHAPE_WEDGE,
  SCENARIO_SOLO_CONQUEST,
} from "@mage-knight/shared";
import { UI_ART, UI_CSS_ASSET_VARS } from "../index";
import { OverlayProvider } from "../../../contexts/OverlayContext";
import { PixiAppProvider } from "../../../contexts/PixiAppContext";
import { CombatPhaseTrack } from "../../../components/Combat/CombatPhaseTrack";
import { EnemyDetailPanel } from "../../../components/Combat/EnemyDetailPanel";
import {
  COMBAT_CHIT_NINE_SLICE_INSETS,
  COMBAT_CHIT_RENDER_SCALE,
  PixiEnemyCard,
  getEnemyCardTheme,
  type EnemyCardData,
} from "../../../components/Combat/PixiEnemyCard";
import { GameIcon, getEnemyAbilityIconType } from "../../../components/Icons";
import { ManaPiece } from "../../../components/ManaPiece/ManaPiece";
import { ScenarioMapPreview } from "../../../components/Setup/ScenarioMapPreview";
import { EnemyDetails } from "../../../components/SitePanel/SiteEnemyDetails";
import { SCENARIO_MAPS } from "../../../rust/generated/scenarioMaps";
import { mountInDom } from "../../../../__tests__/helpers/domTestHarness";
import {
  createMockPixiApp,
  createPixiDomHarness,
  PixiTestBinder,
} from "../../../../__tests__/helpers/pixiDomHarness";

const CLIENT_SRC = resolve(import.meta.dir, "../../..");

function collectNineSliceSprites(root: Container): NineSliceSprite[] {
  const sprites: NineSliceSprite[] = [];
  const visit = (node: Container) => {
    if (node instanceof NineSliceSprite) {
      sprites.push(node);
    }
    for (const child of node.children) {
      if (child instanceof Container) {
        visit(child);
      }
    }
  };
  visit(root);
  return sprites;
}

describe("Pass 4 Wave 2: Bespoke Nano Banana art assets & UI integration", () => {
  beforeAll(async () => {
    if (!getYoga()) {
      await new LayoutSystem().init({
        layout: {
          autoUpdate: false,
          enableDebug: false,
          debugModificationCount: 50,
          throttle: 100,
        },
      });
    }
  });

  it("exports all 7 Pass 4 Wave 2 .webp assets in UI_ART and registers their CSS custom properties", () => {
    const pass4Wave2Keys = [
      "manaSourceTrayFrame",
      "manaDieBezelSlim",
      "combatTraitChitPlate",
      "emblemColdFire",
      "emblemDefend",
      "emblemFortified",
      "mapCartographyCorner",
    ] as const;

    for (const key of pass4Wave2Keys) {
      const url = UI_ART[key];
      expect(typeof url).toBe("string");
      expect(url.length).toBeGreaterThan(0);
      expect(url).toContain(".webp");
      expect(url.startsWith("data:")).toBe(false);
    }

    const cssVarNames = new Set(UI_CSS_ASSET_VARS.map(([name]) => name));
    for (const expectedVar of [
      "--ui-mana-tray-frame",
      "--ui-mana-die-bezel-slim",
      "--ui-combat-chit-plate",
      "--ui-map-cartography-corner",
    ]) {
      expect(cssVarNames.has(expectedVar)).toBe(true);
    }
  });

  it("wires mana-die-bezel-slim into ManaPiece and mana-source-tray-frame into ManaSourceOverlay.css without hue-rotate", () => {
    const dieHtml = renderToStaticMarkup(<ManaPiece color={MANA_RED} variant="die" />);
    expect(dieHtml).toContain(UI_ART.manaDieBezelSlim);
    expect(dieHtml).not.toContain(UI_ART.manaDieBezel);

    const sourceCss = readFileSync(
      resolve(CLIENT_SRC, "components/GameBoard/ManaSourceOverlay.css"),
      "utf8",
    );
    expect(sourceCss).toContain("var(--ui-mana-tray-frame)");
    expect(sourceCss).toContain("border-image-slice: 32 32 32 32 fill;");
    expect(sourceCss).toContain(".mana-source-overlay::before");
    expect(sourceCss).not.toContain("hue-rotate(");
  });

  it("renders canonical cold_fire and fortified game symbols alongside defend emblem in GameIcon, CombatPhaseTrack, EnemyDetailPanel, and SiteEnemyDetails", () => {
    expect(getEnemyAbilityIconType(ABILITY_DEFEND, "block")).toBe("defend");
    expect(getEnemyAbilityIconType(ABILITY_FORTIFIED, "fortified")).toBe("fortified");
    expect(getEnemyAbilityIconType(ABILITY_COLD_FIRE_ATTACK, "ice")).toBe("cold_fire");

    const iconsHtml = renderToStaticMarkup(
      <div>
        <GameIcon type="cold_fire" size={20} />
        <GameIcon type="defend" size={20} />
        <GameIcon type="fortified" size={20} />
      </div>,
    );
    expect(iconsHtml).toContain("icons/cold_fire_attack.png");
    expect(iconsHtml).toContain(UI_ART.emblemDefend);
    expect(iconsHtml).toContain("icons/fortified.png");

    const phaseHtml = renderToStaticMarkup(
      <CombatPhaseTrack phase={COMBAT_PHASE_RANGED_SIEGE} isAtFortifiedSite />,
    );
    expect(phaseHtml).toContain('data-testid="combat-fortification-badge"');
    expect(phaseHtml).toContain("icons/fortified.png");

    const phaseCss = readFileSync(
      resolve(CLIENT_SRC, "components/Combat/CombatPhaseTrack.css"),
      "utf8",
    );
    expect(phaseCss).toContain("var(--ui-combat-chit-plate)");
    expect(phaseCss).toContain("border-image-slice: 15 18 15 18 fill;");
    expect(phaseCss).not.toContain("text-transform: uppercase");
    const fortRule = phaseCss.slice(
      phaseCss.indexOf(".phase-track__fortification {"),
      phaseCss.indexOf(".phase-track__fortification::before"),
    );
    expect(fortRule).not.toContain("border-radius: 999px");

    // EnemyDetailPanel mounts canonical Cold Fire + Fortified icons alongside Defend emblem
    const mounted = mountInDom(
      <OverlayProvider>
        <EnemyDetailPanel
          enemy={{
            instanceId: "shadow_0",
            enemyId: ENEMY_SHADOW,
            name: "Shadow",
            color: "violet",
            attack: 5,
            attackElement: ELEMENT_COLD_FIRE,
            armor: 5,
            effectiveArmor: 5,
            fame: 5,
            resistances: [],
            effectiveResistances: [],
            abilities: [ABILITY_FORTIFIED, ABILITY_DEFEND],
            attacks: null,
            isBlocked: false,
            isDefeated: false,
            isVolkare: false,
            isFactionLeader: false,
          }}
          onClose={() => {}}
        />
      </OverlayProvider>,
    );
    try {
      const panelHtml = mounted.happyWindow.document.body.innerHTML;
      expect(panelHtml).toContain("icons/cold_fire_attack.png");
      expect(panelHtml).toContain(UI_ART.emblemDefend);
      expect(panelHtml).toContain("icons/fortified.png");
      expect(panelHtml).toContain("enemy-detail-element-badge--cold_fire");
    } finally {
      mounted.unmount();
    }

    // SiteEnemyDetails mounts canonical Cold Fire + Fortified icons alongside Defend emblem for scouting revealed enemies
    const siteHtml = renderToStaticMarkup(
      <EnemyDetails
        enemies={[
          { tokenId: `${ENEMY_ELVEN_PROTECTORS}_0`, color: "green", isRevealed: true },
          { tokenId: `${ENEMY_DIGGERS}_0`, color: "green", isRevealed: true },
          { tokenId: `${ENEMY_SHADOW}_0`, color: "brown", isRevealed: true },
        ]}
      />,
    );
    expect(siteHtml).toContain("icons/cold_fire_attack.png");
    expect(siteHtml).toContain(UI_ART.emblemDefend);
    expect(siteHtml).toContain("icons/fortified.png");
  });

  it("renders PixiEnemyCard nameplates with NineSliceSprite (18/15 safe insets) when combatTraitChitPlate is loaded", async () => {
    expect(COMBAT_CHIT_NINE_SLICE_INSETS).toEqual({
      leftWidth: 18,
      rightWidth: 18,
      topHeight: 15,
      bottomHeight: 15,
    });
    expect(COMBAT_CHIT_RENDER_SCALE).toBe(0.5);

    const chitTexture = new Texture({
      source: Texture.WHITE.source,
      frame: new Rectangle(0, 0, 256, 64),
    });
    Assets.cache.set(UI_ART.combatTraitChitPlate, chitTexture);

    const harness = createPixiDomHarness();
    const { app, overlayLayer } = createMockPixiApp();
    const cardData: EnemyCardData = {
      enemy: {
        instanceId: "shadow_1",
        enemyId: ENEMY_SHADOW,
        name: "Shadow",
        color: "violet",
        attack: 5,
        attackElement: ELEMENT_COLD_FIRE,
        armor: 5,
        effectiveArmor: 5,
        fame: 5,
        resistances: [],
        effectiveResistances: [],
        abilities: [ABILITY_FORTIFIED],
        attacks: null,
        isBlocked: false,
        isDefeated: false,
        isVolkare: false,
        isFactionLeader: false,
      },
      position: { x: 240, y: 180 },
      tokenRadius: 48,
      width: 180,
      isTargeted: false,
      moves: [],
      phase: COMBAT_PHASE_RANGED_SIEGE,
    };

    const renderTree = (isNight: boolean) => (
      <PixiAppProvider>
        <PixiTestBinder app={app} overlayLayer={overlayLayer}>
          <PixiEnemyCard enemies={[cardData]} isNight={isNight} />
        </PixiTestBinder>
      </PixiAppProvider>
    );

    try {
      await act(async () => {
        harness.root.render(renderTree(false));
      });
      const daySprites = collectNineSliceSprites(overlayLayer);
      expect(daySprites).toHaveLength(1);
      expect(daySprites[0]?.label).toBe("name-chit-plate");
      expect(daySprites[0]?.leftWidth).toBe(18);
      expect(daySprites[0]?.rightWidth).toBe(18);
      expect(daySprites[0]?.topHeight).toBe(15);
      expect(daySprites[0]?.bottomHeight).toBe(15);
      expect(daySprites[0]?.scale.x).toBe(0.5);
      expect(daySprites[0]?.tint).toBe(getEnemyCardTheme(false).chitPlateTint);

      await act(async () => {
        harness.root.render(renderTree(true));
      });
      const nightSprites = collectNineSliceSprites(overlayLayer);
      expect(nightSprites).toHaveLength(1);
      expect(nightSprites[0]?.tint).toBe(getEnemyCardTheme(true).chitPlateTint);
    } finally {
      Assets.cache.remove(UI_ART.combatTraitChitPlate);
      await harness.cleanup();
      overlayLayer.destroy({ children: true });
      chitTexture.destroy(false);
    }
  });

  it("mounts all 4 mirrored map-cartography-corner brackets on ScenarioMapPreview without altering SVG tile <image> count", () => {
    const tiles = SCENARIO_MAPS[SCENARIO_SOLO_CONQUEST];
    const html = renderToStaticMarkup(
      <ScenarioMapPreview tiles={tiles} mapShape={MAP_SHAPE_WEDGE} />,
    );

    for (const corner of ["tl", "tr", "bl", "br"] as const) {
      expect(html).toContain(`data-testid="map-cartography-corner-${corner}"`);
    }
    expect(html.match(/setup-map-corner--/g)).toHaveLength(4);
    expect(html).toContain(UI_ART.mapCartographyCorner);
    expect(html.match(/<image /g)).toHaveLength(tiles.length);

    const setupCss = readFileSync(
      resolve(CLIENT_SRC, "components/Setup/SetupScreen.css"),
      "utf8",
    );
    expect(setupCss).toContain(".setup-map-corner--tr { top: 0.45rem; right: 0.45rem; transform: scaleX(-1); }");
    expect(setupCss).toContain(".setup-map-corner--bl { bottom: 0.45rem; left: 0.45rem; transform: scaleY(-1); }");
    expect(setupCss).toContain(".setup-map-corner--br { bottom: 0.45rem; right: 0.45rem; transform: scale(-1); }");
  });
});
