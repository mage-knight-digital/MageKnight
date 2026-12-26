import { describe, expect, it, mock } from "bun:test";
import { act } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  FACTION_TOKEN_FIRE_GEM,
  FACTION_TOKEN_HEALING_HERBS,
  FACTION_TOKEN_ICE_SHARD,
  FACTION_TOKEN_ORB_OF_TWILIGHT,
} from "@mage-knight/shared";
import { mountInDom } from "../../../../__tests__/helpers/domTestHarness";
import { extractFactionTokenActions } from "../../../rust/legalActionUtils";
import {
  FACTION_TOKEN_BONUS_FAME,
  FACTION_TOKEN_BONUS_INFLUENCE,
  type ClientFactionToken,
  type LegalAction,
} from "../../../rust/types";
import { FactionTokenControls } from "../FactionTokenControls";

describe("FactionTokenControls", () => {
  const useHealingHerbs: LegalAction = {
    UseFactionToken: { token_id: FACTION_TOKEN_HEALING_HERBS },
  };
  const discardForFame: LegalAction = {
    DiscardFactionTokenForBonus: {
      token_id: FACTION_TOKEN_HEALING_HERBS,
      bonus: FACTION_TOKEN_BONUS_FAME,
    },
  };
  const discardForInfluence: LegalAction = {
    DiscardFactionTokenForBonus: {
      token_id: FACTION_TOKEN_HEALING_HERBS,
      bonus: FACTION_TOKEN_BONUS_INFLUENCE,
    },
  };

  it("extracts usable and discard-for-bonus faction token actions", () => {
    const actions: LegalAction[] = [
      "EndTurn",
      useHealingHerbs,
      discardForFame,
      discardForInfluence,
    ];
    const extracted = extractFactionTokenActions(actions);
    expect(extracted.usable.get(FACTION_TOKEN_HEALING_HERBS)).toEqual(useHealingHerbs);
    expect(extracted.discardForFame.get(FACTION_TOKEN_HEALING_HERBS)).toEqual(discardForFame);
    expect(extracted.discardForInfluence.get(FACTION_TOKEN_HEALING_HERBS)).toEqual(
      discardForInfluence
    );
  });

  it("renders usable token with Use tag, tooltip description, and interaction discard buttons", () => {
    const tokens: ClientFactionToken[] = [
      { tokenId: FACTION_TOKEN_HEALING_HERBS, acquiredThisTurn: false },
    ];
    const html = renderToStaticMarkup(
      <FactionTokenControls
        factionTokens={tokens}
        legalActions={[useHealingHerbs, discardForFame, discardForInfluence]}
        isMyTurn={true}
        epoch={7}
        onDispatch={mock(() => {})}
      />
    );
    expect(html).toContain("faction-token-controls");
    expect(html).toContain(`use-faction-token-${FACTION_TOKEN_HEALING_HERBS}`);
    expect(html).toContain("Healing Herbs");
    expect(html).toContain("Heal 1 or throw away a Wound card from your discard pile.");
    expect(html).toContain(`discard-faction-token-fame-${FACTION_TOKEN_HEALING_HERBS}`);
    expect(html).toContain("+1 Fame");
    expect(html).toContain(`discard-faction-token-influence-${FACTION_TOKEN_HEALING_HERBS}`);
    expect(html).toContain("+3 Infl");
  });

  it("renders newly acquired token as disabled with (New) label and next-turn tooltip", () => {
    const tokens: ClientFactionToken[] = [
      { tokenId: FACTION_TOKEN_ORB_OF_TWILIGHT, acquiredThisTurn: true },
    ];
    const html = renderToStaticMarkup(
      <FactionTokenControls
        factionTokens={tokens}
        legalActions={["EndTurn"]}
        isMyTurn={true}
        epoch={7}
        onDispatch={mock(() => {})}
      />
    );
    expect(html).toContain("Orb of Twilight (New)");
    expect(html).toContain("Acquired this turn — usable starting next turn.");
    expect(html).toContain("disabled");
    expect(html).not.toContain("+1 Fame");
    expect(html).not.toContain("+3 Infl");
  });

  it("groups duplicate copies showing count and partial new badge while keeping older copy usable", () => {
    const useIceShard: LegalAction = { UseFactionToken: { token_id: FACTION_TOKEN_ICE_SHARD } };
    const tokens: ClientFactionToken[] = [
      { tokenId: FACTION_TOKEN_ICE_SHARD, acquiredThisTurn: false },
      { tokenId: FACTION_TOKEN_ICE_SHARD, acquiredThisTurn: true },
    ];
    const html = renderToStaticMarkup(
      <FactionTokenControls
        factionTokens={tokens}
        legalActions={[useIceShard]}
        isMyTurn={true}
        epoch={7}
        onDispatch={mock(() => {})}
      />
    );
    expect(html).toContain("Ice Shard ×2 (1 new)");
    expect(html).toContain(">Use<");
    expect(html).not.toContain("disabled");
  });

  it("disables all actions when it is not the player's turn while keeping tokens visible", () => {
    const tokens: ClientFactionToken[] = [
      { tokenId: FACTION_TOKEN_FIRE_GEM, acquiredThisTurn: false },
    ];
    const useFireGem: LegalAction = { UseFactionToken: { token_id: FACTION_TOKEN_FIRE_GEM } };
    const html = renderToStaticMarkup(
      <FactionTokenControls
        factionTokens={tokens}
        legalActions={[useFireGem]}
        isMyTurn={false}
        epoch={7}
        onDispatch={mock(() => {})}
      />
    );
    expect(html).toContain("Fire Gem");
    expect(html).toContain("Usable on your turn.");
    expect(html).toContain("disabled");
    expect(html).not.toContain(">Use<");
  });

  it("dispatches UseFactionToken and DiscardFactionTokenForBonus with epoch when clicked", () => {
    const onDispatch = mock(() => {});
    const tokens: ClientFactionToken[] = [
      { tokenId: FACTION_TOKEN_HEALING_HERBS, acquiredThisTurn: false },
      { tokenId: FACTION_TOKEN_ORB_OF_TWILIGHT, acquiredThisTurn: true },
    ];
    const mounted = mountInDom(
      <FactionTokenControls
        factionTokens={tokens}
        legalActions={[useHealingHerbs, discardForFame, discardForInfluence]}
        isMyTurn={true}
        epoch={9}
        onDispatch={onDispatch}
      />
    );

    try {
      const useBtn = mounted.container.querySelector<HTMLButtonElement>(
        `[data-testid="use-faction-token-${FACTION_TOKEN_HEALING_HERBS}"]`
      );
      const fameBtn = mounted.container.querySelector<HTMLButtonElement>(
        `[data-testid="discard-faction-token-fame-${FACTION_TOKEN_HEALING_HERBS}"]`
      );
      const inflBtn = mounted.container.querySelector<HTMLButtonElement>(
        `[data-testid="discard-faction-token-influence-${FACTION_TOKEN_HEALING_HERBS}"]`
      );
      const newBtn = mounted.container.querySelector<HTMLButtonElement>(
        `[data-testid="use-faction-token-${FACTION_TOKEN_ORB_OF_TWILIGHT}"]`
      );

      expect(useBtn).not.toBeNull();
      expect(fameBtn).not.toBeNull();
      expect(inflBtn).not.toBeNull();
      expect(newBtn?.disabled).toBe(true);

      act(() => {
        useBtn!.click();
        fameBtn!.click();
        inflBtn!.click();
        newBtn!.click();
      });

      expect(onDispatch).toHaveBeenCalledTimes(3);
      expect(onDispatch).toHaveBeenNthCalledWith(1, useHealingHerbs, 9);
      expect(onDispatch).toHaveBeenNthCalledWith(2, discardForFame, 9);
      expect(onDispatch).toHaveBeenNthCalledWith(3, discardForInfluence, 9);
    } finally {
      mounted.unmount();
    }
  });

  it("renders nothing when the player owns no faction tokens and no token actions are legal", () => {
    const html = renderToStaticMarkup(
      <FactionTokenControls
        factionTokens={[]}
        legalActions={["EndTurn"]}
        isMyTurn={true}
        epoch={7}
        onDispatch={mock(() => {})}
      />
    );
    expect(html).toBe("");
  });
});
