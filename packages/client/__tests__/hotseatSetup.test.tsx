import { describe, expect, it } from "bun:test";
import { act } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  BASE_HEROES,
  DAY_NIGHT_MODE_ALL_DAY,
  DAY_NIGHT_MODE_ALL_NIGHT,
  DAY_NIGHT_MODE_CUSTOM,
  DAY_NIGHT_MODE_DARKNESS_IS_COMING,
  DAY_NIGHT_MODE_NIGHT_ARRIVAL,
  DAY_NIGHT_MODE_STANDARD,
  EXPANSION_KRANG,
  EXPANSION_LOST_LEGION,
  EXPANSION_SHADES_OF_TEZLA,
  GAME_LAUNCH_MODE_HOTSEAT,
  GAME_LAUNCH_MODE_SOLO,
  GAME_SEAT_CONTROLLER_LOCAL,
  HERO_ARYTHEA,
  HERO_BRAEVALAR,
  HERO_GOLDYX,
  HERO_KRANG,
  HERO_TOVAK,
  HERO_WOLFHAWK,
  MAP_SHAPE_OPEN3,
  MAP_SHAPE_OPEN4,
  MAP_SHAPE_OPEN5,
  MAP_SHAPE_WEDGE,
  RAMPAGE_VARIANT_DISPLAY_NAMES,
  RAMPAGE_VARIANT_MORE_RAMPAGE,
  RAMPAGE_VARIANT_NONE,
  RAMPAGE_VARIANT_RAMPAGE,
  SCENARIO_BLITZ_CONQUEST_3P,
  SCENARIO_BLITZ_CONQUEST_5P,
  SCENARIO_CONQUER_AND_HOLD_2P,
  SCENARIO_CONQUER_AND_HOLD_2P_REVEALED,
  SCENARIO_CONQUER_AND_HOLD_3P,
  SCENARIO_CONQUER_AND_HOLD_3P_REVEALED,
  SCENARIO_CONQUER_AND_HOLD_4P,
  SCENARIO_CONQUER_AND_HOLD_4P_REVEALED,
  SCENARIO_DRUID_NIGHTS_2P,
  SCENARIO_DRUID_NIGHTS_3P,
  SCENARIO_DRUID_NIGHTS_4P,
  SCENARIO_DRUID_NIGHTS_COMPETITIVE_2P,
  SCENARIO_DRUID_NIGHTS_COMPETITIVE_3P,
  SCENARIO_DRUID_NIGHTS_COMPETITIVE_4P,
  SCENARIO_DRUID_NIGHTS_EPIC_2P,
  SCENARIO_DRUID_NIGHTS_EPIC_3P,
  SCENARIO_DRUID_NIGHTS_EPIC_COMPETITIVE_2P,
  SCENARIO_DRUID_NIGHTS_EPIC_COMPETITIVE_3P,
  SCENARIO_FIRST_RECONNAISSANCE_2P,
  SCENARIO_FIRST_RECONNAISSANCE_3P,
  SCENARIO_FIRST_RECONNAISSANCE_4P,
  SCENARIO_FULL_CONQUEST_2P,
  SCENARIO_FULL_CONQUEST_4P,
  SCENARIO_FULL_CONQUEST_5P,
  SCENARIO_FULL_COOPERATION_2P,
  SCENARIO_FULL_COOPERATION_3P,
  SCENARIO_FULL_COOPERATION_4P,
  SCENARIO_LOST_RELIC_COMPETITIVE,
  SCENARIO_LOST_RELIC_COMPETITIVE_2P,
  SCENARIO_LOST_RELIC_COMPETITIVE_3P,
  SCENARIO_LOST_RELIC_COMPETITIVE_4P,
  SCENARIO_LOST_RELIC_COOP,
  SCENARIO_LOST_RELIC_COOP_2P,
  SCENARIO_LOST_RELIC_COOP_3P,
  SCENARIO_LOST_RELIC_COOP_4P,
  SCENARIO_LOST_RELIC_SOLO,
  SCENARIO_LIFE_AND_DEATH_COMPETITIVE,
  SCENARIO_LIFE_AND_DEATH_COMPETITIVE_2P,
  SCENARIO_LIFE_AND_DEATH_COMPETITIVE_3P,
  SCENARIO_LIFE_AND_DEATH_COMPETITIVE_4P,
  SCENARIO_LIFE_AND_DEATH_COOP,
  SCENARIO_LIFE_AND_DEATH_COOP_2P,
  SCENARIO_LIFE_AND_DEATH_COOP_3P,
  SCENARIO_LIFE_AND_DEATH_COOP_4P,
  SCENARIO_LIFE_AND_DEATH_SOLO,
  SCENARIO_REALM_OF_THE_DEAD_COMP,
  SCENARIO_REALM_OF_THE_DEAD_COMP_2P,
  SCENARIO_REALM_OF_THE_DEAD_COMP_3P,
  SCENARIO_REALM_OF_THE_DEAD_COMP_4P,
  SCENARIO_REALM_OF_THE_DEAD_COOP,
  SCENARIO_REALM_OF_THE_DEAD_COOP_2P,
  SCENARIO_REALM_OF_THE_DEAD_COOP_3P,
  SCENARIO_REALM_OF_THE_DEAD_COOP_4P,
  SCENARIO_REALM_OF_THE_DEAD_SOLO,
  SCENARIO_HIDDEN_VALLEY_COMP,
  SCENARIO_HIDDEN_VALLEY_COMP_2P,
  SCENARIO_HIDDEN_VALLEY_COMP_3P,
  SCENARIO_HIDDEN_VALLEY_COMP_4P,
  SCENARIO_HIDDEN_VALLEY_COOP,
  SCENARIO_HIDDEN_VALLEY_COOP_2P,
  SCENARIO_HIDDEN_VALLEY_COOP_3P,
  SCENARIO_HIDDEN_VALLEY_COOP_4P,
  SCENARIO_HIDDEN_VALLEY_SOLO,
  SCENARIO_MINE_LIBERATION_2P,
  TILE_HEX_OFFSETS,
  VARIANT_PURSUIT_LABEL,
  SCENARIO_MINE_LIBERATION_3P,
  SCENARIO_MINE_LIBERATION_4P,
  SCENARIO_SOLO_CONQUEST,
  SCENARIO_VOLKARES_RETURN_BLITZ,
  SCENARIO_VOLKARES_RETURN_BLITZ_1P,
  SCENARIO_VOLKARES_RETURN_BLITZ_2P,
  SCENARIO_VOLKARES_RETURN_BLITZ_3P,
  SCENARIO_VOLKARES_RETURN_BLITZ_4P,
  VOLKARE_COMBAT_LEVELS,
  VOLKARE_RACE_LEVELS,
  isVolkareReturnScenario,
  TIME_OF_DAY_DAY,
  TIME_OF_DAY_NIGHT,
  VARIANT_ACTION_UPGRADES_HINT,
  VARIANT_LABEL_ACTION_UPGRADES,
  VARIANT_LABEL_AMBUSH,
  VARIANT_LABEL_AMBUSH_FULL,
  VARIANT_LABEL_AUCTION_HEROES,
  VARIANT_LABEL_CONTROL_OVER_OFFERS,
  VARIANT_LABEL_DRAFT_AT_START,
  VARIANT_LABEL_RANDOM_CITIES,
  VARIANT_LABEL_RANDOM_TILE_ORIENTATION,
  getAvailableHeroes,
  isHeroAvailable,
  supportsBalancedDevelopment,
  type GameConfig,
} from "@mage-knight/shared";
import {
  OPEN4_LIFE_AND_DEATH_FORBIDDEN_CITY_COLUMNS,
  buildCanonicalScenarioPreview,
  buildCustomMapPreview,
  isCityTileId,
  isCountrysideTileId,
  isStartingTileId,
  validateCustomMapConfig,
} from "../src/components/Setup/customMapPreview";
import { LobbyScreen } from "../src/components/Setup/LobbyScreen";
import {
  SETUP_FILTER_HOTSEAT,
  SETUP_FILTER_SOLO,
  SETUP_MODE_CREATE_ONLINE,
  SetupScreen,
  createGameConfigForSetup,
  getSetupScenarioLaunchConfig,
  getSetupScenarioMap,
  type CreateOnlineRoomParams,
  type SetupScenarioFilter,
} from "../src/components/Setup/SetupScreen";
import { HotseatPassScreen } from "../src/components/HotseatPassScreen";
import { MAX_CUSTOM_DAY_NIGHT_PATTERN_LEN } from "../src/rust";
import { SCENARIO_MAPS, SCENARIO_MAP_DEFAULTS } from "../src/rust/generated/scenarioMaps";
import { mountInDom, type MountedDom } from "./helpers/domTestHarness";

describe("hotseat setup", () => {
  it("emits hotseat config with stable engine player ids", () => {
    const config = createGameConfigForSetup(
      2,
      ["arythea", "tovak"],
      { scenarioId: SCENARIO_FULL_CONQUEST_2P }
    );

    expect(config).not.toBeNull();
    expect(config?.launchMode).toBe(GAME_LAUNCH_MODE_HOTSEAT);
    expect(config?.playerIds).toEqual(["player_0", "player_1"]);
    expect(config?.seats).toEqual([
      {
        playerId: "player_0",
        heroId: "arythea",
        controller: GAME_SEAT_CONTROLLER_LOCAL,
      },
      {
        playerId: "player_1",
        heroId: "tovak",
        controller: GAME_SEAT_CONTROLLER_LOCAL,
      },
    ]);
  });

  it("maps conquest scenarios to explicit player-count variants", () => {
    expect(getSetupScenarioLaunchConfig("full_conquest", 2)?.scenarioId).toBe(
      SCENARIO_FULL_CONQUEST_2P
    );
    expect(getSetupScenarioLaunchConfig("full_conquest", 4)?.scenarioId).toBe(
      SCENARIO_FULL_CONQUEST_4P
    );
    expect(getSetupScenarioLaunchConfig("full_conquest", 5)?.scenarioId).toBe(
      SCENARIO_FULL_CONQUEST_5P
    );
    expect(getSetupScenarioLaunchConfig("blitz_conquest", 3)?.scenarioId).toBe(
      SCENARIO_BLITZ_CONQUEST_3P
    );
    expect(getSetupScenarioLaunchConfig("blitz_conquest", 5)?.scenarioId).toBe(
      SCENARIO_BLITZ_CONQUEST_5P
    );
    expect(getSetupScenarioLaunchConfig("mine_liberation", 2)?.scenarioId).toBe(
      SCENARIO_MINE_LIBERATION_2P
    );
    expect(getSetupScenarioLaunchConfig("mine_liberation", 3)?.scenarioId).toBe(
      SCENARIO_MINE_LIBERATION_3P
    );
    expect(getSetupScenarioLaunchConfig("mine_liberation", 4)?.scenarioId).toBe(
      SCENARIO_MINE_LIBERATION_4P
    );
    expect(getSetupScenarioLaunchConfig("full_cooperation", 2)?.scenarioId).toBe(
      SCENARIO_FULL_COOPERATION_2P
    );
    expect(getSetupScenarioLaunchConfig("full_cooperation", 3)?.scenarioId).toBe(
      SCENARIO_FULL_COOPERATION_3P
    );
    expect(getSetupScenarioLaunchConfig("full_cooperation", 4)?.scenarioId).toBe(
      SCENARIO_FULL_COOPERATION_4P
    );
    expect(getSetupScenarioLaunchConfig("conquer_and_hold", 2)?.scenarioId).toBe(
      SCENARIO_CONQUER_AND_HOLD_2P
    );
    expect(getSetupScenarioLaunchConfig("conquer_and_hold", 3)?.scenarioId).toBe(
      SCENARIO_CONQUER_AND_HOLD_3P
    );
    expect(getSetupScenarioLaunchConfig("conquer_and_hold", 4)?.scenarioId).toBe(
      SCENARIO_CONQUER_AND_HOLD_4P
    );
    expect(getSetupScenarioLaunchConfig("conquer_and_hold", 2, true)?.scenarioId).toBe(
      SCENARIO_CONQUER_AND_HOLD_2P_REVEALED
    );
    expect(getSetupScenarioLaunchConfig("conquer_and_hold", 3, true)?.scenarioId).toBe(
      SCENARIO_CONQUER_AND_HOLD_3P_REVEALED
    );
    expect(getSetupScenarioLaunchConfig("conquer_and_hold", 4, true)?.scenarioId).toBe(
      SCENARIO_CONQUER_AND_HOLD_4P_REVEALED
    );
    expect(getSetupScenarioLaunchConfig("druid_nights", 2)?.scenarioId).toBe(
      SCENARIO_DRUID_NIGHTS_2P
    );
    expect(getSetupScenarioLaunchConfig("druid_nights", 3)?.scenarioId).toBe(
      SCENARIO_DRUID_NIGHTS_3P
    );
    expect(getSetupScenarioLaunchConfig("druid_nights", 4)?.scenarioId).toBe(
      SCENARIO_DRUID_NIGHTS_4P
    );
    expect(getSetupScenarioLaunchConfig("druid_nights", 2, false, true, false)?.scenarioId).toBe(
      SCENARIO_DRUID_NIGHTS_COMPETITIVE_2P
    );
    expect(getSetupScenarioLaunchConfig("druid_nights", 3, false, true, false)?.scenarioId).toBe(
      SCENARIO_DRUID_NIGHTS_COMPETITIVE_3P
    );
    expect(getSetupScenarioLaunchConfig("druid_nights", 4, false, true, false)?.scenarioId).toBe(
      SCENARIO_DRUID_NIGHTS_COMPETITIVE_4P
    );
    expect(getSetupScenarioLaunchConfig("druid_nights", 2, false, false, true)?.scenarioId).toBe(
      SCENARIO_DRUID_NIGHTS_EPIC_2P
    );
    expect(getSetupScenarioLaunchConfig("druid_nights", 3, false, false, true)?.scenarioId).toBe(
      SCENARIO_DRUID_NIGHTS_EPIC_3P
    );
    expect(getSetupScenarioLaunchConfig("druid_nights", 2, false, true, true)?.scenarioId).toBe(
      SCENARIO_DRUID_NIGHTS_EPIC_COMPETITIVE_2P
    );
    expect(getSetupScenarioLaunchConfig("druid_nights", 3, false, true, true)?.scenarioId).toBe(
      SCENARIO_DRUID_NIGHTS_EPIC_COMPETITIVE_3P
    );
  });

  it("maps solo conquest to a one-player solo launch", () => {
    const launchConfig = getSetupScenarioLaunchConfig("solo_conquest", 1);
    expect(launchConfig?.scenarioId).toBe(SCENARIO_SOLO_CONQUEST);

    const config = createGameConfigForSetup(1, ["goldyx"], launchConfig!);
    expect(config?.launchMode).toBe(GAME_LAUNCH_MODE_SOLO);
    expect(config?.scenarioId).toBe(SCENARIO_SOLO_CONQUEST);
    expect(config?.serverScenario).toBeUndefined();
  });

  it("renders the hotseat pass screen for the next active player", () => {
    const html = renderToStaticMarkup(
      <HotseatPassScreen hero="tovak" onContinue={() => {}} />
    );

    expect(html).toContain("Pass to Tovak");
    expect(html).toContain("Reveal turn");
  });

  it("gates available heroes by enabled expansions", () => {
    expect(getAvailableHeroes([])).toEqual(BASE_HEROES);
    expect(isHeroAvailable(HERO_ARYTHEA, [])).toBe(true);
    expect(isHeroAvailable(HERO_WOLFHAWK, [])).toBe(false);
    expect(isHeroAvailable(HERO_KRANG, [])).toBe(false);
    expect(isHeroAvailable(HERO_BRAEVALAR, [])).toBe(false);

    expect(getAvailableHeroes([EXPANSION_LOST_LEGION])).toEqual([
      ...BASE_HEROES,
      HERO_WOLFHAWK,
    ]);
    expect(getAvailableHeroes([EXPANSION_KRANG])).toEqual([...BASE_HEROES, HERO_KRANG]);
    expect(getAvailableHeroes([EXPANSION_SHADES_OF_TEZLA])).toEqual([
      ...BASE_HEROES,
      HERO_BRAEVALAR,
    ]);
  });

  it("rejects unavailable expansion heroes and forwards enabled expansions when valid", () => {
    const soloLaunch = getSetupScenarioLaunchConfig("solo_conquest", 1)!;

    expect(createGameConfigForSetup(1, [HERO_WOLFHAWK], soloLaunch)).toBeNull();
    expect(
      createGameConfigForSetup(1, [HERO_WOLFHAWK], soloLaunch, [EXPANSION_KRANG])
    ).toBeNull();
    expect(
      createGameConfigForSetup(
        2,
        [HERO_ARYTHEA, HERO_BRAEVALAR],
        { scenarioId: SCENARIO_FULL_CONQUEST_2P },
        [EXPANSION_LOST_LEGION]
      )
    ).toBeNull();

    const soloWolfhawk = createGameConfigForSetup(1, [HERO_WOLFHAWK], soloLaunch, [
      EXPANSION_LOST_LEGION,
    ]);
    expect(soloWolfhawk?.heroIds).toEqual([HERO_WOLFHAWK]);
    expect(soloWolfhawk?.enabledExpansions).toEqual([EXPANSION_LOST_LEGION]);

    const hotseatKrang = createGameConfigForSetup(
      2,
      [HERO_ARYTHEA, HERO_KRANG],
      { scenarioId: SCENARIO_FULL_CONQUEST_2P },
      [EXPANSION_KRANG]
    );
    expect(hotseatKrang?.launchMode).toBe(GAME_LAUNCH_MODE_HOTSEAT);
    expect(hotseatKrang?.heroIds).toEqual([HERO_ARYTHEA, HERO_KRANG]);
    expect(hotseatKrang?.enabledExpansions).toEqual([EXPANSION_KRANG]);
  });

  it("forwards non-standard dayNightSequence and omits it for standard and drills", () => {
    const soloLaunch = getSetupScenarioLaunchConfig("solo_conquest", 1)!;
    const drillLaunch = getSetupScenarioLaunchConfig("recon_explore", 1)!;

    const standardConfig = createGameConfigForSetup(1, [HERO_ARYTHEA], soloLaunch, [], {
      mode: DAY_NIGHT_MODE_STANDARD,
    });
    expect(standardConfig).not.toBeNull();
    expect(standardConfig!.dayNightSequence).toBeUndefined();

    const drillConfig = createGameConfigForSetup(1, [HERO_ARYTHEA], drillLaunch, [], {
      mode: DAY_NIGHT_MODE_ALL_NIGHT,
    });
    expect(drillConfig).not.toBeNull();
    expect(drillConfig!.dayNightSequence).toBeUndefined();

    const allDayConfig = createGameConfigForSetup(1, [HERO_ARYTHEA], soloLaunch, [], {
      mode: DAY_NIGHT_MODE_ALL_DAY,
    });
    expect(allDayConfig).not.toBeNull();
    expect(allDayConfig!.dayNightSequence).toEqual({ mode: DAY_NIGHT_MODE_ALL_DAY });

    const custom = {
      mode: DAY_NIGHT_MODE_CUSTOM,
      pattern: [TIME_OF_DAY_DAY, TIME_OF_DAY_DAY, TIME_OF_DAY_NIGHT],
    } as const;
    const customConfig = createGameConfigForSetup(
      2,
      [HERO_ARYTHEA, HERO_TOVAK],
      { scenarioId: SCENARIO_FULL_CONQUEST_2P },
      [],
      custom
    );
    expect(customConfig).not.toBeNull();
    expect(customConfig!.dayNightSequence).toEqual(custom);

    const nightArrivalDefault = {
      mode: DAY_NIGHT_MODE_NIGHT_ARRIVAL,
      rerollInitialMana: true,
    } as const;
    const nightArrivalConfig = createGameConfigForSetup(
      1,
      [HERO_ARYTHEA],
      soloLaunch,
      [],
      nightArrivalDefault
    );
    expect(nightArrivalConfig).not.toBeNull();
    expect(nightArrivalConfig!.dayNightSequence).toEqual(nightArrivalDefault);

    const nightArrivalStandardMana = {
      mode: DAY_NIGHT_MODE_NIGHT_ARRIVAL,
      rerollInitialMana: false,
    } as const;
    const nightArrivalStandardConfig = createGameConfigForSetup(
      1,
      [HERO_ARYTHEA],
      soloLaunch,
      [],
      nightArrivalStandardMana
    );
    expect(nightArrivalStandardConfig).not.toBeNull();
    expect(nightArrivalStandardConfig!.dayNightSequence).toEqual(nightArrivalStandardMana);

    const drillNightArrivalConfig = createGameConfigForSetup(
      1,
      [HERO_ARYTHEA],
      drillLaunch,
      [],
      nightArrivalDefault
    );
    expect(drillNightArrivalConfig).not.toBeNull();
    expect(drillNightArrivalConfig!.dayNightSequence).toBeUndefined();
  });
});

function setupControls(dom: MountedDom) {
  const button = (label: string): HTMLButtonElement => {
    const match = dom
      .queryAll("button")
      .find((el) => (el.getAttribute("aria-label") ?? el.textContent)?.startsWith(label));
    if (!match) throw new Error(`No button starting with "${label}"`);
    return match as HTMLButtonElement;
  };
  const click = (label: string) => act(() => button(label).click());
  return { button, click };
}

function mountPartyStep(scenarioFilter: SetupScenarioFilter = SETUP_FILTER_HOTSEAT) {
  const launched: GameConfig[] = [];
  const dom = mountInDom(
    <SetupScreen
      scenarioFilter={scenarioFilter}
      onComplete={(config) => launched.push(config)}
    />
  );
  const controls = setupControls(dom);
  controls.click("Take your seats");
  return { dom, launched, ...controls };
}

describe("The Lost Relic (Competitive)", () => {
  it("selects a map and preset for each supported player count", () => {
    expect(getSetupScenarioLaunchConfig(SCENARIO_LOST_RELIC_COMPETITIVE, 1)).toBeUndefined();
    for (const [count, scenarioId, tileCount] of [
      [2, SCENARIO_LOST_RELIC_COMPETITIVE_2P, 10],
      [3, SCENARIO_LOST_RELIC_COMPETITIVE_3P, 13],
      [4, SCENARIO_LOST_RELIC_COMPETITIVE_4P, 16],
    ] as const) {
      const launch = getSetupScenarioLaunchConfig(SCENARIO_LOST_RELIC_COMPETITIVE, count);
      expect(launch?.scenarioId).toBe(scenarioId);
      expect(getSetupScenarioMap(SCENARIO_LOST_RELIC_COMPETITIVE, count)).toHaveLength(tileCount);
    }
  });

  it("merges required Tezla with manual expansions and clears unavailable heroes on switching", () => {
    const launches: GameConfig[] = [];
    const dom = mountInDom(
      <SetupScreen scenarioFilter={SETUP_FILTER_HOTSEAT} onComplete={(config) => launches.push(config)} />
    );
    const { click, button } = setupControls(dom);
    try {
      click("The Lost Legion");
      click(VARIANT_LABEL_RANDOM_CITIES);
      click("The Lost Relic");
      expect(button("Shades of Tezla").disabled).toBe(true);
      expect(button("Shades of Tezla").getAttribute("aria-pressed")).toBe("true");
      expect(dom.container.textContent).not.toContain("City level");
      expect(dom.container.textContent).not.toContain(VARIANT_LABEL_RANDOM_CITIES);
      click("Take your seats");
      click("Braevalar");
      click("Wolfhawk");
      click("Review the muster");
      expect(dom.container.textContent).toContain("The Lost Legion, Shades of Tezla");
      click("March out");
      expect(launches[0]?.enabledExpansions).toEqual([EXPANSION_LOST_LEGION, EXPANSION_SHADES_OF_TEZLA]);
      expect(launches[0]?.randomCities).toBeUndefined();
      expect(launches[0]?.cityLevel).toBeUndefined();
      click("IAdventure");
      click("Full Conquest");
      expect(button("Shades of Tezla").getAttribute("aria-pressed")).toBe("false");
      click("Take your seats");
      expect(dom.container.textContent).not.toContain("Braevalar");
      expect(button("Review the muster").disabled).toBe(true);
      click("Arythea");
      click("Review the muster");
      click("March out");
      expect(launches[1]?.heroIds).toEqual([HERO_ARYTHEA, HERO_WOLFHAWK]);
      expect(launches[1]?.enabledExpansions).toEqual([EXPANSION_LOST_LEGION]);
    } finally {
      dom.unmount();
    }
  });

  it("lets the host choose Braevalar without a manual expansion selector", () => {
    const created: CreateOnlineRoomParams[] = [];
    const dom = mountInDom(
      <SetupScreen mode={SETUP_MODE_CREATE_ONLINE} onCreateOnlineRoom={(params) => void created.push(params)} />
    );
    const { click } = setupControls(dom);
    try {
      click("The Lost Relic");
      click("Choose your hero");
      click("Braevalar");
      click("Create room");
      expect(created).toEqual([{
        playerCount: 2, scenarioId: SCENARIO_LOST_RELIC_COMPETITIVE_2P, heroId: HERO_BRAEVALAR,
      }]);
    } finally {
      dom.unmount();
    }
  });
});

describe("The Lost Relic (Cooperative & Solo)", () => {
  it("selects cooperative and solo launch configs and map sizes", () => {
    expect(getSetupScenarioLaunchConfig(SCENARIO_LOST_RELIC_COOP, 1)).toBeUndefined();
    for (const [count, scenarioId, tileCount] of [
      [2, SCENARIO_LOST_RELIC_COOP_2P, 13],
      [3, SCENARIO_LOST_RELIC_COOP_3P, 16],
      [4, SCENARIO_LOST_RELIC_COOP_4P, 19],
    ] as const) {
      expect(getSetupScenarioLaunchConfig(SCENARIO_LOST_RELIC_COOP, count)?.scenarioId).toBe(scenarioId);
      expect(getSetupScenarioMap(SCENARIO_LOST_RELIC_COOP, count)).toHaveLength(tileCount);
    }
    expect(getSetupScenarioLaunchConfig(SCENARIO_LOST_RELIC_SOLO, 1)?.scenarioId).toBe(SCENARIO_LOST_RELIC_SOLO);
    expect(getSetupScenarioMap(SCENARIO_LOST_RELIC_SOLO, 1)).toHaveLength(10);
  });

  it("maps 5p competitive and 4p coop scenarios and auto-enables Lost Legion / Wolfhawk", () => {
    expect(getSetupScenarioMap("full_conquest", 5)).toHaveLength(23);
    expect(getSetupScenarioMap("blitz_conquest", 5)).toHaveLength(21);
    expect(getSetupScenarioMap("full_cooperation", 4)).toHaveLength(22);

    const dom = mountInDom(
      <SetupScreen scenarioFilter={SETUP_FILTER_HOTSEAT} onComplete={() => {}} />
    );
    const { click, button } = setupControls(dom);
    try {
      click("Full Conquest");
      expect(button("The Lost Legion").disabled).toBe(false);
      click("5");
      expect(button("The Lost Legion").disabled).toBe(true);
      expect(button("The Lost Legion").getAttribute("aria-pressed")).toBe("true");
      click("Take your seats");
      click("Wolfhawk");
      expect(dom.container.textContent).toContain("Wolfhawk");
      click("IAdventure");
      click("4");
      expect(button("The Lost Legion").disabled).toBe(false);
      expect(button("The Lost Legion").getAttribute("aria-pressed")).toBe("false");
      click("Take your seats");
      expect(dom.container.textContent).not.toContain("Wolfhawk");
    } finally {
      dom.unmount();
    }

    const created: CreateOnlineRoomParams[] = [];
    const onlineDom = mountInDom(
      <SetupScreen
        mode={SETUP_MODE_CREATE_ONLINE}
        onCreateOnlineRoom={(params) => void created.push(params)}
      />
    );
    const onlineControls = setupControls(onlineDom);
    try {
      onlineControls.click("Full Conquest");
      onlineControls.click("5");
      onlineControls.click("Choose your hero");
      onlineControls.click("Wolfhawk");
      onlineControls.click("Create room");
      expect(created).toEqual([
        {
          playerCount: 5,
          scenarioId: SCENARIO_FULL_CONQUEST_5P,
          heroId: HERO_WOLFHAWK,
        },
      ]);
    } finally {
      onlineDom.unmount();
    }
  });
  it("enables Lost Legion only at 4p coop and clears Wolfhawk when switching 4p -> 3p", () => {
    const dom = mountInDom(
      <SetupScreen scenarioFilter={SETUP_FILTER_HOTSEAT} onComplete={() => {}} />
    );
    const { click, button } = setupControls(dom);
    try {
      click("The Lost Relic (Cooperative)");
      expect(dom.container.textContent).not.toContain(VARIANT_LABEL_RANDOM_CITIES);
      expect(button("Shades of Tezla").disabled).toBe(true);
      expect(button("Shades of Tezla").getAttribute("aria-pressed")).toBe("true");
      expect(button("The Lost Legion").disabled).toBe(false);
      click("4");
      expect(button("The Lost Legion").disabled).toBe(true);
      expect(button("The Lost Legion").getAttribute("aria-pressed")).toBe("true");
      click("Take your seats");
      click("Wolfhawk");
      expect(dom.container.textContent).toContain("Wolfhawk");
      click("IAdventure");
      click("3");
      expect(button("The Lost Legion").disabled).toBe(false);
      expect(button("The Lost Legion").getAttribute("aria-pressed")).toBe("false");
      click("Take your seats");
      expect(dom.container.textContent).not.toContain("Wolfhawk");
    } finally {
      dom.unmount();
    }
  });

  it("hides random cities and locks Shades of Tezla for solo Lost Relic", () => {
    const dom = mountInDom(
      <SetupScreen scenarioFilter={SETUP_FILTER_SOLO} onComplete={() => {}} />
    );
    const { click, button } = setupControls(dom);
    try {
      click("The Lost Relic (Solo)");
      expect(dom.container.textContent).not.toContain(VARIANT_LABEL_RANDOM_CITIES);
      expect(button("Shades of Tezla").disabled).toBe(true);
      expect(button("Shades of Tezla").getAttribute("aria-pressed")).toBe("true");
    } finally {
      dom.unmount();
    }
  });
});

describe("solo party step", () => {
  it("launches with the hero picked last", () => {
    const { dom, click, launched } = mountPartyStep(SETUP_FILTER_SOLO);
    try {
      click("Arythea");
      click("Tovak");
      click("Review the muster");
      click("March out");
      expect(launched.map((config) => config.heroIds)).toEqual([[HERO_TOVAK]]);
    } finally {
      dom.unmount();
    }
  });

  it("goes back to the hero the keyboard is on when the pointer leaves another", () => {
    const { dom, button } = mountPartyStep(SETUP_FILTER_SOLO);
    const introduced = () => dom.query("h1")?.textContent;
    const pointer = (type: "mouseover" | "mouseout", label: string) =>
      act(() => {
        const MouseEvent = dom.happyWindow.MouseEvent;
        button(label).dispatchEvent(new MouseEvent(type, { bubbles: true }) as unknown as Event);
      });
    try {
      act(() => button("Goldyx").focus());
      expect(introduced()).toBe("Goldyx");
      pointer("mouseover", "Tovak");
      expect(introduced()).toBe("Tovak");
      pointer("mouseout", "Tovak");
      expect(introduced()).toBe("Goldyx");
      act(() => button("Goldyx").blur());
      expect(introduced()).toBe("Arythea");
    } finally {
      dom.unmount();
    }
  });
});

describe("creating an online room", () => {
  it("holds the hero and the steps still until the room exists", () => {
    const requested: CreateOnlineRoomParams[] = [];
    const screen = (isCreatingRoom: boolean) => (
      <SetupScreen
        mode={SETUP_MODE_CREATE_ONLINE}
        isCreatingRoom={isCreatingRoom}
        onCreateOnlineRoom={(params) => void requested.push(params)}
      />
    );
    const dom = mountInDom(screen(false));
    const { button, click } = setupControls(dom);
    try {
      click("Choose your hero");
      click("Goldyx");
      click("Create room");
      expect(requested.map((params) => params.heroId)).toEqual([HERO_GOLDYX]);

      dom.render(screen(true));
      expect(button("Tovak").disabled).toBe(true);
      expect(button("IAdventure").disabled).toBe(true);

      dom.render(screen(false));
      expect(button("Tovak").disabled).toBe(false);
      expect(button("IAdventure").disabled).toBe(false);
    } finally {
      dom.unmount();
    }
  });
});

describe("hotseat party step", () => {
  it("lets the last player switch hero once every seat is filled", () => {
    const { dom, click, launched } = mountPartyStep();
    try {
      click("Goldyx");
      click("Tovak");
      click("Arythea");
      click("Review the muster");
      click("March out");
      expect(launched.map((config) => config.heroIds)).toEqual([[HERO_GOLDYX, HERO_ARYTHEA]]);
    } finally {
      dom.unmount();
    }
  });

  it("keeps the same player choosing when the current step is clicked", () => {
    const { dom, click, launched } = mountPartyStep();
    try {
      click("Goldyx");
      click("Tovak");
      click("IIParty");
      click("Arythea");
      click("Review the muster");
      click("March out");
      expect(launched.map((config) => config.heroIds)).toEqual([[HERO_GOLDYX, HERO_ARYTHEA]]);
    } finally {
      dom.unmount();
    }
  });

  it("introduces the hero in the seat the keyboard is on", () => {
    const { dom, button, click } = mountPartyStep();
    const introduced = () => dom.query("h1")?.textContent;
    try {
      click("Goldyx");
      click("Tovak");
      expect(introduced()).toBe("Tovak");
      act(() => button("Player 1").focus());
      expect(introduced()).toBe("Goldyx");
      act(() => button("Player 1").blur());
      expect(introduced()).toBe("Tovak");
    } finally {
      dom.unmount();
    }
  });

  it("keeps the keyboard on a seat after clearing it", () => {
    const { dom, button, click } = mountPartyStep();
    try {
      click("Goldyx");
      click("Tovak");
      act(() => button("Clear Player 1's hero").focus());
      click("Clear Player 1's hero");
      expect(document.activeElement?.textContent).toStartWith("Player 1");
      expect(dom.query("h1")?.textContent).toBe("Arythea");
    } finally {
      dom.unmount();
    }
  });

  it("locks the March step again when a seat is cleared", () => {
    const { dom, button, click } = mountPartyStep();
    try {
      click("Goldyx");
      click("Tovak");
      click("Review the muster");
      click("IIParty");
      expect(button("IIIMarch").disabled).toBe(false);

      click("Clear Player 1's hero");
      expect(button("IIIMarch").disabled).toBe(true);

      click("Norowas");
      expect(button("IIIMarch").disabled).toBe(false);
    } finally {
      dom.unmount();
    }
  });
});

describe("day / night sequence setup", () => {
  it("hides the Day/Night selector on training drills and edits/launches a custom pattern", () => {
    const launched: GameConfig[] = [];
    const dom = mountInDom(
      <SetupScreen
        scenarioFilter={SETUP_FILTER_SOLO}
        onComplete={(config) => launched.push(config)}
      />
    );
    const { button, click } = setupControls(dom);
    try {
      // Full scenario shows Day / Night selector.
      expect(dom.query('[aria-label="Day / Night"]')).not.toBeNull();

      // Switching to a training drill hides Day / Night selector.
      click("Wedge of Exploration");
      expect(dom.query('[aria-label="Day / Night"]')).toBeNull();

      // Back to Solo Conquest (6 rounds): select Custom, verify default [day, day, night].
      click("Solo Conquest");
      expect(dom.query('[aria-label="Day / Night"]')).not.toBeNull();
      click("Custom");

      expect(dom.queryAll(".setup-day-night__slot")).toHaveLength(3);
      expect(dom.query(".setup-day-night__preview")?.getAttribute("role")).toBe("img");
      expect(dom.query(".setup-day-night__preview")?.getAttribute("aria-label")).toBe(
        "Round preview: Day, Day, Night, Day, Day, Night"
      );

      // Toggle slot 1 from Day -> Night: pattern becomes [night, day, night].
      click("Pattern slot 1: Day");
      expect(dom.query(".setup-day-night__preview")?.getAttribute("aria-label")).toBe(
        "Round preview: Night, Day, Night, Night, Day, Night"
      );

      // Remove down to 1 disables remove button; add up to 16 disables add button.
      click("Remove pattern slot");
      click("Remove pattern slot");
      expect(dom.queryAll(".setup-day-night__slot")).toHaveLength(1);
      expect(button("Remove pattern slot").disabled).toBe(true);

      for (let i = 1; i < MAX_CUSTOM_DAY_NIGHT_PATTERN_LEN; i++) {
        click("Add pattern slot");
      }
      expect(dom.queryAll(".setup-day-night__slot")).toHaveLength(
        MAX_CUSTOM_DAY_NIGHT_PATTERN_LEN
      );
      expect(button("Add pattern slot").disabled).toBe(true);

      // Trim back to 2 slots ([night, day]) and verify MarchReview + launch config.
      for (let i = 0; i < MAX_CUSTOM_DAY_NIGHT_PATTERN_LEN - 2; i++) {
        click("Remove pattern slot");
      }
      click("Take your seats");
      click("Arythea");
      click("Review the muster");
      expect(dom.container.textContent).toContain("Custom (Night, Day)");

      click("March out");
      expect(launched).toHaveLength(1);
      expect(launched[0]?.dayNightSequence).toEqual({
        mode: DAY_NIGHT_MODE_CUSTOM,
        pattern: [TIME_OF_DAY_NIGHT, TIME_OF_DAY_DAY],
      });
    } finally {
      dom.unmount();
    }
  });

  it("forwards non-standard dayNightSequence when creating an online room", () => {
    const requested: CreateOnlineRoomParams[] = [];
    const dom = mountInDom(
      <SetupScreen
        mode={SETUP_MODE_CREATE_ONLINE}
        onCreateOnlineRoom={(params) => void requested.push(params)}
      />
    );
    const { click } = setupControls(dom);
    try {
      click("All Night");
      click("Choose your hero");
      click("Goldyx");
      click("Create room");
      expect(requested).toEqual([
        {
          playerCount: 2,
          scenarioId: SCENARIO_FULL_CONQUEST_2P,
          heroId: HERO_GOLDYX,
          dayNightSequence: { mode: DAY_NIGHT_MODE_ALL_NIGHT },
        },
      ]);
    } finally {
      dom.unmount();
    }
  });

  it("preserves an edited custom pattern when switching modes and returning from the Party step", () => {
    const dom = mountInDom(<SetupScreen scenarioFilter={SETUP_FILTER_SOLO} onComplete={() => {}} />);
    const { click } = setupControls(dom);
    try {
      click("Solo Conquest");
      click("Custom");
      // Edit default [day, day, night] -> [night, day].
      click("Pattern slot 1: Day");
      click("Remove pattern slot");
      expect(dom.queryAll(".setup-day-night__slot")).toHaveLength(2);

      // Switch away to Standard, visit Party step (unmounting AdventureStep), then return.
      click("Standard");
      click("Take your seats");
      click("IAdventure");
      click("Custom");

      expect(dom.queryAll(".setup-day-night__slot")).toHaveLength(2);
      expect(dom.query(".setup-day-night__preview")?.getAttribute("aria-label")).toBe(
        "Round preview: Night, Day, Night, Day, Night, Day"
      );
    } finally {
      dom.unmount();
    }
  });

  it("selects Night Arrival, previews Night-first rounds, toggles initial mana reroll, and launches with payload", () => {
    const launched: GameConfig[] = [];
    const dom = mountInDom(
      <SetupScreen
        scenarioFilter={SETUP_FILTER_SOLO}
        onComplete={(config) => launched.push(config)}
      />
    );
    const { button, click } = setupControls(dom);
    try {
      click("Solo Conquest");
      click("Night Arrival");

      const rerollButton = button("Reroll starting Gold / Black dice");
      expect(rerollButton.getAttribute("aria-pressed")).toBe("true");
      expect(dom.query(".setup-day-night__preview")?.getAttribute("aria-label")).toBe(
        "Round preview: Night, Day, Night, Day, Night, Day"
      );
      const pips = dom.queryAll(".setup-day-night__pip").map((el) => el.textContent);
      expect(pips).toEqual(["☾", "☀", "☾", "☀", "☾", "☀"]);

      // Verify MarchReview summary and launch payload with default rerollInitialMana: true.
      click("Take your seats");
      click("Arythea");
      click("Review the muster");
      expect(dom.container.textContent).toContain("Night Arrival (reroll Gold/Black)");
      click("March out");
      expect(launched).toHaveLength(1);
      expect(launched[0]?.dayNightSequence).toEqual({
        mode: DAY_NIGHT_MODE_NIGHT_ARRIVAL,
        rerollInitialMana: true,
      });

      // Return to Adventure, toggle rerollInitialMana off, re-verify clicking Night Arrival preserves false,
      // and confirm MarchReview + launch payload reflect rerollInitialMana: false.
      click("IAdventure");
      click("Reroll starting Gold / Black dice");
      expect(button("Reroll starting Gold / Black dice").getAttribute("aria-pressed")).toBe("false");
      click("Night Arrival");
      expect(button("Reroll starting Gold / Black dice").getAttribute("aria-pressed")).toBe("false");

      click("Take your seats");
      click("Review the muster");
      expect(dom.container.textContent).toContain("Night Arrival (standard mana)");
      click("March out");
      expect(launched).toHaveLength(2);
      expect(launched[1]?.dayNightSequence).toEqual({
        mode: DAY_NIGHT_MODE_NIGHT_ARRIVAL,
        rerollInitialMana: false,
      });
    } finally {
      dom.unmount();
    }
  });

  it("selects Darkness is Coming, displays rule note, summarizes in MarchReview, and launches with payload", () => {
    const launched: GameConfig[] = [];
    const dom = mountInDom(
      <SetupScreen
        scenarioFilter={SETUP_FILTER_SOLO}
        onComplete={(config) => launched.push(config)}
      />
    );
    const { button, click } = setupControls(dom);
    try {
      click("Solo Conquest");
      click("Darkness is Coming");

      expect(button("Darkness is Coming").getAttribute("aria-pressed")).toBe("true");
      expect(dom.query(".setup-day-night__note")?.textContent).toBe(
        "Starts at Day. Roll 2 mana dice after each Day round; any black die brings Eternal Night."
      );
      expect(dom.query(".setup-day-night__preview")).toBeNull();
      expect(dom.queryAll(".setup-day-night__slot")).toHaveLength(0);

      click("Take your seats");
      click("Arythea");
      click("Review the muster");
      expect(dom.container.textContent).toContain("Darkness is Coming");

      click("March out");
      expect(launched).toHaveLength(1);
      expect(launched[0]?.dayNightSequence).toEqual({
        mode: DAY_NIGHT_MODE_DARKNESS_IS_COMING,
      });
    } finally {
      dom.unmount();
    }
  });

  it("toggles Balanced Development on Full Cooperation and resets it when switching to Full Conquest", () => {
    const launched: GameConfig[] = [];
    const dom = mountInDom(
      <SetupScreen
        scenarioFilter={SETUP_FILTER_HOTSEAT}
        onComplete={(config) => launched.push(config)}
      />
    );
    const { button, click } = setupControls(dom);
    try {
      // Hidden on competitive scenarios by default.
      click("Full Conquest");
      expect(dom.container.textContent).not.toContain("Balanced Development");

      // Shown and toggleable on Full Cooperation.
      click("Full Cooperation");
      expect(button("Balanced Development").getAttribute("aria-pressed")).toBe("false");
      click("Balanced Development");
      expect(button("Balanced Development").getAttribute("aria-pressed")).toBe("true");

      // Switching back to Full Conquest hides and resets the flag (no leakage on launch).
      click("Full Conquest");
      expect(dom.container.textContent).not.toContain("Balanced Development");
      click("Take your seats");
      click("Arythea");
      click("Tovak");
      click("Review the muster");
      expect(dom.container.textContent).not.toContain("Balanced Development");
      click("March out");
      expect(launched).toHaveLength(1);
      expect(launched[0]?.scenarioId).toBe(SCENARIO_FULL_CONQUEST_2P);
      expect(launched[0]?.balancedDevelopment).toBeUndefined();

      // Re-selecting Full Cooperation starts with Balanced Development reset to false,
      // and toggling it on surfaces Variant in MarchReview and launches with balancedDevelopment: true.
      click("IAdventure");
      click("Full Cooperation");
      expect(button("Balanced Development").getAttribute("aria-pressed")).toBe("false");
      click("Balanced Development");
      click("Take your seats");
      click("Review the muster");
      expect(dom.query('[data-testid="march-active-rules"]')?.textContent).toContain(
        "Balanced Development"
      );
      click("March out");
      expect(launched).toHaveLength(2);
      expect(launched[1]?.scenarioId).toBe(SCENARIO_FULL_COOPERATION_2P);
      expect(launched[1]?.balancedDevelopment).toBe(true);
    } finally {
      dom.unmount();
    }
  });

  it("forwards balancedDevelopment when creating an online Full Cooperation room", () => {
    const created: unknown[] = [];
    const dom = mountInDom(
      <SetupScreen
        mode={SETUP_MODE_CREATE_ONLINE}
        onCreateOnlineRoom={(params) => {
          created.push(params);
        }}
      />
    );
    const { button, click } = setupControls(dom);
    try {
      click("Full Cooperation");
      click("Balanced Development");
      expect(button("Balanced Development").getAttribute("aria-pressed")).toBe("true");
      click("Choose your hero");
      click("Arythea");
      click("Create room");
      expect(created).toEqual([
        {
          playerCount: 2,
          scenarioId: SCENARIO_FULL_COOPERATION_2P,
          heroId: HERO_ARYTHEA,
          balancedDevelopment: true,
        },
      ]);
    } finally {
      dom.unmount();
    }
  });

  it("toggles Revealed Map on Conquer and Hold and launches the revealed scenario variant", () => {
    const launched: GameConfig[] = [];
    const dom = mountInDom(
      <SetupScreen
        scenarioFilter={SETUP_FILTER_HOTSEAT}
        onComplete={(config) => launched.push(config)}
      />
    );
    const { button, click } = setupControls(dom);
    try {
      click("Full Conquest");
      expect(dom.container.textContent).not.toContain("Revealed Map");

      click("Conquer and Hold");
      expect(button("Revealed Map").getAttribute("aria-pressed")).toBe("false");
      click("Revealed Map");
      expect(button("Revealed Map").getAttribute("aria-pressed")).toBe("true");
      click("Take your seats");
      click("Arythea");
      click("Tovak");
      click("Review the muster");
      click("March out");
      expect(launched).toHaveLength(1);
      expect(launched[0]?.scenarioId).toBe(SCENARIO_CONQUER_AND_HOLD_2P_REVEALED);
    } finally {
      dom.unmount();
    }
  });

  it("gates createGameConfigForSetup justFameVariant on Shades of Tezla", () => {
    const soloLaunch = getSetupScenarioLaunchConfig("solo_conquest", 1)!;
    const withoutSot = createGameConfigForSetup(
      1,
      [HERO_ARYTHEA],
      soloLaunch,
      [EXPANSION_LOST_LEGION],
      undefined,
      false,
      true
    );
    expect(withoutSot?.justFameVariant).toBeUndefined();

    const withSotOff = createGameConfigForSetup(
      1,
      [HERO_ARYTHEA],
      soloLaunch,
      [EXPANSION_SHADES_OF_TEZLA],
      undefined,
      false,
      false
    );
    expect(withSotOff?.justFameVariant).toBeUndefined();

    const withSotOn = createGameConfigForSetup(
      1,
      [HERO_ARYTHEA],
      soloLaunch,
      [EXPANSION_SHADES_OF_TEZLA],
      undefined,
      false,
      true
    );
    expect(withSotOn?.justFameVariant).toBe(true);
  });

  it("shows Just Fame only with Shades of Tezla, resets on deselect, and summarizes in MarchReview", () => {
    const launched: GameConfig[] = [];
    const dom = mountInDom(
      <SetupScreen
        scenarioFilter={SETUP_FILTER_SOLO}
        onComplete={(config) => launched.push(config)}
      />
    );
    const { button, click } = setupControls(dom);
    try {
      // Hidden until Shades of Tezla is enabled.
      expect(dom.container.textContent).not.toContain("Just Fame (no faction tokens)");

      click("Shades of Tezla");
      expect(button("Just Fame (no faction tokens)").getAttribute("aria-pressed")).toBe("false");
      click("Just Fame (no faction tokens)");
      expect(button("Just Fame (no faction tokens)").getAttribute("aria-pressed")).toBe("true");

      // Disabling Shades of Tezla clears Just Fame so no stale flag leaks into GameConfig.
      click("Shades of Tezla");
      expect(dom.container.textContent).not.toContain("Just Fame (no faction tokens)");
      click("Take your seats");
      click("Arythea");
      click("Review the muster");
      expect(dom.container.textContent).not.toContain("Just Fame (no faction tokens)");
      click("March out");
      expect(launched).toHaveLength(1);
      expect(launched[0]?.justFameVariant).toBeUndefined();

      // Re-enabling Shades of Tezla starts with Just Fame reset to false.
      click("IAdventure");
      click("Shades of Tezla");
      expect(button("Just Fame (no faction tokens)").getAttribute("aria-pressed")).toBe("false");
      click("Just Fame (no faction tokens)");
      click("Take your seats");
      click("Review the muster");
      expect(dom.query('[data-testid="march-active-rules"]')?.textContent).toContain(
        "Just Fame (no faction tokens)"
      );
      click("March out");
      expect(launched).toHaveLength(2);
      expect(launched[1]?.justFameVariant).toBe(true);
    } finally {
      dom.unmount();
    }
  });

  it("propagates randomCities through createGameConfigForSetup, local setup/MarchReview, and online room creation", () => {
    const soloLaunch = getSetupScenarioLaunchConfig("solo_conquest", 1)!;
    const offConfig = createGameConfigForSetup(
      1,
      [HERO_ARYTHEA],
      soloLaunch,
      [],
      undefined,
      false,
      false,
      undefined,
      false
    );
    expect(offConfig?.randomCities).toBeUndefined();

    const onConfig = createGameConfigForSetup(
      1,
      [HERO_ARYTHEA],
      soloLaunch,
      [],
      undefined,
      false,
      false,
      undefined,
      true
    );
    expect(onConfig?.randomCities).toBe(true);

    // Local flow: toggle on, verify MarchReview displays label, launch with randomCities: true.
    const launched: GameConfig[] = [];
    const localDom = mountInDom(
      <SetupScreen
        scenarioFilter={SETUP_FILTER_SOLO}
        onComplete={(config) => launched.push(config)}
      />
    );
    const localControls = setupControls(localDom);
    try {
      expect(localControls.button(VARIANT_LABEL_RANDOM_CITIES).getAttribute("aria-pressed")).toBe(
        "false"
      );
      localControls.click(VARIANT_LABEL_RANDOM_CITIES);
      expect(localControls.button(VARIANT_LABEL_RANDOM_CITIES).getAttribute("aria-pressed")).toBe(
        "true"
      );
      localControls.click("Take your seats");
      localControls.click("Arythea");
      localControls.click("Review the muster");
      expect(localDom.query('[data-testid="march-active-rules"]')?.textContent).toContain(
        VARIANT_LABEL_RANDOM_CITIES
      );
      localControls.click("March out");
      expect(launched).toHaveLength(1);
      expect(launched[0]?.randomCities).toBe(true);
    } finally {
      localDom.unmount();
    }

    // Online create flow: toggle on, verify onCreateOnlineRoom receives randomCities: true.
    const created: CreateOnlineRoomParams[] = [];
    const onlineDom = mountInDom(
      <SetupScreen
        mode={SETUP_MODE_CREATE_ONLINE}
        onCreateOnlineRoom={(params) => {
          created.push(params);
        }}
      />
    );
    const onlineControls = setupControls(onlineDom);
    try {
      onlineControls.click(VARIANT_LABEL_RANDOM_CITIES);
      onlineControls.click("Choose your hero");
      onlineControls.click("Arythea");
      onlineControls.click("Create room");
      expect(created).toHaveLength(1);
      expect(created[0]?.randomCities).toBe(true);
    } finally {
      onlineDom.unmount();
    }
  });

  it("propagates randomTileOrientation through createGameConfigForSetup, local setup/MarchReview, and online room creation", () => {
    const soloLaunch = getSetupScenarioLaunchConfig("solo_conquest", 1)!;
    const offConfig = createGameConfigForSetup(
      1,
      [HERO_ARYTHEA],
      soloLaunch,
      [],
      undefined,
      false,
      false,
      undefined,
      false,
      false
    );
    expect(offConfig?.randomTileOrientation).toBeUndefined();

    const onConfig = createGameConfigForSetup(
      1,
      [HERO_ARYTHEA],
      soloLaunch,
      [],
      undefined,
      false,
      false,
      undefined,
      false,
      true
    );
    expect(onConfig?.randomTileOrientation).toBe(true);

    // Local flow: toggle on, verify MarchReview displays label, launch with randomTileOrientation: true.
    const launched: GameConfig[] = [];
    const localDom = mountInDom(
      <SetupScreen
        scenarioFilter={SETUP_FILTER_SOLO}
        onComplete={(config) => launched.push(config)}
      />
    );
    const localControls = setupControls(localDom);
    try {
      expect(
        localControls.button(VARIANT_LABEL_RANDOM_TILE_ORIENTATION).getAttribute("aria-pressed")
      ).toBe("false");
      localControls.click(VARIANT_LABEL_RANDOM_TILE_ORIENTATION);
      expect(
        localControls.button(VARIANT_LABEL_RANDOM_TILE_ORIENTATION).getAttribute("aria-pressed")
      ).toBe("true");
      localControls.click("Take your seats");
      localControls.click("Arythea");
      localControls.click("Review the muster");
      expect(localDom.query('[data-testid="march-active-rules"]')?.textContent).toContain(
        VARIANT_LABEL_RANDOM_TILE_ORIENTATION
      );
      localControls.click("March out");
      expect(launched).toHaveLength(1);
      expect(launched[0]?.randomTileOrientation).toBe(true);
    } finally {
      localDom.unmount();
    }

    // Online create flow: toggle on, verify onCreateOnlineRoom receives randomTileOrientation: true.
    const created: CreateOnlineRoomParams[] = [];
    const onlineDom = mountInDom(
      <SetupScreen
        mode={SETUP_MODE_CREATE_ONLINE}
        onCreateOnlineRoom={(params) => {
          created.push(params);
        }}
      />
    );
    const onlineControls = setupControls(onlineDom);
    try {
      onlineControls.click(VARIANT_LABEL_RANDOM_TILE_ORIENTATION);
      onlineControls.click("Choose your hero");
      onlineControls.click("Arythea");
      onlineControls.click("Create room");
      expect(created).toHaveLength(1);
      expect(created[0]?.randomTileOrientation).toBe(true);
    } finally {
      onlineDom.unmount();
    }
  });

  it("propagates ambushVariant through createGameConfigForSetup, local setup/MarchReview, and online room creation", () => {
    const soloLaunch = getSetupScenarioLaunchConfig("solo_conquest", 1)!;
    const offConfig = createGameConfigForSetup(
      1,
      [HERO_ARYTHEA],
      soloLaunch,
      [],
      undefined,
      false,
      false,
      undefined,
      false,
      false,
      false
    );
    expect(offConfig?.ambushVariant).toBeUndefined();

    const onConfig = createGameConfigForSetup(
      1,
      [HERO_ARYTHEA],
      soloLaunch,
      [],
      undefined,
      false,
      false,
      undefined,
      false,
      false,
      true
    );
    expect(onConfig?.ambushVariant).toBe(true);

    // Local flow: toggle on, verify MarchReview displays label, launch with ambushVariant: true.
    const launched: GameConfig[] = [];
    const localDom = mountInDom(
      <SetupScreen
        scenarioFilter={SETUP_FILTER_SOLO}
        onComplete={(config) => launched.push(config)}
      />
    );
    const localControls = setupControls(localDom);
    try {
      expect(localControls.button(VARIANT_LABEL_AMBUSH).getAttribute("aria-pressed")).toBe("false");
      localControls.click(VARIANT_LABEL_AMBUSH);
      expect(localControls.button(VARIANT_LABEL_AMBUSH).getAttribute("aria-pressed")).toBe("true");
      localControls.click("Take your seats");
      localControls.click("Arythea");
      localControls.click("Review the muster");
      expect(localDom.query('[data-testid="march-active-rules"]')?.textContent).toContain(
        VARIANT_LABEL_AMBUSH_FULL
      );
      localControls.click("March out");
      expect(launched).toHaveLength(1);
      expect(launched[0]?.ambushVariant).toBe(true);
    } finally {
      localDom.unmount();
    }

    // Online create flow: toggle on, verify onCreateOnlineRoom receives ambushVariant: true.
    const created: CreateOnlineRoomParams[] = [];
    const onlineDom = mountInDom(
      <SetupScreen
        mode={SETUP_MODE_CREATE_ONLINE}
        onCreateOnlineRoom={(params) => {
          created.push(params);
        }}
      />
    );
    const onlineControls = setupControls(onlineDom);
    try {
      onlineControls.click(VARIANT_LABEL_AMBUSH);
      onlineControls.click("Choose your hero");
      onlineControls.click("Arythea");
      onlineControls.click("Create room");
      expect(created).toHaveLength(1);
      expect(created[0]?.ambushVariant).toBe(true);
    } finally {
      onlineDom.unmount();
    }
  });

  it("propagates pursuitVariant through createGameConfigForSetup, local setup/MarchReview, and online room creation", () => {
    const soloLaunch = getSetupScenarioLaunchConfig("solo_conquest", 1)!;
    const offConfig = createGameConfigForSetup(
      1,
      [HERO_ARYTHEA],
      soloLaunch,
      [],
      undefined,
      false,
      false,
      undefined,
      false,
      false,
      false,
      false
    );
    expect(offConfig?.pursuitVariant).toBeUndefined();

    const onConfig = createGameConfigForSetup(
      1,
      [HERO_ARYTHEA],
      soloLaunch,
      [],
      undefined,
      false,
      false,
      undefined,
      false,
      false,
      false,
      true
    );
    expect(onConfig?.pursuitVariant).toBe(true);

    // Local flow: toggle on, verify MarchReview displays label, launch with pursuitVariant: true.
    const launched: GameConfig[] = [];
    const localDom = mountInDom(
      <SetupScreen
        scenarioFilter={SETUP_FILTER_SOLO}
        onComplete={(config) => launched.push(config)}
      />
    );
    const localControls = setupControls(localDom);
    try {
      expect(localControls.button(VARIANT_PURSUIT_LABEL).getAttribute("aria-pressed")).toBe(
        "false"
      );
      localControls.click(VARIANT_PURSUIT_LABEL);
      expect(localControls.button(VARIANT_PURSUIT_LABEL).getAttribute("aria-pressed")).toBe("true");
      localControls.click("Take your seats");
      localControls.click("Arythea");
      localControls.click("Review the muster");
      expect(localDom.query('[data-testid="march-active-rules"]')?.textContent).toContain(
        VARIANT_PURSUIT_LABEL
      );
      localControls.click("March out");
      expect(launched).toHaveLength(1);
      expect(launched[0]?.pursuitVariant).toBe(true);
    } finally {
      localDom.unmount();
    }

    // Online create flow: toggle on, verify onCreateOnlineRoom receives pursuitVariant: true.
    const created: CreateOnlineRoomParams[] = [];
    const onlineDom = mountInDom(
      <SetupScreen
        mode={SETUP_MODE_CREATE_ONLINE}
        onCreateOnlineRoom={(params) => {
          created.push(params);
        }}
      />
    );
    const onlineControls = setupControls(onlineDom);
    try {
      onlineControls.click(VARIANT_PURSUIT_LABEL);
      onlineControls.click("Choose your hero");
      onlineControls.click("Arythea");
      onlineControls.click("Create room");
      expect(created).toHaveLength(1);
      expect(created[0]?.pursuitVariant).toBe(true);
    } finally {
      onlineDom.unmount();
    }
  });

  it("validates cityLevel bounds in createGameConfigForSetup", () => {
    const soloLaunch = getSetupScenarioLaunchConfig("solo_conquest", 1)!;
    expect(
      createGameConfigForSetup(1, [HERO_ARYTHEA], soloLaunch, [], undefined, false, false, 0)
    ).toBeNull();
    expect(
      createGameConfigForSetup(1, [HERO_ARYTHEA], soloLaunch, [], undefined, false, false, 12)
    ).toBeNull();
    expect(
      createGameConfigForSetup(1, [HERO_ARYTHEA], soloLaunch, [], undefined, false, false, 1.5)
    ).toBeNull();
    expect(
      createGameConfigForSetup(1, [HERO_ARYTHEA], soloLaunch, [], undefined, false, false, 1)?.cityLevel
    ).toBe(1);
    expect(
      createGameConfigForSetup(1, [HERO_ARYTHEA], soloLaunch, [], undefined, false, false, 11)?.cityLevel
    ).toBe(11);
    expect(
      createGameConfigForSetup(1, [HERO_ARYTHEA], soloLaunch, [], undefined, false, false, undefined)?.cityLevel
    ).toBeUndefined();
  });

  it("shows City level stepper on Conquest scenarios, resets on scenario switch, and summarizes in MarchReview", () => {
    const launched: GameConfig[] = [];
    const dom = mountInDom(
      <SetupScreen onComplete={(config) => launched.push(config)} />
    );
    const { button, click } = setupControls(dom);
    try {
      // Hidden on First Reconnaissance (cities cannot be entered).
      expect(dom.container.textContent).not.toContain("City level");

      // Shown on Full Conquest with default 4; step up to 6 and verify MarchReview.
      click("Full Conquest");
      expect(button("Default (4)").getAttribute("aria-pressed")).toBe("true");
      const inc = dom.container.querySelector(
        'button[aria-label="Increase city level"]'
      ) as HTMLButtonElement;
      act(() => {
        inc.click();
      });
      act(() => {
        inc.click();
      });
      expect(button("Default (4)").getAttribute("aria-pressed")).toBe("false");
      expect(dom.container.textContent).toContain("Level 6");

      // Switch to First Reconnaissance -> control hidden and stale override cleared.
      click("First Reconnaissance");
      expect(dom.container.textContent).not.toContain("City level");
      click("Take your seats");
      click("Arythea");
      click("Review the muster");
      expect(dom.container.innerHTML).not.toContain("<dt>Cities</dt>");
      click("March out");
      expect(launched).toHaveLength(1);
      expect(launched[0]?.cityLevel).toBeUndefined();

      // Switch to Solo Conquest -> reset to Default (5 / 8); clamp to 11 then back to Default.
      click("IAdventure");
      click("Solo Conquest");
      expect(button("Default (5 / 8)").getAttribute("aria-pressed")).toBe("true");
      const incSolo = () =>
        (
          dom.container.querySelector(
            'button[aria-label="Increase city level"]'
          ) as HTMLButtonElement
        );
      for (let i = 0; i < 6; i++) {
        act(() => {
          incSolo().click();
        });
      }
      expect(dom.container.textContent).toContain("Level 11");
      expect(incSolo().disabled).toBe(true);
      const decSolo = dom.container.querySelector(
        'button[aria-label="Decrease city level"]'
      ) as HTMLButtonElement;
      expect(decSolo.disabled).toBe(false);

      click("Take your seats");
      click("Review the muster");
      expect(dom.container.innerHTML).toContain("<dt>Cities</dt><dd>Level 11</dd>");
      click("March out");
      expect(launched).toHaveLength(2);
      expect(launched[1]?.cityLevel).toBe(11);

      // Clicking Default clears the override back to undefined.
      click("IAdventure");
      click("Default (5 / 8)");
      expect(button("Default (5 / 8)").getAttribute("aria-pressed")).toBe("true");
      click("Take your seats");
      click("Review the muster");
      expect(dom.container.innerHTML).not.toContain("<dt>Cities</dt>");
      click("March out");
      expect(launched).toHaveLength(3);
      expect(launched[2]?.cityLevel).toBeUndefined();
    } finally {
      dom.unmount();
    }
  });

  it("gates Control Over the Offers strictly to 1p local setup across 1p -> 2p -> 1p", () => {
    const launched: GameConfig[] = [];
    const dom = mountInDom(
      <SetupScreen onComplete={(config) => launched.push(config)} />
    );
    const { button, click } = setupControls(dom);
    try {
      // 1p: Solo Conquest displays the toggle, initially off.
      click("Solo Conquest");
      expect(button(VARIANT_LABEL_CONTROL_OVER_OFFERS).getAttribute("aria-pressed")).toBe("false");

      // Turn it on in 1p.
      click(VARIANT_LABEL_CONTROL_OVER_OFFERS);
      expect(button(VARIANT_LABEL_CONTROL_OVER_OFFERS).getAttribute("aria-pressed")).toBe("true");

      // Switch to 2p (Full Conquest): toggle disappears and hotseat launch omits controlOverOffers.
      click("Full Conquest");
      expect(dom.container.textContent).not.toContain(VARIANT_LABEL_CONTROL_OVER_OFFERS);
      click("Take your seats");
      click("Arythea");
      click("Tovak");
      click("Review the muster");
      expect(dom.container.textContent).not.toContain(VARIANT_LABEL_CONTROL_OVER_OFFERS);
      click("March out");
      expect(launched).toHaveLength(1);
      expect(launched[0]?.controlOverOffers).toBeUndefined();

      // Switch back to 1p (Solo Conquest): toggle reappears and solo launch carries controlOverOffers: true.
      click("IAdventure");
      click("Solo Conquest");
      expect(button(VARIANT_LABEL_CONTROL_OVER_OFFERS).getAttribute("aria-pressed")).toBe("true");
      click("Take your seats");
      click("Review the muster");
      expect(dom.query('[data-testid="march-active-rules"]')?.textContent).toContain(
        VARIANT_LABEL_CONTROL_OVER_OFFERS
      );
      click("March out");
      expect(launched).toHaveLength(2);
      expect(launched[1]?.controlOverOffers).toBe(true);
    } finally {
      dom.unmount();
    }
  });

  it("wires Volkare's Return (Blitz) launch variants, expansion, and difficulty selectors", () => {
    const legendary = VOLKARE_COMBAT_LEVELS[2];
    const thrilling = VOLKARE_RACE_LEVELS[2];
    expect(isVolkareReturnScenario(SCENARIO_VOLKARES_RETURN_BLITZ)).toBe(true);
    expect(getSetupScenarioLaunchConfig(SCENARIO_VOLKARES_RETURN_BLITZ, 1)?.scenarioId).toBe(
      SCENARIO_VOLKARES_RETURN_BLITZ_1P
    );
    expect(getSetupScenarioLaunchConfig(SCENARIO_VOLKARES_RETURN_BLITZ, 2)?.scenarioId).toBe(
      SCENARIO_VOLKARES_RETURN_BLITZ_2P
    );
    expect(getSetupScenarioLaunchConfig(SCENARIO_VOLKARES_RETURN_BLITZ, 3)?.scenarioId).toBe(
      SCENARIO_VOLKARES_RETURN_BLITZ_3P
    );
    expect(getSetupScenarioLaunchConfig(SCENARIO_VOLKARES_RETURN_BLITZ, 4)?.scenarioId).toBe(
      SCENARIO_VOLKARES_RETURN_BLITZ_4P
    );

    const cfg = createGameConfigForSetup(
      4,
      [HERO_ARYTHEA, HERO_TOVAK, HERO_GOLDYX, HERO_WOLFHAWK],
      { scenarioId: SCENARIO_VOLKARES_RETURN_BLITZ_4P },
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
      undefined,
      legendary,
      thrilling
    );
    expect(cfg).not.toBeNull();
    expect(cfg?.enabledExpansions).toContain(EXPANSION_LOST_LEGION);
    expect(cfg?.volkareCombatLevel).toBe(legendary);
    expect(cfg?.volkareRaceLevel).toBe(thrilling);

    const launched: GameConfig[] = [];
    const dom = mountInDom(<SetupScreen onComplete={(c) => launched.push(c)} />);
    const { button, click } = setupControls(dom);
    try {
      click("Volkare's Return (Blitz)");
      expect(dom.container.textContent).toContain("4 rounds");
      expect(button("Heroic").getAttribute("aria-pressed")).toBe("true");
      expect(button("Fair").getAttribute("aria-pressed")).toBe("true");

      click("Legendary");
      click("Thrilling");
      expect(button("Legendary").getAttribute("aria-pressed")).toBe("true");
      expect(button("Thrilling").getAttribute("aria-pressed")).toBe("true");

      click("Take your seats");
      click("Arythea");
      click("Review the muster");
      click("March out");
      expect(launched).toHaveLength(1);
      expect(launched[0]?.scenarioId).toBe(SCENARIO_VOLKARES_RETURN_BLITZ_1P);
      expect(launched[0]?.enabledExpansions).toContain(EXPANSION_LOST_LEGION);
      expect(launched[0]?.volkareCombatLevel).toBe(legendary);
      expect(launched[0]?.volkareRaceLevel).toBe(thrilling);
    } finally {
      dom.unmount();
    }
  });

  it("produces balanced explore-ordered canonical previews and avoids hex overlaps across extreme custom maps", () => {
    const TOUCHING_DIST = 3;
    const hexDist = (a: { q: number; r: number }, b: { q: number; r: number }) => {
      const dq = a.q - b.q;
      const dr = a.r - b.r;
      return Math.max(Math.abs(dq), Math.abs(dr), Math.abs(dq + dr));
    };
    const assertValidExploreOrder = (
      preview: readonly { tileId: string; center: { q: number; r: number } }[],
      shape: typeof MAP_SHAPE_WEDGE | typeof MAP_SHAPE_OPEN3 | typeof MAP_SHAPE_OPEN4 | typeof MAP_SHAPE_OPEN5,
    ) => {
      expect(preview[0]?.center).toEqual({ q: 0, r: 0 });
      expect(isStartingTileId(preview[0]!.tileId as never)).toBe(true);
      const placed: { tileId: string; center: { q: number; r: number } }[] = [preview[0]!];
      let sawCore = false;
      for (let i = 1; i < preview.length; i += 1) {
        const tile = preview[i]!;
        const isCore = !isCountrysideTileId(tile.tileId as never);
        if (isCore) {
          sawCore = true;
        } else {
          // All countryside tiles precede core/city tiles in canonical explore order.
          expect(sawCore).toBe(false);
        }
        const adj = placed.filter((other) => hexDist(other.center, tile.center) === TOUCHING_DIST);
        expect(adj.length).toBeGreaterThanOrEqual(isCore ? 2 : 1);
        if (!isCore && adj.length === 1 && placed.length > 1) {
          const onlyAdj = adj[0]!;
          const adjNeighbors = placed.filter(
            (other) =>
              (other.center.q !== onlyAdj.center.q || other.center.r !== onlyAdj.center.r) &&
              hexDist(other.center, onlyAdj.center) === TOUCHING_DIST,
          );
          expect(adjNeighbors.length).toBeGreaterThanOrEqual(2);
        }
        if (isCore && shape === MAP_SHAPE_WEDGE) {
          // Wedge coastlines lie along NE ray (q + 3*r = 0? No: NE=(1,-3), E=(3,-2))
          // Solve a*(1,-3) + b*(3,-2) = (q,r) => a = (-2q - 3r)/7, b = (3q + r)/7
          const neSteps = (-2 * tile.center.q - 3 * tile.center.r) / 7;
          const eSteps = (3 * tile.center.q + tile.center.r) / 7;
          expect(neSteps).toBeGreaterThan(0);
          expect(eSteps).toBeGreaterThan(0);
        }
        placed.push(tile);
      }
    };

    const cases = [
      { id: SCENARIO_SOLO_CONQUEST, shape: MAP_SHAPE_WEDGE, c: 7, core: 2, city: 2 },
      { id: SCENARIO_FIRST_RECONNAISSANCE_2P, shape: MAP_SHAPE_OPEN3, c: 8, core: 2, city: 1 },
      { id: SCENARIO_FIRST_RECONNAISSANCE_3P, shape: MAP_SHAPE_OPEN4, c: 9, core: 2, city: 1 },
      { id: SCENARIO_FIRST_RECONNAISSANCE_4P, shape: MAP_SHAPE_OPEN5, c: 11, core: 2, city: 1 },
    ] as const;

    for (const { id, shape, c, core, city } of cases) {
      const preview = buildCustomMapPreview(shape, c, core, city);
      expect(preview).toHaveLength(SCENARIO_MAPS[id].length);
      assertValidExploreOrder(preview, shape);
      const covered = new Set<string>();
      for (const tile of preview) {
        for (const offset of TILE_HEX_OFFSETS) {
          const key = `${tile.center.q + offset.q},${tile.center.r + offset.r}`;
          expect(covered.has(key)).toBe(false);
          covered.add(key);
        }
      }
    }

    // Solo Conquest Wedge fills both Row 3 coastlines (3,-9) and (9,-6) so Row 3 has all 4 tiles (zero pinch).
    const soloPreview = buildCustomMapPreview(MAP_SHAPE_WEDGE, 7, 2, 2);
    const soloCoords = new Set(soloPreview.map((t) => `${t.center.q},${t.center.r}`));
    expect(soloCoords.has("3,-9")).toBe(true);
    expect(soloCoords.has("9,-6")).toBe(true);
    expect(soloCoords.has("5,-8")).toBe(true);
    expect(soloCoords.has("7,-7")).toBe(true);

    // 4-player Life and Death (Open 4) forbids cities in the southern column (col 2: i=-2, j=(row+2)/2 => 3*r + 2*q = 14)
    for (const id of [SCENARIO_LIFE_AND_DEATH_COMPETITIVE_4P, SCENARIO_LIFE_AND_DEATH_COOP_4P] as const) {
      const preview = buildCanonicalScenarioPreview(MAP_SHAPE_OPEN4, SCENARIO_MAPS[id], {
        forbiddenCityColumns: OPEN4_LIFE_AND_DEATH_FORBIDDEN_CITY_COLUMNS,
      });
      assertValidExploreOrder(preview, MAP_SHAPE_OPEN4);
      for (const tile of preview) {
        if (!isCityTileId(tile.tileId)) continue;
        // Open map coords: q = -col + 3*j, r = 3*col - 2*j => 2*q + 3*r = 7*col
        const col = (2 * tile.center.q + 3 * tile.center.r) / 7;
        expect(col).not.toBe(2);
      }
    }

    const extremes = [
      [MAP_SHAPE_WEDGE, 2, 0, 1],
      [MAP_SHAPE_WEDGE, 4, 2, 2],
      [MAP_SHAPE_WEDGE, 6, 3, 2],
      [MAP_SHAPE_OPEN3, 3, 4, 4],
      [MAP_SHAPE_OPEN4, 3, 4, 4],
      [MAP_SHAPE_OPEN5, 11, 4, 4],
    ] as const;

    for (const [shape, c, core, city] of extremes) {
      const preview = buildCustomMapPreview(shape, c, core, city);
      expect(preview).toHaveLength(1 + c + core + city);
      assertValidExploreOrder(preview, shape);
      const covered = new Set<string>();
      for (const tile of preview) {
        for (const offset of TILE_HEX_OFFSETS) {
          const key = `${tile.center.q + offset.q},${tile.center.r + offset.r}`;
          expect(covered.has(key)).toBe(false);
          covered.add(key);
        }
      }
    }
  });

  it("validates custom map overrides, hides controls on drills/predefined, and forwards overrides in setup and lobby", () => {
    const soloDefaults = SCENARIO_MAP_DEFAULTS[SCENARIO_SOLO_CONQUEST];
    expect(
      validateCustomMapConfig(
        { mapShape: MAP_SHAPE_WEDGE, countrysideTileCount: 4, coreTileCount: 2, cityTileCount: 2 },
        soloDefaults
      )
    ).toBeNull();
    expect(
      validateCustomMapConfig(
        { mapShape: MAP_SHAPE_WEDGE, countrysideTileCount: 5, coreTileCount: 2, cityTileCount: 2 },
        soloDefaults
      )
    ).not.toBeNull();
    expect(
      validateCustomMapConfig(
        { mapShape: MAP_SHAPE_WEDGE, countrysideTileCount: 7, coreTileCount: 2, cityTileCount: 0 },
        soloDefaults
      )
    ).not.toBeNull();

    // Rejects customMap on drills and invalid overrides in createGameConfigForSetup.
    const drillLaunch = getSetupScenarioLaunchConfig("exploration_tiny", 1)!;
    expect(
      createGameConfigForSetup(
        1,
        [HERO_ARYTHEA],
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
        undefined,
        undefined,
        undefined,
        undefined,
        undefined,
        false,
        undefined,
        undefined,
        { mapShape: MAP_SHAPE_OPEN3 }
      )
    ).toBeNull();
    expect(
      createGameConfigForSetup(
        2,
        [HERO_ARYTHEA, HERO_TOVAK],
        { scenarioId: SCENARIO_CONQUER_AND_HOLD_2P },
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
        undefined,
        undefined,
        undefined,
        undefined,
        undefined,
        false,
        undefined,
        undefined,
        { mapShape: MAP_SHAPE_OPEN3 }
      )
    ).toBeNull();

    const launched: GameConfig[] = [];
    const dom = mountInDom(<SetupScreen onComplete={(config) => launched.push(config)} />);
    const { button, click } = setupControls(dom);
    try {
      // Hidden on drills and predefined scenarios.
      click("Tiny Exploration");
      expect(dom.container.textContent).not.toContain("Map & Tiles");
      click("Conquer and Hold");
      expect(dom.container.textContent).not.toContain("Map & Tiles");

      // Solo Conquest: test tight Wedge C=4 -> C=5 error gating + reset.
      click("Solo Conquest");
      expect(dom.container.textContent).toContain("Map & Tiles");
      const decCs = () =>
        dom.container.querySelector(
          'button[aria-label="Decrease countryside tiles"]'
        ) as HTMLButtonElement;
      const incCs = () =>
        dom.container.querySelector(
          'button[aria-label="Increase countryside tiles"]'
        ) as HTMLButtonElement;

      for (let i = 0; i < 3; i++) {
        act(() => {
          decCs().click();
        });
      }
      expect(button("Take your seats").disabled).toBe(false);
      // C=4 -> C=5 with Core+City=4 exceeds Wedge capacity table (max 3).
      act(() => {
        incCs().click();
      });
      expect(dom.container.textContent).toContain("supports at most 3 core+city tiles");
      expect(button("Take your seats").disabled).toBe(true);

      click("Reset to scenario defaults");
      expect(button("Take your seats").disabled).toBe(false);

      // Switch to Open 3 and launch with sparse override.
      click("Open 3");
      click("Take your seats");
      click("Arythea");
      click("Review the muster");
      expect(dom.container.innerHTML).toContain("<dt>Map</dt><dd>Open (3 cols)</dd>");
      click("March out");
      expect(launched).toHaveLength(1);
      expect(launched[0]?.customMap).toEqual({ mapShape: MAP_SHAPE_OPEN3 });
    } finally {
      dom.unmount();
    }

    const lobbyHtml = renderToStaticMarkup(
      <LobbyScreen
        lobby={{
          gameId: "MAP476",
          scenarioId: SCENARIO_FULL_CONQUEST_2P,
          playerCount: 2,
          status: "lobby",
          slots: [
            { playerId: "player_0", heroId: HERO_ARYTHEA, ready: true },
            { playerId: null, heroId: null, ready: false },
          ],
          balancedDevelopment: false,
          randomCities: false,
          ambushVariant: false,
          randomTileOrientation: false,
          pursuitVariant: false,
          customMap: { mapShape: MAP_SHAPE_OPEN4, countrysideTileCount: 6, cityTileCount: 1 },
        }}
        myPlayerId="player_0"
        connectionStatus="connected"
        errorMessage={null}
        onSelectHero={() => {}}
        onLeave={() => {}}
      />
    );
    expect(lobbyHtml).toContain("Open (4 cols) · 6 CS · 1 City");

    const emptySummaryHtml = renderToStaticMarkup(
      <LobbyScreen
        lobby={{
          gameId: "MAP477",
          scenarioId: SCENARIO_FULL_CONQUEST_2P,
          playerCount: 2,
          status: "lobby",
          slots: [
            { playerId: "player_0", heroId: HERO_ARYTHEA, ready: true },
            { playerId: null, heroId: null, ready: false },
          ],
          balancedDevelopment: false,
          randomCities: false,
          ambushVariant: false,
          randomTileOrientation: false,
          pursuitVariant: false,
          customMap: {},
        }}
        myPlayerId="player_0"
        connectionStatus="connected"
        errorMessage={null}
        onSelectHero={() => {}}
        onLeave={() => {}}
      />
    );
    expect(emptySummaryHtml).not.toContain("<dt>Map</dt>");
    expect(emptySummaryHtml).not.toContain(" · </span>");
  });

  it("blocks SetupSpine navigation when customMap becomes invalid and forwards valid online customMap", () => {
    const created: CreateOnlineRoomParams[] = [];
    const dom = mountInDom(
      <SetupScreen
        mode={SETUP_MODE_CREATE_ONLINE}
        onCreateOnlineRoom={(params) => {
          created.push(params);
        }}
      />
    );
    const { button, click } = setupControls(dom);
    try {
      // Full Conquest 2p defaults: Wedge, 8 CS, 1 Core, 2 Cities.
      click("Full Conquest");
      click("Choose your hero");
      click("Arythea");
      // Go back to Beat I via SetupSpine and invalidate custom map.
      click("IAdventure");
      const decCs = () =>
        dom.container.querySelector(
          'button[aria-label="Decrease countryside tiles"]'
        ) as HTMLButtonElement;
      const incCs = () =>
        dom.container.querySelector(
          'button[aria-label="Increase countryside tiles"]'
        ) as HTMLButtonElement;
      const incCore = () =>
        dom.container.querySelector(
          'button[aria-label="Increase core tiles"]'
        ) as HTMLButtonElement;

      for (let i = 0; i < 4; i++) {
        act(() => {
          decCs().click();
        });
      }
      act(() => {
        incCore().click();
      });
      // C=4, Core=2, City=2 is valid.
      expect(button("Choose your hero").disabled).toBe(false);
      expect(button("IIYour Hero").disabled).toBe(false);

      // Step to C=5 (invalid for Wedge with Core+City=4): spine and Next CTA must both lock.
      act(() => {
        incCs().click();
      });
      expect(dom.container.textContent).toContain("supports at most 3 core+city tiles");
      expect(button("Choose your hero").disabled).toBe(true);
      expect(button("IIYour Hero").disabled).toBe(true);
      click("IIYour Hero");
      expect(dom.container.textContent).toContain("Map & Tiles");
      expect(created).toHaveLength(0);

      // Restore C=4, navigate via SetupSpine, and create online room with sparse customMap override.
      act(() => {
        decCs().click();
      });
      expect(button("IIYour Hero").disabled).toBe(false);
      click("IIYour Hero");
      click("Create room");
      expect(created).toHaveLength(1);
      expect(created[0]?.customMap).toEqual({
        countrysideTileCount: 4,
        coreTileCount: 2,
      });
    } finally {
      dom.unmount();
    }
  });

  it("propagates rampageVariant through createGameConfigForSetup, local setup/MarchReview, online create, and rejects drills", () => {
    const soloLaunch = getSetupScenarioLaunchConfig("solo_conquest", 1)!;
    const drillLaunch = getSetupScenarioLaunchConfig("recon_explore", 1)!;

    const noneConfig = createGameConfigForSetup(
      1,
      [HERO_ARYTHEA],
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
      undefined,
      undefined,
      undefined,
      undefined,
      undefined,
      false,
      undefined,
      RAMPAGE_VARIANT_NONE
    );
    expect(noneConfig?.rampageVariant).toBeUndefined();

    const rampageConfig = createGameConfigForSetup(
      1,
      [HERO_ARYTHEA],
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
      undefined,
      undefined,
      undefined,
      undefined,
      undefined,
      false,
      undefined,
      RAMPAGE_VARIANT_RAMPAGE
    );
    expect(rampageConfig?.rampageVariant).toBe(RAMPAGE_VARIANT_RAMPAGE);

    expect(
      createGameConfigForSetup(
        1,
        [HERO_ARYTHEA],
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
        undefined,
        undefined,
        undefined,
        undefined,
        undefined,
        false,
        undefined,
        RAMPAGE_VARIANT_MORE_RAMPAGE
      )
    ).toBeNull();

    // Local flow: select More Rampage!, verify MarchReview displays it, launch with rampageVariant.
    const launched: GameConfig[] = [];
    const localDom = mountInDom(
      <SetupScreen
        scenarioFilter={SETUP_FILTER_SOLO}
        onComplete={(config) => launched.push(config)}
      />
    );
    const localControls = setupControls(localDom);
    try {
      expect(
        localControls.button(RAMPAGE_VARIANT_DISPLAY_NAMES[RAMPAGE_VARIANT_NONE]).getAttribute("aria-pressed")
      ).toBe("true");
      localControls.click(RAMPAGE_VARIANT_DISPLAY_NAMES[RAMPAGE_VARIANT_MORE_RAMPAGE]);
      expect(
        localControls.button(RAMPAGE_VARIANT_DISPLAY_NAMES[RAMPAGE_VARIANT_MORE_RAMPAGE]).getAttribute("aria-pressed")
      ).toBe("true");
      localControls.click("Take your seats");
      localControls.click("Arythea");
      localControls.click("Review the muster");
      expect(localDom.query('[data-testid="march-active-rules"]')?.textContent).toContain(
        RAMPAGE_VARIANT_DISPLAY_NAMES[RAMPAGE_VARIANT_MORE_RAMPAGE]
      );
      localControls.click("March out");
      expect(launched).toHaveLength(1);
      expect(launched[0]?.rampageVariant).toBe(RAMPAGE_VARIANT_MORE_RAMPAGE);
    } finally {
      localDom.unmount();
    }

    // Online create flow: select Rampage!, verify onCreateOnlineRoom receives rampageVariant.
    const created: CreateOnlineRoomParams[] = [];
    const onlineDom = mountInDom(
      <SetupScreen
        mode={SETUP_MODE_CREATE_ONLINE}
        onCreateOnlineRoom={(params) => {
          created.push(params);
        }}
      />
    );
    const onlineControls = setupControls(onlineDom);
    try {
      onlineControls.click(RAMPAGE_VARIANT_DISPLAY_NAMES[RAMPAGE_VARIANT_RAMPAGE]);
      onlineControls.click("Choose your hero");
      onlineControls.click("Arythea");
      onlineControls.click("Create room");
      expect(created).toHaveLength(1);
      expect(created[0]?.rampageVariant).toBe(RAMPAGE_VARIANT_RAMPAGE);
    } finally {
      onlineDom.unmount();
    }
  });
});

describe("Life and Death", () => {
  it("configures Competitive, Cooperative, and Solo launch mappings and masks Random Cities", () => {
    expect(getSetupScenarioLaunchConfig(SCENARIO_LIFE_AND_DEATH_COMPETITIVE, 1)).toBeUndefined();
    for (const [count, scenarioId, tileCount] of [
      [2, SCENARIO_LIFE_AND_DEATH_COMPETITIVE_2P, 12],
      [3, SCENARIO_LIFE_AND_DEATH_COMPETITIVE_3P, 15],
      [4, SCENARIO_LIFE_AND_DEATH_COMPETITIVE_4P, 18],
    ] as const) {
      expect(getSetupScenarioLaunchConfig(SCENARIO_LIFE_AND_DEATH_COMPETITIVE, count)?.scenarioId).toBe(
        scenarioId
      );
      expect(getSetupScenarioMap(SCENARIO_LIFE_AND_DEATH_COMPETITIVE, count)).toHaveLength(tileCount);
    }
    expect(getSetupScenarioLaunchConfig(SCENARIO_LIFE_AND_DEATH_COOP, 1)).toBeUndefined();
    for (const [count, scenarioId, tileCount] of [
      [2, SCENARIO_LIFE_AND_DEATH_COOP_2P, 13],
      [3, SCENARIO_LIFE_AND_DEATH_COOP_3P, 16],
      [4, SCENARIO_LIFE_AND_DEATH_COOP_4P, 19],
    ] as const) {
      expect(getSetupScenarioLaunchConfig(SCENARIO_LIFE_AND_DEATH_COOP, count)?.scenarioId).toBe(
        scenarioId
      );
      expect(getSetupScenarioMap(SCENARIO_LIFE_AND_DEATH_COOP, count)).toHaveLength(tileCount);
    }
    expect(getSetupScenarioLaunchConfig(SCENARIO_LIFE_AND_DEATH_SOLO, 1)?.scenarioId).toBe(
      SCENARIO_LIFE_AND_DEATH_SOLO
    );
    expect(getSetupScenarioMap(SCENARIO_LIFE_AND_DEATH_SOLO, 1)).toHaveLength(12);

    const compLaunch = getSetupScenarioLaunchConfig(SCENARIO_LIFE_AND_DEATH_COMPETITIVE, 2)!;
    const maskedConfig = createGameConfigForSetup(
      2,
      [HERO_ARYTHEA, HERO_BRAEVALAR],
      compLaunch,
      [EXPANSION_SHADES_OF_TEZLA],
      undefined,
      false,
      false,
      undefined,
      true
    );
    expect(maskedConfig?.randomCities).toBeUndefined();

    // Hotseat Coop 4p: Shades of Tezla locked, Lost Legion NOT locked, Random Cities hidden, Braevalar enabled.
    const hotseat = mountInDom(
      <SetupScreen scenarioFilter={SETUP_FILTER_HOTSEAT} onComplete={() => {}} />
    );
    const { click, button } = setupControls(hotseat);
    try {
      click("Life and Death (Cooperative)");
      click("4");
      expect(hotseat.container.textContent).not.toContain(VARIANT_LABEL_RANDOM_CITIES);
      expect(button("Shades of Tezla").disabled).toBe(true);
      expect(button("Shades of Tezla").getAttribute("aria-pressed")).toBe("true");
      expect(button("The Lost Legion").disabled).toBe(false);
      expect(button("The Lost Legion").getAttribute("aria-pressed")).toBe("false");
    } finally {
      hotseat.unmount();
    }

    // Solo filter lists Life and Death (Solo) with Shades of Tezla locked.
    const solo = mountInDom(
      <SetupScreen scenarioFilter={SETUP_FILTER_SOLO} onComplete={() => {}} />
    );
    const soloControls = setupControls(solo);
    try {
      soloControls.click("Life and Death (Solo)");
      expect(solo.container.textContent).not.toContain(VARIANT_LABEL_RANDOM_CITIES);
      expect(soloControls.button("Shades of Tezla").disabled).toBe(true);
      expect(soloControls.button("Shades of Tezla").getAttribute("aria-pressed")).toBe("true");
    } finally {
      solo.unmount();
    }
  });
});

describe("Realm of the Dead", () => {
  it("configures Competitive, Cooperative, and Solo launch mappings and masks Random Cities", () => {
    expect(getSetupScenarioLaunchConfig(SCENARIO_REALM_OF_THE_DEAD_COMP, 1)).toBeUndefined();
    for (const [count, scenarioId, tileCount] of [
      [2, SCENARIO_REALM_OF_THE_DEAD_COMP_2P, 10],
      [3, SCENARIO_REALM_OF_THE_DEAD_COMP_3P, 13],
      [4, SCENARIO_REALM_OF_THE_DEAD_COMP_4P, 16],
    ] as const) {
      expect(getSetupScenarioLaunchConfig(SCENARIO_REALM_OF_THE_DEAD_COMP, count)?.scenarioId).toBe(
        scenarioId
      );
      expect(getSetupScenarioMap(SCENARIO_REALM_OF_THE_DEAD_COMP, count)).toHaveLength(tileCount);
      expect(supportsBalancedDevelopment(scenarioId)).toBe(false);
    }
    expect(getSetupScenarioLaunchConfig(SCENARIO_REALM_OF_THE_DEAD_COOP, 1)).toBeUndefined();
    for (const [count, scenarioId, tileCount] of [
      [2, SCENARIO_REALM_OF_THE_DEAD_COOP_2P, 11],
      [3, SCENARIO_REALM_OF_THE_DEAD_COOP_3P, 14],
      [4, SCENARIO_REALM_OF_THE_DEAD_COOP_4P, 17],
    ] as const) {
      expect(getSetupScenarioLaunchConfig(SCENARIO_REALM_OF_THE_DEAD_COOP, count)?.scenarioId).toBe(
        scenarioId
      );
      expect(getSetupScenarioMap(SCENARIO_REALM_OF_THE_DEAD_COOP, count)).toHaveLength(tileCount);
      expect(supportsBalancedDevelopment(scenarioId)).toBe(true);
    }
    expect(getSetupScenarioLaunchConfig(SCENARIO_REALM_OF_THE_DEAD_SOLO, 1)?.scenarioId).toBe(
      SCENARIO_REALM_OF_THE_DEAD_SOLO
    );
    expect(getSetupScenarioMap(SCENARIO_REALM_OF_THE_DEAD_SOLO, 1)).toHaveLength(9);
    expect(supportsBalancedDevelopment(SCENARIO_REALM_OF_THE_DEAD_SOLO)).toBe(false);

    const compLaunch = getSetupScenarioLaunchConfig(SCENARIO_REALM_OF_THE_DEAD_COMP, 2)!;
    const maskedConfig = createGameConfigForSetup(
      2,
      [HERO_ARYTHEA, HERO_BRAEVALAR],
      compLaunch,
      [EXPANSION_SHADES_OF_TEZLA],
      undefined,
      false,
      false,
      undefined,
      true
    );
    expect(maskedConfig?.randomCities).toBeUndefined();

    const hotseat = mountInDom(
      <SetupScreen scenarioFilter={SETUP_FILTER_HOTSEAT} onComplete={() => {}} />
    );
    const { click, button } = setupControls(hotseat);
    try {
      click("Realm of the Dead (Competitive)");
      expect(hotseat.container.textContent).not.toContain(VARIANT_LABEL_RANDOM_CITIES);
      expect(button("Shades of Tezla").disabled).toBe(true);
      expect(button("Shades of Tezla").getAttribute("aria-pressed")).toBe("true");
      click("Realm of the Dead (Cooperative)");
      click("4");
      expect(hotseat.container.textContent).not.toContain(VARIANT_LABEL_RANDOM_CITIES);
      expect(button("Shades of Tezla").disabled).toBe(true);
      expect(button("Shades of Tezla").getAttribute("aria-pressed")).toBe("true");
    } finally {
      hotseat.unmount();
    }

    const solo = mountInDom(
      <SetupScreen scenarioFilter={SETUP_FILTER_SOLO} onComplete={() => {}} />
    );
    const soloControls = setupControls(solo);
    try {
      soloControls.click("Realm of the Dead (Solo)");
      expect(solo.container.textContent).not.toContain(VARIANT_LABEL_RANDOM_CITIES);
      expect(soloControls.button("Shades of Tezla").disabled).toBe(true);
      expect(soloControls.button("Shades of Tezla").getAttribute("aria-pressed")).toBe("true");
    } finally {
      solo.unmount();
    }
  });

  it("toggles Action Upgrades, displays city-level hint, forwards config, and rejects drills", () => {
    const soloLaunch = getSetupScenarioLaunchConfig(SCENARIO_SOLO_CONQUEST, 1)!;
    const enabled = createGameConfigForSetup(
      1,
      [HERO_ARYTHEA],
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
      undefined,
      undefined,
      undefined,
      undefined,
      undefined,
      false,
      undefined,
      undefined,
      undefined,
      undefined,
      undefined,
      undefined,
      undefined,
      undefined,
      true
    );
    expect(enabled?.actionUpgrades).toBe(true);

    const drillLaunch = {
      scenarioId: SCENARIO_SOLO_CONQUEST,
      serverScenario: "exploration_tiny",
    } as const;
    expect(
      createGameConfigForSetup(
        1,
        [HERO_ARYTHEA],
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
        undefined,
        undefined,
        undefined,
        undefined,
        undefined,
        false,
        undefined,
        undefined,
        undefined,
        undefined,
        undefined,
        undefined,
        undefined,
        undefined,
        true
      )
    ).toBeNull();

    const screen = mountInDom(
      <SetupScreen scenarioFilter={SETUP_FILTER_SOLO} onComplete={() => {}} />
    );
    const { click, button } = setupControls(screen);
    try {
      expect(screen.container.textContent).not.toContain(VARIANT_ACTION_UPGRADES_HINT);
      click(VARIANT_LABEL_ACTION_UPGRADES);
      expect(button(VARIANT_LABEL_ACTION_UPGRADES).getAttribute("aria-pressed")).toBe("true");
      expect(screen.container.textContent).toContain(VARIANT_ACTION_UPGRADES_HINT);
    } finally {
      screen.unmount();
    }
  });
});

describe("The Hidden Valley", () => {
  it("configures Competitive, Cooperative, and Solo launch mappings and masks Random Cities", () => {
    expect(getSetupScenarioLaunchConfig(SCENARIO_HIDDEN_VALLEY_COMP, 1)).toBeUndefined();
    for (const [count, scenarioId, tileCount] of [
      [2, SCENARIO_HIDDEN_VALLEY_COMP_2P, 10],
      [3, SCENARIO_HIDDEN_VALLEY_COMP_3P, 13],
      [4, SCENARIO_HIDDEN_VALLEY_COMP_4P, 16],
    ] as const) {
      expect(getSetupScenarioLaunchConfig(SCENARIO_HIDDEN_VALLEY_COMP, count)?.scenarioId).toBe(
        scenarioId
      );
      expect(getSetupScenarioMap(SCENARIO_HIDDEN_VALLEY_COMP, count)).toHaveLength(tileCount);
      expect(supportsBalancedDevelopment(scenarioId)).toBe(false);
    }
    expect(getSetupScenarioLaunchConfig(SCENARIO_HIDDEN_VALLEY_COOP, 1)).toBeUndefined();
    for (const [count, scenarioId, tileCount] of [
      [2, SCENARIO_HIDDEN_VALLEY_COOP_2P, 11],
      [3, SCENARIO_HIDDEN_VALLEY_COOP_3P, 14],
      [4, SCENARIO_HIDDEN_VALLEY_COOP_4P, 17],
    ] as const) {
      expect(getSetupScenarioLaunchConfig(SCENARIO_HIDDEN_VALLEY_COOP, count)?.scenarioId).toBe(
        scenarioId
      );
      expect(getSetupScenarioMap(SCENARIO_HIDDEN_VALLEY_COOP, count)).toHaveLength(tileCount);
      expect(supportsBalancedDevelopment(scenarioId)).toBe(true);
    }
    expect(getSetupScenarioLaunchConfig(SCENARIO_HIDDEN_VALLEY_SOLO, 1)?.scenarioId).toBe(
      SCENARIO_HIDDEN_VALLEY_SOLO
    );
    expect(getSetupScenarioMap(SCENARIO_HIDDEN_VALLEY_SOLO, 1)).toHaveLength(9);
    expect(supportsBalancedDevelopment(SCENARIO_HIDDEN_VALLEY_SOLO)).toBe(false);

    const compLaunch = getSetupScenarioLaunchConfig(SCENARIO_HIDDEN_VALLEY_COMP, 2)!;
    const maskedConfig = createGameConfigForSetup(
      2,
      [HERO_ARYTHEA, HERO_BRAEVALAR],
      compLaunch,
      [EXPANSION_SHADES_OF_TEZLA],
      undefined,
      false,
      false,
      undefined,
      true
    );
    expect(maskedConfig?.randomCities).toBeUndefined();

    const hotseat = mountInDom(
      <SetupScreen scenarioFilter={SETUP_FILTER_HOTSEAT} onComplete={() => {}} />
    );
    const { click, button } = setupControls(hotseat);
    try {
      click("The Hidden Valley (Competitive)");
      expect(hotseat.container.textContent).not.toContain(VARIANT_LABEL_RANDOM_CITIES);
      expect(button("Shades of Tezla").disabled).toBe(true);
      expect(button("Shades of Tezla").getAttribute("aria-pressed")).toBe("true");
      click("The Hidden Valley (Cooperative)");
      click("4");
      expect(hotseat.container.textContent).not.toContain(VARIANT_LABEL_RANDOM_CITIES);
      expect(button("Shades of Tezla").disabled).toBe(true);
      expect(button("Shades of Tezla").getAttribute("aria-pressed")).toBe("true");
    } finally {
      hotseat.unmount();
    }

    const solo = mountInDom(
      <SetupScreen scenarioFilter={SETUP_FILTER_SOLO} onComplete={() => {}} />
    );
    const soloControls = setupControls(solo);
    try {
      soloControls.click("The Hidden Valley (Solo)");
      expect(solo.container.textContent).not.toContain(VARIANT_LABEL_RANDOM_CITIES);
      expect(soloControls.button("Shades of Tezla").disabled).toBe(true);
      expect(soloControls.button("Shades of Tezla").getAttribute("aria-pressed")).toBe("true");
    } finally {
      solo.unmount();
    }
  });

  it("supports Drafting at the Start toggle, difficulty note, and drill rejection", () => {
    const enabled = createGameConfigForSetup(
      1,
      [HERO_ARYTHEA],
      { scenarioId: SCENARIO_SOLO_CONQUEST },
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
      undefined,
      undefined,
      undefined,
      undefined,
      undefined,
      false,
      undefined,
      RAMPAGE_VARIANT_NONE,
      undefined,
      undefined,
      undefined,
      undefined,
      undefined,
      true
    );
    expect(enabled?.draftAtStart).toBe(true);

    const rejectedDrill = createGameConfigForSetup(
      1,
      [HERO_ARYTHEA],
      { scenarioId: SCENARIO_SOLO_CONQUEST, serverScenario: "exploration_tiny" },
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
      undefined,
      undefined,
      undefined,
      undefined,
      undefined,
      false,
      undefined,
      RAMPAGE_VARIANT_NONE,
      undefined,
      undefined,
      undefined,
      undefined,
      undefined,
      true
    );
    expect(rejectedDrill).toBeNull();

    const mounted = mountInDom(
      <SetupScreen scenarioFilter={SETUP_FILTER_SOLO} onComplete={() => {}} />
    );
    const { click } = setupControls(mounted);
    try {
      expect(mounted.container.textContent).toContain(VARIANT_LABEL_DRAFT_AT_START);
      expect(
        mounted.container.querySelector('[data-testid="draft-at-start-difficulty-note"]')
      ).toBeNull();
      click(VARIANT_LABEL_DRAFT_AT_START);
      expect(
        mounted.container.querySelector('[data-testid="draft-at-start-difficulty-note"]')
      ).not.toBeNull();
    } finally {
      mounted.unmount();
    }
  });
});

describe("online room creation variant parity (auction vs hero pick)", () => {
  it("forwards draftAtStart and actionUpgrades identically with and without auctionHeroes", () => {
    const cases: readonly {
      readonly auctionHeroes: boolean;
      readonly draftAtStart: boolean;
      readonly actionUpgrades: boolean;
    }[] = [
      { auctionHeroes: false, draftAtStart: false, actionUpgrades: false },
      { auctionHeroes: false, draftAtStart: true, actionUpgrades: false },
      { auctionHeroes: false, draftAtStart: false, actionUpgrades: true },
      { auctionHeroes: false, draftAtStart: true, actionUpgrades: true },
      { auctionHeroes: true, draftAtStart: false, actionUpgrades: false },
      { auctionHeroes: true, draftAtStart: true, actionUpgrades: false },
      { auctionHeroes: true, draftAtStart: false, actionUpgrades: true },
      { auctionHeroes: true, draftAtStart: true, actionUpgrades: true },
    ];

    for (const testCase of cases) {
      const created: CreateOnlineRoomParams[] = [];
      const dom = mountInDom(
        <SetupScreen
          mode={SETUP_MODE_CREATE_ONLINE}
          onCreateOnlineRoom={(params) => {
            created.push(params);
          }}
        />
      );
      const { click } = setupControls(dom);
      try {
        click("Full Conquest");
        if (testCase.draftAtStart) {
          click(VARIANT_LABEL_DRAFT_AT_START);
        }
        if (testCase.actionUpgrades) {
          click(VARIANT_LABEL_ACTION_UPGRADES);
        }
        if (testCase.auctionHeroes) {
          click(VARIANT_LABEL_AUCTION_HEROES);
          click("Create room");
        } else {
          click("Choose your hero");
          click("Arythea");
          click("Create room");
        }

        expect(created).toHaveLength(1);
        expect(created[0]).toEqual({
          playerCount: 2,
          scenarioId: SCENARIO_FULL_CONQUEST_2P,
          ...(testCase.auctionHeroes ? { auctionHeroes: true } : { heroId: HERO_ARYTHEA }),
          ...(testCase.draftAtStart ? { draftAtStart: true } : {}),
          ...(testCase.actionUpgrades ? { actionUpgrades: true } : {}),
        });
      } finally {
        dom.unmount();
      }
    }
  });
});
