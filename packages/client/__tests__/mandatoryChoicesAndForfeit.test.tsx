import { describe, expect, it } from "bun:test";
import { act, useContext, type ReactNode } from "react";
import {
  ACHIEVEMENT_MODE_COMPETITIVE,
  BASE_SCORE_INDIVIDUAL_FAME,
  CARD_MARCH,
  CARD_RAGE,
  CARD_WOUND,
  GAME_LAUNCH_MODE_HOTSEAT,
  GAME_LAUNCH_MODE_SOLO,
  GAME_PHASE_END,
  GAME_SEAT_CONTROLLER_LOCAL,
  ROUND_PHASE_TACTICS_SELECTION,
  SCENARIO_FULL_CONQUEST_2P,
  SCENARIO_SOLO_CONQUEST,
  type GameConfig,
} from "@mage-knight/shared";
import { GameContext, type GameContextValue } from "../src/contexts/GameContext";
import {
  evaluateActionDispatch,
  resolveHotseatViewerPlayerId,
} from "../src/contexts/GameProvider";
import { AnimationDispatcherProvider } from "../src/contexts/AnimationDispatcherContext";
import { GameIntroProvider } from "../src/contexts/GameIntroContext";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import { BannerProtectionDecision } from "../src/components/Overlays/BannerProtectionDecision";
import { BookOfWisdomDecision } from "../src/components/Overlays/BookOfWisdomDecision";
import { CircletOfProficiencyDecision } from "../src/components/Overlays/CircletOfProficiencyDecision";
import { GameOverOverlay } from "../src/components/Overlays/GameOverOverlay";
import { ManaSearchReroll } from "../src/components/Overlays/ManaSearchReroll";
import { TomeOfAllSpellsDecision } from "../src/components/Overlays/TomeOfAllSpellsDecision";
import { TrainingDecision } from "../src/components/Overlays/TrainingDecision";
import { TurnActions } from "../src/components/TurnActions/TurnActions";
import { WaitingOverlay } from "../src/components/WaitingOverlay";
import {
  PENDING_KIND_BANNER_PROTECTION,
  PENDING_KIND_BOOK_OF_WISDOM,
  PENDING_KIND_CIRCLET_OF_PROFICIENCY,
  PENDING_KIND_MANA_SEARCH,
  PENDING_KIND_TOME_OF_ALL_SPELLS,
  PENDING_KIND_TRAINING,
  PENDING_PHASE_SELECT_CARD,
  PENDING_PHASE_SELECT_SPELL,
  type ClientGameState as WireClientGameState,
  type ClientPlayer,
  type LegalAction,
  type ServerMessage,
} from "../src/rust/types";
import {
  createMockGameContext,
  createWirePlayer,
  createWireState,
} from "./helpers/clientStateFixtures";
import { mountInDom } from "./helpers/domTestHarness";
import type { FakeSocketContext } from "./helpers/fakeWebSocketHarness";
import { mountGameProviderHarness } from "./helpers/gameProviderTestHarness";

// =============================================================================
// Fixture builders
// =============================================================================

const SOLO_CONFIG: GameConfig = {
  launchMode: GAME_LAUNCH_MODE_SOLO,
  scenarioId: SCENARIO_SOLO_CONQUEST,
  heroIds: ["arythea"],
  playerIds: ["player_0"],
  seats: [
    { playerId: "player_0", heroId: "arythea", controller: GAME_SEAT_CONTROLLER_LOCAL },
  ],
};

const HOTSEAT_CONFIG: GameConfig = {
  launchMode: GAME_LAUNCH_MODE_HOTSEAT,
  scenarioId: SCENARIO_FULL_CONQUEST_2P,
  heroIds: ["arythea", "tovak"],
  playerIds: ["player_0", "player_1"],
  seats: [
    { playerId: "player_0", heroId: "arythea", controller: GAME_SEAT_CONTROLLER_LOCAL },
    { playerId: "player_1", heroId: "tovak", controller: GAME_SEAT_CONTROLLER_LOCAL },
  ],
};

interface WireSnapshot {
  readonly state: WireClientGameState;
  readonly legalActions: LegalAction[];
  readonly epoch: number;
}

/**
 * Mounts the real production `GameProvider` wired to a queued `FakeWebSocket`.
 * All server `state_update` and `error` frames are queued until `flush()` so
 * tests exercise `GameProvider`'s real `inFlightEpochRef`, `epochRef`,
 * `onError` recovery, and `HotseatPassScreen` privacy gating.
 */
function mountGameProviderWithFakeSocket(options: {
  readonly gameConfig?: GameConfig;
  readonly initialSnapshot: WireSnapshot;
  readonly onServerAction?: (action: LegalAction, current: WireSnapshot) => WireSnapshot | null;
  readonly children: ReactNode;
}) {
  let activeSnapshot = options.initialSnapshot;
  const queuedDeliveries: Array<() => void> = [];
  const sentActions: Array<{ type: "action"; action: LegalAction; epoch: number }> = [];
  let activeCtx: FakeSocketContext | null = null;

  const queueServerFrame = (ctx: FakeSocketContext, msg: ServerMessage): void => {
    queuedDeliveries.push(() => ctx.deliverImmediate(msg));
  };

  const harness = mountGameProviderHarness({
    gameConfig: options.gameConfig ?? SOLO_CONFIG,
    initialReadyState: 1,
    onConnect: (ctx) => {
      activeCtx = ctx;
      queuedDeliveries.push(() => {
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
    onClientMessage: (parsed, ctx) => {
      if (parsed.type !== "action") return;
      sentActions.push(parsed);

      if (parsed.epoch !== activeSnapshot.epoch) {
        queueServerFrame(ctx, {
          type: "error",
          message: `Stale epoch: state is at ${activeSnapshot.epoch}, you sent ${parsed.epoch}.`,
          errorCode: "stale_epoch",
        });
        return;
      }

      const next = options.onServerAction?.(parsed.action, activeSnapshot) ?? null;
      if (!next) {
        queueServerFrame(ctx, {
          type: "error",
          message: "Action is not legal in the current state.",
          errorCode: "action_not_legal",
        });
        return;
      }
      activeSnapshot = next;
      queueServerFrame(ctx, {
        type: "state_update",
        state: activeSnapshot.state,
        legal_actions: activeSnapshot.legalActions,
        epoch: activeSnapshot.epoch,
        events: [],
      });
    },
    children: (
      <AnimationDispatcherProvider>
        <GameIntroProvider initialComplete>
          <OverlayProvider>{options.children}</OverlayProvider>
        </GameIntroProvider>
      </AnimationDispatcherProvider>
    ),
  });

  const flush = (): void => {
    act(() => {
      while (queuedDeliveries.length > 0) {
        const next = queuedDeliveries.shift();
        next?.();
      }
    });
  };

  try {
    // Deliver initial state_update from server
    flush();
  } catch (err) {
    harness.dispose();
    throw err;
  }

  return {
    dom: harness.dom,
    sentActions,
    allSentFrames: harness.sentFrames,
    flush,
    pushServerSnapshot(next: WireSnapshot): void {
      activeSnapshot = next;
      act(() => {
        activeCtx?.deliverImmediate({
          type: "state_update",
          state: next.state,
          legal_actions: next.legalActions,
          epoch: next.epoch,
          events: [],
        });
      });
    },
    dispose: harness.dispose,
  };
}

// =============================================================================
// Tests
// =============================================================================

describe("issue #1242 mandatory Rust choices and Forfeit", () => {
  it("clicks through Banner of Protection (remove_all and keep) via mounted GameProvider", () => {
    const removeAction: LegalAction = { ResolveBannerProtection: { remove_all: true } };
    const keepAction: LegalAction = { ResolveBannerProtection: { remove_all: false } };
    const initial: WireSnapshot = {
      epoch: 12,
      legalActions: [removeAction, keepAction],
      state: createWireState({
        players: [
          createWirePlayer({
            hand: [CARD_WOUND, "march"],
            playArea: ["banner_of_protection"],
            pending: {
              kind: PENDING_KIND_BANNER_PROTECTION,
              label: "Banner of Protection",
              options: [
                "Remove all 1 wound (destroy Banner of Protection)",
                "Keep wounds (keep Banner of Protection)",
              ],
            },
          }),
        ],
      }),
    };

    const mounted = mountGameProviderWithFakeSocket({
      initialSnapshot: initial,
      onServerAction: (action, cur) => {
        if (
          typeof action === "object" &&
          "ResolveBannerProtection" in action &&
          action.ResolveBannerProtection.remove_all
        ) {
          return {
            epoch: cur.epoch + 1,
            legalActions: ["EndTurn"],
            state: createWireState({
              players: [
                createWirePlayer({
                  hand: ["march"],
                  playArea: [],
                  pending: null,
                }),
              ],
            }),
          };
        }
        return null;
      },
      children: <BannerProtectionDecision />,
    });

    try {
      expect(mounted.dom.container.textContent).toContain("Banner of Protection");
      expect(mounted.dom.container.textContent).toContain("Remove all 1 wound");
      expect(mounted.dom.container.textContent).toContain("Keep wounds");

      mounted.dom.clickButton("banner-protection-remove-btn");
      mounted.flush();

      expect(mounted.sentActions).toEqual([
        {
          type: "action",
          action: { ResolveBannerProtection: { remove_all: true } },
          epoch: 12,
        },
      ]);
      expect(mounted.dom.queryButton("banner-protection-remove-btn")).toBeNull();
    } finally {
      mounted.dispose();
    }

    // Keep path through mounted GameProvider
    const keepMounted = mountGameProviderWithFakeSocket({
      initialSnapshot: initial,
      onServerAction: (action, cur) => {
        if (
          typeof action === "object" &&
          "ResolveBannerProtection" in action &&
          !action.ResolveBannerProtection.remove_all
        ) {
          return {
            epoch: cur.epoch + 1,
            legalActions: ["EndTurn"],
            state: createWireState({
              players: [
                createWirePlayer({
                  hand: [CARD_WOUND, "march"],
                  playArea: ["banner_of_protection"],
                  pending: null,
                }),
              ],
            }),
          };
        }
        return null;
      },
      children: <BannerProtectionDecision />,
    });

    try {
      keepMounted.dom.clickButton("banner-protection-keep-btn");
      keepMounted.flush();
      expect(keepMounted.sentActions).toEqual([
        {
          type: "action",
          action: { ResolveBannerProtection: { remove_all: false } },
          epoch: 12,
        },
      ]);
      expect(keepMounted.dom.queryButton("banner-protection-keep-btn")).toBeNull();
    } finally {
      keepMounted.dispose();
    }
  });

  it("clicks through Training Phase 1 (sparse hand index) and Phase 2 (offer choice) via GameProvider", () => {
    const selectRage: LegalAction = { ResolveTraining: { selection_index: 1 } };
    const selectSwiftness: LegalAction = { ResolveTraining: { selection_index: 2 } };
    const pickOffer0: LegalAction = { ResolveTraining: { selection_index: 0 } };
    const pickOffer1: LegalAction = { ResolveTraining: { selection_index: 1 } };

    const mounted = mountGameProviderWithFakeSocket({
      initialSnapshot: {
        epoch: 20,
        legalActions: [selectRage, selectSwiftness, "Undo"],
        state: createWireState({
          players: [
            createWirePlayer({
              hand: [CARD_WOUND, "rage", "swiftness"],
              pending: {
                kind: PENDING_KIND_TRAINING,
                label: "Training: Choose a card to throw away",
                options: ["Throw away Wound", "Throw away Rage", "Throw away Swiftness"],
                cardIds: [CARD_WOUND, "rage", "swiftness"],
              },
            }),
          ],
        }),
      },
      onServerAction: (action, cur) => {
        if (typeof action !== "object" || !("ResolveTraining" in action)) return null;
        if (cur.epoch === 20 && action.ResolveTraining.selection_index === 1) {
          return {
            epoch: 21,
            legalActions: [pickOffer0, pickOffer1, "Undo"],
            state: createWireState({
              players: [
                createWirePlayer({
                  hand: [CARD_WOUND, "swiftness"],
                  pending: {
                    kind: PENDING_KIND_TRAINING,
                    label: "Training: Choose an Advanced Action (to discard)",
                    options: ["Gain Blood Rage", "Gain Fire Bolt"],
                    cardIds: ["blood_rage", "fire_bolt"],
                  },
                }),
              ],
            }),
          };
        }
        if (cur.epoch === 21 && action.ResolveTraining.selection_index === 0) {
          return {
            epoch: 22,
            legalActions: ["EndTurn"],
            state: createWireState({
              players: [
                createWirePlayer({
                  hand: [CARD_WOUND, "swiftness"],
                  discardCount: 6,
                  pending: null,
                }),
              ],
            }),
          };
        }
        return null;
      },
      children: <TrainingDecision />,
    });

    try {
      expect(mounted.dom.container.textContent).toContain("Training: Choose a card to throw away");
      expect(mounted.dom.queryButton("training-option-0")).toBeNull();
      expect(mounted.dom.container.textContent).toContain("Throw away Rage");
      expect(mounted.dom.container.textContent).toContain("Throw away Swiftness");

      mounted.dom.clickButton("training-option-1");
      mounted.flush();

      expect(mounted.dom.container.textContent).toContain("Gain Blood Rage");
      expect(mounted.dom.container.textContent).toContain("Gain Fire Bolt");

      mounted.dom.clickButton("training-option-0");
      mounted.flush();

      expect(mounted.sentActions).toEqual([
        { type: "action", action: { ResolveTraining: { selection_index: 1 } }, epoch: 20 },
        { type: "action", action: { ResolveTraining: { selection_index: 0 } }, epoch: 21 },
      ]);
      expect(mounted.dom.queryButton("training-option-0")).toBeNull();
    } finally {
      mounted.dispose();
    }
  });

  it("clicks through Book of Wisdom Phase 1 (excluding wound and self) and Phase 2 via GameProvider", () => {
    const selectRage: LegalAction = { ResolveBookOfWisdom: { selection_index: 2 } };
    const pickFireball: LegalAction = { ResolveBookOfWisdom: { selection_index: 0 } };
    const pickFlameWall: LegalAction = { ResolveBookOfWisdom: { selection_index: 1 } };

    const mounted = mountGameProviderWithFakeSocket({
      initialSnapshot: {
        epoch: 30,
        legalActions: [selectRage, "Undo"],
        state: createWireState({
          players: [
            createWirePlayer({
              hand: [CARD_WOUND, "book_of_wisdom", "rage"],
              pending: {
                kind: PENDING_KIND_BOOK_OF_WISDOM,
                label: "Book of Wisdom: Choose a card to throw away",
                options: ["Throw away Wound", "Throw away Book of Wisdom", "Throw away Rage"],
                cardIds: [CARD_WOUND, "book_of_wisdom", "rage"],
              },
            }),
          ],
        }),
      },
      onServerAction: (action, cur) => {
        if (typeof action !== "object" || !("ResolveBookOfWisdom" in action)) return null;
        if (cur.epoch === 30 && action.ResolveBookOfWisdom.selection_index === 2) {
          return {
            epoch: 31,
            legalActions: [pickFireball, pickFlameWall],
            state: createWireState({
              players: [
                createWirePlayer({
                  hand: [CARD_WOUND, "book_of_wisdom"],
                  pending: {
                    kind: PENDING_KIND_BOOK_OF_WISDOM,
                    label: "Book of Wisdom: Choose a Spell",
                    options: ["Gain Fireball", "Gain Flame Wall"],
                    cardIds: ["fireball", "flame_wall"],
                  },
                }),
              ],
            }),
          };
        }
        if (cur.epoch === 31 && action.ResolveBookOfWisdom.selection_index === 1) {
          return {
            epoch: 32,
            legalActions: ["EndTurn"],
            state: createWireState({
              players: [
                createWirePlayer({
                  hand: [CARD_WOUND, "book_of_wisdom"],
                  crystals: { red: 1, blue: 0, green: 0, white: 0 },
                  pending: null,
                }),
              ],
            }),
          };
        }
        return null;
      },
      children: <BookOfWisdomDecision />,
    });

    try {
      expect(mounted.dom.queryButton("book-of-wisdom-option-0")).toBeNull();
      expect(mounted.dom.queryButton("book-of-wisdom-option-1")).toBeNull();
      expect(mounted.dom.container.textContent).toContain("Throw away Rage");

      mounted.dom.clickButton("book-of-wisdom-option-2");
      mounted.flush();

      expect(mounted.dom.container.textContent).toContain("Gain Fireball");
      expect(mounted.dom.container.textContent).toContain("Gain Flame Wall");

      mounted.dom.clickButton("book-of-wisdom-option-1");
      mounted.flush();

      expect(mounted.sentActions).toEqual([
        { type: "action", action: { ResolveBookOfWisdom: { selection_index: 2 } }, epoch: 30 },
        { type: "action", action: { ResolveBookOfWisdom: { selection_index: 1 } }, epoch: 31 },
      ]);
      expect(mounted.dom.queryButton("book-of-wisdom-option-1")).toBeNull();
    } finally {
      mounted.dispose();
    }
  });

  it("clicks through Mana Search initiate, die subset select, and confirm via GameProvider", () => {
    const mounted = mountGameProviderWithFakeSocket({
      initialSnapshot: {
        epoch: 40,
        legalActions: ["InitiateManaSearch", "EndTurn"],
        state: createWireState(),
      },
      onServerAction: (action, cur) => {
        if (cur.epoch === 40 && action === "InitiateManaSearch") {
          return {
            epoch: 41,
            legalActions: [
              { SubsetSelect: { index: 0 } },
              { SubsetSelect: { index: 1 } },
              "Undo",
            ],
            state: createWireState({
              players: [
                createWirePlayer({
                  pending: {
                    kind: PENDING_KIND_MANA_SEARCH,
                    label: "Select dice to reroll",
                    options: ["Blue die", "Green die"],
                    selected: [],
                  },
                }),
              ],
            }),
          };
        }
        if (
          cur.epoch === 41 &&
          typeof action === "object" &&
          "SubsetSelect" in action &&
          action.SubsetSelect.index === 0
        ) {
          return {
            epoch: 42,
            legalActions: [{ SubsetSelect: { index: 1 } }, "SubsetConfirm", "Undo"],
            state: createWireState({
              players: [
                createWirePlayer({
                  pending: {
                    kind: PENDING_KIND_MANA_SEARCH,
                    label: "Select dice to reroll",
                    options: ["Blue die", "Green die"],
                    selected: [0],
                  },
                }),
              ],
            }),
          };
        }
        if (cur.epoch === 42 && action === "SubsetConfirm") {
          return {
            epoch: 43,
            legalActions: ["EndTurn"],
            state: createWireState({
              players: [createWirePlayer({ pending: null })],
            }),
          };
        }
        return null;
      },
      children: <ManaSearchReroll />,
    });

    try {
      expect(mounted.dom.queryButton("mana-search-initiate-btn")).not.toBeNull();
      mounted.dom.clickButton("mana-search-initiate-btn");
      mounted.flush();

      expect(mounted.dom.container.textContent).toContain("Blue die");
      expect(mounted.dom.container.textContent).toContain("Green die");
      expect(mounted.dom.queryButton("mana-search-confirm-btn")).toBeNull();

      mounted.dom.clickButton("mana-search-die-0");
      mounted.flush();

      expect(mounted.dom.queryButton("mana-search-die-0")?.disabled).toBe(true);
      expect(mounted.dom.queryButton("mana-search-die-1")?.disabled).toBe(false);
      mounted.dom.clickButton("mana-search-confirm-btn");
      mounted.flush();

      expect(mounted.sentActions).toEqual([
        { type: "action", action: "InitiateManaSearch", epoch: 40 },
        { type: "action", action: { SubsetSelect: { index: 0 } }, epoch: 41 },
        { type: "action", action: "SubsetConfirm", epoch: 42 },
      ]);
      expect(mounted.dom.queryButton("mana-search-confirm-btn")).toBeNull();
    } finally {
      mounted.dispose();
    }
  });

  it("clicks forced solo and multiplayer ForfeitTurn buttons via mounted GameProvider", () => {
    // 1. Forced solo Forfeit
    const solo = mountGameProviderWithFakeSocket({
      initialSnapshot: {
        epoch: 50,
        legalActions: ["ForfeitTurn"],
        state: createWireState({
          players: [createWirePlayer({ hand: [], handCount: 0, deckCount: 0 })],
        }),
      },
      onServerAction: (action, cur) => {
        if (action === "ForfeitTurn") {
          return {
            epoch: cur.epoch + 1,
            legalActions: [{ SelectTactic: { tactic_id: "early_bird" } }],
            state: createWireState({
              round: 2,
              roundPhase: ROUND_PHASE_TACTICS_SELECTION,
              players: [createWirePlayer({ selectedTactic: null })],
            }),
          };
        }
        return null;
      },
      children: <TurnActions />,
    });

    try {
      expect(solo.dom.queryButton("end-turn-btn")?.textContent).toContain("Forfeit");
      solo.dom.clickButton("end-turn-btn");
      solo.flush();
      expect(solo.sentActions).toEqual([
        { type: "action", action: "ForfeitTurn", epoch: 50 },
      ]);
    } finally {
      solo.dispose();
    }

    // 2. Forced multiplayer Forfeit (other player announced end of round)
    const mp = mountGameProviderWithFakeSocket({
      gameConfig: HOTSEAT_CONFIG,
      initialSnapshot: {
        epoch: 60,
        legalActions: ["ForfeitTurn"],
        state: createWireState({
          turnOrder: ["player_0", "player_1"],
          currentPlayerId: "player_1",
          viewerPlayerId: "player_1",
          endOfRoundAnnouncedBy: "player_0",
          players: [
            createWirePlayer({ id: "player_0", hero: "arythea" }),
            createWirePlayer({ id: "player_1", hero: "tovak", hand: [], handCount: 0, deckCount: 0 }),
          ],
        }),
      },
      onServerAction: (action, cur) => {
        if (action === "ForfeitTurn") {
          return {
            epoch: cur.epoch + 1,
            legalActions: [{ SelectTactic: { tactic_id: "early_bird" } }],
            state: createWireState({
              round: 2,
              roundPhase: ROUND_PHASE_TACTICS_SELECTION,
              turnOrder: ["player_0", "player_1"],
              currentPlayerId: "player_0",
              viewerPlayerId: "player_0",
              endOfRoundAnnouncedBy: null,
              players: [
                createWirePlayer({ id: "player_0", hero: "arythea", selectedTactic: null }),
                createWirePlayer({ id: "player_1", hero: "tovak", selectedTactic: null }),
              ],
            }),
          };
        }
        return null;
      },
      children: <TurnActions />,
    });

    try {
      expect(mp.dom.queryButton("end-turn-btn")?.textContent).toContain("Forfeit");
      mp.dom.clickButton("end-turn-btn");
      mp.flush();
      expect(mp.sentActions).toEqual([
        { type: "action", action: "ForfeitTurn", epoch: 60 },
      ]);
    } finally {
      mp.dispose();
    }

    // 3. Multiplayer empty hand+deck before announcement: seal disabled, Announce Round End
    // immediately forfeits P0's turn and advances directly to P1 (who must ForfeitTurn if depleted).
    const announce = mountGameProviderWithFakeSocket({
      gameConfig: HOTSEAT_CONFIG,
      initialSnapshot: {
        epoch: 70,
        legalActions: ["AnnounceEndOfRound"],
        state: createWireState({
          turnOrder: ["player_0", "player_1"],
          currentPlayerId: "player_0",
          viewerPlayerId: "player_0",
          endOfRoundAnnouncedBy: null,
          players: [
            createWirePlayer({ id: "player_0", hand: [], handCount: 0, deckCount: 0 }),
            createWirePlayer({ id: "player_1", hero: "tovak", hand: [], handCount: 0, deckCount: 0 }),
          ],
        }),
      },
      onServerAction: (action, cur) => {
        if (action === "AnnounceEndOfRound") {
          return {
            epoch: cur.epoch + 1,
            legalActions: ["ForfeitTurn"],
            state: createWireState({
              turnOrder: ["player_0", "player_1"],
              currentPlayerId: "player_1",
              viewerPlayerId: "player_1",
              endOfRoundAnnouncedBy: "player_0",
              players: [
                createWirePlayer({ id: "player_0", hand: [], handCount: 0, deckCount: 0 }),
                createWirePlayer({ id: "player_1", hero: "tovak", hand: [], handCount: 0, deckCount: 0 }),
              ],
            }),
          };
        }
        return null;
      },
      children: (
        <>
          <WaitingOverlay />
          <TurnActions />
        </>
      ),
    });

    try {
      expect(announce.dom.queryButton("end-turn-btn")?.disabled).toBe(true);
      announce.dom.clickButton("announce-end-of-round-btn");
      announce.flush();
      expect(announce.sentActions).toEqual([
        { type: "action", action: "AnnounceEndOfRound", epoch: 70 },
      ]);
      // 1-step AnnounceEndOfRound hands off directly to player_1 behind the hotseat pass screen.
      expect(announce.dom.container.textContent).toContain("Pass to Tovak");
      const revealBtn = Array.from(announce.dom.container.querySelectorAll("button")).find(
        (btn) => btn.textContent?.includes("Reveal turn")
      );
      expect(revealBtn).toBeDefined();
      act(() => {
        revealBtn?.click();
      });
      // Once player_1 reveals their final turn, announce button is gone and Forfeit is enabled.
      expect(announce.dom.queryButton("announce-end-of-round-btn")).toBeNull();
      expect(announce.dom.queryButton("end-turn-btn")?.disabled).toBe(false);
      expect(announce.dom.queryButton("end-turn-btn")?.textContent).toContain("Forfeit");
    } finally {
      announce.dispose();
    }
  });

  it("asserts explicit snapshot epoch at every connected control callback boundary and rejects stale clicks", () => {
    const controls: Array<{
      readonly name: string;
      readonly epoch: number;
      readonly state: WireClientGameState;
      readonly legalActions: LegalAction[];
      readonly node: ReactNode;
      readonly buttonTestId: string;
      readonly expectedAction: LegalAction;
    }> = [
      {
        name: "BannerProtectionDecision",
        epoch: 11,
        state: createWireState({
          players: [
            createWirePlayer({
              pending: {
                kind: PENDING_KIND_BANNER_PROTECTION,
                label: "Banner of Protection",
                options: ["Remove all 1 wound", "Keep wounds"],
              },
            }),
          ],
        }),
        legalActions: [
          { ResolveBannerProtection: { remove_all: true } },
          { ResolveBannerProtection: { remove_all: false } },
        ],
        node: <BannerProtectionDecision />,
        buttonTestId: "banner-protection-remove-btn",
        expectedAction: { ResolveBannerProtection: { remove_all: true } },
      },
      {
        name: "TrainingDecision",
        epoch: 22,
        state: createWireState({
          players: [
            createWirePlayer({
              hand: [CARD_WOUND, "march"],
              pending: {
                kind: PENDING_KIND_TRAINING,
                label: "Training: Choose a card to throw away",
                options: ["Throw away Wound", "Throw away March"],
                cardIds: [CARD_WOUND, "march"],
              },
            }),
          ],
        }),
        legalActions: [{ ResolveTraining: { selection_index: 1 } }],
        node: <TrainingDecision />,
        buttonTestId: "training-option-1",
        expectedAction: { ResolveTraining: { selection_index: 1 } },
      },
      {
        name: "BookOfWisdomDecision",
        epoch: 33,
        state: createWireState({
          players: [
            createWirePlayer({
              hand: [CARD_WOUND, "book_of_wisdom", "rage"],
              pending: {
                kind: PENDING_KIND_BOOK_OF_WISDOM,
                label: "Book of Wisdom: Choose a card to throw away",
                options: ["Throw away Wound", "Throw away Book of Wisdom", "Throw away Rage"],
                cardIds: [CARD_WOUND, "book_of_wisdom", "rage"],
              },
            }),
          ],
        }),
        legalActions: [{ ResolveBookOfWisdom: { selection_index: 2 } }],
        node: <BookOfWisdomDecision />,
        buttonTestId: "book-of-wisdom-option-2",
        expectedAction: { ResolveBookOfWisdom: { selection_index: 2 } },
      },
      {
        name: "ManaSearchReroll (initiate)",
        epoch: 44,
        state: createWireState(),
        legalActions: ["InitiateManaSearch"],
        node: <ManaSearchReroll />,
        buttonTestId: "mana-search-initiate-btn",
        expectedAction: "InitiateManaSearch",
      },
      {
        name: "ManaSearchReroll (select & confirm)",
        epoch: 45,
        state: createWireState({
          players: [
            createWirePlayer({
              pending: {
                kind: PENDING_KIND_MANA_SEARCH,
                label: "Select dice to reroll",
                options: ["Blue die", "Green die"],
                selected: [0],
              },
            }),
          ],
        }),
        legalActions: [{ SubsetSelect: { index: 1 } }, "SubsetConfirm"],
        node: <ManaSearchReroll />,
        buttonTestId: "mana-search-confirm-btn",
        expectedAction: "SubsetConfirm",
      },
      {
        name: "TurnActions (Forfeit seal)",
        epoch: 55,
        state: createWireState({
          players: [createWirePlayer({ hand: [], handCount: 0, deckCount: 0 })],
        }),
        legalActions: ["ForfeitTurn"],
        node: <TurnActions />,
        buttonTestId: "end-turn-btn",
        expectedAction: "ForfeitTurn",
      },
    ];

    for (const control of controls) {
      const received: Array<{ action: LegalAction; actionEpoch: number | undefined }> = [];
      const dom = mountInDom(
        <GameContext.Provider
          value={createMockGameContext(
            control.state,
            control.legalActions,
            (action, actionEpoch) => {
              received.push({ action, actionEpoch });
            },
            { epoch: control.epoch }
          )}
        >
          <AnimationDispatcherProvider>
            <GameIntroProvider initialComplete>
              <OverlayProvider>{control.node}</OverlayProvider>
            </GameIntroProvider>
          </AnimationDispatcherProvider>
        </GameContext.Provider>
      );
      try {
        dom.clickButton(control.buttonTestId);
        // Strictly assert explicit epoch was passed BEFORE any optional-epoch fallback
        expect(received).toEqual([
          { action: control.expectedAction, actionEpoch: control.epoch },
        ]);
        // Verify that this explicit epoch is rejected once currentEpoch advances
        expect(
          evaluateActionDispatch({
            actionEpoch: received[0]!.actionEpoch,
            currentEpoch: control.epoch + 1,
            inFlightEpoch: null,
            hasPendingHotseatHandoff: false,
          }).allowed
        ).toBe(false);
      } finally {
        dom.unmount();
      }
    }

    // Separate test for the optional-epoch fallback when actionEpoch is omitted
    expect(
      evaluateActionDispatch({
        actionEpoch: undefined,
        currentEpoch: 77,
        inFlightEpoch: null,
        hasPendingHotseatHandoff: false,
      })
    ).toEqual({ allowed: true, targetEpoch: 77 });
  });

  it("enforces pending ownership using actionable fixtures (same state/actions, only myPlayerId changes)", () => {
    const cases: Array<{
      readonly pending: NonNullable<ClientPlayer["pending"]>;
      readonly legalActions: LegalAction[];
      readonly node: ReactNode;
      readonly expectedButtonId: string;
    }> = [
      {
        pending: {
          kind: PENDING_KIND_BANNER_PROTECTION,
          label: "Banner of Protection",
          options: ["Remove all 1 wound", "Keep wounds"],
        },
        legalActions: [
          { ResolveBannerProtection: { remove_all: true } },
          { ResolveBannerProtection: { remove_all: false } },
        ],
        node: <BannerProtectionDecision />,
        expectedButtonId: "banner-protection-remove-btn",
      },
      {
        pending: {
          kind: PENDING_KIND_TRAINING,
          label: "Training: Choose a card to throw away",
          options: ["Throw away Wound", "Throw away March"],
          cardIds: [CARD_WOUND, "march"],
        },
        legalActions: [{ ResolveTraining: { selection_index: 1 } }],
        node: <TrainingDecision />,
        expectedButtonId: "training-option-1",
      },
      {
        pending: {
          kind: PENDING_KIND_BOOK_OF_WISDOM,
          label: "Book of Wisdom: Choose a card to throw away",
          options: ["Throw away Wound", "Throw away Book of Wisdom", "Throw away Rage"],
          cardIds: [CARD_WOUND, "book_of_wisdom", "rage"],
        },
        legalActions: [{ ResolveBookOfWisdom: { selection_index: 2 } }],
        node: <BookOfWisdomDecision />,
        expectedButtonId: "book-of-wisdom-option-2",
      },
      {
        pending: {
          kind: PENDING_KIND_MANA_SEARCH,
          label: "Select dice to reroll",
          options: ["Blue die", "Green die"],
          selected: [],
        },
        legalActions: [
          { SubsetSelect: { index: 0 } },
          { SubsetSelect: { index: 1 } },
        ],
        node: <ManaSearchReroll />,
        expectedButtonId: "mana-search-die-0",
      },
    ];

    for (const c of cases) {
      const state = createWireState({
        turnOrder: ["player_0", "player_1"],
        currentPlayerId: "player_0",
        players: [
          createWirePlayer({
            id: "player_0",
            hand: [CARD_WOUND, "march", "rage"],
            pending: c.pending,
          }),
          createWirePlayer({ id: "player_1", hero: "tovak", pending: null }),
        ],
      });

      // 1. Owner sees actionable controls
      const ownerDom = mountInDom(
        <GameContext.Provider
          value={createMockGameContext(state, c.legalActions, () => {}, {
            epoch: 10,
            myPlayerId: "player_0",
          })}
        >
          <AnimationDispatcherProvider>
            <GameIntroProvider initialComplete>
              <OverlayProvider>{c.node}</OverlayProvider>
            </GameIntroProvider>
          </AnimationDispatcherProvider>
        </GameContext.Provider>
      );
      try {
        expect(ownerDom.queryButton(c.expectedButtonId)).not.toBeNull();
      } finally {
        ownerDom.unmount();
      }

      // 2. Non-owner with the EXACT same state & legalActions renders nothing
      const nonOwnerDom = mountInDom(
        <GameContext.Provider
          value={createMockGameContext(state, c.legalActions, () => {}, {
            epoch: 10,
            myPlayerId: "player_1",
          })}
        >
          <AnimationDispatcherProvider>
            <GameIntroProvider initialComplete>
              <OverlayProvider>{c.node}</OverlayProvider>
            </GameIntroProvider>
          </AnimationDispatcherProvider>
        </GameContext.Provider>
      );
      try {
        expect(nonOwnerDom.queryButton(c.expectedButtonId)).toBeNull();
        expect(nonOwnerDom.container.textContent).toBe("");
      } finally {
        nonOwnerDom.unmount();
      }
    }
  });

  it("preserves hotseat privacy during an actual GameProvider handoff until Reveal turn", () => {
    const p0Snapshot: WireSnapshot = {
      epoch: 1,
      legalActions: ["EndTurn"],
      state: createWireState({
        turnOrder: ["player_0", "player_1"],
        currentPlayerId: "player_0",
        viewerPlayerId: "player_0",
        players: [
          createWirePlayer({ id: "player_0", hero: "arythea", hand: ["stamina"], handCount: 1 }),
          createWirePlayer({ id: "player_1", hero: "tovak", hand: [], handCount: 1, pending: null }),
        ],
      }),
    };

    const p1OutOfTurnPendingSnapshot: WireSnapshot = {
      epoch: 2,
      legalActions: [{ ResolveTraining: { selection_index: 0 } }],
      state: createWireState({
        turnOrder: ["player_0", "player_1"],
        currentPlayerId: "player_0",
        viewerPlayerId: "player_1",
        players: [
          createWirePlayer({ id: "player_0", hero: "arythea", hand: [], handCount: 1, pending: null }),
          createWirePlayer({
            id: "player_1",
            hero: "tovak",
            hand: ["march"],
            handCount: 1,
            pending: {
              kind: PENDING_KIND_TRAINING,
              label: "Training: Choose a card to throw away",
              options: ["Throw away March"],
              cardIds: ["march"],
            },
          }),
        ],
      }),
    };

    const mounted = mountGameProviderWithFakeSocket({
      gameConfig: HOTSEAT_CONFIG,
      initialSnapshot: p0Snapshot,
      onServerAction: (action, cur) => {
        if (typeof action === "object" && "ResolveTraining" in action) {
          return {
            epoch: cur.epoch + 1,
            legalActions: ["EndTurn"],
            state: p0Snapshot.state,
          };
        }
        return null;
      },
      children: (
        <>
          <WaitingOverlay />
          <TrainingDecision />
        </>
      ),
    });

    try {
      // Initial viewer is player_0: no pass screen, no Training overlay
      expect(mounted.dom.container.textContent).not.toContain("Pass to Tovak");
      expect(mounted.dom.queryButton("training-option-0")).toBeNull();

      // Deliver player_1's out-of-turn pending snapshot while player_0 is active
      mounted.pushServerSnapshot(p1OutOfTurnPendingSnapshot);

      // Privacy check: HotseatPassScreen covers the handoff and player_1's private Training label is ABSENT
      expect(mounted.dom.container.textContent).toContain("Pass to Tovak");
      expect(mounted.dom.container.textContent).not.toContain("Throw away March");
      expect(mounted.dom.queryButton("training-option-0")).toBeNull();

      // Click the real "Reveal turn" button on HotseatPassScreen
      const revealBtn = Array.from(mounted.dom.container.querySelectorAll("button")).find(
        (btn) => btn.textContent?.includes("Reveal turn")
      );
      expect(revealBtn).toBeDefined();
      act(() => {
        revealBtn?.click();
      });

      // After Reveal turn: pass screen disappears, WaitingOverlay stays hidden, and player_1's private label appears
      expect(mounted.dom.container.textContent).not.toContain("Pass to Tovak");
      expect(mounted.dom.container.textContent).not.toContain("Waiting for");
      expect(mounted.dom.container.textContent).toContain("Throw away March");
      expect(mounted.dom.queryButton("training-option-0")).not.toBeNull();

      // Clicking player_1's option dispatches with player_1's snapshot epoch (2)
      mounted.dom.clickButton("training-option-0");
      mounted.flush();
      expect(mounted.sentActions).toEqual([
        { type: "action", action: { ResolveTraining: { selection_index: 0 } }, epoch: 2 },
      ]);
    } finally {
      mounted.dispose();
    }

    // Also verify empty-hand cooperative assault responder resolves to player_1 via viewerPlayerId
    const emptyHandCoopState = createWireState({
      turnOrder: ["player_0", "player_1"],
      currentPlayerId: "player_0",
      viewerPlayerId: "player_1",
      players: [
        createWirePlayer({ id: "player_0", hero: "arythea", hand: [], handCount: 5, pending: null }),
        createWirePlayer({ id: "player_1", hero: "tovak", hand: [], handCount: 0, pending: null }),
      ],
    });
    expect(resolveHotseatViewerPlayerId(emptyHandCoopState)).toBe("player_1");
  });

  it("bypasses and clears the hotseat pass curtain when an ended snapshot arrives through GameProvider", () => {
    const p0Snapshot: WireSnapshot = {
      epoch: 1,
      legalActions: ["EndTurn"],
      state: createWireState({
        turnOrder: ["player_0", "player_1"],
        currentPlayerId: "player_0",
        viewerPlayerId: "player_0",
        players: [
          createWirePlayer({ id: "player_0", hero: "arythea", hand: ["stamina"], handCount: 1 }),
          createWirePlayer({ id: "player_1", hero: "tovak", hand: [], handCount: 1, pending: null }),
        ],
      }),
    };

    const p1PendingHandoffSnapshot: WireSnapshot = {
      epoch: 2,
      legalActions: [{ ResolveTraining: { selection_index: 0 } }],
      state: createWireState({
        turnOrder: ["player_0", "player_1"],
        currentPlayerId: "player_0",
        viewerPlayerId: "player_1",
        players: [
          createWirePlayer({ id: "player_0", hero: "arythea", hand: [], handCount: 1, pending: null }),
          createWirePlayer({
            id: "player_1",
            hero: "tovak",
            hand: ["march"],
            handCount: 1,
            pending: {
              kind: PENDING_KIND_TRAINING,
              label: "Training: Choose a card to throw away",
              options: ["Throw away March"],
              cardIds: ["march"],
            },
          }),
        ],
      }),
    };

    const p1EndedSnapshot: WireSnapshot = {
      epoch: 3,
      legalActions: [],
      state: createWireState({
        phase: GAME_PHASE_END,
        turnOrder: ["player_0", "player_1"],
        currentPlayerId: "player_1",
        viewerPlayerId: "player_1",
        players: [
          createWirePlayer({ id: "player_0", hero: "arythea", fame: 18 }),
          createWirePlayer({ id: "player_1", hero: "tovak", fame: 31 }),
        ],
        gameEnded: true,
        winningPlayerId: "player_1",
        finalScoreResult: {
          config: {
            baseScoreMode: BASE_SCORE_INDIVIDUAL_FAME,
            achievements: {
              enabled: false,
              mode: ACHIEVEMENT_MODE_COMPETITIVE,
              overrides: {},
            },
            modules: [],
          },
          playerResults: [
            { playerId: "player_0", baseScore: 18, moduleResults: [], totalScore: 18 },
            { playerId: "player_1", baseScore: 31, moduleResults: [], totalScore: 31 },
          ],
          rankings: ["player_1", "player_0"],
          isTied: false,
          objectiveCompleted: true,
        },
      }),
    };

    // Case 1: Direct ended snapshot with a different viewer applies immediately without a pass curtain
    const directMounted = mountGameProviderWithFakeSocket({
      gameConfig: HOTSEAT_CONFIG,
      initialSnapshot: p0Snapshot,
      children: (
        <OverlayProvider>
          <WaitingOverlay />
          <GameOverOverlay />
        </OverlayProvider>
      ),
    });

    try {
      expect(directMounted.dom.query('[data-testid="game-over-overlay"]')).toBeNull();

      directMounted.pushServerSnapshot(p1EndedSnapshot);

      expect(directMounted.dom.container.textContent).not.toContain("Pass to Tovak");
      expect(directMounted.dom.container.textContent).not.toContain("Reveal turn");
      expect(directMounted.dom.query(".waiting-overlay")).toBeNull();
      expect(directMounted.dom.query('[data-testid="game-over-overlay"]')).not.toBeNull();
      expect(directMounted.dom.query('[data-testid="game-over-headline"]')?.textContent).toBe(
        "Tovak Wins!"
      );
    } finally {
      directMounted.dispose();
    }

    // Case 2: Ended snapshot arriving after a handoff is already pending clears the pass curtain
    // and ensures the pending handoff snapshot can no longer be revealed or restored
    const pendingMounted = mountGameProviderWithFakeSocket({
      gameConfig: HOTSEAT_CONFIG,
      initialSnapshot: p0Snapshot,
      children: (
        <OverlayProvider>
          <WaitingOverlay />
          <TrainingDecision />
          <GameOverOverlay />
        </OverlayProvider>
      ),
    });

    try {
      pendingMounted.pushServerSnapshot(p1PendingHandoffSnapshot);
      expect(pendingMounted.dom.container.textContent).toContain("Pass to Tovak");
      expect(pendingMounted.dom.container.textContent).toContain("Reveal turn");
      expect(pendingMounted.dom.query('[data-testid="game-over-overlay"]')).toBeNull();

      pendingMounted.pushServerSnapshot(p1EndedSnapshot);

      expect(pendingMounted.dom.container.textContent).not.toContain("Pass to Tovak");
      expect(pendingMounted.dom.container.textContent).not.toContain("Reveal turn");
      expect(pendingMounted.dom.queryButton("training-option-0")).toBeNull();
      expect(pendingMounted.dom.query(".waiting-overlay")).toBeNull();
      expect(pendingMounted.dom.query('[data-testid="game-over-overlay"]')).not.toBeNull();
      expect(pendingMounted.dom.query('[data-testid="game-over-headline"]')?.textContent).toBe(
        "Tovak Wins!"
      );
    } finally {
      pendingMounted.dispose();
    }
  });

  it("blocks duplicate in-flight clicks, retries after server error, and blocks stale clicks through GameProvider", () => {
    const removeAction: LegalAction = { ResolveBannerProtection: { remove_all: true } };
    const keepAction: LegalAction = { ResolveBannerProtection: { remove_all: false } };
    let rejectFirstRequest = true;
    let providerSendAction: GameContextValue["sendAction"] | null = null;

    function SendActionProbe() {
      const ctx = useContext(GameContext);
      providerSendAction = ctx?.sendAction ?? null;
      return null;
    }

    const mounted = mountGameProviderWithFakeSocket({
      initialSnapshot: {
        epoch: 100,
        legalActions: [removeAction, keepAction],
        state: createWireState({
          players: [
            createWirePlayer({
              pending: {
                kind: PENDING_KIND_BANNER_PROTECTION,
                label: "Banner of Protection",
                options: ["Remove all 1 wound", "Keep wounds"],
              },
            }),
          ],
        }),
      },
      onServerAction: (action, cur) => {
        if (rejectFirstRequest) {
          rejectFirstRequest = false;
          return null;
        }
        if (typeof action === "object" && "ResolveBannerProtection" in action) {
          return {
            epoch: cur.epoch + 1,
            legalActions: ["EndTurn"],
            state: createWireState({ players: [createWirePlayer({ pending: null })] }),
          };
        }
        if (cur.epoch === 101 && action === "EndTurn") {
          return {
            epoch: cur.epoch + 1,
            legalActions: [],
            state: createWireState({ players: [createWirePlayer({ pending: null })] }),
          };
        }
        return null;
      },
      children: (
        <>
          <BannerProtectionDecision />
          <SendActionProbe />
        </>
      ),
    });

    try {
      // 1. Click sends action at epoch 100; reply is still queued (in-flight inside GameProvider)
      mounted.dom.clickButton("banner-protection-remove-btn");
      expect(mounted.sentActions).toHaveLength(1);

      // 2. Duplicate click BEFORE reply arrives is suppressed by GameProvider's inFlightEpochRef
      mounted.dom.clickButton("banner-protection-keep-btn");
      expect(mounted.sentActions).toHaveLength(1);

      // 3. Server rejects without advancing epoch -> GameProvider's onError clears inFlightEpochRef
      mounted.flush();
      expect(mounted.dom.queryButton("banner-protection-remove-btn")).not.toBeNull();

      // 4. Retrying the click at the same epoch 100 sends a second frame through GameProvider
      mounted.dom.clickButton("banner-protection-remove-btn");
      expect(mounted.sentActions).toHaveLength(2);
      expect(mounted.sentActions[1]).toEqual({
        type: "action",
        action: removeAction,
        epoch: 100,
      });

      // 5. Server accepts and advances epoch to 101 -> overlay unmounts
      mounted.flush();
      expect(mounted.dom.queryButton("banner-protection-remove-btn")).toBeNull();

      // 6. Submitting the retained stale epoch-100 action through the mounted GameProvider
      //    must be dropped without sending any new WebSocket frame
      expect(providerSendAction).not.toBeNull();
      act(() => {
        providerSendAction?.(keepAction, 100);
      });
      expect(mounted.sentActions).toHaveLength(2);

      // 7. Submitting a legal epoch-101 action through the mounted GameProvider succeeds
      act(() => {
        providerSendAction?.("EndTurn", 101);
      });
      expect(mounted.sentActions).toHaveLength(3);
      expect(mounted.sentActions[2]).toEqual({
        type: "action",
        action: "EndTurn",
        epoch: 101,
      });
      mounted.flush();
    } finally {
      mounted.dispose();
    }
  });
});

describe("issue #1328 Circlet of Proficiency and Tome of All Spells choice UI", () => {
  const CARD_SWIFTNESS = "swiftness";
  const CARD_WINGS_OF_WIND = "wings_of_wind";
  const CARD_CHARM = "charm";
  const SKILL_DARK_PATHS = "arythea_dark_paths";
  const SKILL_DARK_NEGOTIATION = "arythea_dark_negotiation";

  it("clicks through Tome of All Spells SelectCard (sparse hand indices) and SelectSpell via GameProvider", () => {
    const selectMarch: LegalAction = { ResolveTomeOfAllSpells: { selection_index: 2 } };
    const selectSwiftness: LegalAction = { ResolveTomeOfAllSpells: { selection_index: 3 } };
    const castWings: LegalAction = { ResolveTomeOfAllSpells: { selection_index: 0 } };
    const castCharm: LegalAction = { ResolveTomeOfAllSpells: { selection_index: 1 } };

    const mounted = mountGameProviderWithFakeSocket({
      initialSnapshot: {
        epoch: 50,
        legalActions: [selectMarch, selectSwiftness, "Undo"],
        state: createWireState({
          players: [
            createWirePlayer({
              hand: [CARD_WOUND, CARD_WINGS_OF_WIND, CARD_MARCH, CARD_SWIFTNESS],
              pending: {
                kind: PENDING_KIND_TOME_OF_ALL_SPELLS,
                label: "Tome of All Spells: Choose a card to discard",
                phase: PENDING_PHASE_SELECT_CARD,
                options: [
                  "Discard Wound",
                  "Discard Wings of Wind",
                  "Discard March",
                  "Discard Swiftness",
                ],
                cardIds: [CARD_WOUND, CARD_WINGS_OF_WIND, CARD_MARCH, CARD_SWIFTNESS],
              },
            }),
          ],
        }),
      },
      onServerAction: (action, cur) => {
        if (typeof action !== "object" || !("ResolveTomeOfAllSpells" in action)) return null;
        if (cur.epoch === 50 && action.ResolveTomeOfAllSpells.selection_index === 3) {
          return {
            epoch: 51,
            legalActions: [castWings, castCharm, "Undo"],
            state: createWireState({
              players: [
                createWirePlayer({
                  hand: [CARD_WOUND, CARD_WINGS_OF_WIND, CARD_MARCH],
                  pending: {
                    kind: PENDING_KIND_TOME_OF_ALL_SPELLS,
                    label: "Tome of All Spells: Choose a Spell (basic)",
                    phase: PENDING_PHASE_SELECT_SPELL,
                    options: ["Cast Wings of Wind", "Cast Charm"],
                    cardIds: [CARD_WINGS_OF_WIND, CARD_CHARM],
                  },
                }),
              ],
            }),
          };
        }
        if (cur.epoch === 51 && action.ResolveTomeOfAllSpells.selection_index === 1) {
          return {
            epoch: 52,
            legalActions: ["EndTurn"],
            state: createWireState({
              players: [
                createWirePlayer({
                  hand: [CARD_WOUND, CARD_WINGS_OF_WIND, CARD_MARCH],
                  influencePoints: 4,
                  pending: null,
                }),
              ],
            }),
          };
        }
        return null;
      },
      children: <TomeOfAllSpellsDecision />,
    });

    try {
      const phase1Overlay = mounted.dom.container.querySelector(
        '[data-testid="tome-of-all-spells-overlay"]'
      );
      expect(phase1Overlay?.getAttribute("data-phase")).toBe(PENDING_PHASE_SELECT_CARD);
      expect(mounted.dom.queryButton("tome-of-all-spells-option-0")).toBeNull();
      expect(mounted.dom.queryButton("tome-of-all-spells-option-1")).toBeNull();
      expect(
        mounted.dom.queryButton("tome-of-all-spells-option-2")?.getAttribute("data-card-id")
      ).toBe(CARD_MARCH);
      expect(
        mounted.dom.queryButton("tome-of-all-spells-option-3")?.getAttribute("data-card-id")
      ).toBe(CARD_SWIFTNESS);
      expect(mounted.dom.container.textContent).toContain("Discard Swiftness");

      mounted.dom.clickButton("tome-of-all-spells-option-3");
      mounted.flush();

      const phase2Overlay = mounted.dom.container.querySelector(
        '[data-testid="tome-of-all-spells-overlay"]'
      );
      expect(phase2Overlay?.getAttribute("data-phase")).toBe(PENDING_PHASE_SELECT_SPELL);
      expect(mounted.dom.container.textContent).toContain(
        "Tome of All Spells: Choose a Spell (basic)"
      );
      expect(
        mounted.dom.queryButton("tome-of-all-spells-option-0")?.getAttribute("data-card-id")
      ).toBe(CARD_WINGS_OF_WIND);
      expect(
        mounted.dom.queryButton("tome-of-all-spells-option-1")?.getAttribute("data-card-id")
      ).toBe(CARD_CHARM);
      expect(mounted.dom.container.textContent).toContain("Cast Charm");

      mounted.dom.clickButton("tome-of-all-spells-option-1");
      mounted.flush();

      expect(mounted.sentActions).toEqual([
        { type: "action", action: { ResolveTomeOfAllSpells: { selection_index: 3 } }, epoch: 50 },
        { type: "action", action: { ResolveTomeOfAllSpells: { selection_index: 1 } }, epoch: 51 },
      ]);
      expect(mounted.dom.queryButton("tome-of-all-spells-option-1")).toBeNull();
    } finally {
      mounted.dispose();
    }
  });

  it("shows Circlet of Proficiency skill options with skill IDs and dispatches exact legal token", () => {
    const pickDarkPaths: LegalAction = { ResolveCircletOfProficiency: { selection_index: 0 } };
    const pickDarkNegotiation: LegalAction = { ResolveCircletOfProficiency: { selection_index: 1 } };

    const mounted = mountGameProviderWithFakeSocket({
      initialSnapshot: {
        epoch: 60,
        legalActions: [pickDarkPaths, pickDarkNegotiation, "Undo"],
        state: createWireState({
          players: [
            createWirePlayer({
              hand: [CARD_MARCH, CARD_RAGE],
              pending: {
                kind: PENDING_KIND_CIRCLET_OF_PROFICIENCY,
                label: "Circlet of Proficiency: Choose a skill to use",
                options: ["Use Arythea Dark Paths", "Use Arythea Dark Negotiation"],
                skillIds: [SKILL_DARK_PATHS, SKILL_DARK_NEGOTIATION],
              },
            }),
          ],
        }),
      },
      onServerAction: (action, cur) => {
        if (
          typeof action === "object" &&
          "ResolveCircletOfProficiency" in action &&
          action.ResolveCircletOfProficiency.selection_index === 1
        ) {
          return {
            epoch: cur.epoch + 1,
            legalActions: ["EndTurn"],
            state: createWireState({
              players: [createWirePlayer({ influencePoints: 2, pending: null })],
            }),
          };
        }
        return null;
      },
      children: <CircletOfProficiencyDecision />,
    });

    try {
      const btn0 = mounted.dom.queryButton("circlet-of-proficiency-option-0");
      const btn1 = mounted.dom.queryButton("circlet-of-proficiency-option-1");
      expect(btn0?.getAttribute("data-skill-id")).toBe(SKILL_DARK_PATHS);
      expect(btn1?.getAttribute("data-skill-id")).toBe(SKILL_DARK_NEGOTIATION);
      expect(btn1?.getAttribute("data-card-id")).toBeNull();
      expect(btn1?.querySelector("img")?.getAttribute("src")).toContain(
        "skills/arythea_dark_negotiation.jpg"
      );
      expect(btn1?.textContent).toContain("Use Arythea Dark Negotiation");

      mounted.dom.clickButton("circlet-of-proficiency-option-1");
      mounted.flush();

      expect(mounted.sentActions).toEqual([
        {
          type: "action",
          action: { ResolveCircletOfProficiency: { selection_index: 1 } },
          epoch: 60,
        },
      ]);
      expect(mounted.dom.queryButton("circlet-of-proficiency-option-1")).toBeNull();
    } finally {
      mounted.dispose();
    }
  });

  it("fails closed without guessing when Tome phase/cardIds/labels or Circlet skillIds/labels are missing", () => {
    const tomeMissingPhase = mountGameProviderWithFakeSocket({
      initialSnapshot: {
        epoch: 70,
        legalActions: [{ ResolveTomeOfAllSpells: { selection_index: 0 } }],
        state: createWireState({
          players: [
            createWirePlayer({
              hand: [CARD_MARCH],
              pending: {
                kind: PENDING_KIND_TOME_OF_ALL_SPELLS,
                label: "Tome of All Spells",
                options: ["Discard March"],
                cardIds: [CARD_MARCH],
              },
            }),
          ],
        }),
      },
      children: <TomeOfAllSpellsDecision />,
    });
    try {
      expect(
        tomeMissingPhase.dom.container.querySelector('[data-testid="tome-of-all-spells-overlay"]')
      ).toBeNull();
    } finally {
      tomeMissingPhase.dispose();
    }

    const tomeMissingCardIds = mountGameProviderWithFakeSocket({
      initialSnapshot: {
        epoch: 71,
        legalActions: [{ ResolveTomeOfAllSpells: { selection_index: 0 } }],
        state: createWireState({
          players: [
            createWirePlayer({
              hand: [CARD_MARCH],
              pending: {
                kind: PENDING_KIND_TOME_OF_ALL_SPELLS,
                label: "Tome of All Spells: Choose a Spell (basic)",
                phase: PENDING_PHASE_SELECT_SPELL,
                options: ["Cast Charm"],
              },
            }),
          ],
        }),
      },
      children: <TomeOfAllSpellsDecision />,
    });
    try {
      expect(
        tomeMissingCardIds.dom.container.querySelector('[data-testid="tome-of-all-spells-overlay"]')
      ).toBeNull();
    } finally {
      tomeMissingCardIds.dispose();
    }

    const tomeMissingLabel = mountGameProviderWithFakeSocket({
      initialSnapshot: {
        epoch: 72,
        legalActions: [{ ResolveTomeOfAllSpells: { selection_index: 0 } }],
        state: createWireState({
          players: [
            createWirePlayer({
              hand: [CARD_MARCH],
              pending: {
                kind: PENDING_KIND_TOME_OF_ALL_SPELLS,
                label: "Tome of All Spells: Choose a Spell (basic)",
                phase: PENDING_PHASE_SELECT_SPELL,
                options: [],
                cardIds: [CARD_CHARM],
              },
            }),
          ],
        }),
      },
      children: <TomeOfAllSpellsDecision />,
    });
    try {
      expect(
        tomeMissingLabel.dom.container.querySelector('[data-testid="tome-of-all-spells-overlay"]')
      ).toBeNull();
    } finally {
      tomeMissingLabel.dispose();
    }

    const circletMissingSkillIds = mountGameProviderWithFakeSocket({
      initialSnapshot: {
        epoch: 73,
        legalActions: [{ ResolveCircletOfProficiency: { selection_index: 0 } }],
        state: createWireState({
          players: [
            createWirePlayer({
              hand: [CARD_MARCH],
              pending: {
                kind: PENDING_KIND_CIRCLET_OF_PROFICIENCY,
                label: "Circlet of Proficiency: Choose a skill to use",
                options: ["Use Arythea Dark Paths"],
              },
            }),
          ],
        }),
      },
      children: <CircletOfProficiencyDecision />,
    });
    try {
      expect(
        circletMissingSkillIds.dom.container.querySelector(
          '[data-testid="circlet-of-proficiency-overlay"]'
        )
      ).toBeNull();
    } finally {
      circletMissingSkillIds.dispose();
    }

    const circletMissingLabel = mountGameProviderWithFakeSocket({
      initialSnapshot: {
        epoch: 74,
        legalActions: [{ ResolveCircletOfProficiency: { selection_index: 0 } }],
        state: createWireState({
          players: [
            createWirePlayer({
              hand: [CARD_MARCH],
              pending: {
                kind: PENDING_KIND_CIRCLET_OF_PROFICIENCY,
                label: "Circlet of Proficiency: Choose a skill to use",
                options: [],
                skillIds: [SKILL_DARK_PATHS],
              },
            }),
          ],
        }),
      },
      children: <CircletOfProficiencyDecision />,
    });
    try {
      expect(
        circletMissingLabel.dom.container.querySelector(
          '[data-testid="circlet-of-proficiency-overlay"]'
        )
      ).toBeNull();
    } finally {
      circletMissingLabel.dispose();
    }

    const circletRedacted = mountGameProviderWithFakeSocket({
      initialSnapshot: {
        epoch: 75,
        legalActions: [{ ResolveCircletOfProficiency: { selection_index: 0 } }],
        state: createWireState({
          players: [
            createWirePlayer({
              hand: [CARD_MARCH],
              pending: {
                kind: PENDING_KIND_CIRCLET_OF_PROFICIENCY,
                label: "Circlet of Proficiency",
                options: [],
              },
            }),
          ],
        }),
      },
      children: <CircletOfProficiencyDecision />,
    });
    try {
      expect(
        circletRedacted.dom.container.querySelector(
          '[data-testid="circlet-of-proficiency-overlay"]'
        )
      ).toBeNull();
    } finally {
      circletRedacted.dispose();
    }
  });

  it("detects unredacted Circlet skillIds and Tome phase in hotseat viewer fallback", () => {
    const circletState = createWireState({
      viewerPlayerId: undefined,
      currentPlayerId: "player_0",
      players: [
        createWirePlayer({ id: "player_0", hand: [], pending: null }),
        createWirePlayer({
          id: "player_1",
          hand: [],
          pending: {
            kind: PENDING_KIND_CIRCLET_OF_PROFICIENCY,
            label: "Circlet of Proficiency: Choose a skill to use",
            options: [],
            skillIds: [SKILL_DARK_PATHS],
          },
        }),
      ],
    });
    expect(resolveHotseatViewerPlayerId(circletState)).toBe("player_1");

    const tomeState = createWireState({
      viewerPlayerId: undefined,
      currentPlayerId: "player_0",
      players: [
        createWirePlayer({ id: "player_0", hand: [], pending: null }),
        createWirePlayer({
          id: "player_1",
          hand: [],
          pending: {
            kind: PENDING_KIND_TOME_OF_ALL_SPELLS,
            label: "Tome of All Spells",
            options: [],
            phase: PENDING_PHASE_SELECT_SPELL,
          },
        }),
      ],
    });
    expect(resolveHotseatViewerPlayerId(tomeState)).toBe("player_1");
  });
});
