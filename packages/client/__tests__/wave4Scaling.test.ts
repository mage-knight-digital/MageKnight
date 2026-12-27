import { describe, expect, test } from "bun:test";
import {
  getCardStageAsideLayout,
  getCardStageRect,
} from "../src/components/CardInteraction/cardStageGeometry";
import { getEnemyRow, PHASE_TRACK_TO_TOKEN_GAP, ENEMY_TOKEN_RIM_OFFSET } from "../src/components/Combat/combatLayout";
import { estimateEnemyPlateHeight } from "../src/components/Combat/PixiEnemyCard";
import { getPieceHeight } from "../src/components/PiecePicker/pieceLayout";
import { PIECE_UNIT } from "../src/components/PiecePicker/pieceFace";
import { getPlayedCardTrayTopY } from "../src/components/Hand/playedCards";
import { computeTopGapBounds } from "../src/utils/topGapLayout";
import {
  ABILITY_FORTIFIED,
  COMBAT_PHASE_RANGED_SIEGE,
  ELEMENT_PHYSICAL,
} from "@mage-knight/shared";
import type { ClientCombatEnemy } from "../src/rust/types";

const VIEWPORTS = [
  { name: "1920x1080", width: 1920, height: 1080 },
  { name: "1440x900", width: 1440, height: 900 },
  { name: "1280x720", width: 1280, height: 720 },
  { name: "1024x768", width: 1024, height: 768 },
  { name: "960x640", width: 960, height: 640 },
  { name: "1280x600", width: 1280, height: 600 },
] as const;

function makeFortifiedEnemy(id: string): ClientCombatEnemy {
  return {
    instanceId: id,
    enemyId: id,
    name: "Diggers",
    armor: 3,
    effectiveArmor: 5,
    attack: 3,
    attackElement: ELEMENT_PHYSICAL,
    attacks: [{ damage: 3, element: ELEMENT_PHYSICAL, count: 1 }],
    abilities: [ABILITY_FORTIFIED],
    resistances: [],
    effectiveResistances: [],
    fame: 2,
    isBlocked: false,
    isDefeated: false,
    summonedBy: null,
  } as unknown as ClientCombatEnemy;
}

describe("Wave 4 scaling & layout invariants", () => {
  test("computeTopGapBounds centers CombatPhaseTrack strictly between RoundBoard and ManaSource with >=8px clearance", () => {
    const cases = [
      { width: 1440, leftRight: 347, rightLeft: 1230 },
      { width: 1024, leftRight: 265, rightLeft: 854 },
      { width: 960, leftRight: 260, rightLeft: 795 },
    ];
    for (const c of cases) {
      const bounds = computeTopGapBounds(c.width, c.leftRight, c.rightLeft);
      expect(bounds.left).toBeGreaterThanOrEqual(c.leftRight + 8);
      expect(bounds.right).toBeLessThanOrEqual(c.rightLeft - 8);
      expect(bounds.center - bounds.width / 2).toBeCloseTo(bounds.left, 5);
      expect(bounds.center + bounds.width / 2).toBeCloseTo(bounds.right, 5);
    }
  });

  test("combatLayout decouples plateWidth from vertical token shrink for multi-enemy and single-enemy rows", () => {
    for (const vp of [
      { width: 960, height: 640 },
      { width: 1280, height: 600 },
      { width: 1280, height: 720 },
    ]) {
      const row3 = getEnemyRow(vp, 3, {
        phaseTrackBottom: 80,
        bottomLimit: 280,
        plateReserveHeight: 156,
      });
      expect(row3.plateWidth).toBeGreaterThanOrEqual(140);
      expect(row3.centers[0]!.x - row3.plateWidth / 2).toBeGreaterThanOrEqual(0);
      expect(row3.centers[2]!.x + row3.plateWidth / 2).toBeLessThanOrEqual(vp.width);

      const row1 = getEnemyRow(vp, 1, {
        phaseTrackBottom: 80,
        bottomLimit: 280,
        plateReserveHeight: 156,
      });
      expect(row1.plateWidth).toBe(216);
    }
  });

  test("short-viewport combat CardStage + compact fortified enemy plates keep >=8px gap across all 6 viewports", () => {
    const enemy = makeFortifiedEnemy("diggers_1");
    const compactReserve = estimateEnemyPlateHeight({
      enemy,
      moves: [{ id: "atk", label: "Attack this enemy", isQuiet: false }],
      isTargeted: true,
      phase: COMBAT_PHASE_RANGED_SIEGE,
      isAtFortifiedSite: true,
      isEligibleTarget: false,
      isCompact: true,
    });
    expect(compactReserve).toBeLessThanOrEqual(130);

    const measuredPhaseBottomByVp: Record<string, number> = {
      "1920x1080": 99,
      "1440x900": 107,
      "1280x720": 68,
      "1024x768": 81,
      "960x640": 80,
      "1280x600": 61,
    };

    for (const vp of VIEWPORTS) {
      const ptB = measuredPhaseBottomByVp[vp.name]!;
      const stage = getCardStageRect(vp, { inCombat: true });
      const bottomLimit = stage.top - 16;
      const row = getEnemyRow(vp, 3, {
        phaseTrackBottom: ptB,
        bottomLimit,
        plateReserveHeight: compactReserve,
      });
      const minTop = row.centers[0]!.y - row.tokenRadius;
      const maxBottom = row.centers[0]!.y + row.tokenRadius + compactReserve;
      expect(minTop - ptB).toBeGreaterThanOrEqual(PHASE_TRACK_TO_TOKEN_GAP + ENEMY_TOKEN_RIM_OFFSET - 0.1);
      expect(stage.top - maxBottom).toBeGreaterThanOrEqual(8);
    }
  });

  test("getCardStageAsideLayout keeps sideways tray level with stage.top and clamps PAY WITH below minTop", () => {
    // 960x640 sideways tray with ~141px vertical room above activity-feed__toggle
    const vp960 = { width: 960, height: 640 };
    const stage960 = getCardStageRect(vp960);
    const sidewaysAside = getCardStageAsideLayout(vp960, stage960, 197, { minHeight: 118 });
    expect(sidewaysAside.placement).toBe("beside");
    expect(sidewaysAside.top).toBe(stage960.top);

    // 1440x900 combat PAY WITH clamped below enemyControlsBottomY + 8
    const vp1440 = { width: 1440, height: 900 };
    const stage1440 = getCardStageRect(vp1440, { inCombat: true });
    const payAside = getCardStageAsideLayout(vp1440, stage1440, 287, { minTop: 366 });
    expect(payAside.placement).toBe("beside");
    expect(payAside.top).toBeGreaterThanOrEqual(366);
  });

  test("getPieceHeight honors maxSpreadHeight for OfferView fitting above corner plates", () => {
    const height = getPieceHeight(
      { width: 960, height: 640 },
      [{ kind: PIECE_UNIT, count: 3, hasHeading: false }],
      { maxSpreadHeight: 300 },
    );
    expect(height + 56).toBeLessThanOrEqual(300);
  });

  test("getPlayedCardTrayTopY returns tray ceiling strictly above the ready hand", () => {
    const top1440 = getPlayedCardTrayTopY({ width: 1440, height: 900 }, "ready");
    expect(top1440).toBeGreaterThan(400);
    expect(top1440).toBeLessThan(675);
  });
});
