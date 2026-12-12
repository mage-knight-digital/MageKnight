import { describe, expect, it } from "bun:test";
import { act } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  BASE_HEROES,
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
  HERO_WOLFHAWK,
  SCENARIO_BLITZ_CONQUEST_3P,
  SCENARIO_FULL_CONQUEST_2P,
  SCENARIO_FULL_CONQUEST_4P,
  SCENARIO_SOLO_CONQUEST,
  getAvailableHeroes,
  isHeroAvailable,
  type GameConfig,
} from "@mage-knight/shared";
import {
  SETUP_FILTER_HOTSEAT,
  SetupScreen,
  createGameConfigForSetup,
  getSetupScenarioLaunchConfig,
} from "../src/components/Setup/SetupScreen";
import { HotseatPassScreen } from "../src/components/HotseatPassScreen";
import { mountInDom } from "./helpers/domTestHarness";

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
    expect(getSetupScenarioLaunchConfig("blitz_conquest", 3)?.scenarioId).toBe(
      SCENARIO_BLITZ_CONQUEST_3P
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
      <HotseatPassScreen playerId="player_1" hero="tovak" onContinue={() => {}} />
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
});

describe("hotseat party step", () => {
  function mountPartyStep() {
    const launched: GameConfig[] = [];
    const dom = mountInDom(
      <SetupScreen
        scenarioFilter={SETUP_FILTER_HOTSEAT}
        onComplete={(config) => launched.push(config)}
      />
    );
    const button = (label: string): HTMLButtonElement => {
      const match = dom
        .queryAll("button")
        .find((el) => (el.getAttribute("aria-label") ?? el.textContent)?.startsWith(label));
      if (!match) throw new Error(`No button starting with "${label}"`);
      return match as HTMLButtonElement;
    };
    const click = (label: string) => act(() => button(label).click());
    click("Take your seats");
    return { dom, button, click, launched };
  }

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
