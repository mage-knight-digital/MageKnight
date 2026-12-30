import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { act } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  ABILITY_FORTIFIED,
  COMBAT_PHASE_RANGED_SIEGE,
  ENEMY_ALTEM_GUARDSMEN,
  ENEMY_DIGGERS,
  HERO_WOLFHAWK,
  RESIST_FIRE,
  RESIST_ICE,
  RESIST_PHYSICAL,
} from "@mage-knight/shared";
import { CombatPhaseTrack } from "../src/components/Combat/CombatPhaseTrack";
import {
  STATUS_LABEL_NEEDS_SIEGE,
  STATUS_LABEL_NO_RANGED_SIEGE,
} from "../src/components/Combat/combatMathPreview";
import {
  estimateEnemyPlateHeight,
  estimateTraitPillWidth,
  getEnemyTraitTags,
  partitionTraitRows,
} from "../src/components/Combat/PixiEnemyCard";
import { HeroIntro } from "../src/components/Setup/HeroPicker";
import { createCombatEnemy } from "./helpers/clientStateFixtures";
import { mountInDom } from "./helpers/domTestHarness";

const CLIENT_SRC = resolve(import.meta.dir, "../src");

function makeAltemGuardsmen() {
  return createCombatEnemy({
    instanceId: "enemy_guardsmen",
    enemyId: ENEMY_ALTEM_GUARDSMEN,
    name: "Altem Guardsmen",
    color: "white",
    attack: 7,
    armor: 7,
    effectiveArmor: 7,
    fame: 8,
    abilities: [ABILITY_FORTIFIED],
    resistances: [RESIST_FIRE, RESIST_ICE, RESIST_PHYSICAL],
    effectiveResistances: [RESIST_FIRE, RESIST_ICE, RESIST_PHYSICAL],
  });
}

function makeFortifiedEnemy() {
  return createCombatEnemy({
    instanceId: "enemy_diggers",
    enemyId: ENEMY_DIGGERS,
    name: "Diggers",
    color: "green",
    attack: 3,
    armor: 3,
    effectiveArmor: 3,
    fame: 2,
    abilities: [ABILITY_FORTIFIED],
    resistances: [RESIST_PHYSICAL],
    effectiveResistances: [RESIST_PHYSICAL],
  });
}

describe("Pass 4 Wave 4: Multi-Viewport Scaling & Overlap Fixes", () => {
  it("P0-1: CombatPhaseTrack yields behind OfferView with phase-track--behind-offers and aria-hidden", () => {
    const visibleHtml = renderToStaticMarkup(
      <CombatPhaseTrack phase={COMBAT_PHASE_RANGED_SIEGE} isOfferViewVisible={false} />,
    );
    expect(visibleHtml).not.toContain("phase-track--behind-offers");
    expect(visibleHtml).not.toMatch(/<section[^>]*aria-hidden="true"/);

    const hiddenHtml = renderToStaticMarkup(
      <CombatPhaseTrack phase={COMBAT_PHASE_RANGED_SIEGE} isOfferViewVisible />,
    );
    expect(hiddenHtml).toContain("phase-track--behind-offers");
    expect(hiddenHtml).toMatch(/<section[^>]*aria-hidden="true"/);

    const trackCss = readFileSync(
      resolve(CLIENT_SRC, "components/Combat/CombatPhaseTrack.css"),
      "utf8",
    );
    expect(trackCss).toMatch(
      /\.phase-track--behind-offers\s*\{[^}]*opacity:\s*0;[^}]*pointer-events:\s*none;/s,
    );

    const gameViewSrc = readFileSync(resolve(CLIENT_SRC, "components/GameView.tsx"), "utf8");
    expect(gameViewSrc).toContain("isOfferViewVisible={effectiveOfferViewVisible}");
  });

  it("P0-2: ManaSourceOverlay enforces a >= 12px font-size floor on Source label in base and dense narrow rules", () => {
    const css = readFileSync(
      resolve(CLIENT_SRC, "components/GameBoard/ManaSourceOverlay.css"),
      "utf8",
    );
    expect(css).toContain("font-size: max(12px, 1.15em);");
    expect(css).toContain("font-size: max(12px, 1em);");
    expect(css).not.toMatch(/font-size:\s*1em;/);
  });

  it("P1-1: Beat II SetupSpine keeps Main Menu single-line and shrinks gracefully on compact widths", () => {
    const css = readFileSync(resolve(CLIENT_SRC, "components/Setup/SetupScreen.css"), "utf8");
    expect(css).toMatch(
      /\.setup-spine\s+\.setup-button--ghost\s*\{[^}]*white-space:\s*nowrap;[^}]*flex-shrink:\s*0;/s,
    );
    expect(css).toMatch(/\.setup-spine__context-btn\s*\{[^}]*min-width:\s*0;/s);
  });

  it("P1-2: Beat II HeroIntro exposes zero-jump scroll fade/cue on overflow and single-row desktop CTAs", () => {
    const dom = mountInDom(<HeroIntro heroId={HERO_WOLFHAWK} isLostLegionEnabled />);
    try {
      const wrap = dom.query(".setup-feature-wrap--hero") as HTMLElement | null;
      const scroller = dom.query(".setup-feature--hero") as HTMLElement | null;
      const cue = dom.query('[data-testid="hero-profile-scroll-cue"]') as HTMLElement | null;
      expect(wrap).not.toBeNull();
      expect(scroller).not.toBeNull();
      expect(cue).not.toBeNull();

      let mockScrollTop = 0;
      Object.defineProperty(scroller!, "scrollHeight", { configurable: true, get: () => 760 });
      Object.defineProperty(scroller!, "clientHeight", { configurable: true, get: () => 460 });
      Object.defineProperty(scroller!, "scrollTop", {
        configurable: true,
        get: () => mockScrollTop,
        set: (value: number) => {
          mockScrollTop = value;
        },
      });

      // Trigger resize to evaluate overflow -> fade scrim + scroll cue activate.
      act(() => {
        dom.happyWindow.dispatchEvent(new dom.happyWindow.Event("resize"));
      });
      expect(wrap?.getAttribute("data-can-scroll-down")).toBe("true");
      expect(cue?.getAttribute("data-visible")).toBe("true");

      // Scroll to bottom -> fade scrim + scroll cue hide cleanly.
      act(() => {
        mockScrollTop = 300;
        scroller!.dispatchEvent(new Event("scroll"));
      });
      expect(wrap?.getAttribute("data-can-scroll-down")).toBeNull();
      expect(cue?.getAttribute("data-visible")).toBe("false");
    } finally {
      dom.unmount();
    }

    const css = readFileSync(resolve(CLIENT_SRC, "components/Setup/SetupScreen.css"), "utf8");
    expect(css).toMatch(/\.setup-party__actions\s*\{[^}]*flex-wrap:\s*nowrap;/s);
    expect(css).toMatch(/\.setup-feature--hero\s*\{[^}]*padding-bottom:\s*2\.2rem;/s);
    expect(css).toMatch(/@media \(max-width: 1440px\)\s*\{[^}]*\.setup-party--shared/s);
  });

  it("P1-3: PixiEnemyCard omits duplicate No Ranged/Siege & Needs Siege War-Chits when statusReadout already renders them", () => {
    const guardsmen = makeAltemGuardsmen();
    const compactPlateWidth = 170;

    // Without statusReadout (standalone caller parity): includes "No Ranged/Siege"
    const standaloneTags = getEnemyTraitTags({
      enemy: guardsmen,
      phase: COMBAT_PHASE_RANGED_SIEGE,
      isAtFortifiedSite: true,
      isEligibleTarget: false,
    });
    expect(standaloneTags.map((t) => t.label)).toEqual([
      "Fortified ×2",
      STATUS_LABEL_NO_RANGED_SIEGE,
      "Fire Res",
      "Ice Res",
      "Phys Res",
    ]);

    // With live statusReadout owning "No Ranged/Siege": duplicate War-Chit is omitted, saving 1 full row
    const noRangedReadout = {
      label: STATUS_LABEL_NO_RANGED_SIEGE,
      progress: 0,
      tone: "muted" as const,
    };
    const dedupedTags = getEnemyTraitTags({
      enemy: guardsmen,
      phase: COMBAT_PHASE_RANGED_SIEGE,
      isAtFortifiedSite: true,
      isEligibleTarget: false,
      statusReadout: noRangedReadout,
    });
    expect(dedupedTags.map((t) => t.label)).toEqual([
      "Fortified ×2",
      "Fire Res",
      "Ice Res",
      "Phys Res",
    ]);

    const rowsBefore = partitionTraitRows(standaloneTags, compactPlateWidth, (tag) =>
      estimateTraitPillWidth(tag.label, true, compactPlateWidth),
    );
    const rowsAfter = partitionTraitRows(dedupedTags, compactPlateWidth, (tag) =>
      estimateTraitPillWidth(tag.label, true, compactPlateWidth),
    );
    expect(rowsAfter.length).toBeLessThan(rowsBefore.length);

    const heightWithoutStatus = estimateEnemyPlateHeight({
      enemy: guardsmen,
      moves: [],
      isTargeted: false,
      phase: COMBAT_PHASE_RANGED_SIEGE,
      isAtFortifiedSite: true,
      isEligibleTarget: false,
      plateWidth: compactPlateWidth,
      isCompact: true,
    });
    const heightWithStatus = estimateEnemyPlateHeight({
      enemy: guardsmen,
      moves: [],
      isTargeted: false,
      phase: COMBAT_PHASE_RANGED_SIEGE,
      isAtFortifiedSite: true,
      isEligibleTarget: false,
      statusReadout: noRangedReadout,
      plateWidth: compactPlateWidth,
      isCompact: true,
    });
    // Saving a 21px+4px trait row offsets the 18px+4px status readout badge (net <= heightWithoutStatus)
    expect(heightWithStatus).toBeLessThanOrEqual(heightWithoutStatus);

    // Single-fortified enemy with "Needs Siege" statusReadout omits duplicate "Needs Siege" War-Chit
    const stonemasons = makeFortifiedEnemy();
    const needsSiegeTags = getEnemyTraitTags({
      enemy: stonemasons,
      phase: COMBAT_PHASE_RANGED_SIEGE,
      isAtFortifiedSite: false,
      isEligibleTarget: false,
      statusReadout: { label: STATUS_LABEL_NEEDS_SIEGE, progress: 0, tone: "warn" },
    });
    expect(needsSiegeTags.map((t) => t.label)).toEqual(["Fortified", "Phys Res"]);
  });

  it("P2-1: WaitingOverlay.css qualifies spectator-dock modifiers with .waiting-overlay to win specificity", () => {
    const css = readFileSync(
      resolve(CLIENT_SRC, "components/WaitingOverlay/WaitingOverlay.css"),
      "utf8",
    );
    expect(css).toContain(".waiting-overlay.spectator-dock--narrow");
    expect(css).toContain(".waiting-overlay.spectator-dock--below-combat");
    expect(css).toContain(".waiting-overlay.spectator-dock--behind-offers");
    expect(css).not.toMatch(/^\.spectator-dock--(?:narrow|below-combat|behind-offers)\s*\{/m);
  });

  it("P2-2: SetupScreen.css shrinks and tucks Beat I compass watermark to keep bottom-right map tiles clear", () => {
    const css = readFileSync(resolve(CLIENT_SRC, "components/Setup/SetupScreen.css"), "utf8");
    expect(css).toMatch(
      /\.setup-adventure__compass\s*\{[^}]*right:\s*0\.85rem;[^}]*bottom:\s*0\.85rem;[^}]*width:\s*clamp\(48px,\s*4\.6vw,\s*72px\);[^}]*opacity:\s*0\.14;/s,
    );
    expect(css).toMatch(/@media \(max-height: 760px\)\s*\{[^}]*\.setup-adventure__compass\s*\{/s);
  });
});
