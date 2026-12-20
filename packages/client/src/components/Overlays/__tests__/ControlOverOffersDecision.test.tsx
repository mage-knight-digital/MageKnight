import { describe, expect, it } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  HERO_ARYTHEA,
  HERO_TOVAK,
  SCENARIO_FIRST_RECONNAISSANCE,
  SCENARIO_FULL_CONQUEST_2P,
} from "@mage-knight/shared";
import {
  buildControlOverOffersModel,
  ControlOverOffersView,
} from "../ControlOverOffersDecision";
import { OverlayProvider } from "../../../contexts/OverlayContext";
import { createGameConfigForSetup } from "../../Setup/SetupScreen";
import { PENDING_KIND_CONTROL_OVER_OFFERS, type ClientOffers, type LegalAction } from "../../../rust/types";
import { createMinimalPlayer } from "../../../../__tests__/helpers/clientStateFixtures";

const SAMPLE_OFFERS: ClientOffers = {
  spells: ["ice_bolt", "mana_bolt", "fireball"],
  advancedActions: ["refreshing_walk", "blood_rage", "chivalry"],
  units: [],
  monasteryAdvancedActions: [],
};

const ALL_FOUR_OPTIONS: LegalAction[] = [
  { ResolveControlOverOffers: { remove_middle_aa: false, remove_middle_spell: false } },
  { ResolveControlOverOffers: { remove_middle_aa: true, remove_middle_spell: false } },
  { ResolveControlOverOffers: { remove_middle_aa: false, remove_middle_spell: true } },
  { ResolveControlOverOffers: { remove_middle_aa: true, remove_middle_spell: true } },
];

describe("ControlOverOffersDecision", () => {
  it("builds active model only when pending kind matches and actions exist", () => {
    const activePlayer = {
      ...createMinimalPlayer(),
      pending: {
        kind: PENDING_KIND_CONTROL_OVER_OFFERS,
        label: "Control Over the Offers",
        options: [],
        optionSemantics: [],
        isCardChoice: false,
      },
    };

    const inactive = buildControlOverOffersModel(activePlayer, SAMPLE_OFFERS, true, []);
    expect(inactive.isActive).toBe(false);

    const active = buildControlOverOffersModel(
      activePlayer,
      SAMPLE_OFFERS,
      true,
      ALL_FOUR_OPTIONS
    );
    expect(active.isActive).toBe(true);
    expect(active.canRemoveMiddleAa).toBe(true);
    expect(active.canRemoveMiddleSpell).toBe(true);
    expect(active.hasDummy).toBe(true);

    const html = renderToStaticMarkup(
      <OverlayProvider>
        <ControlOverOffersView model={active} epoch={7} onDispatch={() => {}} />
      </OverlayProvider>
    );
    expect(html).toContain("control-over-offers-overlay");
    expect(html).toContain("control-offers-spell-middle-toggle");
    expect(html).toContain("control-offers-aa-middle-toggle");
    expect(html).toContain("Dummy crystal");
    expect(html).toContain("Dummy deck");
    expect(html).toContain("Confirm Offer Refresh");
  });

  it("hides middle toggle when an offer has fewer than 3 cards", () => {
    const activePlayer = {
      ...createMinimalPlayer(),
      pending: {
        kind: PENDING_KIND_CONTROL_OVER_OFFERS,
        label: "Control Over the Offers",
        options: [],
        optionSemantics: [],
        isCardChoice: false,
      },
    };
    const partialOffers: ClientOffers = {
      ...SAMPLE_OFFERS,
      spells: ["ice_bolt", "fireball"],
    };
    const aaOnlyActions: LegalAction[] = [
      { ResolveControlOverOffers: { remove_middle_aa: false, remove_middle_spell: false } },
      { ResolveControlOverOffers: { remove_middle_aa: true, remove_middle_spell: false } },
    ];
    const model = buildControlOverOffersModel(activePlayer, partialOffers, false, aaOnlyActions);
    expect(model.canRemoveMiddleAa).toBe(true);
    expect(model.canRemoveMiddleSpell).toBe(false);

    const html = renderToStaticMarkup(
      <OverlayProvider>
        <ControlOverOffersView model={model} epoch={3} onDispatch={() => {}} />
      </OverlayProvider>
    );
    expect(html).not.toContain("control-offers-spell-middle-toggle");
    expect(html).toContain("control-offers-aa-middle-toggle");
    expect(html).toContain("to deck bottom");
  });

  it("createGameConfigForSetup enables controlOverOffers strictly for solo", () => {
    const soloConfig = createGameConfigForSetup(
      1,
      [HERO_ARYTHEA],
      { scenarioId: SCENARIO_FIRST_RECONNAISSANCE },
      [],
      undefined,
      false,
      false,
      undefined,
      false,
      true
    );
    expect(soloConfig?.controlOverOffers).toBe(true);

    const hotseatConfig = createGameConfigForSetup(
      2,
      [HERO_ARYTHEA, HERO_TOVAK],
      { scenarioId: SCENARIO_FULL_CONQUEST_2P },
      [],
      undefined,
      false,
      false,
      undefined,
      false,
      true
    );
    expect(hotseatConfig?.controlOverOffers).toBeUndefined();
  });
});
