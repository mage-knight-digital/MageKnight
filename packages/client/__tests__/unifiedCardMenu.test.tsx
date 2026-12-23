import { describe, expect, it, mock, spyOn } from "bun:test";
import { act, useEffect } from "react";
import { Assets, Texture, TextureSource } from "pixi.js";
import {
  CARD_MARCH,
  PLAY_SIDEWAYS_AS_MOVE,
  type CardId,
  type PlayableCard,
} from "@mage-knight/shared";
import { loadAtlas, resetAtlasCache } from "../src/utils/cardAtlas";
import { GameContext } from "../src/contexts/GameContext";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import { getHeldPlayedCardId } from "../src/components/CardInteraction/cardPlayAnswer";
import {
  CardInteractionProvider,
  UnifiedCardMenu,
  useCardInteraction,
  type CardInteractionAction,
  type CardInteractionState,
} from "../src/components/CardInteraction";
import {
  CARD_INTERACTION_OPEN_MENU,
} from "../src/components/CardInteraction/types";
import { groupCardActions } from "../src/rust/legalActionUtils";
import type { ClientPendingInfo, LegalAction } from "../src/rust/types";
import {
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
} from "./helpers/clientStateFixtures";
import { mountInDom } from "./helpers/domTestHarness";
import { createPixiDomHarness } from "./helpers/pixiDomHarness";

const UNDO: LegalAction = "Undo";
const CARD_IMPROVISATION = "improvisation" as CardId;

const IMPROVISATION_PLAYABILITY: PlayableCard = {
  cardId: CARD_IMPROVISATION,
  name: "Improvisation",
  canPlayBasic: true,
  canPlayPowered: false,
  basicEffectDescription: "",
  poweredEffectDescription: "",
  isSpell: false,
  canPlaySideways: true,
  sidewaysOptions: [{ as: PLAY_SIDEWAYS_AS_MOVE, value: 1 }],
};

interface HarnessHandle {
  state: CardInteractionState;
  dispatch: (action: CardInteractionAction) => void;
}

function Probe({ handle }: { readonly handle: HarnessHandle }) {
  const { state, dispatch } = useCardInteraction();
  useEffect(() => {
    handle.state = state;
    handle.dispatch = dispatch;
  });
  return null;
}

function openImprovisation(handle: HarnessHandle, epoch: number, legalActions: LegalAction[]) {
  const cardActions = groupCardActions(legalActions).get(0);
  if (!cardActions) throw new Error("Expected Improvisation at hand index 0");
  act(() => {
    handle.dispatch({
      type: CARD_INTERACTION_OPEN_MENU,
      cardId: CARD_IMPROVISATION,
      cardIndex: 0,
      snapshotEpoch: epoch,
      playability: IMPROVISATION_PLAYABILITY,
      cardActions,
    });
  });
}

describe("CardInteractionProvider + UnifiedCardMenu behavioral lifecycle", () => {
  it("keeps the card held through SELECT_CHOICE so a second follow-up choice opens on the next epoch", () => {
    const playBasic: LegalAction = { PlayCardBasic: { hand_index: 0, card_id: CARD_IMPROVISATION } };
    const choice0: LegalAction = { ResolveChoice: { choice_index: 0 } };
    const choice1: LegalAction = { ResolveChoice: { choice_index: 1 } };
    const sent: Array<{ action: LegalAction; epoch?: number }> = [];
    const sendAction = mock((action: LegalAction, epoch?: number) => {
      sent.push({ action, epoch });
      return true;
    });
    const handle: HarnessHandle = {
      state: { type: "idle" },
      dispatch: () => {},
    };

    const renderScene = (epoch: number, pending: ClientPendingInfo | null, legalActions: LegalAction[]) => (
      <OverlayProvider>
        <GameContext.Provider
          value={createMockGameContext(
            createMinimalState({
              players: [createMinimalPlayer({ hand: [CARD_IMPROVISATION, CARD_MARCH], pending })],
            }),
            legalActions,
            sendAction,
            { epoch },
          )}
        >
          <CardInteractionProvider>
            <Probe handle={handle} />
            <UnifiedCardMenu />
          </CardInteractionProvider>
        </GameContext.Provider>
      </OverlayProvider>
    );

    const dom = mountInDom(renderScene(1, null, [playBasic]));
    try {
      openImprovisation(handle, 1, [playBasic]);
      expect(handle.state.type).toBe("action-select");

      // Play basic effect -> enters completing at epoch 1
      const basicBtn = dom.query('button[aria-label="Play the basic effect"]');
      const poweredBtn = dom.query('button[aria-label="Powered effect"]');
      expect(basicBtn !== null).toBe(true);
      expect(poweredBtn?.textContent).toBe("Can't be used now");
      act(() => basicBtn?.click());
      expect(sent).toEqual([{ action: playBasic, epoch: 1 }]);
      expect(handle.state.type).toBe("completing");
      // The engine has not taken it from the hand yet, so an earlier copy on the table stays there
      expect(getHeldPlayedCardId(handle.state, 1)).toBeNull();
      expect(getHeldPlayedCardId(handle.state, 2)).toBe(CARD_IMPROVISATION);

      // Epoch 2: first prompt (choose card to discard)
      const firstPending: ClientPendingInfo = {
        kind: "choice",
        label: "Discard a card",
        options: ["Discard March", "Discard Rage"],
      };
      dom.render(renderScene(2, firstPending, [choice0, choice1, UNDO]));
      expect(handle.state.type).toBe("effect-choice");
      expect(dom.container.textContent).toContain("Discard March");
      expect(dom.container.textContent).toContain("Discard Rage");

      // Answer first prompt -> SELECT_CHOICE transitions to completing with snapshotEpoch = 2
      dom.clickText("button", "Discard March");
      expect(sent.at(-1)).toEqual({ action: choice0, epoch: 2 });
      expect(handle.state.type).toBe("completing");
      // Played by now, though its answer is still on the way
      expect(getHeldPlayedCardId(handle.state, 2)).toBe(CARD_IMPROVISATION);
      if (handle.state.type === "completing") {
        expect(handle.state.snapshotEpoch).toBe(2);
      }

      // Same epoch 2 must stay in completing (must NOT prematurely close) AND keep the card visible without active choices
      dom.render(renderScene(2, firstPending, [choice0, choice1, UNDO]));
      expect(handle.state.type).toBe("completing");
      expect(dom.query(".card-stage__face") !== null).toBe(true);
      expect(dom.queryAll("button.choice-plates__plate")).toHaveLength(0);

      // Epoch 3: second prompt (choose Move 3 / Attack 3) opens on the same held card
      const secondPending: ClientPendingInfo = {
        kind: "choice",
        label: "Choose an option",
        options: ["Move 3", "Attack 3"],
      };
      dom.render(renderScene(3, secondPending, [choice0, choice1, UNDO]));
      expect(handle.state.type).toBe("effect-choice");
      expect(dom.container.textContent).toContain("Move 3");
      expect(dom.container.textContent).toContain("Attack 3");

      // Global keyboard Undo (e.g. Ctrl+Z) restores the first prompt without going through handleUndo:
      // displayed labels must synchronize with the authoritative pending state.
      dom.render(renderScene(4, firstPending, [choice0, choice1, UNDO]));
      expect(handle.state.type).toBe("effect-choice");
      expect(dom.container.textContent).toContain("Discard March");
      expect(dom.container.textContent).not.toContain("Move 3");

      // Answer again and finish at epoch 5 with no pending -> returns to idle
      dom.clickText("button", "Discard Rage");
      expect(sent.at(-1)).toEqual({ action: choice1, epoch: 4 });
      expect(handle.state.type).toBe("completing");

      dom.render(renderScene(5, null, []));
      expect(handle.state.type).toBe("idle");
      expect(dom.query('[role="dialog"]') === null).toBe(true);
    } finally {
      dom.unmount();
    }
  });

  it("auto-pays only for a single actual payment without Undo, preserves Undo and multi-die choices, and resets the unanswered-play timeout", () => {
    const playPowered: LegalAction = { PlayCardPowered: { hand_index: 0, card_id: CARD_IMPROVISATION, mana_color: "red" } };
    const pay0: LegalAction = { ResolveChoice: { choice_index: 0 } };
    const pay1: LegalAction = { ResolveChoice: { choice_index: 1 } };

    // Capture timers deterministically so timeout tests run synchronously
    const scheduled = new Map<number, { fn: () => void; ms: number; cleared: boolean }>();
    let nextTimerId = 1;
    const origSetTimeout = globalThis.setTimeout;
    const origClearTimeout = globalThis.clearTimeout;
    globalThis.setTimeout = ((fn: () => void, ms?: number) => {
      const id = nextTimerId++;
      scheduled.set(id, { fn, ms: ms ?? 0, cleared: false });
      return id as unknown as ReturnType<typeof setTimeout>;
    }) as typeof setTimeout;
    globalThis.clearTimeout = ((id: ReturnType<typeof setTimeout>) => {
      const entry = scheduled.get(Number(id));
      if (entry) entry.cleared = true;
    }) as typeof clearTimeout;

    const handle: HarnessHandle = { state: { type: "idle" }, dispatch: () => {} };
    let allowSend = true;
    const sent: Array<{ action: LegalAction; epoch?: number }> = [];
    const sendAction = mock((action: LegalAction, epoch?: number) => {
      if (!allowSend) return false;
      sent.push({ action, epoch });
      return true;
    });

    const renderScene = (epoch: number, pending: ClientPendingInfo | null, legalActions: LegalAction[]) => (
      <OverlayProvider>
        <GameContext.Provider
          value={createMockGameContext(
            createMinimalState({
              players: [createMinimalPlayer({ hand: [CARD_IMPROVISATION], pending })],
            }),
            legalActions,
            sendAction,
            { epoch },
          )}
        >
          <CardInteractionProvider>
            <Probe handle={handle} />
            <UnifiedCardMenu />
          </CardInteractionProvider>
        </GameContext.Provider>
      </OverlayProvider>
    );

    const dom = mountInDom(renderScene(1, null, [playPowered]));
    try {
      // 1. Single payment option with NO Undo -> auto-sends payment, dispatches SELECT_CHOICE, and resets the 5s timer
      openImprovisation(handle, 1, [playPowered]);
      act(() => dom.query('button[aria-label*="powered effect"]')?.click());
      expect(handle.state.type).toBe("completing");
      const firstTimerId = nextTimerId - 1;
      expect(scheduled.get(firstTimerId)?.ms).toBe(5000);

      dom.render(
        renderScene(2, { kind: "choice", label: "Choose mana", options: ["Spend Red Die"] }, [pay0]),
      );
      expect(sent).toEqual([
        { action: playPowered, epoch: 1 },
        { action: pay0, epoch: 2 },
      ]);
      expect(handle.state.type).toBe("completing");
      if (handle.state.type === "completing") {
        expect(handle.state.snapshotEpoch).toBe(2);
      }
      // First timer was cleared when completingEpoch advanced from 1 -> 2, and a fresh 5s timer was started
      expect(scheduled.get(firstTimerId)?.cleared).toBe(true);
      const secondTimerId = nextTimerId - 1;
      expect(secondTimerId).toBeGreaterThan(firstTimerId);
      expect(scheduled.get(secondTimerId)?.ms).toBe(5000);

      // Firing the unanswered-play timeout releases the held card to idle
      act(() => scheduled.get(secondTimerId)?.fn());
      expect(handle.state.type).toBe("idle");

      // 2. Single payment option WITH Undo -> must NOT auto-submit so player can still back out
      sent.length = 0;
      dom.render(renderScene(10, null, [playPowered]));
      openImprovisation(handle, 10, [playPowered]);
      act(() => dom.query('button[aria-label*="powered effect"]')?.click());
      dom.render(
        renderScene(11, { kind: "choice", label: "Choose mana", options: ["Spend Red Die"] }, [pay0, UNDO]),
      );
      expect(sent).toEqual([{ action: playPowered, epoch: 10 }]);
      expect(handle.state.type).toBe("effect-choice");
      expect(dom.container.textContent).toContain("Red die");
      expect(dom.container.textContent).toContain("Undo");

      // Failed sendAction returns false -> choice stays open instead of entering completing
      allowSend = false;
      dom.clickText("button", "Red die");
      expect(handle.state.type).toBe("effect-choice");
      // So does an Undo that could not be sent
      dom.clickText("button", "Undo");
      expect(handle.state.type).toBe("effect-choice");
      allowSend = true;

      // Finish this choice
      dom.clickText("button", "Red die");
      expect(sent.at(-1)).toEqual({ action: pay0, epoch: 11 });
      dom.render(renderScene(12, null, []));
      expect(handle.state.type).toBe("idle");

      // 3. Shared red die + Mana Steal reserved red die with identical labels -> keep both and never auto-pay
      sent.length = 0;
      dom.render(renderScene(20, null, [playPowered]));
      openImprovisation(handle, 20, [playPowered]);
      act(() => dom.query('button[aria-label*="powered effect"]')?.click());
      dom.render(
        renderScene(
          21,
          { kind: "choice", label: "Choose mana", options: ["Spend Red Die", "Spend Red Die"] },
          [pay0, pay1],
        ),
      );
      expect(sent).toEqual([{ action: playPowered, epoch: 20 }]);
      expect(handle.state.type).toBe("effect-choice");
      const plates = dom.queryAll("button.choice-plates__plate");
      expect(plates).toHaveLength(2);
      act(() => plates[1]?.click());
      expect(sent.at(-1)).toEqual({ action: pay1, epoch: 21 });
    } finally {
      dom.unmount();
      globalThis.setTimeout = origSetTimeout;
      globalThis.clearTimeout = origClearTimeout;
    }
  });

  it("reuses a warmed PixiJS card sheet via canvas for sideways previews instead of double-fetching via CSS", async () => {
    resetAtlasCache();
    const SHEET_FILE = "atlas/cards/basic_actions.jpg";
    const SHEET_URL = `/assets/${SHEET_FILE}`;
    const fetchSpy = spyOn(globalThis, "fetch").mockImplementation(
      Object.assign(
        async () =>
          new Response(
            JSON.stringify({
              sheets: {
                basic_actions: {
                  file: SHEET_FILE,
                  width: 2000,
                  height: 1400,
                  cols: 2,
                  rows: 1,
                  cardWidth: 1000,
                  cardHeight: 1400,
                },
              },
              cards: {
                basic_actions: { [CARD_IMPROVISATION]: { row: 0, col: 1 } },
                advanced_actions: {},
                spells: {},
                artifacts: {},
                wound: {},
                tactics: {},
              },
              units: { elite: {}, regular: {} },
              icons: { crystals: {} },
            }),
            { status: 200 },
          ),
        { preconnect: () => {} },
      ) as unknown as typeof fetch,
    );

    const playSideways: LegalAction = {
      PlayCardSideways: {
        hand_index: 0,
        card_id: CARD_IMPROVISATION,
        sideways_as: PLAY_SIDEWAYS_AS_MOVE,
      },
    };
    const handle: HarnessHandle = { state: { type: "idle" }, dispatch: () => {} };
    const renderScene = () => (
      <OverlayProvider>
        <GameContext.Provider
          value={createMockGameContext(
            createMinimalState({ players: [createMinimalPlayer({ hand: [CARD_IMPROVISATION] })] }),
            [playSideways],
            mock(() => true),
            { epoch: 1 },
          )}
        >
          <CardInteractionProvider>
            <Probe handle={handle} />
            <UnifiedCardMenu />
          </CardInteractionProvider>
        </GameContext.Provider>
      </OverlayProvider>
    );

    const harness = createPixiDomHarness();
    const cacheHasSpy = spyOn(Assets.cache, "has");
    const cacheGetSpy = spyOn(Assets.cache, "get");
    const sheetCanvas = document.createElement("canvas");
    sheetCanvas.width = 2000;
    sheetCanvas.height = 1400;
    const source = new TextureSource({ width: 2000, height: 1400 });
    Object.defineProperty(source, "resource", {
      value: sheetCanvas,
      configurable: true,
      writable: true,
    });
    const warmedTex = new Texture({ source });
    const drawCalls: unknown[][] = [];
    const origGetContext = HTMLCanvasElement.prototype.getContext as (
      this: HTMLCanvasElement,
      contextId: string,
    ) => unknown;
    const ctxSpy = spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(
      function (this: HTMLCanvasElement, type: string) {
        if (type === "2d") {
          return {
            imageSmoothingEnabled: false,
            imageSmoothingQuality: "low",
            clearRect: () => {},
            drawImage: (...args: unknown[]) => drawCalls.push(args),
          } as unknown as CanvasRenderingContext2D;
        }
        return origGetContext.call(this, type);
      } as unknown as typeof HTMLCanvasElement.prototype.getContext,
    );

    try {
      await loadAtlas();
      cacheHasSpy.mockImplementation((key: string) => key === SHEET_URL);
      cacheGetSpy.mockImplementation(((key: string) =>
        key === SHEET_URL ? warmedTex : undefined
      ) as typeof Assets.cache.get);

      await act(async () => harness.root.render(renderScene()));
      openImprovisation(handle, 1, [playSideways]);

      const sidewaysCard = document.querySelector(".card-stage__sideways-card") as HTMLElement | null;
      expect(sidewaysCard).not.toBeNull();
      expect(sidewaysCard?.dataset["spriteSrc"]).toBe(SHEET_URL);
      const canvas = sidewaysCard?.querySelector("canvas.card-stage__canvas") as HTMLCanvasElement | null;
      expect(canvas).not.toBeNull();
      expect(sidewaysCard?.style.backgroundImage).toBe("");
      expect(drawCalls.length).toBe(1);
      // Fixture card is in col=1, row=0 of a 2000x1400 sheet (1000x1400 card with 1.5% inset:
      // insetX=15, insetY=21 -> sx=1015, sy=21, sw=970, sh=1358).
      const [src, sx, sy, sw, sh, dx, dy, dw, dh] = drawCalls[0]!;
      expect(src).toBe(sheetCanvas);
      expect(sx).toBe(1015);
      expect(sy).toBe(21);
      expect(sw).toBe(970);
      expect(sh).toBe(1358);
      expect(dx).toBe(0);
      expect(dy).toBe(0);
      expect(dw).toBe(canvas!.width);
      expect(dh).toBe(canvas!.height);
      expect(dw).toBeGreaterThan(0);
      expect(dh).toBeGreaterThan(0);
    } finally {
      ctxSpy.mockRestore();
      warmedTex.destroy(true);
      cacheGetSpy.mockRestore();
      cacheHasSpy.mockRestore();
      fetchSpy.mockRestore();
      resetAtlasCache();
      await harness.cleanup();
    }
  });
});
