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

  it("renders Higher-Level Start toggle and level/influence controls when enabled", () => {
    const soloScenario = SOLO_CONQUEST_SCENARIO;
    const html = renderToStaticMarkup(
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

    expect(html).toContain("Higher-Level Start");
    expect(html).toContain("Level 3");
    expect(html).toContain("Influence / level");
    expect(html).toContain("Custom influence per level");
  });
});
