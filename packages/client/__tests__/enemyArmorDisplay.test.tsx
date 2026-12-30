import { beforeAll, describe, expect, it } from "bun:test";
import { getYoga, LayoutSystem } from "@pixi/layout";
import { Container, Graphics, Text } from "pixi.js";
import { act } from "react";
import {
  ENEMY_COLOR_RED,
  ENEMY_DARK_CRUSADER_LEADER,
  ENEMY_ORC_TRACKER,
  RESIST_FIRE,
  RESIST_PHYSICAL,
} from "@mage-knight/shared";
import type { ClientCombatEnemy } from "../src/rust";
import { EnemyDetailPanel } from "../src/components/Combat/EnemyDetailPanel";
import { PixiEnemyCard, type EnemyCardData } from "../src/components/Combat/PixiEnemyCard";
import { PixiAppProvider } from "../src/contexts/PixiAppContext";
import {
  getEnemyAttackElements,
  getEnemyAttacks,
  groupEnemyAttacks,
} from "../src/utils/enemyAttacks";
import { createCombatEnemy } from "./helpers/clientStateFixtures";
import { mountInDom } from "./helpers/domTestHarness";
import {
  createMockPixiApp,
  createPixiDomHarness,
  PixiTestBinder,
} from "./helpers/pixiDomHarness";

const noop = () => {};

function createEnemyCardData(
  enemy: ClientCombatEnemy,
  overrides: Partial<EnemyCardData> = {}
): EnemyCardData {
  return {
    enemy,
    position: { x: 400, y: 240 },
    tokenRadius: 48,
    width: 200,
    isTargeted: false,
    moves: [],
    ...overrides,
  };
}

function getArmorStatContent(body: Document["body"]): HTMLElement {
  const stats = Array.from(body.querySelectorAll(".enemy-detail-stat"));
  const armorStat = stats.find((el) =>
    el.querySelector(".enemy-detail-stat-label")?.textContent?.trim() === "Armor"
  );
  expect(armorStat).toBeDefined();
  const content = armorStat!.querySelector(".enemy-detail-stat-content") as HTMLElement | null;
  expect(content).not.toBeNull();
  return content!;
}

function expectStrikeCrossesText(strike: Graphics, baseText: Text): void {
  expect(strike).toBeInstanceOf(Graphics);
  const strikeBounds = strike.getBounds();
  const baseBounds = baseText.getBounds();
  expect(strikeBounds.width).toBeGreaterThan(0);
  expect(strikeBounds.height).toBeGreaterThan(0);
  expect(strikeBounds.minX).toBeLessThanOrEqual(baseBounds.minX);
  expect(strikeBounds.maxX).toBeGreaterThanOrEqual(baseBounds.maxX);
  expect(strikeBounds.minY).toBeGreaterThanOrEqual(baseBounds.minY);
  expect(strikeBounds.maxY).toBeLessThanOrEqual(baseBounds.maxY);
}

describe("EnemyDetailPanel effective armor display", () => {
  it("shows the leader's two summons without a zero-damage attack", () => {
    const enemy = createCombatEnemy({
      enemyId: ENEMY_DARK_CRUSADER_LEADER,
      name: "Dark Crusader",
      isFactionLeader: true,
      leaderLevel: 10,
      attack: 0,
      attacks: [],
      summons: [ENEMY_COLOR_RED, ENEMY_COLOR_RED],
      fame: 3,
    });
    const mounted = mountInDom(<EnemyDetailPanel enemy={enemy} onClose={noop} />);
    try {
      const body = mounted.happyWindow.document.body;
      expect(getEnemyAttacks(enemy)).toEqual([]);
      expect(body.querySelector(".enemy-detail-stat--attacks")?.textContent).toContain("2 red");
      expect(body.querySelector(".enemy-detail-attack-group")).toBeNull();
      expect(body.textContent).toContain("Fame per level");
      expect(body.textContent).toContain("Level 10");
    } finally {
      mounted.unmount();
    }
  });

  it("renders plain base armor when unmodified", () => {
    const mounted = mountInDom(
      <EnemyDetailPanel enemy={createCombatEnemy({ armor: 5, effectiveArmor: 5 })} onClose={noop} />
    );
    try {
      const armorContent = getArmorStatContent(mounted.happyWindow.document.body as unknown as Document["body"]);
      expect(armorContent.querySelector(".enemy-detail-stat-base")).toBeNull();
      expect(armorContent.querySelector(".enemy-detail-stat-armor-modified")).toBeNull();
      const value = armorContent.querySelector(".enemy-detail-stat-value");
      expect(value?.textContent?.trim()).toBe("5");
      expect(value?.classList.contains("enemy-detail-stat-value--reduced")).toBe(false);
      expect(value?.classList.contains("enemy-detail-stat-value--increased")).toBe(false);
    } finally {
      mounted.unmount();
    }
  });

  it("renders struck-through base armor and reduced effective armor styling when reduced", () => {
    const mounted = mountInDom(
      <EnemyDetailPanel enemy={createCombatEnemy({ armor: 3, effectiveArmor: 1 })} onClose={noop} />
    );
    try {
      const armorContent = getArmorStatContent(mounted.happyWindow.document.body as unknown as Document["body"]);
      const base = armorContent.querySelector("s.enemy-detail-stat-base");
      const value = armorContent.querySelector(".enemy-detail-stat-value");
      expect(base?.textContent?.trim()).toBe("3");
      expect(value?.textContent?.trim()).toBe("1");
      expect(value?.classList.contains("enemy-detail-stat-value--reduced")).toBe(true);
      expect(value?.classList.contains("enemy-detail-stat-value--increased")).toBe(false);
    } finally {
      mounted.unmount();
    }
  });

  it("renders struck-through base armor and increased effective armor styling when increased, then clears on transition", () => {
    const elusiveEnemy = createCombatEnemy({
      enemyId: ENEMY_ORC_TRACKER,
      name: "Orc Tracker",
      armor: 3,
      effectiveArmor: 6,
    });
    const mounted = mountInDom(<EnemyDetailPanel enemy={elusiveEnemy} onClose={noop} />);
    try {
      const body = mounted.happyWindow.document.body as unknown as Document["body"];
      let armorContent = getArmorStatContent(body);
      expect(armorContent.querySelector("s.enemy-detail-stat-base")?.textContent?.trim()).toBe("3");
      let value = armorContent.querySelector(".enemy-detail-stat-value");
      expect(value?.textContent?.trim()).toBe("6");
      expect(value?.classList.contains("enemy-detail-stat-value--increased")).toBe(true);
      expect(value?.classList.contains("enemy-detail-stat-value--reduced")).toBe(false);

      // Blocked Orc Tracker in Attack phase reverts effectiveArmor back to base 3.
      mounted.render(
        <EnemyDetailPanel
          enemy={{ ...elusiveEnemy, isBlocked: true, effectiveArmor: 3 }}
          onClose={noop}
        />
      );
      armorContent = getArmorStatContent(body);
      expect(armorContent.querySelector("s.enemy-detail-stat-base")).toBeNull();
      value = armorContent.querySelector(".enemy-detail-stat-value");
      expect(value?.textContent?.trim()).toBe("3");
      expect(value?.classList.contains("enemy-detail-stat-value--increased")).toBe(false);
    } finally {
      mounted.unmount();
    }
  });

  it("accepts wire ClientCombatEnemy with multi-attack entries directly when not in static ENEMIES table", () => {
    const wireEnemy = createCombatEnemy({
      enemyId: "unlisted_rust_hydra",
      name: "Unlisted Hydra",
      attack: 3,
      attackElement: "fire",
      armor: 6,
      effectiveArmor: 6,
      attacks: [
        { damage: 3, element: "fire", ability: null },
        { damage: 3, element: "fire", ability: null },
        { damage: 2, element: "ice", ability: "poison" },
      ],
    });
    const attacks = getEnemyAttacks(wireEnemy);
    expect(attacks).toHaveLength(3);
    expect(groupEnemyAttacks(attacks)).toEqual([
      { element: "fire", damage: 3, count: 2 },
      { element: "ice", damage: 2, count: 1 },
    ]);
    expect(getEnemyAttackElements(wireEnemy)).toEqual(["fire", "ice"]);

    const mounted = mountInDom(<EnemyDetailPanel enemy={wireEnemy} onClose={noop} />);
    try {
      const body = mounted.happyWindow.document.body as unknown as Document["body"];
      const armorContent = getArmorStatContent(body);
      expect(armorContent.querySelector(".enemy-detail-stat-value")?.textContent?.trim()).toBe("6");

      const attackStat = body.querySelector(".enemy-detail-stat--attacks");
      expect(attackStat).not.toBeNull();
      expect(attackStat?.querySelector(".enemy-detail-stat-label")?.textContent?.trim()).toBe("Attacks");

      const attackValues = Array.from(
        body.querySelectorAll(".enemy-detail-attack-group .enemy-detail-stat-value")
      ).map((el) => el.textContent?.trim());
      expect(attackValues).toEqual(["3×2", "2"]);

      const elementLabels = Array.from(
        body.querySelectorAll(".enemy-detail-element-badge")
      ).map((el) => el.textContent?.trim());
      expect(elementLabels).toEqual(["Fire", "Ice"]);
    } finally {
      mounted.unmount();
    }
  });

  it("hides armor and fame stats for General Volkare while showing his die-rolled attack and abilities", () => {
    const volkareEnemy = createCombatEnemy({
      instanceId: "volkare_0",
      enemyId: "volkare",
      name: "General Volkare",
      color: "red",
      attack: 3,
      attackElement: "fire",
      armor: 0,
      effectiveArmor: 0,
      fame: 0,
      abilities: ["brutal", "assassination", "arcane_immunity"],
      resistances: [],
      isVolkare: true,
    });
    const mounted = mountInDom(<EnemyDetailPanel enemy={volkareEnemy} onClose={noop} />);
    try {
      const body = mounted.happyWindow.document.body as unknown as Document["body"];
      const statLabels = Array.from(body.querySelectorAll(".enemy-detail-stat-label")).map((el) =>
        el.textContent?.trim()
      );
      expect(statLabels).toEqual(["Fire"]);
      expect(statLabels).not.toContain("Armor");
      expect(statLabels).not.toContain("Fame");

      const attackValue = body.querySelector(".enemy-detail-attack-group .enemy-detail-stat-value");
      expect(attackValue?.textContent?.trim()).toBe("3");

      const abilityNames = Array.from(body.querySelectorAll(".enemy-detail-ability-name")).map((el) =>
        el.textContent?.trim()
      );
      expect(abilityNames).toContain("Brutal");
      expect(abilityNames).toContain("Assassination");
      expect(abilityNames).toContain("Arcane Immunity");
    } finally {
      mounted.unmount();
    }
  });

  it("distinguishes active vs stripped resistances using effectiveResistances (partial strip)", () => {
    const enemy = createCombatEnemy({
      resistances: [RESIST_PHYSICAL, RESIST_FIRE],
      effectiveResistances: [RESIST_FIRE],
    });
    const mounted = mountInDom(<EnemyDetailPanel enemy={enemy} onClose={noop} />);
    try {
      const body = mounted.happyWindow.document.body as unknown as Document["body"];
      const activeItems = Array.from(
        body.querySelectorAll(".enemy-detail-resistance:not(.enemy-detail-resistance--removed)"),
      );
      const removedItems = Array.from(
        body.querySelectorAll(".enemy-detail-resistance--removed"),
      );

      expect(activeItems).toHaveLength(1);
      expect(activeItems[0]?.querySelector(".enemy-detail-resistance-name")?.textContent?.trim()).toBe(
        "Fire Resistance",
      );
      expect(activeItems[0]?.querySelector(".enemy-detail-tip")?.textContent).toBeTruthy();

      expect(removedItems).toHaveLength(1);
      expect(removedItems[0]?.querySelector("s.enemy-detail-resistance-name")?.textContent?.trim()).toBe(
        "Physical Resistance",
      );
      expect(removedItems[0]?.querySelector(".enemy-detail-resistance-status")?.textContent?.trim()).toBe(
        "Removed",
      );
      expect(removedItems[0]?.querySelector(".enemy-detail-tip")).toBeNull();
    } finally {
      mounted.unmount();
    }
  });

  it("marks all resistances as removed when effectiveResistances is empty (e.g. Expose)", () => {
    const enemy = createCombatEnemy({
      resistances: [RESIST_PHYSICAL, RESIST_FIRE],
      effectiveResistances: [],
    });
    const mounted = mountInDom(<EnemyDetailPanel enemy={enemy} onClose={noop} />);
    try {
      const body = mounted.happyWindow.document.body as unknown as Document["body"];
      const activeItems = Array.from(
        body.querySelectorAll(".enemy-detail-resistance:not(.enemy-detail-resistance--removed)"),
      );
      const removedNames = Array.from(
        body.querySelectorAll(".enemy-detail-resistance--removed s.enemy-detail-resistance-name"),
      ).map((el) => el.textContent?.trim());

      expect(activeItems).toHaveLength(0);
      expect(removedNames).toEqual(["Physical Resistance", "Fire Resistance"]);
      expect(body.querySelector(".enemy-detail-note")).toBeNull();
    } finally {
      mounted.unmount();
    }
  });

  it("falls back to printed resistances when effectiveResistances is omitted", () => {
    const enemy = createCombatEnemy({
      resistances: [RESIST_PHYSICAL],
    });
    const mounted = mountInDom(<EnemyDetailPanel enemy={enemy} onClose={noop} />);
    try {
      const body = mounted.happyWindow.document.body as unknown as Document["body"];
      const activeItems = Array.from(
        body.querySelectorAll(".enemy-detail-resistance:not(.enemy-detail-resistance--removed)"),
      );
      const removedItems = Array.from(
        body.querySelectorAll(".enemy-detail-resistance--removed"),
      );

      expect(activeItems).toHaveLength(1);
      expect(activeItems[0]?.querySelector(".enemy-detail-resistance-name")?.textContent?.trim()).toBe(
        "Physical Resistance",
      );
      expect(removedItems).toHaveLength(0);
    } finally {
      mounted.unmount();
    }
  });
});

describe("PixiEnemyCard modified armor badge", () => {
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

  async function mountCards(cards: EnemyCardData[]) {
    const harness = createPixiDomHarness();
    const { app, overlayLayer } = createMockPixiApp();

    const renderCards = (nextCards: EnemyCardData[]) => (
      <PixiAppProvider>
        <PixiTestBinder app={app} overlayLayer={overlayLayer}>
          <PixiEnemyCard enemies={nextCards} />
        </PixiTestBinder>
      </PixiAppProvider>
    );

    await act(async () => {
      harness.root.render(renderCards(cards));
    });

    const getCardContainer = (instanceId: string): Container => {
      const root = overlayLayer.children[0] as Container | undefined;
      expect(root).toBeInstanceOf(Container);
      const card = root!.children.find((child) => child.label === `enemy-card-${instanceId}`);
      expect(card).toBeInstanceOf(Container);
      return card as Container;
    };

    return {
      getCardContainer,
      async rerender(nextCards: EnemyCardData[]) {
        await act(async () => {
          harness.root.render(renderCards(nextCards));
        });
      },
      async cleanup() {
        await harness.cleanup();
        app.destroy(true);
      },
    };
  }

  it("omits armor-badge for unmodified enemies", async () => {
    const unmodified = createCombatEnemy({ instanceId: "enemy_0", armor: 5, effectiveArmor: 5 });

    const mounted = await mountCards([createEnemyCardData(unmodified)]);
    try {
      const card0 = mounted.getCardContainer("enemy_0");
      const band2 = card0.children.find((c) => c.label === "trait-badges") as Container;
      expect(card0.children.find((c) => c.label === "armor-badge")).toBeUndefined();
      expect(band2?.children.find((c) => c.label === "armor-badge")).toBeUndefined();
    } finally {
      await mounted.cleanup();
    }
  });

  it("renders reduced and increased armor badges inside Band 2 below name-section with struck-through base armor while keeping Band 3 aligned", async () => {
    const reduced = createCombatEnemy({
      instanceId: "enemy_0",
      armor: 5,
      effectiveArmor: 2,
      isBlocked: true,
    });
    const increased = createCombatEnemy({
      instanceId: "enemy_1",
      enemyId: ENEMY_ORC_TRACKER,
      name: "Orc Tracker",
      armor: 3,
      effectiveArmor: 6,
    });

    const mounted = await mountCards([createEnemyCardData(reduced), createEnemyCardData(increased)]);
    try {
      const reducedCard = mounted.getCardContainer("enemy_0");
      const nameIdx = reducedCard.children.findIndex((c) => c.label === "name-section");
      const band2Idx = reducedCard.children.findIndex((c) => c.label === "trait-badges");
      const blockedIdx = reducedCard.children.findIndex((c) => c.label === "blocked-badge");
      expect(nameIdx).toBeGreaterThanOrEqual(0);
      expect(band2Idx).toBe(nameIdx + 1);
      expect(blockedIdx).toBe(band2Idx + 1);

      const reducedBand2 = reducedCard.children[band2Idx] as Container;
      const reducedBadge = reducedBand2.children.find((c) => c.label === "armor-badge") as Container;
      expect(reducedBadge).toBeDefined();
      const reducedBase = reducedBadge.children.find((c) => c.label === "armor-base") as Text;
      const reducedStrike = reducedBadge.children.find((c) => c.label === "armor-strike") as Graphics;
      const reducedEffective = reducedBadge.children.find((c) => c.label === "armor-effective") as Text;
      expect(reducedBase.text).toBe("5");
      expectStrikeCrossesText(reducedStrike, reducedBase);
      expect(reducedEffective.text).toBe("2");
      expect(reducedEffective.style.fill).toBe(0x7dd87d);

      const increasedCard = mounted.getCardContainer("enemy_1");
      const incNameIdx = increasedCard.children.findIndex((c) => c.label === "name-section");
      const incBand2Idx = increasedCard.children.findIndex((c) => c.label === "trait-badges");
      expect(incBand2Idx).toBe(incNameIdx + 1);

      const incBand2 = increasedCard.children[incBand2Idx] as Container;
      const increasedBadge = incBand2.children.find((c) => c.label === "armor-badge") as Container;
      expect(increasedBadge).toBeDefined();
      const incBase = increasedBadge.children.find((c) => c.label === "armor-base") as Text;
      const incStrike = increasedBadge.children.find((c) => c.label === "armor-strike") as Graphics;
      const incEffective = increasedBadge.children.find((c) => c.label === "armor-effective") as Text;
      expect(incBase.text).toBe("3");
      expectStrikeCrossesText(incStrike, incBase);
      expect(incEffective.text).toBe("6");
      expect(incEffective.style.fill).toBe(0xe8a864);

      // Blocking Elusive Orc Tracker drops effectiveArmor back to base 3, removing armor-badge from Band 2.
      await mounted.rerender([
        createEnemyCardData(reduced),
        createEnemyCardData({ ...increased, isBlocked: true, effectiveArmor: 3 }),
      ]);
      const clearedCard = mounted.getCardContainer("enemy_1");
      const clearedBand2 = clearedCard.children.find((c) => c.label === "trait-badges") as Container;
      expect(clearedBand2.children.find((c) => c.label === "armor-badge")).toBeUndefined();
      expect(clearedCard.children.find((c) => c.label === "blocked-badge")).toBeDefined();
    } finally {
      await mounted.cleanup();
    }
  });

  it("suppresses armor-badge when enemy is defeated even if armor was modified", async () => {
    const defeatedReduced = createCombatEnemy({
      instanceId: "enemy_0",
      armor: 5,
      effectiveArmor: 2,
      isDefeated: true,
    });

    const mounted = await mountCards([createEnemyCardData(defeatedReduced)]);
    try {
      const card = mounted.getCardContainer("enemy_0");
      const band2 = card.children.find((c) => c.label === "trait-badges") as Container;
      expect(card.children.find((c) => c.label === "defeated-badge")).toBeDefined();
      expect(card.children.find((c) => c.label === "armor-badge")).toBeUndefined();
      expect(band2?.children.find((c) => c.label === "armor-badge")).toBeUndefined();
    } finally {
      await mounted.cleanup();
    }
  });
});
