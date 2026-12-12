import { describe, expect, it } from "bun:test";
import { CARD_MARCH, CARD_RAGE, CARD_WOUND, type CardId, type RustEvent } from "@mage-knight/shared";
import { extractSkillActions, getNextLevelFame } from "../src/components/HeroMat/heroMatData";
import { countOwnTurns, getPlayedCards, getPlayedCardSlots, withoutHeldCard } from "../src/components/Hand/playedCards";
import { buildSiteActionItems } from "../src/components/SiteActionList";
import { extractSiteActions } from "../src/rust/legalActionUtils";
import type { LegalAction } from "../src/rust/types";
import { getTableMiddle } from "../src/utils/tableLayout";

const ME = "player_0";
const SOMEONE_ELSE = "player_1";
const DESKTOP = { width: 1440, height: 900 };
const SMALL_LAPTOP = { width: 1024, height: 768 };

const played = (card_id: string, mode: unknown, mana_color?: string, player_id = ME) =>
  ({ type: "cardPlayed", player_id, card_id, mode, mana_color }) as unknown as RustEvent;
const undone = (player_id = ME) => ({ type: "undone", player_id }) as unknown as RustEvent;
const turnStarted = (player_id: string) => ({ type: "turnStarted", player_id }) as unknown as RustEvent;

describe("the cards in front of you", () => {
  it("shows how each one was played", () => {
    const cards = getPlayedCards(
      [CARD_MARCH, CARD_RAGE, CARD_WOUND],
      [played(CARD_MARCH, "basic"), played(CARD_RAGE, "powered", "red"), played(CARD_WOUND, { sideways: "attack" })],
      ME,
    );
    expect(cards.map(({ isPowered, isSideways, manaColor }) => ({ isPowered, isSideways, manaColor }))).toEqual([
      { isPowered: false, isSideways: false, manaColor: undefined },
      { isPowered: true, isSideways: false, manaColor: "red" },
      { isPowered: false, isSideways: true, manaColor: undefined },
    ]);
  });

  it("goes by the latest play when an earlier one was taken back, and by your own plays", () => {
    const events = [
      played(CARD_RAGE, "basic"),
      played(CARD_RAGE, "powered", "red"),
      played(CARD_RAGE, "basic", undefined, SOMEONE_ELSE),
    ];
    expect(getPlayedCards([CARD_RAGE], events, ME)[0]).toMatchObject({ isPowered: true, manaColor: "red" });
  });

  it("excludes an undone powered play before matching a surviving normal copy", () => {
    const events = [
      played(CARD_RAGE, "basic"),
      played(CARD_RAGE, "powered", "red"),
      undone(ME),
    ];
    expect(getPlayedCards([CARD_RAGE], events, ME)[0]).toEqual({
      key: `${CARD_RAGE}-0`,
      cardId: CARD_RAGE,
      isSideways: false,
      isPowered: false,
      manaColor: undefined,
    });
  });

  it("keeps distinct metadata for two surviving copies, ignores undone non-card moves, and resets across turns", () => {
    const moved = { type: "playerMoved", player_id: ME, from: { q: 0, r: 0 }, to: { q: 1, r: 0 } } as unknown as RustEvent;
    const events = [
      turnStarted(ME),
      played(CARD_RAGE, "powered", "red"),
      turnStarted(ME),
      played(CARD_RAGE, "basic"),
      moved,
      undone(ME),
      played(CARD_RAGE, "powered", "red"),
    ];
    expect(getPlayedCards([CARD_RAGE, CARD_RAGE], events, ME)).toEqual([
      { key: `${CARD_RAGE}-0`, cardId: CARD_RAGE, isSideways: false, isPowered: false, manaColor: undefined },
      { key: `${CARD_RAGE}-1`, cardId: CARD_RAGE, isSideways: false, isPowered: true, manaColor: "red" },
    ]);
  });

  it("leaves out only the last copy of a card still held up", () => {
    const cards = getPlayedCards([CARD_RAGE, CARD_MARCH, CARD_RAGE], [], ME);
    expect(withoutHeldCard(cards, CARD_RAGE).map(({ key }) => key)).toEqual([`${CARD_RAGE}-0`, `${CARD_MARCH}-0`]);
    expect(withoutHeldCard(cards, null)).toBe(cards);
  });

  it("keeps a long turn's cards between the corner plates", () => {
    const many: CardId[] = Array.from({ length: 12 }, () => CARD_MARCH);
    for (const viewport of [DESKTOP, SMALL_LAPTOP]) {
      const { left, width } = getTableMiddle(viewport);
      const slots = getPlayedCardSlots(getPlayedCards(many, [], ME), viewport, "ready");
      expect(slots.at(0)!.x).toBeGreaterThan(left);
      expect(slots.at(-1)!.x).toBeLessThan(left + width);
    }
  });

  it("counts only your own turns", () => {
    expect(countOwnTurns([turnStarted(ME), turnStarted(SOMEONE_ELSE), turnStarted(ME)], ME)).toBe(2);
  });
});

describe("the hero's mat", () => {
  it("looks past a threshold that fame already reached, and stops at the top level", () => {
    expect(getNextLevelFame(1, 0)).toBe(3);
    expect(getNextLevelFame(1, 4)).toBe(8);
    expect(getNextLevelFame(10, 120)).toBeNull();
  });

  it("tells skills you can use from skills you can turn down", () => {
    const use: LegalAction = { UseSkill: { skill_id: "arythea_burning_power" } };
    const turnDown: LegalAction = { ReturnInteractiveSkill: { skill_id: "arythea_ritual_of_pain" } };
    const { usable, returnable } = extractSkillActions([use, turnDown, "EndTurn"]);
    expect([...usable]).toEqual([["arythea_burning_power", use]]);
    expect([...returnable]).toEqual([["arythea_ritual_of_pain", turnDown]]);
  });
});

describe("moves a site offers", () => {
  it("lists each kind of move once, however many units it covers", () => {
    const recruit = (offer_index: number): LegalAction => ({
      RecruitUnit: { unit_id: "peasants", offer_index, influence_cost: 4 },
    });
    const items = buildSiteActionItems(extractSiteActions(["BeginInteraction", recruit(0), recruit(1), "PlunderSite"]));
    expect(items.map(({ label }) => label)).toEqual(["Talk to the locals", "Recruit a Unit", "Plunder the village"]);
  });

  it("is empty where there is nothing to do", () => {
    expect(buildSiteActionItems(extractSiteActions(["EndTurn", "DeclareRest"]))).toEqual([]);
  });

  it("opens the units offer for monastery learning and the AA offer for city learning", () => {
    const monastery: LegalAction = { LearnAdvancedAction: { card_id: CARD_MARCH, offer_index: 0 } };
    const city: LegalAction = { BuyCityAdvancedAction: { card_id: CARD_RAGE, offer_index: 0 } };
    expect(buildSiteActionItems(extractSiteActions([monastery]))[0]?.siteAction).toEqual({
      kind: "openUnitOffer",
    });
    expect(buildSiteActionItems(extractSiteActions([city]))[0]?.siteAction).toEqual({
      kind: "openAAOffer",
    });
  });
});
