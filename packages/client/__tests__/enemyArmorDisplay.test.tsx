import { beforeAll, describe, expect, it } from "bun:test";
import { getYoga, LayoutSystem } from "@pixi/layout";
import { Container, Graphics, Text } from "pixi.js";
import { act } from "react";
import {
  ELEMENT_PHYSICAL,
  ENEMY_ORC_TRACKER,
  ENEMY_PROWLERS,
  type ClientCombatEnemy,
} from "@mage-knight/shared";
import { EnemyDetailPanel } from "../src/components/Combat/EnemyDetailPanel";
import { PixiEnemyCard, type EnemyCardData } from "../src/components/Combat/PixiEnemyCard";
import { PixiAppProvider } from "../src/contexts/PixiAppContext";
import { mountInDom } from "./helpers/domTestHarness";
import {
  createMockPixiApp,
  createPixiDomHarness,
  PixiTestBinder,
} from "./helpers/pixiDomHarness";

const noop = () => {};

function createCombatEnemy(overrides: Partial<ClientCombatEnemy> = {}): ClientCombatEnemy {
  return {
    instanceId: "enemy_0",
    enemyId: ENEMY_PROWLERS,
    name: "Prowlers",
    attack: 4,
    attackElement: ELEMENT_PHYSICAL,
    armor: 5,
    effectiveArmor: 5,
    fame: 2,
    abilities: [],
    resistances: [],
    isBlocked: false,
    isDefeated: false,
    damageAssigned: false,
    ...overrides,
  };
}

function createEnemyCardData(
  enemy: ClientCombatEnemy,
  overrides: Partial<EnemyCardData> = {}
): EnemyCardData {
  return {
    enemy,
    position: { x: 400, y: 240 },
    tokenRadius: 48,
    blockActions: [],
    bannerFearActions: [],
    damageToUnitActions: [],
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
  const strikeBounds = strike.getLocalBounds();
  const baseBounds = baseText.getLocalBounds();
  expect(strikeBounds.width).toBeGreaterThan(0);
  expect(strikeBounds.height).toBeGreaterThan(0);
  expect(strikeBounds.minX).toBeLessThanOrEqual(baseText.x + baseBounds.minX);
  expect(strikeBounds.maxX).toBeGreaterThanOrEqual(baseText.x + baseBounds.maxX);
  expect(strikeBounds.minY).toBeGreaterThanOrEqual(baseText.y + baseBounds.minY);
  expect(strikeBounds.maxY).toBeLessThanOrEqual(baseText.y + baseBounds.maxY);
}

describe("EnemyDetailPanel effective armor display", () => {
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

  it("falls back cleanly to base armor when effectiveArmor is omitted (legacy replay)", () => {
    const legacyEnemy: ClientCombatEnemy = {
      instanceId: "enemy_0",
      enemyId: ENEMY_PROWLERS,
      name: "Prowlers",
      attack: 4,
      attackElement: ELEMENT_PHYSICAL,
      armor: 4,
      fame: 2,
      abilities: [],
      resistances: [],
      isBlocked: false,
      isDefeated: false,
      damageAssigned: false,
    };
    const mounted = mountInDom(<EnemyDetailPanel enemy={legacyEnemy} onClose={noop} />);
    try {
      const armorContent = getArmorStatContent(mounted.happyWindow.document.body as unknown as Document["body"]);
      expect(armorContent.querySelector(".enemy-detail-stat-base")).toBeNull();
      expect(armorContent.querySelector(".enemy-detail-stat-value")?.textContent?.trim()).toBe("4");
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

  it("omits armor-badge for unmodified enemies and legacy snapshots without effectiveArmor", async () => {
    const unmodified = createCombatEnemy({ instanceId: "enemy_0", armor: 5, effectiveArmor: 5 });
    const legacy: ClientCombatEnemy = {
      instanceId: "enemy_1",
      enemyId: ENEMY_PROWLERS,
      name: "Prowlers",
      attack: 4,
      attackElement: ELEMENT_PHYSICAL,
      armor: 4,
      fame: 2,
      abilities: [],
      resistances: [],
      isBlocked: false,
      isDefeated: false,
      damageAssigned: false,
    };

    const mounted = await mountCards([createEnemyCardData(unmodified), createEnemyCardData(legacy)]);
    try {
      const card0 = mounted.getCardContainer("enemy_0");
      const card1 = mounted.getCardContainer("enemy_1");
      expect(card0.children.find((c) => c.label === "armor-badge")).toBeUndefined();
      expect(card1.children.find((c) => c.label === "armor-badge")).toBeUndefined();
    } finally {
      await mounted.cleanup();
    }
  });

  it("renders reduced and increased armor badges immediately below name-section with struck-through base armor", async () => {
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
      const badgeIdx = reducedCard.children.findIndex((c) => c.label === "armor-badge");
      const blockedIdx = reducedCard.children.findIndex((c) => c.label === "blocked-badge");
      expect(nameIdx).toBeGreaterThanOrEqual(0);
      expect(badgeIdx).toBe(nameIdx + 1);
      expect(blockedIdx).toBe(badgeIdx + 1);

      const reducedBadge = reducedCard.children[badgeIdx] as Container;
      const reducedBase = reducedBadge.children.find((c) => c.label === "armor-base") as Text;
      const reducedStrike = reducedBadge.children.find((c) => c.label === "armor-strike") as Graphics;
      const reducedEffective = reducedBadge.children.find((c) => c.label === "armor-effective") as Text;
      expect(reducedBase.text).toBe("5");
      expectStrikeCrossesText(reducedStrike, reducedBase);
      expect(reducedEffective.text).toBe("2");
      expect(reducedEffective.style.fill).toBe(0x7dd87d);

      const increasedCard = mounted.getCardContainer("enemy_1");
      const incNameIdx = increasedCard.children.findIndex((c) => c.label === "name-section");
      const incBadgeIdx = increasedCard.children.findIndex((c) => c.label === "armor-badge");
      expect(incBadgeIdx).toBe(incNameIdx + 1);

      const increasedBadge = increasedCard.children[incBadgeIdx] as Container;
      const incBase = increasedBadge.children.find((c) => c.label === "armor-base") as Text;
      const incStrike = increasedBadge.children.find((c) => c.label === "armor-strike") as Graphics;
      const incEffective = increasedBadge.children.find((c) => c.label === "armor-effective") as Text;
      expect(incBase.text).toBe("3");
      expectStrikeCrossesText(incStrike, incBase);
      expect(incEffective.text).toBe("6");
      expect(incEffective.style.fill).toBe(0xd4a574);

      // Blocking Elusive Orc Tracker drops effectiveArmor back to base 3, removing armor-badge.
      await mounted.rerender([
        createEnemyCardData(reduced),
        createEnemyCardData({ ...increased, isBlocked: true, effectiveArmor: 3 }),
      ]);
      const clearedCard = mounted.getCardContainer("enemy_1");
      expect(clearedCard.children.find((c) => c.label === "armor-badge")).toBeUndefined();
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
      expect(card.children.find((c) => c.label === "defeated-badge")).toBeDefined();
      expect(card.children.find((c) => c.label === "armor-badge")).toBeUndefined();
    } finally {
      await mounted.cleanup();
    }
  });
});
