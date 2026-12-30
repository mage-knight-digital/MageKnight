import { describe, expect, it } from "bun:test";
import { act } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  ALL_EXPANSIONS,
  ENVY_AND_PITY_INTENSE,
  EXPANSION_KRANG,
  EXPANSION_LOST_LEGION,
  EXPANSION_SHADES_OF_TEZLA,
  HERO_ARYTHEA,
  HERO_TOVAK,
  MAGICAL_SEALS_MILD,
  RAMPAGE_VARIANT_DESCRIPTION,
  RAMPAGE_VARIANT_DISPLAY_NAMES,
  RAMPAGE_VARIANT_MORE_RAMPAGE,
  RAMPAGE_VARIANT_RAMPAGE,
  VARIANT_LABEL_AMBUSH,
  VARIANT_LABEL_HIGHER_LEVEL_START,
  VARIANT_LABEL_MAGICAL_SEALS,
  VARIANT_LABEL_MEGAPOLIS,
  VARIANT_LABEL_RANDOM_CITIES,
  VARIANT_VOLKARE_CAMP_LABEL,
  VOLKARE_CAMP_TILE_FINAL_CHALLENGE,
  VOLKARE_CAMP_TILE_GUARANTEED,
  getLevelStats,
} from "@mage-knight/shared";
import { mountInDom, type MountedDom } from "../../../../__tests__/helpers/domTestHarness";
import { AdventureStep, HOVER_ENTER_DELAY_MS } from "../AdventureStep";
import { MarchReview } from "../MarchReview";
import {
  SETUP_CATEGORY_LABELS,
  SETUP_FILTER_HOTSEAT,
  SETUP_FILTER_SOLO,
  SETUP_SCENARIOS,
  SetupScreen,
} from "../SetupScreen";
import {
  CATCHUP_GROUP_CAPTION,
  MEGAPOLIS_BLOCKED_BY_VOLKARE_CAMP_REASON,
  REQUIRED_EXPANSION_REASON,
  VARIANT_CATALOG,
  VARIANT_GROUP_COMBAT_THREATS,
  VARIANT_GROUP_MAP_CITIES,
  VARIANT_GROUP_PACING_TABLE,
  VARIANT_GROUP_START_DECKBUILDING,
  VARIANT_KEY_ACTION_UPGRADES,
  VARIANT_KEY_AMBUSH,
  VARIANT_KEY_AUCTION_HEROES,
  VARIANT_KEY_BALANCED_DEVELOPMENT,
  VARIANT_KEY_CITY_LEVEL,
  VARIANT_KEY_COMPETITIVE_GLADES,
  VARIANT_KEY_CONTROL_OVER_OFFERS,
  VARIANT_KEY_CUSTOM_MAP,
  VARIANT_KEY_DAY_NIGHT,
  VARIANT_KEY_DRAFT_AT_START,
  VARIANT_KEY_ENVY_AND_PITY,
  VARIANT_KEY_EPIC_DRUID_NIGHTS,
  VARIANT_KEY_FRIENDLY_MANA,
  VARIANT_KEY_GHOSTLY_ATTACKS,
  VARIANT_KEY_HIGHER_LEVEL_START,
  VARIANT_KEY_INTERACTIVE_COMBAT,
  VARIANT_KEY_JUST_FAME,
  VARIANT_KEY_MAGICAL_SEALS,
  VARIANT_KEY_MEGAPOLIS,
  VARIANT_KEY_NO_INTERACTIVE_SKILLS,
  VARIANT_KEY_NO_INTERACTIVE_SPELLS,
  VARIANT_KEY_NO_PVP_COMBAT,
  VARIANT_KEY_PURSUIT,
  VARIANT_KEY_RAMPAGE,
  VARIANT_KEY_RANDOM_CITIES,
  VARIANT_KEY_RANDOM_TILE_ORIENTATION,
  VARIANT_KEY_REVEALED_MAP,
  VARIANT_KEY_VOLKARE_CAMP,
  VARIANT_KEY_VOLKARE_COMBAT_LEVEL,
  VARIANT_KEY_VOLKARE_RACE_LEVEL,
  getRampageMarchRecall,
  type VariantCatalogKey,
} from "../variantCatalog";

const FULL_CONQUEST_SCENARIO = SETUP_SCENARIOS.find((s) => s.key === "full_conquest")!;

function findButton(dom: MountedDom, label: string): HTMLButtonElement {
  const match = dom
    .queryAll("button")
    .find((el) => (el.getAttribute("aria-label") ?? el.textContent)?.startsWith(label));
  if (!match) {
    throw new Error(`No button starting with "${label}"`);
  }
  return match as HTMLButtonElement;
}

describe("Setup Variants Encyclopedia & Flow Clarity (Pass 2 Wave 1)", () => {
  it("documents every expansion, scenario option, and variant with zero arrow/bullet/em-dash glue", () => {
    const expectedKeys: readonly VariantCatalogKey[] = [
      ...ALL_EXPANSIONS,
      VARIANT_KEY_VOLKARE_COMBAT_LEVEL,
      VARIANT_KEY_VOLKARE_RACE_LEVEL,
      VARIANT_KEY_BALANCED_DEVELOPMENT,
      VARIANT_KEY_REVEALED_MAP,
      VARIANT_KEY_COMPETITIVE_GLADES,
      VARIANT_KEY_EPIC_DRUID_NIGHTS,
      VARIANT_KEY_JUST_FAME,
      VARIANT_KEY_RAMPAGE,
      VARIANT_KEY_AMBUSH,
      VARIANT_KEY_PURSUIT,
      VARIANT_KEY_INTERACTIVE_COMBAT,
      VARIANT_KEY_MAGICAL_SEALS,
      VARIANT_KEY_GHOSTLY_ATTACKS,
      VARIANT_KEY_ENVY_AND_PITY,
      VARIANT_KEY_HIGHER_LEVEL_START,
      VARIANT_KEY_DRAFT_AT_START,
      VARIANT_KEY_ACTION_UPGRADES,
      VARIANT_KEY_AUCTION_HEROES,
      VARIANT_KEY_CONTROL_OVER_OFFERS,
      VARIANT_KEY_CITY_LEVEL,
      VARIANT_KEY_MEGAPOLIS,
      VARIANT_KEY_VOLKARE_CAMP,
      VARIANT_KEY_RANDOM_CITIES,
      VARIANT_KEY_RANDOM_TILE_ORIENTATION,
      VARIANT_KEY_CUSTOM_MAP,
      VARIANT_KEY_DAY_NIGHT,
      VARIANT_KEY_FRIENDLY_MANA,
      VARIANT_KEY_NO_INTERACTIVE_SPELLS,
      VARIANT_KEY_NO_INTERACTIVE_SKILLS,
      VARIANT_KEY_NO_PVP_COMBAT,
    ];

    expect(Object.keys(VARIANT_CATALOG).sort()).toEqual([...expectedKeys].sort());

    const forbiddenGlue = /[→·—]/;
    for (const key of expectedKeys) {
      const entry = VARIANT_CATALOG[key];
      expect(entry.id).toBe(key);
      expect(entry.title.length).toBeGreaterThan(0);
      expect(entry.subtitle.length).toBeGreaterThan(15);
      expect(entry.ledgerSummary.length).toBeGreaterThan(25);
      expect(entry.marchRecall.length).toBeGreaterThan(15);

      const copyStrings: string[] = [
        entry.title,
        entry.scopeLabel,
        entry.sourceLabel ?? "",
        entry.impactTag,
        entry.subtitle,
        entry.ledgerSummary,
        entry.balanceHint ?? "",
        entry.marchRecall,
        ...(entry.conflictNotes ?? []),
        ...(entry.tierComparisonRows?.flatMap((r) => [r.optionLabel, r.summary]) ?? []),
        ...(entry.comparisonMatrix?.columns ?? []),
        ...(entry.comparisonMatrix?.rows.flatMap((r) => [r.metric, ...r.values]) ?? []),
      ];
      for (const text of copyStrings) {
        expect(forbiddenGlue.test(text)).toBe(false);
      }
    }

    // Verify Rampage! vs More Rampage! canonical comparison matrix and shared description
    const rampage = VARIANT_CATALOG[VARIANT_KEY_RAMPAGE];
    expect(rampage.comparisonMatrix).toBeDefined();
    expect(rampage.comparisonMatrix?.rows).toHaveLength(3);
    expect(rampage.comparisonMatrix?.rows[0]?.values).toEqual([
      "-2 Reputation",
      "-4 Reputation",
    ]);
    expect(rampage.comparisonMatrix?.rows[1]?.values[0]).toContain("50%");
    expect(rampage.comparisonMatrix?.rows[1]?.values[1]).toContain("Always");
    expect(RAMPAGE_VARIANT_DESCRIPTION).toContain("-2 Reputation");
    expect(RAMPAGE_VARIANT_DESCRIPTION).toContain("-4 Reputation");
    expect(RAMPAGE_VARIANT_DESCRIPTION).toContain("50%");
    expect(RAMPAGE_VARIANT_DESCRIPTION).toContain("always respawns");
    expect(getRampageMarchRecall(RAMPAGE_VARIANT_RAMPAGE)).toContain("-2 Reputation");
    expect(getRampageMarchRecall(RAMPAGE_VARIANT_MORE_RAMPAGE)).toContain("-4 Reputation");

    // Verify tier comparisons exist for all multi-tier variants
    for (const key of [
      VARIANT_KEY_MAGICAL_SEALS,
      VARIANT_KEY_ENVY_AND_PITY,
      VARIANT_KEY_VOLKARE_CAMP,
      VARIANT_KEY_DAY_NIGHT,
      VARIANT_KEY_VOLKARE_COMBAT_LEVEL,
      VARIANT_KEY_VOLKARE_RACE_LEVEL,
    ] as const) {
      expect(VARIANT_CATALOG[key].tierComparisonRows?.length).toBeGreaterThanOrEqual(2);
    }
  });

  it("collapses all 4 native <details> variant accordions by default, surfaces active summaries, and resets cleanly", () => {
    const dom = mountInDom(<SetupScreen scenarioFilter={SETUP_FILTER_HOTSEAT} />);
    try {
      const groupIds = [
        VARIANT_GROUP_COMBAT_THREATS,
        VARIANT_GROUP_START_DECKBUILDING,
        VARIANT_GROUP_MAP_CITIES,
        VARIANT_GROUP_PACING_TABLE,
      ] as const;

      for (const id of groupIds) {
        const details = dom.query(`[data-testid="variant-group-${id}"]`) as HTMLDetailsElement;
        expect(details).not.toBeNull();
        expect(details.tagName).toBe("DETAILS");
        expect(details.open).toBe(false);
      }

      // No active count or reset button when all variants are default
      expect(dom.query('[data-testid="variants-active-count"]')).toBeNull();
      expect(dom.query('[data-testid="reset-variants-button"]')).toBeNull();

      // Activate Rampage! and Ambush -> Combat group auto-opens and active count shows 2 active
      act(() => findButton(dom, RAMPAGE_VARIANT_DISPLAY_NAMES[RAMPAGE_VARIANT_MORE_RAMPAGE]).click());
      act(() => findButton(dom, VARIANT_LABEL_AMBUSH).click());

      expect(dom.query('[data-testid="variants-active-count"]')?.textContent).toBe("2 active");
      expect(dom.query('[data-testid="reset-variants-button"]')).not.toBeNull();

      const combatDetails = dom.query(
        `[data-testid="variant-group-${VARIANT_GROUP_COMBAT_THREATS}"]`
      ) as HTMLDetailsElement;
      expect(combatDetails.open).toBe(true);

      // Collapse group -> summary displays active variant names inline
      act(() => {
        combatDetails.open = false;
        combatDetails.dispatchEvent(new dom.happyWindow.Event("toggle") as unknown as Event);
      });
      const summaryPill = dom.query(
        `[data-testid="variant-group-summary-${VARIANT_GROUP_COMBAT_THREATS}"]`
      );
      expect(summaryPill?.textContent).toBe("More Rampage!, Ambush");

      // Clicking Reset variants clears all variants and collapses groups
      act(() => (dom.query('[data-testid="reset-variants-button"]') as HTMLButtonElement).click());
      expect(dom.query('[data-testid="variants-active-count"]')).toBeNull();
      expect(combatDetails.open).toBe(false);
    } finally {
      dom.unmount();
    }

    // Groups with zero supported controls are omitted completely
    const minimalHtml = renderToStaticMarkup(
      <AdventureStep
        scenarios={[FULL_CONQUEST_SCENARIO]}
        categoryLabels={SETUP_CATEGORY_LABELS}
        selectedScenarioKey={FULL_CONQUEST_SCENARIO.key}
        scenario={FULL_CONQUEST_SCENARIO}
        playerCount={2}
        mapTiles={undefined}
        isLaunchable
        ambushVariant={false}
        onToggleAmbushVariant={() => {}}
        onSelectScenario={() => {}}
        onPlayerCountChange={() => {}}
        onNext={() => {}}
      />
    );
    expect(minimalHtml).toContain(`variant-group-${VARIANT_GROUP_COMBAT_THREATS}`);
    expect(minimalHtml).not.toContain(`variant-group-${VARIANT_GROUP_START_DECKBUILDING}`);
    expect(minimalHtml).not.toContain(`variant-group-${VARIANT_GROUP_MAP_CITIES}`);
    expect(minimalHtml).not.toContain(`variant-group-${VARIANT_GROUP_PACING_TABLE}`);

    // Training drills omit drill-unsupported controls (Higher-Level Start, Day / Night, Map & Tiles)
    const drillDom = mountInDom(<SetupScreen scenarioFilter={SETUP_FILTER_SOLO} />);
    try {
      act(() => findButton(drillDom, "Tiny Exploration").click());
      expect(drillDom.container.textContent).not.toContain(VARIANT_LABEL_HIGHER_LEVEL_START);
      expect(drillDom.query('[aria-label="Day / Night"]') === null).toBe(true);
    } finally {
      drillDom.unmount();
    }
  });

  it("shows VariantDetailCard on hover, focus, and Rules pin inside the map frame, and dismisses on Close or Escape", async () => {
    const dom = mountInDom(<SetupScreen scenarioFilter={SETUP_FILTER_HOTSEAT} />);
    try {
      // Unmounted by default so map stays pristine
      expect(dom.query('[data-testid="variant-detail-card"]')).toBeNull();

      // Hover Rampage! row -> Rulebook Ledger mounts inside .setup-adventure__map-frame after hover-intent delay
      const rampageRow = dom.query(`[data-variant-row="${VARIANT_KEY_RAMPAGE}"]`)!;
      act(() => {
        rampageRow.dispatchEvent(
          new dom.happyWindow.MouseEvent("mouseover", { bubbles: true }) as unknown as Event
        );
      });
      await act(async () => {
        await new Promise((resolveTimer) => setTimeout(resolveTimer, HOVER_ENTER_DELAY_MS + 25));
      });
      const card = dom.query('[data-testid="variant-detail-card"]');
      expect(card).not.toBeNull();
      expect(card?.getAttribute("data-variant-id")).toBe(VARIANT_KEY_RAMPAGE);
      expect(card?.closest(".setup-adventure__map-frame")).not.toBeNull();
      const matrix = dom.query('[data-testid="variant-detail-comparison-matrix"]');
      expect(matrix?.textContent).toContain("-2 Reputation");
      expect(matrix?.textContent).toContain("-4 Reputation");
      expect(matrix?.textContent).toContain("50%");
      expect(matrix?.textContent).toContain("Always respawns original enemy");

      // Click Rules button to pin -> aria-pressed="true", visible Close button
      const rulesBtn = dom.query(
        `[data-testid="variant-rules-btn-${VARIANT_KEY_RAMPAGE}"]`
      ) as HTMLButtonElement;
      act(() => rulesBtn.click());
      expect(rulesBtn.getAttribute("aria-pressed")).toBe("true");
      expect(dom.query('[data-testid="variant-detail-card"]')?.getAttribute("data-pinned")).toBe(
        "true"
      );
      const closeBtn = dom.query('[data-testid="variant-detail-close"]') as HTMLButtonElement;
      expect(closeBtn).not.toBeNull();

      // Close button dismisses card and unpins button
      act(() => closeBtn.click());
      expect(dom.query('[data-testid="variant-detail-card"]')).toBeNull();
      expect(rulesBtn.getAttribute("aria-pressed")).toBe("false");

      // Pin again and press Escape -> dismisses card
      act(() => rulesBtn.click());
      expect(dom.query('[data-testid="variant-detail-card"]')).not.toBeNull();
      act(() => {
        dom.happyWindow.dispatchEvent(
          new dom.happyWindow.KeyboardEvent("keydown", { key: "Escape", bubbles: true })
        );
      });
      expect(dom.query('[data-testid="variant-detail-card"]')).toBeNull();

      // Required expansion explains why it is locked when inspected
      act(() => findButton(dom, "5").click());
      const llRulesBtn = dom.query(
        `[data-testid="variant-rules-btn-${EXPANSION_LOST_LEGION}"]`
      ) as HTMLButtonElement;
      act(() => llRulesBtn.click());
      expect(dom.query('[data-testid="variant-detail-context"]')?.textContent).toBe(
        REQUIRED_EXPANSION_REASON
      );
    } finally {
      dom.unmount();
    }
  });

  it("frames Catch-up rules, announces Higher-Level Start and Magical Seals switches, and keeps Megapolis visible when blocked by Volkare's Camp", () => {
    const dom = mountInDom(<SetupScreen scenarioFilter={SETUP_FILTER_HOTSEAT} />);
    try {
      // 1. Catch-up rules sub-ledger groups Magical Seals, Ghostly Attacks (Off/On segmented), and Envy & Pity
      const catchup = dom.query('[data-testid="catch-up-rules-group"]');
      expect(catchup).not.toBeNull();
      expect(catchup?.textContent).toContain(CATCHUP_GROUP_CAPTION);
      expect(catchup?.querySelector('[data-testid="magical-seals-option-mild"]')).not.toBeNull();
      const ghostlyOff = catchup?.querySelector(
        '[data-testid="ghostly-attacks-option-off"]'
      ) as HTMLButtonElement | null;
      const ghostlyOn = catchup?.querySelector(
        '[data-testid="ghostly-attacks-option-on"]'
      ) as HTMLButtonElement | null;
      expect(ghostlyOff?.getAttribute("aria-pressed")).toBe("true");
      expect(ghostlyOn?.getAttribute("aria-pressed")).toBe("false");
      act(() => ghostlyOn?.click());
      expect(ghostlyOn?.getAttribute("aria-pressed")).toBe("true");
      expect(ghostlyOff?.getAttribute("aria-pressed")).toBe("false");
      act(() => ghostlyOff?.click());
      expect(ghostlyOff?.getAttribute("aria-pressed")).toBe("true");
      expect(catchup?.querySelector('[data-testid="envy-and-pity-option-normal"]')).not.toBeNull();

      // 2. Higher-Level Start <-> Magical Seals inline conflict note and polite live notice
      act(() => findButton(dom, VARIANT_LABEL_HIGHER_LEVEL_START).click());
      expect(dom.query('[data-testid="magical-seals-conflict-note"]')?.textContent).toContain(
        "Higher-Level Start"
      );

      act(() =>
        (dom.query('[data-testid="magical-seals-option-mild"]') as HTMLButtonElement).click()
      );
      expect(findButton(dom, VARIANT_LABEL_HIGHER_LEVEL_START).getAttribute("aria-pressed")).toBe(
        "false"
      );
      const noticeAfterSeals = dom.query('[data-testid="variant-conflict-notice"]');
      expect(noticeAfterSeals?.getAttribute("aria-live")).toBe("polite");
      expect(noticeAfterSeals?.textContent).toContain("Higher-Level Start turned off");
      expect(dom.query('[data-testid="higher-level-conflict-note"]')?.textContent).toContain(
        VARIANT_LABEL_MAGICAL_SEALS
      );

      act(() => findButton(dom, VARIANT_LABEL_HIGHER_LEVEL_START).click());
      expect(dom.query('[data-testid="variant-conflict-notice"]')?.textContent).toContain(
        "Magical Seals turned off"
      );

      // 3. Volkare's Camp keeps Megapolis visible with disabled controls and explicit explanation
      act(() =>
        (
          dom.query(
            `[data-testid="volkare-camp-mode-${VOLKARE_CAMP_TILE_GUARANTEED}"]`
          ) as HTMLButtonElement
        ).click()
      );
      const megapolisRow = dom.query(`[data-variant-row="${VARIANT_KEY_MEGAPOLIS}"]`);
      expect(megapolisRow).not.toBeNull();
      expect(dom.query('[data-testid="megapolis-blocked-reason"]')?.textContent).toBe(
        MEGAPOLIS_BLOCKED_BY_VOLKARE_CAMP_REASON
      );
      const megapolisButtons = Array.from(
        megapolisRow!.querySelectorAll<HTMLButtonElement>(".setup-toggle")
      );
      expect(megapolisButtons.length).toBeGreaterThanOrEqual(2);
      for (const btn of megapolisButtons) {
        expect(btn.disabled).toBe(true);
      }
      // Megapolis Rules button remains enabled so player can inspect rules even while blocked
      const megapolisRulesBtn = dom.query(
        `[data-testid="variant-rules-btn-${VARIANT_KEY_MEGAPOLIS}"]`
      ) as HTMLButtonElement;
      expect(megapolisRulesBtn.disabled).toBe(false);
    } finally {
      dom.unmount();
    }
  });

  it("renders level-adjusted Starting Kit stats, Volkare settings, and compact vs expanded Active rules in MarchReview", () => {
    // Canonical level progression matches mk_data::levels::get_level_stats
    expect(getLevelStats(1)).toEqual({ armor: 2, handLimit: 5, commandSlots: 1 });
    expect(getLevelStats(2)).toEqual({ armor: 2, handLimit: 5, commandSlots: 1 });
    expect(getLevelStats(3)).toEqual({ armor: 3, handLimit: 5, commandSlots: 2 });
    expect(getLevelStats(4)).toEqual({ armor: 3, handLimit: 5, commandSlots: 2 });
    expect(getLevelStats(5)).toEqual({ armor: 3, handLimit: 6, commandSlots: 3 });
    expect(getLevelStats(6)).toEqual({ armor: 3, handLimit: 6, commandSlots: 3 });
    expect(getLevelStats(7)).toEqual({ armor: 4, handLimit: 6, commandSlots: 4 });
    expect(getLevelStats(8)).toEqual({ armor: 4, handLimit: 6, commandSlots: 4 });
    expect(getLevelStats(9)).toEqual({ armor: 4, handLimit: 7, commandSlots: 5 });
    expect(getLevelStats(10)).toEqual({ armor: 4, handLimit: 7, commandSlots: 5 });

    // Higher-Level Start Level 7 + Volkare settings + 2 variants (inline recalls)
    const inlineHtml = renderToStaticMarkup(
      <MarchReview
        scenario={FULL_CONQUEST_SCENARIO}
        seats={[HERO_ARYTHEA, HERO_TOVAK]}
        mapTiles={undefined}
        enabledExpansions={[EXPANSION_LOST_LEGION, EXPANSION_KRANG, EXPANSION_SHADES_OF_TEZLA]}
        higherLevelStart={{ startingLevel: 7, influencePerLevel: 6 }}
        volkareCampTile={VOLKARE_CAMP_TILE_FINAL_CHALLENGE}
        volkareCombatLevel="legendary"
        volkareRaceLevel="thrilling"
        isLaunchable
        onBack={() => {}}
        onLaunch={() => {}}
      />
    );
    expect(inlineHtml).toContain("Level 7, Armor 4, Hand limit 6, 16 cards");
    expect(inlineHtml).toContain("Combat Legendary, Race Thrilling");
    expect(inlineHtml).toContain(
      `${VARIANT_VOLKARE_CAMP_LABEL.replaceAll("'", "&#x27;")} (Final Challenge)`
    );
    expect(inlineHtml).toContain("Places Volkare&#x27;s Camp as the final city tile revealed");
    expect(inlineHtml).not.toContain("march-rules-toggle");

    // >= 4 active variants uses compact chips + "Show rule notes" toggle
    const dom = mountInDom(
      <MarchReview
        scenario={FULL_CONQUEST_SCENARIO}
        seats={[HERO_ARYTHEA, HERO_TOVAK]}
        mapTiles={undefined}
        rampageVariant={RAMPAGE_VARIANT_MORE_RAMPAGE}
        ambushVariant
        randomCities
        magicalSeals={MAGICAL_SEALS_MILD}
        envyAndPity={ENVY_AND_PITY_INTENSE}
        megapolis={{ count: 1, level: 12 }}
        isLaunchable
        onBack={() => {}}
        onLaunch={() => {}}
      />
    );
    try {
      const toggle = dom.query('[data-testid="march-rules-toggle"]') as HTMLButtonElement;
      expect(toggle).not.toBeNull();
      expect(toggle.textContent).toBe("Show rule notes");
      expect(toggle.getAttribute("aria-expanded")).toBe("false");
      expect(dom.query('[data-testid="march-rule-preview"]')).not.toBeNull();

      // Clicking a chip previews its plain-English recall
      const megapolisChip = dom
        .queryAll(".setup-march__rule-chip")
        .find((el) => el.textContent?.includes(VARIANT_LABEL_MEGAPOLIS)) as HTMLButtonElement;
      expect(megapolisChip).toBeDefined();
      act(() => megapolisChip.click());
      expect(dom.query('[data-testid="march-rule-preview"]')?.textContent).toContain(
        "two-hex Double City"
      );

      // Clicking "Show rule notes" expands full recall list without clipping
      act(() => toggle.click());
      expect(toggle.textContent).toBe("Hide rule notes");
      expect(toggle.getAttribute("aria-expanded")).toBe("true");
      const expandedList = dom.query(".setup-march__rules-list");
      expect(expandedList).not.toBeNull();
      expect(expandedList?.classList.contains("is-scrollable")).toBe(false);
      expect(dom.query('[data-testid="march-active-rules"]')?.textContent).toContain(
        VARIANT_LABEL_RANDOM_CITIES
      );
      expect(dom.query('[data-testid="march-active-rules"]')?.textContent).toContain(
        "Start at -4 Reputation"
      );
    } finally {
      dom.unmount();
    }
  });

  it("omits Players selector on Solo Volkare's Return and provides compact Volkare Combat/Race inspection", () => {
    const soloDom = mountInDom(<SetupScreen scenarioFilter={SETUP_FILTER_SOLO} />);
    try {
      act(() => findButton(soloDom, "Volkare's Return").click());
      expect(soloDom.query('[aria-label="Number of players"]') === null).toBe(true);
      const combatRulesBtn = soloDom.query(
        `[data-testid="variant-rules-btn-${VARIANT_KEY_VOLKARE_COMBAT_LEVEL}"]`
      ) as HTMLButtonElement;
      expect(combatRulesBtn).not.toBeNull();
      act(() => combatRulesBtn.click());
      expect(soloDom.query('[data-testid="variant-detail-card"]')?.textContent).toContain(
        "Legendary"
      );
      const raceRulesBtn = soloDom.query(
        `[data-testid="variant-rules-btn-${VARIANT_KEY_VOLKARE_RACE_LEVEL}"]`
      ) as HTMLButtonElement;
      act(() => raceRulesBtn.click());
      expect(soloDom.query('[data-testid="variant-detail-card"]')?.textContent).toContain(
        "Thrilling"
      );
    } finally {
      soloDom.unmount();
    }

    const hotseatDom = mountInDom(<SetupScreen scenarioFilter={SETUP_FILTER_HOTSEAT} />);
    try {
      act(() => findButton(hotseatDom, "Volkare's Return").click());
      expect(hotseatDom.query('[aria-label="Number of players"]')).not.toBeNull();
    } finally {
      hotseatDom.unmount();
    }
  });
});
