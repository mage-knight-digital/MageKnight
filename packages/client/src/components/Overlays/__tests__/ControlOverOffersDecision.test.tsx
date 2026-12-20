import { describe, expect, it } from "bun:test";
import { act } from "react";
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
import { mountInDom } from "../../../../__tests__/helpers/domTestHarness";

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
      false,
      false,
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
      false,
      false,
      false,
      true
    );
    expect(hotseatConfig?.controlOverOffers).toBeUndefined();
  });

  it("renders non-interactive Kept label when middle card cannot be removed", () => {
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
    const aaOnlyActions: LegalAction[] = [
      { ResolveControlOverOffers: { remove_middle_aa: false, remove_middle_spell: false } },
      { ResolveControlOverOffers: { remove_middle_aa: true, remove_middle_spell: false } },
    ];
    const model = buildControlOverOffersModel(activePlayer, SAMPLE_OFFERS, false, aaOnlyActions);

    const dom = mountInDom(
      <OverlayProvider>
        <ControlOverOffersView model={model} epoch={4} onDispatch={() => {}} />
      </OverlayProvider>
    );
    try {
      expect(
        dom.container.querySelector('[data-testid="control-offers-spell-middle-toggle"]')
      ).toBeNull();
      const spellMiddleCard = dom.container.querySelector(
        '[data-testid="control-offers-spell-slot-middle"]'
      );
      expect(spellMiddleCard).not.toBeNull();
      expect(spellMiddleCard?.textContent).not.toContain("click to remove");
      expect(spellMiddleCard?.textContent).toContain("Kept");
    } finally {
      dom.unmount();
    }
  });

  it("toggles middle cards, dispatches matching payload/epoch, and resets on inactive->active", () => {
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
    const activeModel = buildControlOverOffersModel(
      activePlayer,
      SAMPLE_OFFERS,
      true,
      ALL_FOUR_OPTIONS
    );
    const inactiveModel = { ...activeModel, isActive: false };

    const dispatched: Array<{ action: LegalAction; epoch: number }> = [];
    const onDispatch = (action: LegalAction, actionEpoch: number) => {
      dispatched.push({ action, epoch: actionEpoch });
    };

    const dom = mountInDom(
      <OverlayProvider>
        <ControlOverOffersView model={activeModel} epoch={7} onDispatch={onDispatch} />
      </OverlayProvider>
    );
    try {
      const spellToggle = () =>
        dom.container.querySelector(
          '[data-testid="control-offers-spell-middle-toggle"]'
        ) as HTMLButtonElement;
      const aaToggle = () =>
        dom.container.querySelector(
          '[data-testid="control-offers-aa-middle-toggle"]'
        ) as HTMLButtonElement;
      const confirmBtn = () =>
        dom.container.querySelector(
          '[data-testid="control-offers-confirm-btn"]'
        ) as HTMLButtonElement;

      expect(spellToggle().getAttribute("aria-pressed")).toBe("false");
      expect(aaToggle().getAttribute("aria-pressed")).toBe("false");

      // Toggle both middle cards on and confirm -> (true, true) at epoch 7.
      act(() => {
        spellToggle().click();
        aaToggle().click();
      });
      expect(spellToggle().getAttribute("aria-pressed")).toBe("true");
      expect(aaToggle().getAttribute("aria-pressed")).toBe("true");
      act(() => {
        confirmBtn().click();
      });
      expect(dispatched).toEqual([
        {
          action: {
            ResolveControlOverOffers: { remove_middle_aa: true, remove_middle_spell: true },
          },
          epoch: 7,
        },
      ]);

      // Toggle AA on, transition isActive true -> false -> true (even at same epoch), confirm resets.
      act(() => {
        aaToggle().click();
      });
      expect(aaToggle().getAttribute("aria-pressed")).toBe("true");

      dom.render(
        <OverlayProvider>
          <ControlOverOffersView model={inactiveModel} epoch={7} onDispatch={onDispatch} />
        </OverlayProvider>
      );
      expect(
        dom.container.querySelector('[data-testid="control-over-offers-overlay"]')
      ).toBeNull();

      dom.render(
        <OverlayProvider>
          <ControlOverOffersView model={activeModel} epoch={7} onDispatch={onDispatch} />
        </OverlayProvider>
      );
      expect(spellToggle().getAttribute("aria-pressed")).toBe("false");
      expect(aaToggle().getAttribute("aria-pressed")).toBe("false");

      // Re-open with a new epoch while toggled on also resets cleanly.
      act(() => {
        spellToggle().click();
      });
      expect(spellToggle().getAttribute("aria-pressed")).toBe("true");
      dom.render(
        <OverlayProvider>
          <ControlOverOffersView model={activeModel} epoch={11} onDispatch={onDispatch} />
        </OverlayProvider>
      );
      expect(spellToggle().getAttribute("aria-pressed")).toBe("false");
      act(() => {
        confirmBtn().click();
      });
      expect(dispatched[1]).toEqual({
        action: {
          ResolveControlOverOffers: { remove_middle_aa: false, remove_middle_spell: false },
        },
        epoch: 11,
      });
    } finally {
      dom.unmount();
    }
  });
});
