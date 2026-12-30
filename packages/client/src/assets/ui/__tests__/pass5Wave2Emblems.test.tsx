import { describe, expect, it } from "bun:test";
import { readFileSync, statSync } from "node:fs";
import { resolve } from "node:path";
import { renderToStaticMarkup } from "react-dom/server";
import {
  ELEMENT_FIRE,
  ELEMENT_ICE,
  ELEMENT_PHYSICAL,
  ENEMY_COLOR_GRAY,
  ENEMY_COLOR_VIOLET,
  ENEMY_FIRE_MAGES,
  ENEMY_GUARDSMEN,
  ENEMY_ICE_MAGES,
} from "@mage-knight/shared";
import { UI_ART } from "../index";
import { OverlayProvider } from "../../../contexts/OverlayContext";
import { EnemyDetailPanel } from "../../../components/Combat/EnemyDetailPanel";
import { GameIcon } from "../../../components/Icons";
import { EnemyDetails } from "../../../components/SitePanel/SiteEnemyDetails";
import type { ClientCombatEnemy } from "../../../rust";
import { mountInDom } from "../../../../__tests__/helpers/domTestHarness";

const UI_ASSETS_DIR = resolve(import.meta.dir, "..");
const CLIENT_SRC = resolve(import.meta.dir, "../../..");

const PASS5_WAVE2_EMBLEMS = [
  { key: "emblemArmor", file: "emblem-armor.webp", iconType: "armor" },
  { key: "emblemFame", file: "emblem-fame.webp", iconType: "fame" },
  { key: "emblemAttackPhysical", file: "emblem-attack-physical.webp", iconType: "attack" },
  { key: "emblemFire", file: "emblem-fire.webp", iconType: "fire" },
  { key: "emblemIce", file: "emblem-ice.webp", iconType: "ice" },
] as const;

describe("Pass 5 Wave 2: Bespoke Nano Banana stat & element emblems", () => {
  it("exports all 5 static .webp emblem imports on UI_ART within the <= 8 KB budget (zero data URIs)", () => {
    for (const { key, file } of PASS5_WAVE2_EMBLEMS) {
      const url = UI_ART[key];
      expect(typeof url).toBe("string");
      expect(url.length).toBeGreaterThan(0);
      expect(url).toContain(".webp");
      expect(url.startsWith("data:")).toBe(false);

      const bytes = statSync(resolve(UI_ASSETS_DIR, file)).size;
      expect(bytes).toBeGreaterThan(0);
      expect(bytes).toBeLessThanOrEqual(8192);
    }
  });

  it("wires all 5 emblems into GameIcon EMBLEM_ICONS and upgrades EnemyDetailPanel & SiteEnemyDetails without legacy armor brightness hacks", () => {
    const iconsHtml = renderToStaticMarkup(
      <div>
        {PASS5_WAVE2_EMBLEMS.map(({ iconType }) => (
          <GameIcon key={iconType} type={iconType} size={24} />
        ))}
      </div>,
    );

    for (const { key, iconType } of PASS5_WAVE2_EMBLEMS) {
      expect(iconsHtml).toContain(`game-icon--emblem game-icon--${iconType}`);
      expect(iconsHtml).toContain(UI_ART[key]);
    }

    // EnemyDetailPanel renders bespoke attack/armor/fame/fire/ice emblems across Fire, Ice, and Physical enemies
    const folioCases: readonly (readonly [ClientCombatEnemy, string])[] = [
      [
        {
          instanceId: "enemy_0",
          enemyId: ENEMY_GUARDSMEN,
          name: "Guardsmen",
          color: ENEMY_COLOR_GRAY,
          attack: 3,
          attackElement: ELEMENT_PHYSICAL,
          armor: 7,
          effectiveArmor: 7,
          fame: 3,
          resistances: [],
          effectiveResistances: [],
          abilities: [],
          attacks: null,
          isBlocked: false,
          isDefeated: false,
          isVolkare: false,
          isFactionLeader: false,
        },
        UI_ART.emblemAttackPhysical,
      ],
      [
        {
          instanceId: "enemy_1",
          enemyId: ENEMY_FIRE_MAGES,
          name: "Fire Mages",
          color: ENEMY_COLOR_VIOLET,
          attack: 3,
          attackElement: ELEMENT_FIRE,
          armor: 5,
          effectiveArmor: 5,
          fame: 5,
          resistances: [],
          effectiveResistances: [],
          abilities: [],
          attacks: null,
          isBlocked: false,
          isDefeated: false,
          isVolkare: false,
          isFactionLeader: false,
        },
        UI_ART.emblemFire,
      ],
      [
        {
          instanceId: "enemy_2",
          enemyId: ENEMY_ICE_MAGES,
          name: "Ice Mages",
          color: ENEMY_COLOR_VIOLET,
          attack: 4,
          attackElement: ELEMENT_ICE,
          armor: 5,
          effectiveArmor: 5,
          fame: 5,
          resistances: [],
          effectiveResistances: [],
          abilities: [],
          attacks: null,
          isBlocked: false,
          isDefeated: false,
          isVolkare: false,
          isFactionLeader: false,
        },
        UI_ART.emblemIce,
      ],
    ];
    for (const [enemy, expectedElementArt] of folioCases) {
      const mounted = mountInDom(
        <OverlayProvider>
          <EnemyDetailPanel enemy={enemy} onClose={() => {}} />
        </OverlayProvider>,
      );
      try {
        const html = mounted.happyWindow.document.body.innerHTML;
        expect(html).toContain(expectedElementArt);
        expect(html).toContain(UI_ART.emblemArmor);
        expect(html).toContain(UI_ART.emblemFame);
      } finally {
        mounted.unmount();
      }
    }

    // SiteEnemyDetails automatically inherits all 5 emblems when scouting revealed enemies
    const siteHtml = renderToStaticMarkup(
      <EnemyDetails
        enemies={[
          { tokenId: `${ENEMY_GUARDSMEN}_0`, color: "gray", isRevealed: true },
          { tokenId: `${ENEMY_FIRE_MAGES}_0`, color: "violet", isRevealed: true },
          { tokenId: `${ENEMY_ICE_MAGES}_0`, color: "violet", isRevealed: true },
        ]}
      />,
    );
    expect(siteHtml).toContain(UI_ART.emblemAttackPhysical);
    expect(siteHtml).toContain(UI_ART.emblemArmor);
    expect(siteHtml).toContain(UI_ART.emblemFame);
    expect(siteHtml).toContain(UI_ART.emblemFire);
    expect(siteHtml).toContain(UI_ART.emblemIce);

    // Legacy monochrome armor brightness filter hack is completely removed from EnemyDetailPanel.css
    const folioCss = readFileSync(
      resolve(CLIENT_SRC, "components/Combat/EnemyDetailPanel.css"),
      "utf8",
    );
    expect(folioCss).not.toContain("brightness(2.05)");
    expect(folioCss).not.toContain("game-icon--armor");
  });
});
