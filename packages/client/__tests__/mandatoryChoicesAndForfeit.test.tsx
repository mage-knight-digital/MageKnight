import { describe, expect, it, spyOn } from "bun:test";
import type { ReactNode } from "react";
import * as jsxDevRuntime from "react/jsx-dev-runtime";
import * as jsxProdRuntime from "react/jsx-runtime";
import { renderToStaticMarkup } from "react-dom/server";
import {
  CARD_WOUND,
  ROUND_PHASE_PLAYER_TURNS,
  ROUND_PHASE_TACTICS_SELECTION,
  type CardId,
  type ClientGameState,
  type ClientPlayer,
} from "@mage-knight/shared";
import { GameContext, type GameContextValue } from "../src/context/GameContext";
import {
  evaluateActionDispatch,
  resolveHotseatViewerPlayerId,
} from "../src/context/GameProvider";
import { AnimationDispatcherProvider } from "../src/contexts/AnimationDispatcherContext";
import { GameIntroProvider } from "../src/contexts/GameIntroContext";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import { BannerProtectionDecision } from "../src/components/Overlays/BannerProtectionDecision";
import { BookOfWisdomDecision } from "../src/components/Overlays/BookOfWisdomDecision";
import { ManaSearchReroll } from "../src/components/Overlays/ManaSearchReroll";
import { TrainingDecision } from "../src/components/Overlays/TrainingDecision";
import { TurnActions } from "../src/components/TurnActions/TurnActions";
import { WaitingOverlay } from "../src/components/WaitingOverlay";
import { HotseatPassScreen } from "../src/components/HotseatPassScreen";
import { RustGameConnection } from "../src/rust/RustGameConnection";
import {
  PENDING_KIND_BANNER_PROTECTION,
  PENDING_KIND_BOOK_OF_WISDOM,
  PENDING_KIND_MANA_SEARCH,
  PENDING_KIND_TRAINING,
  type ClientMessage,
  type LegalAction,
  type RustClientGameStateFields,
  type RustClientPlayerFields,
  type ServerMessage,
} from "../src/rust/types";

interface CapturedButton {
  readonly disabled: boolean;
  readonly onClick?: () => void;
}

interface ConnectedRenderResult {
  readonly html: string;
  readonly buttons: ReadonlyMap<string, CapturedButton>;
  click(testId: string): void;
}

/**
 * Render a connected component inside all real React providers and capture
 * every `<button data-testid="...">` props produced during that render, so
 * tests click the actual `onClick` handler wired by the connected component.
 */
function renderConnected(
  ctx: GameContextValue,
  children: ReactNode
): ConnectedRenderResult {
  const buttons = new Map<string, CapturedButton>();

  const recordButton = (type: unknown, props: unknown) => {
    if (type !== "button" || !props || typeof props !== "object") return;
    const record = props as Record<string, unknown>;
    const testId = record["data-testid"];
    if (typeof testId === "string") {
      buttons.set(testId, {
        disabled: Boolean(record["disabled"]),
        onClick:
          typeof record["onClick"] === "function"
            ? (record["onClick"] as () => void)
            : undefined,
      });
    }
  };

  const origDev = jsxDevRuntime.jsxDEV;
  const origJsx = jsxProdRuntime.jsx;
  const origJsxs = jsxProdRuntime.jsxs;

  const devSpy = spyOn(jsxDevRuntime, "jsxDEV").mockImplementation(
    (type: unknown, props: unknown, ...rest: unknown[]) => {
      recordButton(type, props);
      return (origDev as (...args: unknown[]) => unknown)(type, props, ...rest) as ReturnType<
        typeof jsxDevRuntime.jsxDEV
      >;
    }
  );
  const jsxSpy = spyOn(jsxProdRuntime, "jsx").mockImplementation(
    (type: unknown, props: unknown, ...rest: unknown[]) => {
      recordButton(type, props);
      return (origJsx as (...args: unknown[]) => unknown)(type, props, ...rest) as ReturnType<
        typeof jsxProdRuntime.jsx
      >;
    }
  );
  const jsxsSpy = spyOn(jsxProdRuntime, "jsxs").mockImplementation(
    (type: unknown, props: unknown, ...rest: unknown[]) => {
      recordButton(type, props);
      return (origJsxs as (...args: unknown[]) => unknown)(type, props, ...rest) as ReturnType<
        typeof jsxProdRuntime.jsxs
      >;
    }
  );

  let html: string;
  try {
    html = renderToStaticMarkup(
      <GameContext.Provider value={ctx}>
        <AnimationDispatcherProvider>
          <GameIntroProvider initialComplete>
            <OverlayProvider>{children}</OverlayProvider>
          </GameIntroProvider>
        </AnimationDispatcherProvider>
      </GameContext.Provider>
    );
  } finally {
    devSpy.mockRestore();
    jsxSpy.mockRestore();
    jsxsSpy.mockRestore();
  }

  return {
    html,
    buttons,
    click(testId: string) {
      const btn = buttons.get(testId);
      expect(btn).toBeDefined();
      expect(btn?.disabled).toBe(false);
      expect(typeof btn?.onClick).toBe("function");
      btn?.onClick?.();
    },
  };
}

function makePlayer(
  overrides: Partial<ClientPlayer & RustClientPlayerFields> = {}
): ClientPlayer {
  return {
    id: "player_0",
    hero: "arythea",
    position: { q: 0, r: 0 },
    fame: 0,
    level: 1,
    reputation: 0,
    armor: 2,
    handLimit: 5,
    commandTokens: 1,
    hand: [],
    handCount: 0,
    deckCount: 0,
    discardCount: 5,
    playArea: [],
    units: [],
    attachedBanners: [],
    skills: [],
    crystals: { red: 0, blue: 0, green: 0, white: 0 },
    manaTokens: [],
    keptEnemyTokens: [],
    movePoints: 0,
    influencePoints: 0,
    healingPoints: 0,
    combatAccumulator: {
      attack: {
        normal: 0,
        ranged: 0,
        siege: 0,
        normalElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
        rangedElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
        siegeElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
      },
      block: 0,
      blockElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
    },
    selectedTactic: "mana_search" as ClientPlayer["selectedTactic"],
    tacticFlipped: false,
    stolenManaDie: null,
    hasMovedThisTurn: false,
    hasTakenActionThisTurn: false,
    hasCombattedThisTurn: false,
    usedManaFromSource: false,
    playedCardFromHandThisTurn: false,
    isResting: false,
    knockedOut: false,
    pending: null,
    ...overrides,
  } as ClientPlayer;
}

function makeState(
  overrides: Partial<ClientGameState & RustClientGameStateFields> = {}
): ClientGameState & RustClientGameStateFields {
  return {
    phase: "round",
    roundPhase: ROUND_PHASE_PLAYER_TURNS,
    timeOfDay: "day",
    round: 1,
    turnOrder: ["player_0"],
    currentPlayerId: "player_0",
    viewerPlayerId: "player_0",
    endOfRoundAnnouncedBy: null,
    players: [makePlayer()],
    map: { hexes: {}, tiles: [], tileSlots: {} },
    source: {
      dice: [
        { id: "die_0", color: "red", isDepleted: false, takenByPlayerId: "player_0", isStolenByTactic: false },
        { id: "die_1", color: "blue", isDepleted: false, takenByPlayerId: null, isStolenByTactic: false },
        { id: "die_2", color: "green", isDepleted: false, takenByPlayerId: null, isStolenByTactic: false },
      ],
    },
    offers: {
      units: [],
      advancedActions: ["blood_rage" as CardId, "fire_bolt" as CardId],
      spells: ["fireball" as CardId, "flame_wall" as CardId],
      commonSkills: [],
      monasteryAdvancedActions: [],
    },
    deckCounts: { spells: 10, advancedActions: 10, artifacts: 10, units: 10 },
    combat: null,
    woundPileCount: 16,
    scenarioEndTriggered: false,
    gameEnded: false,
    totalRounds: 6,
    dummyPlayer: null,
    ...overrides,
  } as unknown as ClientGameState & RustClientGameStateFields;
}

function makeCtx(
  state: ClientGameState,
  legalActions: LegalAction[],
  sendAction: GameContextValue["sendAction"] = () => {},
  epoch = 5,
  myPlayerId = "player_0"
): GameContextValue {
  return {
    state,
    events: [],
    sendAction,
    myPlayerId,
    saveGame: () => null,
    loadGame: () => {},
    actionLog: [],
    clearActionLog: () => {},
    isActionLogEnabled: false,
    setActionLogEnabled: () => {},
    legalActions,
    epoch,
  };
}

interface WireSnapshot {
  readonly state: ClientGameState;
  readonly legalActions: LegalAction[];
  readonly epoch: number;
}

/**
 * Live-wire test harness built on RustGameConnection + mock WebSocket.
 * Exchanges real JSON ServerMessage / ClientMessage frames and queues server
 * replies asynchronously so in-flight duplicate suppression, error recovery,
 * and post-reply stale-epoch rejection are all exercised faithfully.
 */
function createLiveWireHarness(
  initialSnapshot: WireSnapshot,
  onServerAction: (action: LegalAction, current: WireSnapshot) => WireSnapshot | null
) {
  let activeSnapshot = initialSnapshot;
  let clientSnapshot: WireSnapshot | null = null;
  let inFlightEpoch: number | null = null;
  const queuedDeliveries: Array<() => void> = [];
  const sentFrames: ClientMessage[] = [];
  const serverErrors: Array<{ message: string; errorCode?: string }> = [];

  class FakeWebSocket {
    static readonly OPEN = 1;
    readyState = FakeWebSocket.OPEN;
    onopen: (() => void) | null = null;
    onmessage: ((event: { data: string }) => void) | null = null;
    onclose: ((event: { code: number; reason: string }) => void) | null = null;
    onerror: (() => void) | null = null;

    constructor(_url: string) {
      queuedDeliveries.push(() => {
        this.onopen?.();
        this.deliverServerFrame({
          type: "state_update",
          state: activeSnapshot.state as unknown as Record<string, unknown>,
          legal_actions: activeSnapshot.legalActions,
          epoch: activeSnapshot.epoch,
          events: [],
        });
      });
    }

    private deliverServerFrame(msg: ServerMessage): void {
      this.onmessage?.({ data: JSON.stringify(msg) });
    }

    private queueServerFrame(msg: ServerMessage): void {
      queuedDeliveries.push(() => this.deliverServerFrame(msg));
    }

    send(raw: string): void {
      const parsed = JSON.parse(raw) as ClientMessage;
      sentFrames.push(parsed);
      if (parsed.type !== "action") return;

      if (parsed.epoch !== activeSnapshot.epoch) {
        this.queueServerFrame({
          type: "error",
          message: `Stale epoch: state is at ${activeSnapshot.epoch}, you sent ${parsed.epoch}.`,
          errorCode: "stale_epoch",
        });
        return;
      }

      const next = onServerAction(parsed.action, activeSnapshot);
      if (!next) {
        this.queueServerFrame({
          type: "error",
          message: "Action is not legal in the current state.",
          errorCode: "action_not_legal",
        });
        return;
      }
      activeSnapshot = next;
      this.queueServerFrame({
        type: "state_update",
        state: activeSnapshot.state as unknown as Record<string, unknown>,
        legal_actions: activeSnapshot.legalActions,
        epoch: activeSnapshot.epoch,
        events: [],
      });
    }

    close(): void {
      this.readyState = 3;
    }
  }

  const originalWebSocket = globalThis.WebSocket;
  (globalThis as unknown as { WebSocket: unknown }).WebSocket = FakeWebSocket;

  const connection = new RustGameConnection({
    serverUrl: "ws://localhost:3030/ws",
    onGameUpdate: (rawState, legalActions, epoch) => {
      inFlightEpoch = null;
      clientSnapshot = {
        state: rawState as unknown as ClientGameState,
        legalActions,
        epoch,
      };
    },
    onError: (message, errorCode) => {
      inFlightEpoch = null;
      serverErrors.push({ message, errorCode });
    },
    onStatusChange: () => {},
  });

  connection.connect();

  const sendAction = (action: LegalAction, actionEpoch?: number): void => {
    const currentEpoch = clientSnapshot?.epoch ?? 0;
    const decision = evaluateActionDispatch({
      actionEpoch,
      currentEpoch,
      inFlightEpoch,
      hasPendingHotseatHandoff: false,
    });
    if (!decision.allowed) return;
    inFlightEpoch = decision.targetEpoch;
    if (!connection.sendAction(action, decision.targetEpoch)) {
      inFlightEpoch = null;
    }
  };

  const flush = (): void => {
    while (queuedDeliveries.length > 0) {
      const next = queuedDeliveries.shift();
      next?.();
    }
  };

  return {
    ready(): WireSnapshot {
      flush();
      if (!clientSnapshot) throw new Error("Initial state_update did not arrive");
      return clientSnapshot;
    },
    flush,
    getSnapshot(): WireSnapshot {
      if (!clientSnapshot) throw new Error("No client snapshot available");
      return clientSnapshot;
    },
    getInFlightEpoch(): number | null {
      return inFlightEpoch;
    },
    sendAction,
    sentFrames,
    serverErrors,
    dispose(): void {
      connection.disconnect();
      (globalThis as unknown as { WebSocket: unknown }).WebSocket = originalWebSocket;
    },
  };
}

describe("issue #1242 mandatory Rust choices and Forfeit", () => {
  it("clicks through Banner of Protection (remove_all and keep) via connected component over live wire", () => {
    const removeAction: LegalAction = { ResolveBannerProtection: { remove_all: true } };
    const keepAction: LegalAction = { ResolveBannerProtection: { remove_all: false } };
    const initial: WireSnapshot = {
      epoch: 12,
      legalActions: [removeAction, keepAction],
      state: makeState({
        players: [
          makePlayer({
            hand: [CARD_WOUND, "march" as CardId],
            playArea: ["banner_of_protection" as CardId],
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

    const harness = createLiveWireHarness(initial, (action, cur) => {
      if (
        typeof action === "object" &&
        "ResolveBannerProtection" in action &&
        action.ResolveBannerProtection.remove_all
      ) {
        return {
          epoch: cur.epoch + 1,
          legalActions: ["EndTurn"],
          state: makeState({
            players: [
              makePlayer({
                hand: ["march" as CardId],
                playArea: [],
                pending: null,
              }),
            ],
          }),
        };
      }
      return null;
    });

    try {
      const snap = harness.ready();
      const rendered = renderConnected(
        makeCtx(snap.state, snap.legalActions, harness.sendAction, snap.epoch),
        <BannerProtectionDecision />
      );
      expect(rendered.html).toContain("Banner of Protection");
      expect(rendered.html).toContain("Remove all 1 wound");
      expect(rendered.html).toContain("Keep wounds");

      rendered.click("banner-protection-remove-btn");
      harness.flush();

      expect(harness.sentFrames).toEqual([
        {
          type: "action",
          action: { ResolveBannerProtection: { remove_all: true } },
          epoch: 12,
        },
      ]);
      const next = harness.getSnapshot();
      expect(next.epoch).toBe(13);
      expect(next.state.players[0]?.pending).toBeNull();
      expect(next.state.players[0]?.hand).toEqual(["march" as CardId]);

      // Verify the keep button rendered by BannerProtectionDecision dispatches { remove_all: false }
      const keepDispatches: Array<{ action: LegalAction; epoch?: number }> = [];
      const keepRendered = renderConnected(
        makeCtx(
          snap.state,
          snap.legalActions,
          (action, ep) => keepDispatches.push({ action, epoch: ep }),
          12
        ),
        <BannerProtectionDecision />
      );
      keepRendered.click("banner-protection-keep-btn");
      expect(keepDispatches).toEqual([{ action: keepAction, epoch: 12 }]);
    } finally {
      harness.dispose();
    }
  });

  it("clicks through Training Phase 1 (sparse hand index) and Phase 2 (offer choice) via connected component", () => {
    const selectMarch: LegalAction = { ResolveTraining: { selection_index: 1 } };
    const selectSwiftness: LegalAction = { ResolveTraining: { selection_index: 2 } };
    const pickOffer0: LegalAction = { ResolveTraining: { selection_index: 0 } };
    const pickOffer1: LegalAction = { ResolveTraining: { selection_index: 1 } };

    const initial: WireSnapshot = {
      epoch: 20,
      legalActions: [selectMarch, selectSwiftness, "Undo"],
      state: makeState({
        players: [
          makePlayer({
            hand: [CARD_WOUND, "march" as CardId, "swiftness" as CardId],
            pending: {
              kind: PENDING_KIND_TRAINING,
              label: "Training: Choose a card to throw away",
              options: ["Throw away Wound", "Throw away March", "Throw away Swiftness"],
              cardIds: [CARD_WOUND, "march" as CardId, "swiftness" as CardId],
            },
          }),
        ],
      }),
    };

    const harness = createLiveWireHarness(initial, (action, cur) => {
      if (typeof action !== "object" || !("ResolveTraining" in action)) return null;
      if (cur.epoch === 20 && action.ResolveTraining.selection_index === 1) {
        return {
          epoch: 21,
          legalActions: [pickOffer0, pickOffer1, "Undo"],
          state: makeState({
            players: [
              makePlayer({
                hand: [CARD_WOUND, "swiftness" as CardId],
                pending: {
                  kind: PENDING_KIND_TRAINING,
                  label: "Training: Choose an Advanced Action (to discard)",
                  options: ["Gain Blood Rage", "Gain Fire Bolt"],
                  cardIds: ["blood_rage" as CardId, "fire_bolt" as CardId],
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
          state: makeState({
            players: [
              makePlayer({
                hand: [CARD_WOUND, "swiftness" as CardId],
                discardCount: 6,
                pending: null,
              }),
            ],
          }),
        };
      }
      return null;
    });

    try {
      const snap1 = harness.ready();
      const rendered1 = renderConnected(
        makeCtx(snap1.state, snap1.legalActions, harness.sendAction, snap1.epoch),
        <TrainingDecision />
      );
      expect(rendered1.html).toContain("Training: Choose a card to throw away");
      expect(rendered1.buttons.has("training-option-0")).toBe(false);
      expect(rendered1.html).toContain("Throw away March");
      expect(rendered1.html).toContain("Throw away Swiftness");

      rendered1.click("training-option-1");
      harness.flush();

      const snap2 = harness.getSnapshot();
      expect(snap2.epoch).toBe(21);
      const rendered2 = renderConnected(
        makeCtx(snap2.state, snap2.legalActions, harness.sendAction, snap2.epoch),
        <TrainingDecision />
      );
      expect(rendered2.html).toContain("Gain Blood Rage");
      expect(rendered2.html).toContain("Gain Fire Bolt");

      rendered2.click("training-option-0");
      harness.flush();

      expect(harness.sentFrames).toEqual([
        { type: "action", action: { ResolveTraining: { selection_index: 1 } }, epoch: 20 },
        { type: "action", action: { ResolveTraining: { selection_index: 0 } }, epoch: 21 },
      ]);
      const snap3 = harness.getSnapshot();
      expect(snap3.epoch).toBe(22);
      expect(snap3.state.players[0]?.pending).toBeNull();
    } finally {
      harness.dispose();
    }
  });

  it("clicks through Book of Wisdom Phase 1 (excluding wound and self) and Phase 2 via connected component", () => {
    const selectRage: LegalAction = { ResolveBookOfWisdom: { selection_index: 2 } };
    const pickFireball: LegalAction = { ResolveBookOfWisdom: { selection_index: 0 } };
    const pickFlameWall: LegalAction = { ResolveBookOfWisdom: { selection_index: 1 } };

    const initial: WireSnapshot = {
      epoch: 30,
      legalActions: [selectRage, "Undo"],
      state: makeState({
        players: [
          makePlayer({
            hand: [CARD_WOUND, "book_of_wisdom" as CardId, "rage" as CardId],
            pending: {
              kind: PENDING_KIND_BOOK_OF_WISDOM,
              label: "Book of Wisdom: Choose a card to throw away",
              options: ["Throw away Wound", "Throw away Book of Wisdom", "Throw away Rage"],
              cardIds: [CARD_WOUND, "book_of_wisdom" as CardId, "rage" as CardId],
            },
          }),
        ],
      }),
    };

    const harness = createLiveWireHarness(initial, (action, cur) => {
      if (typeof action !== "object" || !("ResolveBookOfWisdom" in action)) return null;
      if (cur.epoch === 30 && action.ResolveBookOfWisdom.selection_index === 2) {
        return {
          epoch: 31,
          legalActions: [pickFireball, pickFlameWall],
          state: makeState({
            players: [
              makePlayer({
                hand: [CARD_WOUND, "book_of_wisdom" as CardId],
                pending: {
                  kind: PENDING_KIND_BOOK_OF_WISDOM,
                  label: "Book of Wisdom: Choose a Spell",
                  options: ["Gain Fireball", "Gain Flame Wall"],
                  cardIds: ["fireball" as CardId, "flame_wall" as CardId],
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
          state: makeState({
            players: [
              makePlayer({
                hand: [CARD_WOUND, "book_of_wisdom" as CardId],
                crystals: { red: 1, blue: 0, green: 0, white: 0 },
                pending: null,
              }),
            ],
          }),
        };
      }
      return null;
    });

    try {
      const snap1 = harness.ready();
      const rendered1 = renderConnected(
        makeCtx(snap1.state, snap1.legalActions, harness.sendAction, snap1.epoch),
        <BookOfWisdomDecision />
      );
      expect(rendered1.buttons.has("book-of-wisdom-option-0")).toBe(false);
      expect(rendered1.buttons.has("book-of-wisdom-option-1")).toBe(false);
      expect(rendered1.html).toContain("Throw away Rage");

      rendered1.click("book-of-wisdom-option-2");
      harness.flush();

      const snap2 = harness.getSnapshot();
      expect(snap2.epoch).toBe(31);
      const rendered2 = renderConnected(
        makeCtx(snap2.state, snap2.legalActions, harness.sendAction, snap2.epoch),
        <BookOfWisdomDecision />
      );
      rendered2.click("book-of-wisdom-option-1");
      harness.flush();

      expect(harness.sentFrames).toEqual([
        { type: "action", action: { ResolveBookOfWisdom: { selection_index: 2 } }, epoch: 30 },
        { type: "action", action: { ResolveBookOfWisdom: { selection_index: 1 } }, epoch: 31 },
      ]);
      expect(harness.getSnapshot().epoch).toBe(32);
      expect(harness.getSnapshot().state.players[0]?.crystals.red).toBe(1);
    } finally {
      harness.dispose();
    }
  });

  it("clicks through Mana Search initiate, die subset select, and confirm via connected component", () => {
    const initial: WireSnapshot = {
      epoch: 40,
      legalActions: ["InitiateManaSearch", "EndTurn"],
      state: makeState(),
    };

    const harness = createLiveWireHarness(initial, (action, cur) => {
      if (cur.epoch === 40 && action === "InitiateManaSearch") {
        return {
          epoch: 41,
          legalActions: [
            { SubsetSelect: { index: 0 } },
            { SubsetSelect: { index: 1 } },
            "Undo",
          ],
          state: makeState({
            players: [
              makePlayer({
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
          state: makeState({
            players: [
              makePlayer({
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
          state: makeState({
            players: [makePlayer({ pending: null })],
          }),
        };
      }
      return null;
    });

    try {
      // Step 1: Click Mana Search button rendered by ManaSearchReroll
      const snap0 = harness.ready();
      const rendered0 = renderConnected(
        makeCtx(snap0.state, snap0.legalActions, harness.sendAction, snap0.epoch),
        <ManaSearchReroll />
      );
      expect(rendered0.buttons.has("mana-search-initiate-btn")).toBe(true);
      rendered0.click("mana-search-initiate-btn");
      harness.flush();

      // Step 2: Subset overlay rendered; confirm is NOT yet offered (min_selections = 1)
      const snap1 = harness.getSnapshot();
      expect(snap1.epoch).toBe(41);
      const rendered1 = renderConnected(
        makeCtx(snap1.state, snap1.legalActions, harness.sendAction, snap1.epoch),
        <ManaSearchReroll />
      );
      expect(rendered1.html).toContain("Blue die");
      expect(rendered1.html).toContain("Green die");
      expect(rendered1.buttons.has("mana-search-confirm-btn")).toBe(false);

      rendered1.click("mana-search-die-0");
      harness.flush();

      // Step 3: Die 0 is selected & disabled; die 1 is selectable; confirm IS offered
      const snap2 = harness.getSnapshot();
      expect(snap2.epoch).toBe(42);
      const rendered2 = renderConnected(
        makeCtx(snap2.state, snap2.legalActions, harness.sendAction, snap2.epoch),
        <ManaSearchReroll />
      );
      expect(rendered2.html).toContain("Blue die (Selected)");
      expect(rendered2.buttons.get("mana-search-die-0")?.disabled).toBe(true);
      expect(rendered2.buttons.get("mana-search-die-1")?.disabled).toBe(false);
      rendered2.click("mana-search-confirm-btn");
      harness.flush();

      expect(harness.sentFrames).toEqual([
        { type: "action", action: "InitiateManaSearch", epoch: 40 },
        { type: "action", action: { SubsetSelect: { index: 0 } }, epoch: 41 },
        { type: "action", action: "SubsetConfirm", epoch: 42 },
      ]);
      expect(harness.getSnapshot().epoch).toBe(43);
      expect(harness.getSnapshot().state.players[0]?.pending).toBeNull();
    } finally {
      harness.dispose();
    }
  });

  it("clicks forced solo and multiplayer ForfeitTurn buttons rendered directly by TurnActions", () => {
    // 1. Forced solo Forfeit
    const soloInitial: WireSnapshot = {
      epoch: 50,
      legalActions: ["ForfeitTurn"],
      state: makeState({
        players: [makePlayer({ hand: [], handCount: 0, deckCount: 0 })],
      }),
    };

    const soloHarness = createLiveWireHarness(soloInitial, (action, cur) => {
      if (action === "ForfeitTurn") {
        return {
          epoch: cur.epoch + 1,
          legalActions: [{ SelectTactic: { tactic_id: "early_bird" } }],
          state: makeState({
            round: 2,
            roundPhase: ROUND_PHASE_TACTICS_SELECTION,
            players: [makePlayer({ selectedTactic: null })],
          }),
        };
      }
      return null;
    });

    try {
      const snap = soloHarness.ready();
      const rendered = renderConnected(
        makeCtx(snap.state, snap.legalActions, soloHarness.sendAction, snap.epoch),
        <TurnActions />
      );
      expect(rendered.html).toContain("Forfeit");
      rendered.click("end-turn-btn");
      soloHarness.flush();

      expect(soloHarness.sentFrames).toEqual([
        { type: "action", action: "ForfeitTurn", epoch: 50 },
      ]);
      expect(soloHarness.getSnapshot().epoch).toBe(51);
      expect(soloHarness.getSnapshot().state.round).toBe(2);
      expect(soloHarness.getSnapshot().state.roundPhase).toBe(ROUND_PHASE_TACTICS_SELECTION);
    } finally {
      soloHarness.dispose();
    }

    // 2. Forced multiplayer Forfeit (other player announced end of round)
    const mpInitial: WireSnapshot = {
      epoch: 60,
      legalActions: ["ForfeitTurn"],
      state: makeState({
        turnOrder: ["player_0", "player_1"],
        currentPlayerId: "player_1",
        viewerPlayerId: "player_1",
        endOfRoundAnnouncedBy: "player_0",
        players: [
          makePlayer({ id: "player_0", hero: "arythea" }),
          makePlayer({ id: "player_1", hero: "tovak", hand: [], handCount: 0, deckCount: 0 }),
        ],
      }),
    };

    const mpHarness = createLiveWireHarness(mpInitial, (action, cur) => {
      if (action === "ForfeitTurn") {
        return {
          epoch: cur.epoch + 1,
          legalActions: [{ SelectTactic: { tactic_id: "early_bird" } }],
          state: makeState({
            round: 2,
            roundPhase: ROUND_PHASE_TACTICS_SELECTION,
            turnOrder: ["player_0", "player_1"],
            currentPlayerId: "player_0",
            viewerPlayerId: "player_0",
            endOfRoundAnnouncedBy: null,
            players: [
              makePlayer({ id: "player_0", hero: "arythea", selectedTactic: null }),
              makePlayer({ id: "player_1", hero: "tovak", selectedTactic: null }),
            ],
          }),
        };
      }
      return null;
    });

    try {
      const snap = mpHarness.ready();
      const rendered = renderConnected(
        makeCtx(snap.state, snap.legalActions, mpHarness.sendAction, snap.epoch, "player_1"),
        <TurnActions />
      );
      expect(rendered.html).toContain("Forfeit");
      rendered.click("end-turn-btn");
      mpHarness.flush();

      expect(mpHarness.sentFrames).toEqual([
        { type: "action", action: "ForfeitTurn", epoch: 60 },
      ]);
      expect(mpHarness.getSnapshot().state.round).toBe(2);
    } finally {
      mpHarness.dispose();
    }

    // 3. Multiplayer empty hand+deck before announcement: seal disabled, Announce Round End dispatches
    const announceCalls: Array<{ action: LegalAction; epoch?: number }> = [];
    const announceState = makeState({
      turnOrder: ["player_0", "player_1"],
      currentPlayerId: "player_0",
      endOfRoundAnnouncedBy: null,
      players: [
        makePlayer({ id: "player_0", hand: [], handCount: 0, deckCount: 0 }),
        makePlayer({ id: "player_1", hero: "tovak" }),
      ],
    });
    const announceRendered = renderConnected(
      makeCtx(
        announceState,
        ["AnnounceEndOfRound"],
        (action, ep) => announceCalls.push({ action, epoch: ep }),
        70,
        "player_0"
      ),
      <TurnActions />
    );
    expect(announceRendered.buttons.get("end-turn-btn")?.disabled).toBe(true);
    announceRendered.click("announce-end-of-round-btn");
    expect(announceCalls).toEqual([{ action: "AnnounceEndOfRound", epoch: 70 }]);
  });

  it("enforces pending ownership and preserves hotseat privacy including empty-hand responders", () => {
    // Non-owner player_1 MUST NOT render player_0's pending overlays
    const ownerPendingKinds = [
      {
        pending: {
          kind: PENDING_KIND_BANNER_PROTECTION,
          label: "Banner of Protection",
          options: [],
        },
        node: <BannerProtectionDecision />,
      },
      {
        pending: {
          kind: PENDING_KIND_TRAINING,
          label: "Training: Choose a card to throw away",
          options: [],
        },
        node: <TrainingDecision />,
      },
      {
        pending: {
          kind: PENDING_KIND_BOOK_OF_WISDOM,
          label: "Book of Wisdom: Choose a card to throw away",
          options: [],
        },
        node: <BookOfWisdomDecision />,
      },
      {
        pending: {
          kind: PENDING_KIND_MANA_SEARCH,
          label: "Select dice to reroll",
          options: [],
        },
        node: <ManaSearchReroll />,
      },
    ];

    for (const testCase of ownerPendingKinds) {
      const state = makeState({
        turnOrder: ["player_0", "player_1"],
        currentPlayerId: "player_0",
        viewerPlayerId: "player_1",
        players: [
          makePlayer({ id: "player_0", pending: testCase.pending }),
          makePlayer({ id: "player_1", hero: "tovak", pending: null }),
        ],
      });
      const rendered = renderConnected(
        makeCtx(state, [], () => {}, 10, "player_1"),
        testCase.node
      );
      expect(rendered.html).toBe("");
    }

    // Hotseat privacy: player_1 has an out-of-turn pending while currentPlayerId is still player_0
    const outOfTurnPendingState = makeState({
      turnOrder: ["player_0", "player_1"],
      currentPlayerId: "player_0",
      viewerPlayerId: "player_1",
      players: [
        makePlayer({ id: "player_0", hero: "arythea", hand: [], handCount: 5, pending: null }),
        makePlayer({
          id: "player_1",
          hero: "tovak",
          hand: ["march" as CardId],
          handCount: 1,
          pending: {
            kind: PENDING_KIND_TRAINING,
            label: "Training: Choose a card to throw away",
            options: ["Throw away March"],
            cardIds: ["march" as CardId],
          },
        }),
      ],
    });
    expect(resolveHotseatViewerPlayerId(outOfTurnPendingState)).toBe("player_1");

    // Empty-hand cooperative assault responder: viewerPlayerId identifies player_1 even with empty hand & no pending
    const emptyHandCoopResponderState = makeState({
      turnOrder: ["player_0", "player_1"],
      currentPlayerId: "player_0",
      viewerPlayerId: "player_1",
      players: [
        makePlayer({ id: "player_0", hero: "arythea", hand: [], handCount: 5, pending: null }),
        makePlayer({ id: "player_1", hero: "tovak", hand: [], handCount: 0, pending: null }),
      ],
    });
    expect(resolveHotseatViewerPlayerId(emptyHandCoopResponderState)).toBe("player_1");

    // HotseatPassScreen names player_1 (Tovak) and hides private cards until Reveal turn
    const passHtml = renderToStaticMarkup(
      <HotseatPassScreen playerId="player_1" hero="tovak" onContinue={() => {}} />
    );
    expect(passHtml).toContain("Pass to Tovak");
    expect(passHtml).not.toContain("Throw away March");

    // Once player_1 reveals their screen, WaitingOverlay hides so their pending overlay is playable
    const waitingRendered = renderConnected(
      makeCtx(
        outOfTurnPendingState,
        [{ ResolveTraining: { selection_index: 0 } }],
        () => {},
        15,
        "player_1"
      ),
      <WaitingOverlay />
    );
    expect(waitingRendered.html).toBe("");
  });

  it("blocks duplicate in-flight clicks, allows legal retry after error, and blocks stale clicks after reply", () => {
    expect(
      evaluateActionDispatch({
        actionEpoch: 5,
        currentEpoch: 5,
        inFlightEpoch: null,
        hasPendingHotseatHandoff: true,
      })
    ).toEqual({ allowed: false, targetEpoch: 5 });

    const removeAction: LegalAction = { ResolveBannerProtection: { remove_all: true } };
    const keepAction: LegalAction = { ResolveBannerProtection: { remove_all: false } };
    const initial: WireSnapshot = {
      epoch: 100,
      legalActions: [removeAction, keepAction],
      state: makeState({
        players: [
          makePlayer({
            pending: {
              kind: PENDING_KIND_BANNER_PROTECTION,
              label: "Banner of Protection",
              options: ["Remove all 1 wound", "Keep wounds"],
            },
          }),
        ],
      }),
    };

    let rejectFirstRequest = true;
    const harness = createLiveWireHarness(initial, (action, cur) => {
      if (rejectFirstRequest) {
        rejectFirstRequest = false;
        return null;
      }
      if (typeof action === "object" && "ResolveBannerProtection" in action) {
        return {
          epoch: cur.epoch + 1,
          legalActions: ["EndTurn"],
          state: makeState({ players: [makePlayer({ pending: null })] }),
        };
      }
      return null;
    });

    try {
      const snap = harness.ready();
      const staleRendered = renderConnected(
        makeCtx(snap.state, snap.legalActions, harness.sendAction, snap.epoch),
        <BannerProtectionDecision />
      );

      // 1. Click sends action for epoch 100; reply is still queued (in-flight)
      staleRendered.click("banner-protection-remove-btn");
      expect(harness.getInFlightEpoch()).toBe(100);
      expect(harness.sentFrames).toHaveLength(1);

      // 2. Duplicate click BEFORE queued reply arrives is blocked by in-flight guard
      staleRendered.click("banner-protection-keep-btn");
      expect(harness.sentFrames).toHaveLength(1);

      // 3. Queued error reply arrives -> clears in-flight marker without advancing epoch
      harness.flush();
      expect(harness.serverErrors).toHaveLength(1);
      expect(harness.getInFlightEpoch()).toBeNull();
      expect(harness.getSnapshot().epoch).toBe(100);

      // 4. Legal retry at epoch 100 now succeeds and advances epoch to 101
      staleRendered.click("banner-protection-remove-btn");
      expect(harness.sentFrames).toHaveLength(2);
      harness.flush();
      expect(harness.getInFlightEpoch()).toBeNull();
      expect(harness.getSnapshot().epoch).toBe(101);

      // 5. With in-flight cleared and epoch advanced to 101, clicking the stale
      // epoch-100 button is blocked purely by the snapshot-epoch guard
      staleRendered.click("banner-protection-keep-btn");
      expect(harness.sentFrames).toHaveLength(2);
      expect(harness.serverErrors).toHaveLength(1);
    } finally {
      harness.dispose();
    }
  });
});
