import { describe, expect, it, spyOn } from "bun:test";
import { Assets, Texture } from "pixi.js";
import { act } from "react";
import { TACTIC_EARLY_BIRD, UNIT_PEASANTS, UNIT_STATE_READY } from "@mage-knight/shared";
import { CardInteractionProvider } from "../src/components/CardInteraction";
import { GameView } from "../src/components/GameView";
import { GameContext } from "../src/contexts/GameContext";
import { AnimationDispatcherProvider } from "../src/contexts/AnimationDispatcherContext";
import { CinematicProvider } from "../src/contexts/CinematicContext";
import { DebugDisplayProvider } from "../src/contexts/DebugDisplayContext";
import { GameIntroProvider } from "../src/contexts/GameIntroContext";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import { PixiAppProvider } from "../src/contexts/PixiAppContext";
import {
  PENDING_KIND_SITE_REWARD_CHOICE,
  type ClientPendingInfo,
  type LegalAction,
} from "../src/rust/types";
import {
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
  TEST_PLAYER_0,
} from "./helpers/clientStateFixtures";
import {
  createPixiDomHarness,
  spyMockPixiApplicationInit,
  stubAtlasFetch,
} from "./helpers/pixiDomHarness";

function siteRewardPending(label = "Choose your reward"): ClientPendingInfo {
  return {
    kind: PENDING_KIND_SITE_REWARD_CHOICE,
    label,
    options: [],
  };
}

describe("GameView unit reward routing and hotkey guards", () => {
  it("handles Spell -> Unit -> Spell transitions, blocks 2/S/Escape/backdrop/4, and closes cleanly after completion", async () => {
    const harness = createPixiDomHarness();
    const initSpy = spyMockPixiApplicationInit();
    const fetchSpy = stubAtlasFetch();
    const loadSpy = spyOn(Assets, "load").mockImplementation(
      (async () => Texture.WHITE) as typeof Assets.load,
    );

    const spellReward: LegalAction = {
      SelectReward: { card_id: "fireball", reward_index: 0, unit_id: null },
    };
    const unitReward: LegalAction = {
      SelectReward: { card_id: UNIT_PEASANTS, reward_index: 0, unit_id: UNIT_PEASANTS },
    };
    const disbandReward: LegalAction = {
      DisbandUnitForReward: { unit_instance_id: "u1", reward_unit_id: UNIT_PEASANTS },
    };

    const renderView = async (
      pending: ClientPendingInfo | null,
      legalActions: LegalAction[],
      epoch: number,
      withUnit = false,
    ) => {
      const player = createMinimalPlayer({
        id: TEST_PLAYER_0,
        selectedTactic: TACTIC_EARLY_BIRD,
        pending,
        units: withUnit
          ? [{ instanceId: "u1", unitId: UNIT_PEASANTS, state: UNIT_STATE_READY, wounded: false, level: 1, woundCount: 0 }]
          : [],
      });
      const state = createMinimalState({
        currentPlayerId: TEST_PLAYER_0,
        players: [player],
        offers: {
          units: [UNIT_PEASANTS],
          spells: ["fireball"],
          advancedActions: [],
          monasteryAdvancedActions: [],
        },
      });
      await act(async () => {
        harness.root.render(
          <GameContext.Provider
            value={createMockGameContext(state, legalActions, () => true, {
              myPlayerId: TEST_PLAYER_0,
              epoch,
            })}
          >
            <AnimationDispatcherProvider>
              <GameIntroProvider initialComplete>
                <CinematicProvider>
                  <OverlayProvider>
                    <DebugDisplayProvider>
                      <PixiAppProvider>
                        <CardInteractionProvider>
                          <GameView />
                        </CardInteractionProvider>
                      </PixiAppProvider>
                    </DebugDisplayProvider>
                  </OverlayProvider>
                </CinematicProvider>
              </GameIntroProvider>
            </AnimationDispatcherProvider>
          </GameContext.Provider>,
        );
      });
    };

    const pressKey = async (key: string, code: string) => {
      await act(async () => {
        window.dispatchEvent(new KeyboardEvent("keydown", { key, code, bubbles: true }));
      });
    };

    try {
      // 1. Spell reward opens RewardSelection (NOT OfferView)
      await renderView(siteRewardPending("Choose a spell"), [spellReward], 1);
      expect(harness.host.querySelector(".offer-view")).toBeNull();
      expect(harness.host.querySelector(".piece-picker")).not.toBeNull();

      // 2. Spell -> Unit auto-opens OfferView in reward mode
      await renderView(siteRewardPending("Choose a unit"), [unitReward, "ForfeitUnitReward"], 2);
      expect(harness.host.querySelector(".piece-picker")).toBeNull();
      expect(harness.host.querySelector(".offer-view.offer-view--reward")).not.toBeNull();

      // 3. Hotkeys 2, S, Escape, 4, and backdrop click do NOT dismiss or corrupt offer visibility
      await pressKey("2", "Digit2");
      await pressKey("s", "KeyS");
      await pressKey("Escape", "Escape");
      await pressKey("4", "Digit4");
      await act(async () => {
        (harness.host.querySelector(".offer-view__away") as HTMLButtonElement | null)?.click();
      });
      expect(harness.host.querySelector(".offer-view.offer-view--reward")).not.toBeNull();

      // 4. Unit -> Spell closes OfferView immediately and opens RewardSelection
      await renderView(siteRewardPending("Choose another spell"), [spellReward], 3);
      expect(harness.host.querySelector(".offer-view")).toBeNull();
      expect(harness.host.querySelector(".piece-picker")).not.toBeNull();

      // 5. Manually open OfferView, then start a unit reward -> pressing completion closes cleanly
      await renderView(null, ["EndTurn"], 4);
      await pressKey("4", "Digit4");
      expect(harness.host.querySelector(".offer-view")).not.toBeNull();
      await renderView(siteRewardPending("Unit reward 1"), [disbandReward, "ForfeitUnitReward"], 5, true);
      expect(harness.host.querySelector(".offer-view.offer-view--reward")).not.toBeNull();
      await act(async () => {
        (harness.host.querySelector('[data-testid="disband-unit-u1"]') as HTMLButtonElement).click();
      });
      expect(
        harness.host.querySelector('[data-testid="disband-unit-u1"]')?.getAttribute("aria-pressed"),
      ).toBe("true");

      // 6. Sequential Unit -> Unit reward resets selectedDisbandUnitId on epoch change
      await renderView(siteRewardPending("Unit reward 2"), [disbandReward, "ForfeitUnitReward"], 6, true);
      expect(
        harness.host.querySelector('[data-testid="disband-unit-u1"]')?.getAttribute("aria-pressed"),
      ).toBe("false");

      // 7. Reward completes -> OfferView closes completely (not stuck open from step 5)
      await renderView(null, ["EndTurn"], 7, true);
      expect(harness.host.querySelector(".offer-view")).toBeNull();
    } finally {
      harness.cleanup();
      initSpy.mockRestore();
      fetchSpy.mockRestore();
      loadSpy.mockRestore();
    }
  });
});
