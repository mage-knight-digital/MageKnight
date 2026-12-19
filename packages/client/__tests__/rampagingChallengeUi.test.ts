import { describe, expect, it } from "bun:test";
import { buildRampagingChallengeModel } from "../src/components/Overlays/RampagingChallengeOverlay";
import { formatAction } from "../src/utils/formatAction";
import {
  ACTION_UNDO,
  PENDING_KIND_CHALLENGE_RAMPAGING_SELECTION,
  type LegalAction,
} from "../src/rust/types";
import { createMinimalPlayer, createMinimalState } from "./helpers/clientStateFixtures";

describe("RampagingChallengeOverlay view model", () => {
  it("stays inactive without pending kind or rampaging selection actions", () => {
    const model = buildRampagingChallengeModel(
      createMinimalState(),
      createMinimalPlayer(),
      ["EndTurn"],
    );
    expect(model.isActive).toBe(false);
    expect(model.addTargets).toHaveLength(0);
    expect(model.confirmAction).toBeUndefined();
    expect(model.undoAction).toBeUndefined();
  });

  it("formats enemy summaries, pending label, confirm, and undo actions", () => {
    const addA: LegalAction = { AddRampagingHex: { hex: { q: 1, r: 0 } } };
    const addB: LegalAction = { AddRampagingHex: { hex: { q: 2, r: -1 } } };
    const confirm: LegalAction = "ConfirmRampagingChallenge";
    const state = createMinimalState({
      map: {
        hexes: {
          "1,0": {
            coord: { q: 1, r: 0 },
            terrain: "plains",
            tileId: "countryside_1",
            site: null,
            rampagingEnemies: ["orc_marauder"],
            enemies: [{ color: "green", isRevealed: true, tokenId: "prowlers_1" }],
            ruinsToken: null,
            shieldTokens: [],
          },
          "2,-1": {
            coord: { q: 2, r: -1 },
            terrain: "hills",
            tileId: "countryside_2",
            site: null,
            rampagingEnemies: ["draconum"],
            enemies: [{ color: "red", isRevealed: false, tokenId: null }],
            ruinsToken: null,
            shieldTokens: [],
          },
        },
        tiles: [],
      },
    });
    const player = createMinimalPlayer({
      pending: {
        kind: PENDING_KIND_CHALLENGE_RAMPAGING_SELECTION,
        label: "Challenge rampaging enemies adjacent to assault",
        options: [],
        selected: [],
        cardIds: [],
        skillIds: [],
      },
    });

    const model = buildRampagingChallengeModel(state, player, [addA, addB, confirm, ACTION_UNDO]);
    expect(model.isActive).toBe(true);
    expect(model.title).toBe("Challenge rampaging enemies adjacent to assault");
    expect(model.addTargets).toHaveLength(2);
    expect(model.addTargets[0]?.enemySummary).toBe("Prowlers");
    expect(model.addTargets[0]?.action).toBe(addA);
    expect(model.addTargets[1]?.enemySummary).toBe("Red enemy");
    expect(model.addTargets[1]?.action).toBe(addB);
    expect(model.confirmAction).toBe(confirm);
    expect(model.undoAction).toBe(ACTION_UNDO);
  });

  it("formats AddRampagingHex and ConfirmRampagingChallenge labels", () => {
    expect(formatAction({ AddRampagingHex: { hex: { q: 1, r: -2 } } })).toBe(
      "Add rampaging (1,-2)",
    );
    expect(formatAction("ConfirmRampagingChallenge")).toBe("Enter Combat");
  });
});
