import { describe, expect, it } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { AdventureStep } from "../AdventureStep";
import {
  SETUP_CATEGORY_LABELS,
  SETUP_SCENARIOS,
  createGameConfigForSetup,
  getSetupScenarioLaunchConfig,
} from "../SetupScreen";

const SOLO_CONQUEST_SCENARIO = SETUP_SCENARIOS.find((s) => s.key === "solo_conquest")!;

describe("Higher-Level Start setup", () => {
  it("builds GameConfig with higherLevelStart for standard scenarios and rejects drills or invalid bounds", () => {
    const soloLaunch = getSetupScenarioLaunchConfig("solo_conquest", 1)!;
    const valid = createGameConfigForSetup(
      1,
      ["arythea"],
      soloLaunch,
      [],
      undefined,
      false,
      false,
      undefined,
      false,
      false,
      false,
      false,
      false,
      undefined,
      { startingLevel: 3, influencePerLevel: 6 }
    );
    expect(valid?.higherLevelStart).toEqual({ startingLevel: 3, influencePerLevel: 6 });

    const invalidLevel = createGameConfigForSetup(
      1,
      ["arythea"],
      soloLaunch,
      [],
      undefined,
      false,
      false,
      undefined,
      false,
      false,
      false,
      false,
      false,
      undefined,
      { startingLevel: 1 }
    );
    expect(invalidLevel).toBeNull();

    const invalidInf = createGameConfigForSetup(
      1,
      ["arythea"],
      soloLaunch,
      [],
      undefined,
      false,
      false,
      undefined,
      false,
      false,
      false,
      false,
      false,
      undefined,
      { startingLevel: 3, influencePerLevel: 21 }
    );
    expect(invalidInf).toBeNull();

    const drillLaunch = { ...soloLaunch, serverScenario: "exploration_tiny" as const };
    const drillRejected = createGameConfigForSetup(
      1,
      ["arythea"],
      drillLaunch,
      [],
      undefined,
      false,
      false,
      undefined,
      false,
      false,
      false,
      false,
      false,
      undefined,
      { startingLevel: 3 }
    );
    expect(drillRejected).toBeNull();
  });

  it("renders Higher-Level Start toggle button independently and toggles options panel", () => {
    const soloScenario = SOLO_CONQUEST_SCENARIO;
    const enabledHtml = renderToStaticMarkup(
      <AdventureStep
        scenarios={[soloScenario]}
        categoryLabels={SETUP_CATEGORY_LABELS}
        selectedScenarioKey="solo_conquest"
        scenario={soloScenario}
        playerCount={1}
        mapTiles={undefined}
        isLaunchable
        higherLevelStartEnabled
        higherLevelStartingLevel={3}
        higherLevelInfluencePerLevel={6}
        onToggleHigherLevelStart={() => {}}
        onHigherLevelStartingLevelChange={() => {}}
        onHigherLevelInfluencePerLevelChange={() => {}}
        onSelectScenario={() => {}}
        onPlayerCountChange={() => {}}
        onNext={() => {}}
      />
    );

    expect(enabledHtml).toMatch(/<button[^>]*aria-pressed="true"[^>]*>Higher-Level Start<\/button>/);
    expect(enabledHtml).toContain("Level 3");
    expect(enabledHtml).toContain("Influence / level");
    expect(enabledHtml).toContain("Custom influence per level");

    const disabledHtml = renderToStaticMarkup(
      <AdventureStep
        scenarios={[soloScenario]}
        categoryLabels={SETUP_CATEGORY_LABELS}
        selectedScenarioKey="solo_conquest"
        scenario={soloScenario}
        playerCount={1}
        mapTiles={undefined}
        isLaunchable
        higherLevelStartEnabled={false}
        higherLevelStartingLevel={3}
        higherLevelInfluencePerLevel={6}
        onToggleHigherLevelStart={() => {}}
        onHigherLevelStartingLevelChange={() => {}}
        onHigherLevelInfluencePerLevelChange={() => {}}
        onSelectScenario={() => {}}
        onPlayerCountChange={() => {}}
        onNext={() => {}}
      />
    );

    expect(disabledHtml).toMatch(/<button[^>]*aria-pressed="false"[^>]*>Higher-Level Start<\/button>/);
    expect(disabledHtml).not.toContain('aria-label="Higher-Level Start options"');
    expect(disabledHtml).not.toContain("Custom influence per level");
  });
});
