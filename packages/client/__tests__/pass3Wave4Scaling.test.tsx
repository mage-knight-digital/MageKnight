import { describe, expect, it, mock } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { act } from "react";
import {
  HERO_ARYTHEA,
  HERO_KRANG,
  UNIT_PEASANTS,
  UNIT_STATE_READY,
  type UnitId,
} from "@mage-knight/shared";
import { ActivityFeed, computeChronicleMaxHeight } from "../src/components/ActivityFeed/ActivityFeed";
import { EnemyDetailPanel } from "../src/components/Combat/EnemyDetailPanel";
import { DebugPanel } from "../src/components/DebugPanel/DebugPanel";
import { UnitAbilityMenu } from "../src/components/Hand/UnitAbilityMenu";
import { computeUnitRaiseScale, UnitRow } from "../src/components/Hand/UnitRow";
import { OfferView } from "../src/components/OfferView/OfferView";
import { HotkeyHelp } from "../src/components/RoundBoard/HotkeyHelp";
import {
  computeSiteActionListPosition,
  SiteActionList,
} from "../src/components/SiteActionList/SiteActionList";
import { GameContext } from "../src/contexts/GameContext";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import { extractSiteActions } from "../src/rust/legalActionUtils";
import type { ClientPlayerUnit, LegalAction } from "../src/rust/types";
import {
  createCombatEnemy,
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
} from "./helpers/clientStateFixtures";
import { mountInDom } from "./helpers/domTestHarness";

const EMPTY_SITE_INFO = extractSiteActions([]);

describe("Pass 3 Wave 4: 6-Viewport Scaling, Dynamic Resize, Clamping & Escape Isolation", () => {
  describe("S3-P0-02 & S3-P2-03: UnitRow hover raise clamp & missing-sprite fallback", () => {
    it("clamps --raise-by so hovered unit cards stay at least 6px below combat enemy controls", () => {
      // Unconstrained outside combat -> full 1.75x scale
      expect(
        computeUnitRaiseScale({
          viewportHeight: 900,
          cardHeight: 216,
          isFocus: false,
          ceilingY: null,
        }),
      ).toBe(1.75);

      // Combat at 1440x900 with enemyControlsBottom=523 -> max height = 900 - 10 - 529 = 361px -> 1.671x (0px overlap)
      const scale1440 = computeUnitRaiseScale({
        viewportHeight: 900,
        cardHeight: 216,
        isFocus: false,
        ceilingY: 523,
      });
      expect(900 - 10 - 216 * scale1440).toBeGreaterThanOrEqual(523 + 5.5);
      expect(scale1440).toBeLessThan(1.75);

      // Compact combat at 960x640 with enemyControlsBottom=393 -> cardHeight=154
      const scale960 = computeUnitRaiseScale({
        viewportHeight: 640,
        cardHeight: 154,
        isFocus: false,
        ceilingY: 393,
      });
      expect(640 - 10 - 154 * scale960).toBeGreaterThanOrEqual(393 + 5.5);

      // Focus view never scales further
      expect(
        computeUnitRaiseScale({
          viewportHeight: 900,
          cardHeight: 300,
          isFocus: true,
          ceilingY: 500,
        }),
      ).toBe(1);
    });

    it("renders a styled war-table parchment fallback with formatted name when unit sprite data is missing", () => {
      const unmappedUnit: ClientPlayerUnit = {
        instanceId: "u_missing",
        unitId: "herbalists" as UnitId,
        level: 1,
        state: UNIT_STATE_READY,
        wounded: false,
        woundCount: 0,
      };
      const dom = mountInDom(
        <OverlayProvider>
          <UnitRow
            units={[unmappedUnit]}
            commandTokens={1}
            viewMode="ready"
            activations={new Map()}
            openUnitId={null}
            onOpenChange={() => {}}
          />
        </OverlayProvider>,
      );
      try {
        const fallback = dom.query('[data-testid="unit-fallback-u_missing"]');
        expect(fallback).not.toBeNull();
        expect(fallback?.textContent).toContain("Herbalists");
        expect(fallback?.textContent).toContain("Level 1");
      } finally {
        dom.unmount();
      }
    });
  });

  describe("S3-P0-03: UnitAbilityMenu dynamic resize inline-style cleanup", () => {
    it("clears inline left/top/bottom/transform styles when transitioning from above to viewport placement", () => {
      const activateAction: LegalAction = {
        ActivateUnit: { unit_instance_id: "u_peasants", ability_index: 0 },
      };
      const state = createMinimalState({ players: [createMinimalPlayer()] });

      const renderMenu = (placement: "above" | "viewport") => (
        <OverlayProvider>
          <GameContext.Provider value={createMockGameContext(state, [activateAction])}>
            <button type="button" data-unit-instance-id="u_peasants">
              Peasants
            </button>
            <UnitAbilityMenu
              unitInstanceId="u_peasants"
              unitId={UNIT_PEASANTS}
              activations={[{ abilityIndex: 0, action: activateAction }]}
              placement={placement}
              onClose={() => {}}
            />
          </GameContext.Provider>
        </OverlayProvider>
      );

      const dom = mountInDom(renderMenu("above"));
      try {
        const menu = dom.happyWindow.document.body.querySelector(
          '.unit-ability-menu[data-unit-instance-id="u_peasants"]',
        ) as HTMLElement | null;
        expect(menu).not.toBeNull();
        // Simulate inline coordinates written while open at 1920x1080 in "above" placement
        menu!.style.left = "840px";
        menu!.style.top = "620px";
        menu!.style.bottom = "auto";
        menu!.style.transform = "none";

        // Resize switches placement to "viewport": stale inline styles MUST be cleared
        dom.render(renderMenu("viewport"));
        expect(menu!.style.left).toBe("");
        expect(menu!.style.top).toBe("");
        expect(menu!.style.bottom).toBe("");
        expect(menu!.style.transform).toBe("");
        expect(menu!.dataset["placement"]).toBe("viewport");
      } finally {
        dom.unmount();
      }
    });
  });

  describe("S3-P0-04: SiteActionList 4-edge clamping & >=12px typography", () => {
    it("flips to the hero's left when overflowing the right edge and clamps all 4 viewport bounds", () => {
      // Near right edge on 960x640 -> flips left and stays within [8, 960 - 240 - 8]
      const rightEdge = computeSiteActionListPosition({
        position: { x: 860, y: 320 },
        listSize: { width: 240, height: 140 },
        viewport: { width: 960, height: 640 },
      });
      expect(rightEdge.left).toBeGreaterThanOrEqual(8);
      expect(rightEdge.left + 240).toBeLessThanOrEqual(960 - 8);
      expect(rightEdge.left).toBeLessThan(860 - 240);

      // Near top-left corner -> clamps cleanly inside top & left margins
      const topLeft = computeSiteActionListPosition({
        position: { x: -20, y: 10 },
        listSize: { width: 240, height: 140 },
        viewport: { width: 960, height: 640 },
      });
      expect(topLeft.left).toBe(8);
      expect(topLeft.top).toBe(78); // 140/2 + 8

      // Near bottom-right on 1280x600
      const bottomRight = computeSiteActionListPosition({
        position: { x: 1260, y: 590 },
        listSize: { width: 260, height: 160 },
        viewport: { width: 1280, height: 600 },
      });
      expect(bottomRight.left + 260).toBeLessThanOrEqual(1280 - 8);
      expect(bottomRight.top + 80).toBeLessThanOrEqual(600 - 8);
    });

    it("applies clamped left & top inline styles on mount", () => {
      const dom = mountInDom(
        <OverlayProvider>
          <SiteActionList
            siteInfo={EMPTY_SITE_INFO}
            position={{ x: 1200, y: 20 }}
            onAction={() => {}}
            onClose={() => {}}
          />
        </OverlayProvider>,
      );
      try {
        const list = dom.query(".site-action-list") as HTMLElement | null;
        expect(list).not.toBeNull();
        expect(parseFloat(list!.style.top)).toBeGreaterThanOrEqual(8);
        expect(parseFloat(list!.style.left)).toBeGreaterThanOrEqual(8);
      } finally {
        dom.unmount();
      }
    });
  });

  describe("S3-P1-03: ActivityFeed Exploration & Combat top-HUD ceiling", () => {
    it("caps Chronicle height below ManaSourceOverlay outside combat and below enemy plates in combat", () => {
      // Exploration at 1280x600: TurnPlate toggle top=320, ManaSource bottom=59 -> max = 320 - (59 + 12) = 249
      expect(
        computeChronicleMaxHeight({
          toggleTopY: 320,
          sourceBottomY: 59,
          combatEnemyBottomY: null,
        }),
      ).toBe(249);

      // Tall TurnPlate with FreeMoves (toggle top=210, ManaSource bottom=84) -> max = 210 - 96 = 114
      expect(
        computeChronicleMaxHeight({
          toggleTopY: 210,
          sourceBottomY: 84,
          combatEnemyBottomY: null,
        }),
      ).toBe(114);

      // Combat uses the stricter lower ceiling between ManaSource and enemy controls
      expect(
        computeChronicleMaxHeight({
          toggleTopY: 540,
          sourceBottomY: 84,
          combatEnemyBottomY: 420,
        }),
      ).toBe(108);
    });
  });

  describe("S3-P1-04: Escape stacking & L hotkey isolation", () => {
    it("closes DebugPanel on Escape without toggling or leaking to underlying listeners", () => {
      const state = createMinimalState({
        players: [createMinimalPlayer({ id: "player_0", hero: HERO_KRANG })],
      });
      const underlyingEscape = mock(() => {});
      const dom = mountInDom(
        <OverlayProvider>
          <GameContext.Provider value={createMockGameContext(state, [])}>
            <DebugPanel devEnabled />
            <ActivityFeed />
          </GameContext.Provider>
        </OverlayProvider>,
      );
      dom.happyWindow.addEventListener("keydown", (e) => {
        const keyEvent = e as unknown as KeyboardEvent;
        if (keyEvent.key === "Escape" && !keyEvent.defaultPrevented) underlyingEscape();
      });

      try {
        const openDebugBtn = dom.query("button.debug-panel__toggle") as HTMLButtonElement | null;
        expect(openDebugBtn).not.toBeNull();
        act(() => openDebugBtn?.click());
        expect(dom.query('[data-testid="debug-panel"]')).not.toBeNull();

        // L hotkey MUST NOT toggle ActivityFeed while DebugPanel is open
        const chronicleToggle = dom.query("button.activity-feed__toggle") as HTMLButtonElement;
        expect(chronicleToggle.getAttribute("aria-expanded")).toBe("false");
        act(() => {
          dom.happyWindow.dispatchEvent(
            new dom.happyWindow.KeyboardEvent("keydown", { key: "l", bubbles: true, cancelable: true }),
          );
        });
        expect(chronicleToggle.getAttribute("aria-expanded")).toBe("false");

        // Escape closes DebugPanel cleanly and consumes the event
        act(() => {
          dom.happyWindow.dispatchEvent(
            new dom.happyWindow.KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }),
          );
        });
        expect(dom.query('[data-testid="debug-panel"]')).toBeNull();
        expect(underlyingEscape).toHaveBeenCalledTimes(0);
      } finally {
        dom.unmount();
      }
    });

    it("blocks L hotkey behind EnemyDetailPanel and HotkeyHelp and consumes Escape on close", () => {
      const state = createMinimalState({
        players: [createMinimalPlayer({ id: "player_0", hero: HERO_ARYTHEA })],
      });
      const onCloseEnemy = mock(() => {});
      const onCloseHelp = mock(() => {});

      const dom = mountInDom(
        <OverlayProvider>
          <GameContext.Provider value={createMockGameContext(state, [])}>
            <ActivityFeed />
            <EnemyDetailPanel enemy={createCombatEnemy()} onClose={onCloseEnemy} />
          </GameContext.Provider>
        </OverlayProvider>,
      );
      try {
        const toggle = dom.query("button.activity-feed__toggle") as HTMLButtonElement;
        act(() => {
          dom.happyWindow.dispatchEvent(
            new dom.happyWindow.KeyboardEvent("keydown", { key: "l", bubbles: true, cancelable: true }),
          );
        });
        expect(toggle.getAttribute("aria-expanded")).toBe("false");

        const escEvent = new dom.happyWindow.KeyboardEvent("keydown", {
          key: "Escape",
          bubbles: true,
          cancelable: true,
        });
        act(() => {
          dom.happyWindow.dispatchEvent(escEvent);
        });
        expect(onCloseEnemy).toHaveBeenCalledTimes(1);
        expect(escEvent.defaultPrevented).toBe(true);

        // Same isolation for HotkeyHelp
        dom.render(
          <OverlayProvider>
            <GameContext.Provider value={createMockGameContext(state, [])}>
              <ActivityFeed />
              <HotkeyHelp isOpen onClose={onCloseHelp} />
            </GameContext.Provider>
          </OverlayProvider>,
        );
        act(() => {
          dom.happyWindow.dispatchEvent(
            new dom.happyWindow.KeyboardEvent("keydown", { key: "l", bubbles: true, cancelable: true }),
          );
        });
        expect(toggle.getAttribute("aria-expanded")).toBe("false");
      } finally {
        dom.unmount();
      }
    });
  });

  describe("S3-P2-02: OfferView Q/W/E focus synchronization", () => {
    it("moves keyboard focus to the newly activated offer tab on W and E hotkeys", () => {
      const state = createMinimalState({ players: [createMinimalPlayer()] });
      const dom = mountInDom(
        <OverlayProvider>
          <GameContext.Provider value={createMockGameContext(state, [])}>
            <OfferView isVisible onClose={() => {}} />
          </GameContext.Provider>
        </OverlayProvider>,
      );
      try {
        expect(dom.happyWindow.document.activeElement?.getAttribute("data-offer-pane")).toBe("units");

        act(() => {
          dom.happyWindow.dispatchEvent(
            new dom.happyWindow.KeyboardEvent("keydown", { key: "w", code: "KeyW", bubbles: true }),
          );
        });
        expect(dom.happyWindow.document.activeElement?.getAttribute("data-offer-pane")).toBe("spells");
        expect(dom.happyWindow.document.activeElement?.getAttribute("aria-pressed")).toBe("true");

        act(() => {
          dom.happyWindow.dispatchEvent(
            new dom.happyWindow.KeyboardEvent("keydown", { key: "e", code: "KeyE", bubbles: true }),
          );
        });
        expect(dom.happyWindow.document.activeElement?.getAttribute("data-offer-pane")).toBe(
          "advancedActions",
        );
        expect(dom.happyWindow.document.activeElement?.getAttribute("aria-pressed")).toBe("true");
      } finally {
        dom.unmount();
      }
    });
  });

  describe("S3-P0-01, S3-P1-02, S3-P1-06, S3-P2-01, S3-P2-04 & S3-P2-05 CSS invariants", () => {
    it("enforces pinned MarchReview actions, single-line HeroMat tabs, bounded closer, and zero sub-12px Debug/Overlay rules", () => {
      const srcRoot = resolve(import.meta.dir, "../src");

      const setupCss = readFileSync(resolve(srcRoot, "components/Setup/SetupScreen.css"), "utf8");
      expect(setupCss).toContain('grid-template-areas: "body map" "actions map";');
      expect(setupCss).toContain(".setup-march__body");

      const heroCss = readFileSync(resolve(srcRoot, "components/HeroMat/HeroMat.css"), "utf8");
      expect(heroCss).toContain("width: max-content;");
      expect(heroCss).toContain("max-width: min(25em, calc(100vw - 1.5rem));");

      const draftCss = readFileSync(
        resolve(srcRoot, "components/Overlays/DraftAtStartOverlay.css"),
        "utf8",
      );
      expect(draftCss).toContain("max-height: calc(100vh - 7rem);");
      expect(draftCss).toContain("overflow-y: auto;");

      const debugCss = readFileSync(resolve(srcRoot, "components/DebugPanel/DebugPanel.css"), "utf8");
      expect(debugCss).not.toMatch(/font-size:\s*0\.(6[0-9]*|7[0-4])rem/);

      const mazeCss = readFileSync(resolve(srcRoot, "components/Overlays/MazePathOverlay.css"), "utf8");
      expect(mazeCss).toContain("font-size: max(12px, 0.92em);");
      expect(mazeCss).toContain("font-size: max(12px, 0.95em);");

      const rampagingCss = readFileSync(
        resolve(srcRoot, "components/Overlays/RampagingChallengeOverlay.css"),
        "utf8",
      );
      expect(rampagingCss).toContain("font-size: max(12px, 0.95em);");
      expect(rampagingCss).toContain("font-size: max(12px, 0.9em);");
    });
  });
});
