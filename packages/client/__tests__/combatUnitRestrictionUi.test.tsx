import { describe, expect, it, spyOn } from "bun:test";
import { Assets, Texture } from "pixi.js";
import { act } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  CARD_MARCH,
  COMBAT_PHASE_ASSIGN_DAMAGE,
  COMBAT_PHASE_BLOCK,
  HERO_NOROWAS,
  HERO_TOVAK,
  UNIT_PEASANTS,
  UNIT_STATE_READY,
  UNIT_STATE_SPENT,
  UNIT_UTEM_GUARDSMEN,
} from "@mage-knight/shared";
import { CardInteractionProvider } from "../src/components/CardInteraction";
import { CombatOverlay } from "../src/components/Combat/CombatOverlay";
import { CombatPhaseTrack, getUnitRestrictionBadge } from "../src/components/Combat/CombatPhaseTrack";
import { ClientStateTab } from "../src/components/DebugPanel/ClientStateTab";
import { PlayerHand } from "../src/components/Hand/PlayerHand";
import { UnitRow } from "../src/components/Hand/UnitRow";
import { AnimationDispatcherProvider } from "../src/contexts/AnimationDispatcherContext";
import { GameContext } from "../src/contexts/GameContext";
import { GameIntroProvider } from "../src/contexts/GameIntroContext";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import { PixiAppProvider } from "../src/contexts/PixiAppContext";
import { decodeServerMessage, isCombatUnitRestrictionFields } from "../src/rust/decodeServerMessage";
import {
  SERVER_MSG_STATE_UPDATE,
  SITE_TYPE_MAZE,
  type ClientCombatState,
  type ClientPlayerUnit,
  type LegalAction,
} from "../src/rust/types";
import { disposeAllTextures } from "../src/utils/pixiTextureLoader";
import {
  createCombatState,
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
} from "./helpers/clientStateFixtures";
import { mountInDom } from "./helpers/domTestHarness";
import {
  createMockPixiApp,
  createPixiDomHarness,
  PixiTestBinder,
  stubAtlasFetch,
} from "./helpers/pixiDomHarness";

function createTestTexture(): Texture {
  const canvas = document.createElement("canvas");
  canvas.width = 400;
  canvas.height = 600;
  return Texture.from(canvas);
}

const UNIT_0: ClientPlayerUnit = {
  instanceId: "unit_0",
  unitId: UNIT_PEASANTS,
  level: 1,
  state: UNIT_STATE_READY,
  wounded: false,
  woundCount: 0,
};

const UNIT_1: ClientPlayerUnit = {
  instanceId: "unit_1",
  unitId: UNIT_UTEM_GUARDSMEN,
  level: 1,
  state: UNIT_STATE_READY,
  wounded: false,
  woundCount: 0,
};

describe("combat unit restriction wire validation, banner, UnitRow, PlayerHand, and DebugPanel", () => {
  describe("decodeServerMessage unit restriction fields", () => {
    it("accepts omitted and valid fields and rejects malformed types", () => {
      expect(isCombatUnitRestrictionFields({})).toBe(true);
      expect(
        isCombatUnitRestrictionFields({
          unitsAllowed: false,
          allowedUnitInstanceId: "unit_0",
          disallowedUnitInstanceIds: ["unit_1"],
        }),
      ).toBe(true);
      expect(isCombatUnitRestrictionFields({ unitsAllowed: "no" })).toBe(false);
      expect(isCombatUnitRestrictionFields({ allowedUnitInstanceId: 42 })).toBe(false);
      expect(isCombatUnitRestrictionFields({ disallowedUnitInstanceIds: [123] })).toBe(false);
      expect(isCombatUnitRestrictionFields({ disallowedUnitInstanceIds: "unit_1" })).toBe(false);

      const validState = createMinimalState({
        combat: createCombatState({
          unitsAllowed: false,
          disallowedUnitInstanceIds: ["unit_0"],
        }),
      });
      expect(
        decodeServerMessage(
          JSON.stringify({
            type: SERVER_MSG_STATE_UPDATE,
            state: validState,
            events: [],
            legal_actions: [],
            epoch: 1,
          }),
        ),
      ).not.toBeNull();

      const invalidState = {
        ...validState,
        combat: { ...validState.combat, disallowedUnitInstanceIds: [99] },
      };
      expect(
        decodeServerMessage(
          JSON.stringify({
            type: SERVER_MSG_STATE_UPDATE,
            state: invalidState,
            events: [],
            legal_actions: [],
            epoch: 2,
          }),
        ),
      ).toBeNull();
    });
  });

  describe("CombatPhaseTrack unit restriction badge and AssignDamage copy", () => {
    it("renders the right label, tooltip, and AssignDamage text for each mode", () => {
      expect(getUnitRestrictionBadge(true, false, false)).toBeNull();
      expect(getUnitRestrictionBadge(false, false, false)).toEqual({
        label: "No units allowed",
        title: "Units cannot be used in this combat.",
      });
      expect(getUnitRestrictionBadge(false, false, true)).toEqual({
        label: "Bonds unit only",
        title:
          "Units cannot be used in this combat, except your unit bound to Bonds of Loyalty.",
      });
      expect(getUnitRestrictionBadge(true, true, false, "Peasants")).toEqual({
        label: "1 unit only",
        title: "Only Peasants may participate in this combat.",
      });

      const noUnitsHtml = renderToStaticMarkup(
        <CombatPhaseTrack phase={COMBAT_PHASE_ASSIGN_DAMAGE} unitsAllowed={false} />,
      );
      expect(noUnitsHtml).toContain('data-testid="combat-unit-restriction-badge"');
      expect(noUnitsHtml).toContain("No units allowed");
      expect(noUnitsHtml).toContain("lands on your hero (units cannot be used).");

      const bondsHtml = renderToStaticMarkup(
        <CombatPhaseTrack phase={COMBAT_PHASE_ASSIGN_DAMAGE} unitsAllowed={false} hasExemptUnit />,
      );
      expect(bondsHtml).toContain("Bonds unit only");
      expect(bondsHtml).toContain("lands on you or your units.");

      const mazeHtml = renderToStaticMarkup(
        <CombatPhaseTrack
          phase={COMBAT_PHASE_BLOCK}
          unitsAllowed
          hasSingleUnitLimit
          allowedUnitName="Peasants"
        />,
      );
      expect(mazeHtml).toContain("1 unit only");
      expect(mazeHtml).toContain("Only Peasants may participate in this combat.");

      const wonHtml = renderToStaticMarkup(
        <CombatPhaseTrack phase={COMBAT_PHASE_BLOCK} isWon unitsAllowed={false} />,
      );
      expect(wonHtml).not.toContain('data-testid="combat-unit-restriction-badge"');

      // Default (legacy undefined) renders no badge.
      const legacyHtml = renderToStaticMarkup(<CombatPhaseTrack phase={COMBAT_PHASE_BLOCK} />);
      expect(legacyHtml).not.toContain('data-testid="combat-unit-restriction-badge"');
    });
  });

  describe("UnitRow disallowed rendering and header stack", () => {
    it("dims disallowed units with ribbon/title/aria while keeping exempt units normal", () => {
      const woundedSpentBonds: ClientPlayerUnit = {
        ...UNIT_1,
        state: UNIT_STATE_SPENT,
        wounded: true,
        woundCount: 2,
      };
      const html = renderToStaticMarkup(
        <UnitRow
          units={[UNIT_0, woundedSpentBonds]}
          commandTokens={2}
          bondsOfLoyaltyUnitInstanceId={UNIT_1.instanceId}
          viewMode="ready"
          activations={new Map()}
          disallowedUnitIds={new Set([UNIT_0.instanceId, UNIT_1.instanceId])}
          disallowedReason="Units cannot be used in this combat."
          openUnitId={null}
          onOpenChange={() => {}}
          inCombat
        />,
      );

      expect(html).toContain('data-disallowed="true"');
      expect(html).toContain('title="Units cannot be used in this combat."');
      expect(html).toContain("unit-row__condition--restricted");
      expect(html).toContain("unit-row__unit--out");
      expect(html).toContain("unit-row__header-stack");
      expect(html).toContain("Not allowed");
      expect(html).toContain("2 Wounds, spent · Not allowed");
      expect(html).toContain('aria-label="Peasants, Units cannot be used in this combat."');
      expect(html).toContain("Bonds of Loyalty");
      expect(html).not.toContain("disabled=");

      // Exempt unit is not dimmed or marked disallowed.
      const partialHtml = renderToStaticMarkup(
        <UnitRow
          units={[UNIT_0, UNIT_1]}
          commandTokens={2}
          bondsOfLoyaltyUnitInstanceId={UNIT_1.instanceId}
          viewMode="ready"
          activations={new Map()}
          disallowedUnitIds={new Set([UNIT_0.instanceId])}
          disallowedReason="Units cannot be used in this combat."
          openUnitId={null}
          onOpenChange={() => {}}
          inCombat
        />,
      );
      expect(partialHtml.match(/data-disallowed="true"/g)?.length).toBe(1);
    });

    it("ignores clicks on disallowed units and opens allowed actionable units", () => {
      const opened: (string | null)[] = [];
      const activateAction: LegalAction = {
        ActivateUnit: { unit_instance_id: UNIT_1.instanceId, ability_index: 0 },
      };
      const dom = mountInDom(
        <UnitRow
          units={[UNIT_0, UNIT_1]}
          commandTokens={2}
          bondsOfLoyaltyUnitInstanceId={UNIT_1.instanceId}
          viewMode="ready"
          activations={
            new Map([[UNIT_1.instanceId, [{ abilityIndex: 0, action: activateAction }]]])
          }
          disallowedUnitIds={new Set([UNIT_0.instanceId])}
          disallowedReason="Units cannot be used in this combat."
          openUnitId={null}
          onOpenChange={(id) => opened.push(id)}
          inCombat
        />,
      );
      try {
        const buttons = Array.from(
          dom.container.querySelectorAll<HTMLButtonElement>("button[data-unit-instance-id]"),
        );
        const disallowedBtn = buttons.find((b) => b.dataset["unitInstanceId"] === UNIT_0.instanceId);
        const allowedBtn = buttons.find((b) => b.dataset["unitInstanceId"] === UNIT_1.instanceId);
        expect(disallowedBtn).toBeDefined();
        expect(allowedBtn).toBeDefined();
        act(() => {
          disallowedBtn!.click();
        });
        expect(opened).toEqual([]);
        act(() => {
          allowedBtn!.click();
        });
        expect(opened).toEqual([UNIT_1.instanceId]);
      } finally {
        dom.unmount();
      }
    });
  });

  describe("CombatOverlay unit restriction derivation", () => {
    function renderOverlayBadge(
      state: ReturnType<typeof createMinimalState>,
      combat: ClientCombatState,
      myPlayerId = "player_0",
    ) {
      const dom = mountInDom(
        <OverlayProvider>
          <PixiAppProvider>
            <GameContext.Provider
              value={createMockGameContext(state, [], () => {}, { myPlayerId })}
            >
              <CombatOverlay combat={combat} />
            </GameContext.Provider>
          </PixiAppProvider>
        </OverlayProvider>,
      );
      try {
        const badge = dom.container.querySelector<HTMLElement>(
          '[data-testid="combat-unit-restriction-badge"]',
        );
        return {
          text: badge?.textContent ?? null,
          title: badge?.getAttribute("title") ?? null,
        };
      } finally {
        dom.unmount();
      }
    }

    it("derives No units allowed, Bonds unit only, 1 unit only (with name), spectator view, and legacy omission", () => {
      // (a) Dungeon with non-Bonds unit -> "No units allowed".
      const dungeonCombat = createCombatState({
        unitsAllowed: false,
        disallowedUnitInstanceIds: [UNIT_0.instanceId],
      });
      const dungeonState = createMinimalState({
        combat: dungeonCombat,
        players: [createMinimalPlayer({ id: "player_0", units: [UNIT_0] })],
      });
      expect(renderOverlayBadge(dungeonState, dungeonCombat)).toEqual({
        text: "No units allowed",
        title: "Units cannot be used in this combat.",
      });

      // (b) Dungeon with ONLY a Bonds unit (disallowedUnitInstanceIds omitted) -> "Bonds unit only".
      const bondsOnlyCombat = createCombatState({
        unitsAllowed: false,
      });
      const bondsOnlyState = createMinimalState({
        combat: bondsOnlyCombat,
        players: [
          createMinimalPlayer({
            id: "player_0",
            units: [UNIT_0],
            bondsOfLoyaltyUnitInstanceId: UNIT_0.instanceId,
          }),
        ],
      });
      expect(renderOverlayBadge(bondsOnlyState, bondsOnlyCombat)).toEqual({
        text: "Bonds unit only",
        title: "Units cannot be used in this combat, except your unit bound to Bonds of Loyalty.",
      });

      // (c) Maze with 1 chosen unit, viewed by spectator (player_1 != currentPlayerId player_0).
      const mazeCombat = createCombatState({
        unitsAllowed: true,
        allowedUnitInstanceId: UNIT_0.instanceId,
        disallowedUnitInstanceIds: [UNIT_1.instanceId],
      });
      const mazeState = createMinimalState({
        currentPlayerId: "player_0",
        viewerPlayerId: "player_1",
        combat: mazeCombat,
        players: [
          createMinimalPlayer({ id: "player_0", units: [UNIT_0, UNIT_1] }),
          createMinimalPlayer({ id: "player_1", units: [] }),
        ],
      });
      expect(renderOverlayBadge(mazeState, mazeCombat, "player_1")).toEqual({
        text: "1 unit only",
        title: "Only Peasants may participate in this combat.",
      });

      // (d) Legacy combat omitting unitsAllowed -> no badge.
      const legacyCombat: Partial<ClientCombatState> = { ...createCombatState() };
      delete legacyCombat.unitsAllowed;
      const legacyState = createMinimalState({
        combat: legacyCombat as ClientCombatState,
        players: [createMinimalPlayer({ id: "player_0", units: [UNIT_0] })],
      });
      expect(renderOverlayBadge(legacyState, legacyCombat as ClientCombatState)).toEqual({
        text: null,
        title: null,
      });
    });
  });

  describe("PlayerHand Units tab badge, spectator isolation, and pre-combat mazeEntry", () => {
    async function mountHand(
      state: ReturnType<typeof createMinimalState>,
      options: {
        spectatedPlayer?: ReturnType<typeof createMinimalPlayer> | null;
        myPlayerId?: string;
      } = {},
    ) {
      const harness = createPixiDomHarness();
      const fetchSpy = stubAtlasFetch();
      const assetsSpy = spyOn(Assets, "load").mockImplementation(async () => createTestTexture());
      const { app, overlayLayer } = createMockPixiApp();

      const cleanup = async () => {
        disposeAllTextures();
        assetsSpy.mockRestore();
        fetchSpy.mockRestore();
        app.destroy(true);
        await harness.cleanup();
      };

      await act(async () => {
        harness.root.render(
          <GameContext.Provider
            value={createMockGameContext(state, [], () => {}, {
              myPlayerId: options.myPlayerId ?? "player_0",
            })}
          >
            <AnimationDispatcherProvider>
              <GameIntroProvider initialComplete>
                <OverlayProvider>
                  <PixiAppProvider>
                    <PixiTestBinder app={app} overlayLayer={overlayLayer}>
                      <CardInteractionProvider>
                        <PlayerHand spectatedPlayer={options.spectatedPlayer ?? null} />
                      </CardInteractionProvider>
                    </PixiTestBinder>
                  </PixiAppProvider>
                </OverlayProvider>
              </GameIntroProvider>
            </AnimationDispatcherProvider>
          </GameContext.Provider>,
        );
        await Promise.resolve();
      });

      return { harness, cleanup };
    }

    it("shows restricted badge when all owned units are disallowed, and hides it at 0 units or with an exempt unit", async () => {
      const restrictedState = createMinimalState({
        combat: createCombatState({
          unitsAllowed: false,
          disallowedUnitInstanceIds: [UNIT_0.instanceId],
        }),
        players: [
          createMinimalPlayer({ id: "player_0", hero: HERO_TOVAK, hand: [CARD_MARCH], units: [UNIT_0] }),
          createMinimalPlayer({ id: "player_1", hero: HERO_NOROWAS, hand: [CARD_MARCH], units: [UNIT_1] }),
        ],
      });

      // Active fighter sees restricted badge.
      const active = await mountHand(restrictedState);
      try {
        const badge = active.harness.host.querySelector('[data-testid="units-tab-restricted-badge"]');
        expect(badge?.textContent).toBe("No units");
        const tab = active.harness.host.querySelector<HTMLButtonElement>(
          '[data-testid="hero-mat-units-tab"]',
        );
        expect(tab?.title).toContain("Units cannot be used in this combat.");
      } finally {
        await active.cleanup();
      }

      // 0-unit player does NOT get the badge.
      const emptyUnitsState = createMinimalState({
        combat: createCombatState({ unitsAllowed: false }),
        players: [createMinimalPlayer({ id: "player_0", units: [] })],
      });
      const empty = await mountHand(emptyUnitsState);
      try {
        expect(empty.harness.host.querySelector('[data-testid="units-tab-restricted-badge"]')).toBeNull();
      } finally {
        await empty.cleanup();
      }

      // Player with 1 disallowed + 1 exempt Bonds unit does NOT get "No units".
      const partialState = createMinimalState({
        combat: createCombatState({
          unitsAllowed: false,
          disallowedUnitInstanceIds: [UNIT_0.instanceId],
        }),
        players: [
          createMinimalPlayer({
            id: "player_0",
            units: [UNIT_0, UNIT_1],
            bondsOfLoyaltyUnitInstanceId: UNIT_1.instanceId,
          }),
        ],
      });
      const partial = await mountHand(partialState);
      try {
        expect(partial.harness.host.querySelector('[data-testid="units-tab-restricted-badge"]')).toBeNull();
      } finally {
        await partial.cleanup();
      }

      // Spectator watching fighter sees the badge; viewing own hand (player_1) does not.
      const spectated = await mountHand(
        { ...restrictedState, viewerPlayerId: "player_1" },
        { spectatedPlayer: restrictedState.players[0]!, myPlayerId: "player_1" },
      );
      try {
        expect(
          spectated.harness.host.querySelector('[data-testid="units-tab-restricted-badge"]')?.textContent,
        ).toBe("No units");
        const tab = spectated.harness.host.querySelector<HTMLButtonElement>(
          '[data-testid="hero-mat-units-tab"]',
        );
        expect(tab?.title).toContain("Spectating units:");
        expect(tab?.title).toContain("Units cannot be used in this combat.");
      } finally {
        await spectated.cleanup();
      }

      const ownHandWhileWaiting = await mountHand(
        { ...restrictedState, viewerPlayerId: "player_1" },
        { myPlayerId: "player_1" },
      );
      try {
        expect(
          ownHandWhileWaiting.harness.host.querySelector('[data-testid="units-tab-restricted-badge"]'),
        ).toBeNull();
      } finally {
        await ownHandWhileWaiting.cleanup();
      }

      // Pre-combat Maze/Labyrinth entry marks non-chosen units disallowed.
      const mazeEntryState = createMinimalState({
        combat: null,
        players: [
          createMinimalPlayer({
            id: "player_0",
            units: [UNIT_0, UNIT_1],
            mazeEntry: {
              hexCoord: { q: 1, r: 0 },
              siteType: SITE_TYPE_MAZE,
              chosenUnitInstanceId: UNIT_0.instanceId,
              baselineMovePoints: 2,
            },
          }),
        ],
      });
      const maze = await mountHand(mazeEntryState);
      try {
        const tab = maze.harness.host.querySelector<HTMLButtonElement>(
          '[data-testid="hero-mat-units-tab"]',
        );
        await act(async () => tab?.click());
        const buttons = Array.from(
          maze.harness.host.querySelectorAll<HTMLButtonElement>("button[data-unit-instance-id]"),
        );
        const chosenMazeBtn = buttons.find((b) => b.dataset["unitInstanceId"] === UNIT_0.instanceId);
        expect(chosenMazeBtn).toBeDefined();
        expect(chosenMazeBtn!.dataset["disallowed"]).toBeUndefined();
        const blockedMazeBtn = buttons.find((b) => b.dataset["unitInstanceId"] === UNIT_1.instanceId);
        expect(blockedMazeBtn?.dataset["disallowed"]).toBe("true");
        expect(blockedMazeBtn?.getAttribute("aria-label")).toContain(
          "Only your chosen unit can be used in this Maze/Labyrinth.",
        );
      } finally {
        await maze.cleanup();
      }

      // Maze 1-chosen-unit combat sets per-unit reason and omits "No units" tab badge.
      const mazeCombatState = createMinimalState({
        combat: createCombatState({
          unitsAllowed: true,
          allowedUnitInstanceId: UNIT_0.instanceId,
          disallowedUnitInstanceIds: [UNIT_1.instanceId],
        }),
        players: [createMinimalPlayer({ id: "player_0", units: [UNIT_0, UNIT_1] })],
      });
      const mazeCombat = await mountHand(mazeCombatState);
      try {
        expect(
          mazeCombat.harness.host.querySelector('[data-testid="units-tab-restricted-badge"]'),
        ).toBeNull();
        const tab = mazeCombat.harness.host.querySelector<HTMLButtonElement>(
          '[data-testid="hero-mat-units-tab"]',
        );
        await act(async () => tab?.click());
        const blocked = Array.from(
          mazeCombat.harness.host.querySelectorAll<HTMLButtonElement>("button[data-unit-instance-id]"),
        ).find((b) => b.dataset["unitInstanceId"] === UNIT_1.instanceId);
        expect(blocked?.dataset["disallowed"]).toBe("true");
        expect(blocked?.title).toBe("Only your chosen unit can be used in this combat.");
        expect(blocked?.getAttribute("aria-label")).toContain(
          "Only your chosen unit can be used in this combat.",
        );
      } finally {
        await mazeCombat.cleanup();
      }

      // Pre-combat Maze/Labyrinth entry with NO chosen unit uses Maze wording in tab badge aria-label.
      const mazeNoUnitState = createMinimalState({
        combat: null,
        players: [
          createMinimalPlayer({
            id: "player_0",
            units: [UNIT_0],
            mazeEntry: {
              hexCoord: { q: 1, r: 0 },
              siteType: SITE_TYPE_MAZE,
              chosenUnitInstanceId: null,
              baselineMovePoints: 2,
            },
          }),
        ],
      });
      const mazeNone = await mountHand(mazeNoUnitState);
      try {
        const badge = mazeNone.harness.host.querySelector<HTMLElement>(
          '[data-testid="units-tab-restricted-badge"]',
        );
        expect(badge?.textContent).toBe("No units");
        expect(badge?.getAttribute("aria-label")).toBe(
          "Units cannot be used in this Maze/Labyrinth.",
        );
        const tab = mazeNone.harness.host.querySelector<HTMLButtonElement>(
          '[data-testid="hero-mat-units-tab"]',
        );
        expect(tab?.title).toContain("Units cannot be used in this Maze/Labyrinth.");
      } finally {
        await mazeNone.cleanup();
      }
    });
  });

  describe("ClientStateTab combat summary", () => {
    it("includes no units / 1 unit only labels appropriately and ignores legacy undefined", () => {
      const renderSummary = (combat: ClientCombatState) => {
        const state = createMinimalState({ combat });
        return renderToStaticMarkup(
          <GameContext.Provider value={createMockGameContext(state, [])}>
            <ClientStateTab />
          </GameContext.Provider>,
        );
      };

      expect(renderSummary(createCombatState({ unitsAllowed: false }))).toContain(", no units");
      expect(
        renderSummary(
          createCombatState({ unitsAllowed: true, allowedUnitInstanceId: UNIT_0.instanceId }),
        ),
      ).toContain(", 1 unit only");
      const normal = renderSummary(createCombatState({ unitsAllowed: true }));
      expect(normal).not.toContain(", no units");
      expect(normal).not.toContain(", 1 unit only");

      const legacyCombat: Partial<ClientCombatState> = { ...createCombatState() };
      delete legacyCombat.unitsAllowed;
      const legacy = renderSummary(legacyCombat as ClientCombatState);
      expect(legacy).not.toContain(", no units");
    });
  });
});
