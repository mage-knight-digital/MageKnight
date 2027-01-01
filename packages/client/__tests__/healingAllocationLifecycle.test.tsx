import { describe, expect, it, mock } from "bun:test";
import { act } from "react";
import {
  CARD_MARCH,
  CARD_WOUND,
  GAME_LAUNCH_MODE_SOLO,
  GAME_SEAT_CONTROLLER_LOCAL,
  HERO_ARYTHEA,
  HERO_KRANG,
  RECRUIT_SITE_MONASTERY,
  RECRUIT_SITE_VILLAGE,
  SCENARIO_SOLO_CONQUEST,
  UNIT_STATE_READY,
  UNIT_UTEM_GUARDSMEN,
  type GameConfig,
} from "@mage-knight/shared";
import { HealingAllocationOverlay } from "../src/components/Overlays/HealingAllocationOverlay";
import { GameContext } from "../src/contexts/GameContext";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import type { ClientGameState, LegalAction, ServerMessage } from "../src/rust";
import { createMinimalPlayer, createMinimalState, createMockGameContext } from "./helpers/clientStateFixtures";
import { mountInDom } from "./helpers/domTestHarness";
import { type FakeSocketContext } from "./helpers/fakeWebSocketHarness";
import { mountGameProviderHarness } from "./helpers/gameProviderTestHarness";

const SOLO_CONFIG: GameConfig = {
  launchMode: GAME_LAUNCH_MODE_SOLO,
  scenarioId: SCENARIO_SOLO_CONQUEST,
  heroIds: [HERO_ARYTHEA],
  playerIds: ["player_0"],
  seats: [
    { playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL },
  ],
};

interface WireSnapshot {
  readonly state: ClientGameState;
  readonly legalActions: LegalAction[];
  readonly epoch: number;
}

function makeMonasteryState(options?: {
  readonly isBurned?: boolean;
  readonly isConquered?: boolean;
  readonly healingPoints?: number;
  readonly influencePoints?: number;
  readonly unitWoundCount?: number;
  readonly heroWounds?: number;
}): ClientGameState {
  const unitWoundCount = options?.unitWoundCount ?? 2;
  const heroWounds = options?.heroWounds ?? 1;
  const hand = [
    ...Array.from({ length: heroWounds }, () => CARD_WOUND),
    CARD_MARCH,
  ];
  return createMinimalState({
    currentPlayerId: "player_0",
    players: [
      createMinimalPlayer({
        id: "player_0",
        hero: HERO_ARYTHEA,
        position: { q: 0, r: 0 },
        hand,
        influencePoints: options?.influencePoints ?? 6,
        healingPoints: options?.healingPoints ?? 1,
        isInteracting: true,
        reputationBonusAppliedThisTurn: true,
        units:
          unitWoundCount > 0
            ? [
                {
                  instanceId: "u_poison",
                  unitId: "utem_guardsmen",
                  state: UNIT_STATE_READY,
                  wounded: true,
                  level: 2,
                  woundCount: unitWoundCount,
                },
              ]
            : [],
      }),
    ],
    map: {
      hexes: {
        "0,0": {
          coord: { q: 0, r: 0 },
          terrain: "plains",
          site: {
            siteType: RECRUIT_SITE_MONASTERY,
            owner: null,
            isConquered: options?.isConquered ?? false,
            isBurned: options?.isBurned ?? false,
            cityColor: null,
            mineColor: null,
          },
          enemies: [],
          shieldTokens: [],
          rampagingEnemies: [],
          tileId: "countryside_1",
          ruinsToken: null,
        },
      },
      tiles: [],
      tileSlots: {},
    },
  });
}

function mountHealingWithFakeSocket(options: {
  readonly initialSnapshot: WireSnapshot;
  readonly onServerAction: (
    action: LegalAction,
    current: WireSnapshot,
  ) => WireSnapshot | { readonly error: string; readonly errorCode: string };
  readonly onClose: () => void;
}) {
  let activeSnapshot = options.initialSnapshot;
  let activeCtx: FakeSocketContext | null = null;
  const queued: Array<() => void> = [];
  const sentActions: Array<{ action: LegalAction; epoch: number }> = [];

  const harness = mountGameProviderHarness({
    gameConfig: SOLO_CONFIG,
    initialReadyState: 1,
    onConnect: (ctx) => {
      activeCtx = ctx;
      queued.push(() => {
        ctx.open();
        ctx.deliverImmediate({
          type: "state_update",
          state: activeSnapshot.state,
          legal_actions: activeSnapshot.legalActions,
          epoch: activeSnapshot.epoch,
          events: [],
        });
      });
    },
    onClientMessage: (msg, ctx) => {
      if (msg.type !== "action") return;
      sentActions.push({ action: msg.action, epoch: msg.epoch });
      const outcome = options.onServerAction(msg.action, activeSnapshot);
      if ("error" in outcome) {
        const errMsg: ServerMessage = {
          type: "error",
          message: outcome.error,
          errorCode: outcome.errorCode,
        };
        queued.push(() => ctx.deliverImmediate(errMsg));
        return;
      }
      activeSnapshot = outcome;
      queued.push(() =>
        ctx.deliverImmediate({
          type: "state_update",
          state: activeSnapshot.state,
          legal_actions: activeSnapshot.legalActions,
          epoch: activeSnapshot.epoch,
          events: [],
        }),
      );
    },
    children: (
      <OverlayProvider>
        <HealingAllocationOverlay isOpen onClose={options.onClose} />
      </OverlayProvider>
    ),
  });

  const flush = () => {
    while (queued.length > 0) {
      const next = queued.shift()!;
      act(() => next());
    }
  };

  const flushOne = () => {
    const next = queued.shift();
    if (!next) {
      throw new Error("Expected a queued server message to flush");
    }
    act(() => next());
  };

  return { harness, sentActions, flush, flushOne, getSocket: () => activeCtx };
}

function clickPlusFor(dom: { queryAll: (s: string) => Element[] }, labelFragment: string) {
  const buttons = dom.queryAll("button.healing__step") as HTMLButtonElement[];
  const btn = buttons.find((b) =>
    (b.getAttribute("aria-label") ?? "").includes(`Heal one more: ${labelFragment}`),
  );
  if (!btn) {
    throw new Error(`Could not find increment button for ${labelFragment}`);
  }
  act(() => btn.click());
}

describe("HealingAllocationOverlay lifecycle with GameProvider", () => {
  it("completes a multi-step sequence across epochs and closes on final step", () => {
    const onClose = mock(() => {});
    const poolAction: LegalAction = { SpendHealingOnUnit: { unit_instance_id: "u_poison" } };
    const siteAction: LegalAction = { HealUnitAtSite: { unit_instance_id: "u_poison" } };
    const heroAction: LegalAction = { InteractSite: { healing: 1 } };

    // 1 pool HP + 8 Inf (4 buyable HP) at Monastery = 5 HP -> 2 poisoned wounds (4 HP) + 1 hero (1 HP)
    const initialSnapshot: WireSnapshot = {
      epoch: 5,
      state: makeMonasteryState({ healingPoints: 1, influencePoints: 8, unitWoundCount: 2, heroWounds: 1 }),
      legalActions: [poolAction, siteAction, heroAction],
    };

    const { harness, sentActions, flushOne } = mountHealingWithFakeSocket({
      initialSnapshot,
      onClose,
      onServerAction: (action, current) => {
        if (typeof action !== "string" && "SpendHealingOnUnit" in action) {
          return {
            epoch: current.epoch + 1,
            state: makeMonasteryState({ healingPoints: 0, influencePoints: 8, unitWoundCount: 1, heroWounds: 1 }),
            legalActions: [siteAction, heroAction],
          };
        }
        if (typeof action !== "string" && "HealUnitAtSite" in action) {
          return {
            epoch: current.epoch + 1,
            state: makeMonasteryState({ healingPoints: 0, influencePoints: 4, unitWoundCount: 0, heroWounds: 1 }),
            legalActions: [heroAction],
          };
        }
        return {
          epoch: current.epoch + 1,
          state: makeMonasteryState({ healingPoints: 0, influencePoints: 2, unitWoundCount: 0, heroWounds: 0 }),
          legalActions: [],
        };
      },
    });

    try {
      flushOne();

      clickPlusFor(harness.dom, "Utem Guardsmen");
      clickPlusFor(harness.dom, "Utem Guardsmen");
      clickPlusFor(harness.dom, "1 Wound in your hand");

      const confirm = harness.dom.query('[data-testid="confirm-healing-btn"]') as HTMLButtonElement;
      act(() => confirm.click());
      expect(sentActions).toEqual([{ action: poolAction, epoch: 5 }]);

      flushOne();
      expect(sentActions).toEqual([
        { action: poolAction, epoch: 5 },
        { action: siteAction, epoch: 6 },
      ]);

      flushOne();
      expect(sentActions).toEqual([
        { action: poolAction, epoch: 5 },
        { action: siteAction, epoch: 6 },
        { action: heroAction, epoch: 7 },
      ]);

      flushOne();
      expect(onClose).toHaveBeenCalledTimes(1);
    } finally {
      harness.dispose();
    }
  });

  it("un-wedges on step 2 action_not_legal error and retries only remaining steps", () => {
    const onClose = mock(() => {});
    const poolAction: LegalAction = { SpendHealingOnUnit: { unit_instance_id: "u_poison" } };
    const siteAction: LegalAction = { HealUnitAtSite: { unit_instance_id: "u_poison" } };
    const heroAction: LegalAction = { InteractSite: { healing: 1 } };
    let failSiteOnce = true;

    const initialSnapshot: WireSnapshot = {
      epoch: 5,
      state: makeMonasteryState({ healingPoints: 1, influencePoints: 8, unitWoundCount: 2, heroWounds: 1 }),
      legalActions: [poolAction, siteAction, heroAction],
    };

    const { harness, sentActions, flush } = mountHealingWithFakeSocket({
      initialSnapshot,
      onClose,
      onServerAction: (action, current) => {
        if (typeof action !== "string" && "SpendHealingOnUnit" in action) {
          return {
            epoch: current.epoch + 1,
            state: makeMonasteryState({ healingPoints: 0, influencePoints: 8, unitWoundCount: 1, heroWounds: 1 }),
            legalActions: [siteAction, heroAction],
          };
        }
        if (typeof action !== "string" && "HealUnitAtSite" in action) {
          if (failSiteOnce) {
            failSiteOnce = false;
            return { error: "Action is not legal in the current state.", errorCode: "action_not_legal" };
          }
          return {
            epoch: current.epoch + 1,
            state: makeMonasteryState({ healingPoints: 0, influencePoints: 4, unitWoundCount: 0, heroWounds: 1 }),
            legalActions: [heroAction],
          };
        }
        return {
          epoch: current.epoch + 1,
          state: makeMonasteryState({ healingPoints: 0, influencePoints: 2, unitWoundCount: 0, heroWounds: 0 }),
          legalActions: [],
        };
      },
    });

    try {
      flush();

      clickPlusFor(harness.dom, "Utem Guardsmen");
      clickPlusFor(harness.dom, "Utem Guardsmen");
      clickPlusFor(harness.dom, "1 Wound in your hand");

      const confirm = harness.dom.query('[data-testid="confirm-healing-btn"]') as HTMLButtonElement;
      const cancel = harness.dom.queryAll("button.healing__button").find((b) =>
        b.textContent?.includes("Not now"),
      ) as HTMLButtonElement;

      act(() => confirm.click());
      // Step 1 sent at epoch 5
      expect(sentActions).toEqual([{ action: poolAction, epoch: 5 }]);

      // Step 1 succeeds (epoch 6) -> Step 2 dispatched at epoch 6
      flush();
      expect(sentActions).toEqual([
        { action: poolAction, epoch: 5 },
        { action: siteAction, epoch: 6 },
      ]);

      // Step 2 rejected with action_not_legal (epoch stays 6)
      flush();
      const alert = harness.dom.query('[data-testid="healing-error"]');
      expect(alert).not.toBeNull();
      expect(alert?.getAttribute("role")).toBe("alert");
      expect(alert?.textContent).toContain("Action is not legal");
      expect(cancel.disabled).toBe(false);
      expect(confirm.disabled).toBe(false);
      expect(onClose).toHaveBeenCalledTimes(0);

      // Draft was decremented in lockstep: unit shows 1 remaining wound, hero shows 1
      expect(harness.dom.query('[data-testid="unit-heal-count-u_poison"]')?.textContent).toBe("1");
      expect(harness.dom.query('[data-testid="hero-heal-count"]')?.textContent).toBe("1");

      // Retry Confirm: MUST dispatch ONLY siteAction (never re-dispatching poolAction!)
      act(() => confirm.click());
      expect(sentActions).toEqual([
        { action: poolAction, epoch: 5 },
        { action: siteAction, epoch: 6 },
        { action: siteAction, epoch: 6 },
      ]);

      // Step 2 succeeds (epoch 7) -> Step 3 dispatched
      flush();
      expect(sentActions.at(-1)).toEqual({ action: heroAction, epoch: 7 });

      // Step 3 succeeds (epoch 8) -> closes
      flush();
      expect(onClose).toHaveBeenCalledTimes(1);
    } finally {
      harness.dispose();
    }
  });

  it("aborts submitting and shows a retryable error when the connection drops mid-sequence", () => {
    const onClose = mock(() => {});
    const poolAction: LegalAction = { SpendHealingOnUnit: { unit_instance_id: "u_poison" } };
    const heroAction: LegalAction = { InteractSite: { healing: 1 } };

    const initialSnapshot: WireSnapshot = {
      epoch: 10,
      state: makeMonasteryState({ healingPoints: 2, influencePoints: 4, unitWoundCount: 1, heroWounds: 1 }),
      legalActions: [poolAction, heroAction],
    };

    const { harness, flush, getSocket } = mountHealingWithFakeSocket({
      initialSnapshot,
      onClose,
      onServerAction: () => ({ error: "Unused", errorCode: "unused" }),
    });

    try {
      flush();
      clickPlusFor(harness.dom, "Utem Guardsmen");
      clickPlusFor(harness.dom, "1 Wound in your hand");

      const confirm = harness.dom.query('[data-testid="confirm-healing-btn"]') as HTMLButtonElement;
      const cancel = harness.dom.queryAll("button.healing__button").find((b) =>
        b.textContent?.includes("Not now"),
      ) as HTMLButtonElement;

      act(() => confirm.click());
      expect(confirm.disabled).toBe(true);
      expect(cancel.disabled).toBe(true);

      getSocket()?.closeFromServer(1006, "dropped");

      const alert = harness.dom.query('[data-testid="healing-error"]');
      expect(alert).not.toBeNull();
      expect(alert?.textContent).toContain("Connection lost");
      expect(harness.dom.query('[data-testid="unit-heal-count-u_poison"]')?.textContent).toBe("0");
      expect(harness.dom.query('[data-testid="hero-heal-count"]')?.textContent).toBe("0");
      expect(cancel.disabled).toBe(false);
      expect(onClose).toHaveBeenCalledTimes(0);

      // Escape closes immediately once un-wedged
      act(() => {
        window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
      });
      expect(onClose).toHaveBeenCalledTimes(1);
    } finally {
      harness.dispose();
    }
  });

  it("stays open with an error instead of closing when follow-up legal action disappears", () => {
    const onClose = mock(() => {});
    const poolAction: LegalAction = { SpendHealingOnUnit: { unit_instance_id: "u_poison" } };
    const heroAction: LegalAction = { InteractSite: { healing: 1 } };

    const initialSnapshot: WireSnapshot = {
      epoch: 3,
      state: makeMonasteryState({ healingPoints: 2, influencePoints: 4, unitWoundCount: 1, heroWounds: 1 }),
      legalActions: [poolAction, heroAction],
    };

    const { harness, flush } = mountHealingWithFakeSocket({
      initialSnapshot,
      onClose,
      onServerAction: (_action, current) => ({
        epoch: current.epoch + 1,
        state: makeMonasteryState({ healingPoints: 0, influencePoints: 4, unitWoundCount: 0, heroWounds: 1 }),
        legalActions: [],
      }),
    });

    try {
      flush();
      clickPlusFor(harness.dom, "Utem Guardsmen");
      clickPlusFor(harness.dom, "1 Wound in your hand");
      const confirm = harness.dom.query('[data-testid="confirm-healing-btn"]') as HTMLButtonElement;
      act(() => confirm.click());

      flush();
      const alert = harness.dom.query('[data-testid="healing-error"]');
      expect(alert).not.toBeNull();
      expect(alert?.textContent).toContain("no longer available");
      expect(onClose).toHaveBeenCalledTimes(0);
    } finally {
      harness.dispose();
    }
  });

  it("un-wedges and retains remaining draft when a follow-up sendAction returns false", async () => {
    const onClose = mock(() => {});
    const poolAction: LegalAction = { SpendHealingOnUnit: { unit_instance_id: "u_poison" } };
    const heroAction: LegalAction = { InteractSite: { healing: 1 } };
    let callCount = 0;
    const sendAction = mock((_action: LegalAction) => {
      callCount += 1;
      return callCount !== 2;
    });

    const renderOverlay = (epoch: number, state: ClientGameState, legalActions: LegalAction[]) => (
      <OverlayProvider>
        <GameContext.Provider
          value={createMockGameContext(state, legalActions, sendAction, { epoch })}
        >
          <HealingAllocationOverlay isOpen onClose={onClose} />
        </GameContext.Provider>
      </OverlayProvider>
    );

    const dom = mountInDom(
      renderOverlay(
        5,
        makeMonasteryState({ healingPoints: 2, influencePoints: 4, unitWoundCount: 1, heroWounds: 1 }),
        [poolAction, heroAction],
      ),
    );
    try {
      clickPlusFor(dom, "Utem Guardsmen");
      clickPlusFor(dom, "1 Wound in your hand");
      const confirm = dom.query('[data-testid="confirm-healing-btn"]') as HTMLButtonElement;
      const cancel = dom.queryAll("button.healing__button").find((b) =>
        b.textContent?.includes("Not now"),
      ) as HTMLButtonElement;

      act(() => confirm.click());
      expect(sendAction).toHaveBeenCalledTimes(1);

      // Advance epoch to trigger follow-up dispatch which returns false
      dom.render(
        renderOverlay(
          6,
          makeMonasteryState({ healingPoints: 0, influencePoints: 4, unitWoundCount: 0, heroWounds: 1 }),
          [heroAction],
        ),
      );
      await act(async () => {
        await Promise.resolve();
      });

      expect(sendAction).toHaveBeenCalledTimes(2);
      const alert = dom.query('[data-testid="healing-error"]');
      expect(alert).not.toBeNull();
      expect(alert?.textContent).toContain("Could not send the next healing action");
      expect(cancel.disabled).toBe(false);
      expect(confirm.disabled).toBe(false);
      expect(dom.query('[data-testid="hero-heal-count"]')?.textContent).toBe("1");
      expect(onClose).toHaveBeenCalledTimes(0);

      // Retry succeeds and closes
      act(() => confirm.click());
      expect(sendAction).toHaveBeenCalledTimes(3);
      expect(sendAction.mock.calls[2]?.[0]).toEqual(heroAction);
      expect(onClose).toHaveBeenCalledTimes(1);
    } finally {
      dom.unmount();
    }
  });

  it("renders pool-only mode at a burned monastery even when isConquered is false", () => {
    const onClose = mock(() => {});
    const poolAction: LegalAction = { SpendHealingOnUnit: { unit_instance_id: "u_poison" } };

    const initialSnapshot: WireSnapshot = {
      epoch: 1,
      state: makeMonasteryState({ isBurned: true, isConquered: false, healingPoints: 2, influencePoints: 6, unitWoundCount: 1 }),
      legalActions: [poolAction],
    };

    const { harness, flush } = mountHealingWithFakeSocket({
      initialSnapshot,
      onClose,
      onServerAction: () => ({ error: "Unused", errorCode: "unused" }),
    });

    try {
      flush();
      const dialog = harness.dom.query('[role="dialog"]');
      expect(dialog?.getAttribute("aria-label")).toBe("Share out your healing");
      expect(dialog?.textContent).not.toContain("Healing at the Monastery");
    } finally {
      harness.dispose();
    }
  });

  it("allocates pool healing points to hero wounds in pool-only mode and dispatches SpendHealingOnHero", () => {
    const onClose = mock(() => {});
    const heroPoolAction: LegalAction = "SpendHealingOnHero";
    const unitPoolAction: LegalAction = { SpendHealingOnUnit: { unit_instance_id: "u_poison" } };

    const initialSnapshot: WireSnapshot = {
      epoch: 12,
      state: makeMonasteryState({
        isBurned: true,
        isConquered: false,
        healingPoints: 1,
        influencePoints: 0,
        unitWoundCount: 1,
        heroWounds: 1,
      }),
      legalActions: [heroPoolAction, unitPoolAction],
    };

    const { harness, sentActions, flushOne } = mountHealingWithFakeSocket({
      initialSnapshot,
      onClose,
      onServerAction: (_action, current) => ({
        epoch: current.epoch + 1,
        state: makeMonasteryState({
          isBurned: true,
          isConquered: false,
          healingPoints: 0,
          influencePoints: 0,
          unitWoundCount: 1,
          heroWounds: 0,
        }),
        legalActions: [],
      }),
    });

    try {
      flushOne();
      clickPlusFor(harness.dom, "1 Wound in your hand");
      const confirm = harness.dom.query('[data-testid="confirm-healing-btn"]') as HTMLButtonElement;
      expect(confirm.disabled).toBe(false);
      act(() => confirm.click());
      expect(sentActions).toEqual([{ action: heroPoolAction, epoch: 12 }]);
      expect(onClose).toHaveBeenCalledTimes(1);
    } finally {
      harness.dispose();
    }
  });

  it("enables site healing and dispatches InteractSite at X-space (-7) when IgnoreReputation makes it legal", () => {
    const onClose = mock(() => {});
    const healHero: LegalAction = { InteractSite: { healing: 1 } };
    const sendAction = mock((_action: LegalAction) => true);

    const xSpaceVillageState = createMinimalState({
      currentPlayerId: "player_0",
      players: [
        createMinimalPlayer({
          id: "player_0",
          hero: HERO_KRANG,
          position: { q: 0, r: 0 },
          hand: [CARD_WOUND, CARD_MARCH],
          influencePoints: 3,
          reputation: -7,
          healingPoints: 0,
          isInteracting: true,
          reputationBonusAppliedThisTurn: false,
        }),
      ],
      map: {
        hexes: {
          "0,0": {
            coord: { q: 0, r: 0 },
            terrain: "plains",
            site: {
              siteType: RECRUIT_SITE_VILLAGE,
              owner: null,
              isConquered: false,
              isBurned: false,
              cityColor: null,
              mineColor: null,
            },
            enemies: [],
            shieldTokens: [],
            rampagingEnemies: [],
            tileId: "countryside_1",
            ruinsToken: null,
          },
        },
        tiles: [],
        tileSlots: {},
      },
    });

    const dom = mountInDom(
      <OverlayProvider>
        <GameContext.Provider value={createMockGameContext(xSpaceVillageState, [healHero], sendAction)}>
          <HealingAllocationOverlay isOpen onClose={onClose} />
        </GameContext.Provider>
      </OverlayProvider>,
    );

    try {
      const dialog = dom.query('[role="dialog"]');
      expect(dialog?.getAttribute("aria-label")).toBe("Healing at the Village");
      expect(dialog?.textContent).toContain("You have 3 Influence left to spend.");
      expect(dialog?.textContent).not.toContain("Your Reputation is already counted.");

      clickPlusFor(dom, "1 Wound in your hand");
      expect(dom.query('[data-testid="hero-heal-count"]')?.textContent).toBe("1");

      const confirm = dom.query('[data-testid="confirm-healing-btn"]') as HTMLButtonElement;
      expect(confirm.disabled).toBe(false);
      act(() => confirm.click());
      expect(sendAction).toHaveBeenCalledWith(healHero);
      expect(onClose).toHaveBeenCalledTimes(1);
    } finally {
      dom.unmount();
    }
  });

  it("includes conquered Volkare's Camp adjacent shield tokens in Village site healing budget", () => {
    const onClose = mock(() => {});
    const healHero: LegalAction = { InteractSite: { healing: 1 } };
    const healUnit: LegalAction = { HealUnitAtSite: { unit_instance_id: "u_guards" } };
    const sendAction = mock((_action: LegalAction) => true);

    // 4 base Influence + 2 shields on adjacent conquered Volkare's Camp = 6 Influence (2 HP at Village)
    // Allows allocating 1 hero wound (1 HP) + 1 level-1 unit wound (1 HP) together.
    const campAdjacentVillageState = createMinimalState({
      currentPlayerId: "player_0",
      players: [
        createMinimalPlayer({
          id: "player_0",
          hero: HERO_ARYTHEA,
          position: { q: 0, r: 0 },
          hand: [CARD_WOUND, CARD_MARCH],
          influencePoints: 4,
          reputation: 0,
          healingPoints: 0,
          isInteracting: true,
          reputationBonusAppliedThisTurn: false,
          units: [
            {
              instanceId: "u_guards",
              unitId: UNIT_UTEM_GUARDSMEN,
              state: UNIT_STATE_READY,
              wounded: true,
              level: 1,
              woundCount: 1,
            },
          ],
        }),
      ],
      volkareCamp: {
        coord: { q: 1, r: 0 },
        level: 5,
        isConquered: true,
        pursuedHexes: {},
      },
      map: {
        hexes: {
          "0,0": {
            coord: { q: 0, r: 0 },
            terrain: "plains",
            site: {
              siteType: RECRUIT_SITE_VILLAGE,
              owner: null,
              isConquered: false,
              isBurned: false,
              cityColor: null,
              mineColor: null,
            },
            enemies: [],
            shieldTokens: [],
            rampagingEnemies: [],
            tileId: "countryside_1",
            ruinsToken: null,
          },
          "1,0": {
            coord: { q: 1, r: 0 },
            terrain: "wasteland",
            site: null,
            enemies: [],
            shieldTokens: ["player_0", "player_0"],
            rampagingEnemies: [],
            tileId: "core_1",
            ruinsToken: null,
          },
        },
        tiles: [],
        tileSlots: {},
      },
    });

    const dom = mountInDom(
      <OverlayProvider>
        <GameContext.Provider
          value={createMockGameContext(campAdjacentVillageState, [healHero, healUnit], sendAction)}
        >
          <HealingAllocationOverlay isOpen onClose={onClose} />
        </GameContext.Provider>
      </OverlayProvider>,
    );

    try {
      const dialog = dom.query('[role="dialog"]');
      expect(dialog?.textContent).toContain("You have 6 Influence left to spend.");

      clickPlusFor(dom, "1 Wound in your hand");
      clickPlusFor(dom, "Utem Guardsmen");
      expect(dom.query('[data-testid="hero-heal-count"]')?.textContent).toBe("1");
      expect(dom.query('[data-testid="unit-heal-count-u_guards"]')?.textContent).toBe("1");

      const confirm = dom.query('[data-testid="confirm-healing-btn"]') as HTMLButtonElement;
      expect(confirm.disabled).toBe(false);
    } finally {
      dom.unmount();
    }
  });
});
