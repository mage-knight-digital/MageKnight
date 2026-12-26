import { describe, expect, it } from "bun:test";
import {
  FACTION_DARK_CRUSADERS,
  FACTION_ELEMENTALIST,
  FACTION_TOKEN_CATALOG,
  FACTION_TOKEN_HEALING_HERBS,
  FACTION_TOKEN_ORB_OF_TWILIGHT,
  getFactionTokenInfo,
} from "../src/index.js";

describe("factionTokens catalog", () => {
  it("contains all 12 Shades of Tezla faction tokens (6 Elementalist, 6 Dark Crusaders)", () => {
    const entries = Object.values(FACTION_TOKEN_CATALOG);
    expect(entries).toHaveLength(12);
    expect(entries.filter((e) => e.faction === FACTION_ELEMENTALIST)).toHaveLength(6);
    expect(entries.filter((e) => e.faction === FACTION_DARK_CRUSADERS)).toHaveLength(6);
  });

  it("looks up known tokens and rejects unknown or Object.prototype keys", () => {
    const herbs = getFactionTokenInfo(FACTION_TOKEN_HEALING_HERBS);
    expect(herbs?.name).toBe("Healing Herbs");
    expect(herbs?.faction).toBe(FACTION_ELEMENTALIST);

    const orb = getFactionTokenInfo(FACTION_TOKEN_ORB_OF_TWILIGHT);
    expect(orb?.name).toBe("Orb of Twilight");
    expect(orb?.faction).toBe(FACTION_DARK_CRUSADERS);

    expect(getFactionTokenInfo("unknown_token")).toBeUndefined();
    expect(getFactionTokenInfo("toString")).toBeUndefined();
    expect(getFactionTokenInfo("constructor")).toBeUndefined();
  });
});
