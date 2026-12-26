import { describe, expect, it } from "bun:test";
import {
  FACTION_TOKEN_FIRE_GEM,
  FACTION_TOKEN_HEALING_HERBS,
  FACTION_TOKEN_ICE_SHARD,
  FACTION_TOKEN_ORB_OF_TWILIGHT,
} from "@mage-knight/shared";
import { createMinimalPlayer, createMinimalState } from "../../../__tests__/helpers/clientStateFixtures";
import { decodeServerMessage, isActionToken } from "../decodeServerMessage";
import {
  FACTION_TOKEN_BONUS_FAME,
  FACTION_TOKEN_BONUS_INFLUENCE,
  SERVER_MSG_STATE_UPDATE,
  type LegalAction,
} from "../types";
import { formatAction } from "../../utils/formatAction";

describe("faction token wire validation and formatting", () => {
  it("validates UseFactionToken and DiscardFactionTokenForBonus payloads in isActionToken", () => {
    expect(isActionToken({ UseFactionToken: { token_id: FACTION_TOKEN_HEALING_HERBS } })).toBe(
      true
    );
    expect(isActionToken({ UseFactionToken: {} })).toBe(false);
    expect(isActionToken({ UseFactionToken: { token_id: "" } })).toBe(false);

    expect(
      isActionToken({
        DiscardFactionTokenForBonus: {
          token_id: FACTION_TOKEN_ICE_SHARD,
          bonus: FACTION_TOKEN_BONUS_FAME,
        },
      })
    ).toBe(true);
    expect(
      isActionToken({
        DiscardFactionTokenForBonus: {
          token_id: FACTION_TOKEN_ICE_SHARD,
          bonus: FACTION_TOKEN_BONUS_INFLUENCE,
        },
      })
    ).toBe(true);
    expect(
      isActionToken({
        DiscardFactionTokenForBonus: { token_id: FACTION_TOKEN_ICE_SHARD, bonus: "mana" },
      })
    ).toBe(false);
    expect(
      isActionToken({
        DiscardFactionTokenForBonus: { bonus: FACTION_TOKEN_BONUS_FAME },
      })
    ).toBe(false);
  });

  it("validates player.factionTokens entries in decodeServerMessage", () => {
    const validState = createMinimalState({
      players: [
        createMinimalPlayer({
          factionTokens: [{ tokenId: FACTION_TOKEN_HEALING_HERBS, acquiredThisTurn: true }],
        }),
      ],
    });
    const decoded = decodeServerMessage(
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state: validState,
        events: [],
        legal_actions: [{ UseFactionToken: { token_id: FACTION_TOKEN_HEALING_HERBS } }],
        epoch: 1,
      })
    );
    expect(decoded).not.toBeNull();

    const invalidState = {
      ...validState,
      players: [
        {
          ...validState.players[0],
          factionTokens: [{ tokenId: FACTION_TOKEN_HEALING_HERBS, acquiredThisTurn: "yes" }],
        },
      ],
    };
    const rejected = decodeServerMessage(
      JSON.stringify({
        type: SERVER_MSG_STATE_UPDATE,
        state: invalidState,
        events: [],
        legal_actions: [],
        epoch: 2,
      })
    );
    expect(rejected).toBeNull();
  });

  it("formats UseFactionToken and DiscardFactionTokenForBonus actions clearly", () => {
    const useAction: LegalAction = {
      UseFactionToken: { token_id: FACTION_TOKEN_ORB_OF_TWILIGHT },
    };
    const fameAction: LegalAction = {
      DiscardFactionTokenForBonus: {
        token_id: FACTION_TOKEN_FIRE_GEM,
        bonus: FACTION_TOKEN_BONUS_FAME,
      },
    };
    const influenceAction: LegalAction = {
      DiscardFactionTokenForBonus: {
        token_id: FACTION_TOKEN_FIRE_GEM,
        bonus: FACTION_TOKEN_BONUS_INFLUENCE,
      },
    };

    expect(formatAction(useAction)).toBe("Use Orb of Twilight");
    expect(formatAction(fameAction)).toBe("Discard Fire Gem (+1 Fame)");
    expect(formatAction(influenceAction)).toBe("Discard Fire Gem (+3 Influence)");
  });
});
