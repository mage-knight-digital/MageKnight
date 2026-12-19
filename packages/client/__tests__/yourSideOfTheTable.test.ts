import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "bun:test";
import { CARD_MARCH, CARD_RAGE, CARD_WOUND, type CardId, type RustEvent } from "@mage-knight/shared";
import { CARD_ASPECT } from "../src/components/CardInteraction/cardStageGeometry";
import { extractSkillActions, getNextLevelFame } from "../src/components/HeroMat/heroMatData";
import {
  countOwnTurns,
  getPlayedCardHeight,
  getPlayedCards,
  getPlayedCardSlots,
  withoutHeldCard,
} from "../src/components/Hand/playedCards";
import { buildSiteActionItems } from "../src/components/SiteActionList";
import { extractSiteActions } from "../src/rust/legalActionUtils";
import type { LegalAction } from "../src/rust/types";
import { PIXI_FONT_UI } from "../src/utils/pixiFonts";
import { getTableMiddle, getTableUnit } from "../src/utils/tableLayout";

const ME = "player_0";
const CARD_TRANQUILITY = "tranquility" as CardId;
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

  it("keeps distinct metadata across non-card undo and choice-undo-replay sequences", () => {
    const moved = { type: "playerMoved", player_id: ME, from: { q: 0, r: 0 }, to: { q: 1, r: 0 } } as unknown as RustEvent;
    // Powered Rage -> move -> undo move -> basic Rage -> undo basic Rage:
    // Without non-card undo accounting, the remaining Rage would lose powered/red metadata.
    const nonCardUndoEvents = [
      turnStarted(ME),
      played(CARD_RAGE, "basic"),
      turnStarted(ME),
      played(CARD_RAGE, "powered", "red"),
      moved,
      undone(ME),
      played(CARD_RAGE, "basic"),
      undone(ME),
    ];
    expect(getPlayedCards([CARD_RAGE], nonCardUndoEvents, ME)).toEqual([
      { key: `${CARD_RAGE}-0`, cardId: CARD_RAGE, isSideways: false, isPowered: true, manaColor: "red" },
    ]);

    // Choice frame alignment: March A sideways -> March B basic -> Tranquility basic -> choiceResolved ->
    // undo Heal, Tranquility, March B -> replay March B basic -> undo March B: remaining March A stays sideways.
    const choiceResolved = { type: "choiceResolved", player_id: ME, card_id: CARD_TRANQUILITY } as unknown as RustEvent;
    const choiceUndoReplayEvents = [
      turnStarted(ME),
      played(CARD_MARCH, { sideways: "move" }),
      played(CARD_MARCH, "basic"),
      played(CARD_TRANQUILITY, "basic"),
      choiceResolved,
      undone(ME),
      undone(ME),
      undone(ME),
      played(CARD_MARCH, "basic"),
      undone(ME),
    ];
    expect(getPlayedCards([CARD_MARCH], choiceUndoReplayEvents, ME)).toEqual([
      { key: `${CARD_MARCH}-0`, cardId: CARD_MARCH, isSideways: true, isPowered: false, manaColor: undefined },
    ]);
  });

  it("leaves out only the last copy of a card still held up", () => {
    const cards = getPlayedCards([CARD_RAGE, CARD_MARCH, CARD_RAGE], [], ME);
    expect(withoutHeldCard(cards, CARD_RAGE).map(({ key }) => key)).toEqual([`${CARD_RAGE}-0`, `${CARD_MARCH}-0`]);
    expect(withoutHeldCard(cards, null)).toBe(cards);
  });

  it("keeps played card edges inside the middle region even in narrow 600x1000 viewports", () => {
    const many: CardId[] = Array.from({ length: 12 }, () => CARD_MARCH);
    for (const viewport of [DESKTOP, SMALL_LAPTOP, { width: 600, height: 1000 }]) {
      const { left, width } = getTableMiddle(viewport);
      const baseHeight = getPlayedCardHeight(viewport);
      const baseWidth = baseHeight * CARD_ASPECT;
      for (const count of [1, 2, 12]) {
        const cards = getPlayedCards(many.slice(0, count), [], ME);
        const slots = getPlayedCardSlots(cards, viewport, "board");
        expect(slots).toHaveLength(cards.length);
        for (const slot of slots) {
          const halfWidth = (baseWidth * slot.scale) / 2;
          expect(Number.isFinite(slot.x)).toBe(true);
          expect(slot.x - halfWidth).toBeGreaterThanOrEqual(left - 0.01);
          expect(slot.x + halfWidth).toBeLessThanOrEqual(left + width + 0.01);
        }
      }
    }
  });

  it("keeps a sideways card between the plates when an upright one lies after it", () => {
    const events = [
      turnStarted(ME),
      ...Array.from({ length: 3 }, () => played(CARD_MARCH, { sideways: "move" })),
      played(CARD_RAGE, "basic"),
    ];
    const cards = getPlayedCards([CARD_MARCH, CARD_MARCH, CARD_MARCH, CARD_RAGE], events, ME);
    expect(cards.map(({ isSideways }) => isSideways)).toEqual([true, true, true, false]);

    for (const viewport of [{ width: 650, height: 720 }, SMALL_LAPTOP, DESKTOP]) {
      const { left, width } = getTableMiddle(viewport);
      const height = getPlayedCardHeight(viewport);
      const slots = getPlayedCardSlots(cards, viewport, "board");
      expect(slots).toHaveLength(cards.length);
      slots.forEach((slot, index) => {
        const halfWidth = ((cards[index]?.isSideways ? height : height * CARD_ASPECT) * slot.scale) / 2;
        expect(slot.x - halfWidth).toBeGreaterThanOrEqual(left - 0.01);
        expect(slot.x + halfWidth).toBeLessThanOrEqual(left + width + 0.01);
      });
    }
  });

  it("keeps played-card metadata while End Turn is paused (e.g. Crystal Joy reclaim) until next turn starts", () => {
    const turnEnded = (player_id: string) => ({ type: "turnEnded", player_id }) as unknown as RustEvent;
    const pausedEvents = [
      turnStarted(ME),
      played(CARD_MARCH, { sideways: "move" }),
      played(CARD_RAGE, "powered", "red"),
      turnEnded(ME),
    ];
    expect(getPlayedCards([CARD_MARCH, CARD_RAGE], pausedEvents, ME)).toEqual([
      { key: `${CARD_MARCH}-0`, cardId: CARD_MARCH, isSideways: true, isPowered: false, manaColor: undefined },
      { key: `${CARD_RAGE}-0`, cardId: CARD_RAGE, isSideways: false, isPowered: true, manaColor: "red" },
    ]);
    const nextTurnEvents = [...pausedEvents, turnStarted(ME)];
    expect(getPlayedCards([CARD_MARCH], nextTurnEvents, ME)).toEqual([
      { key: `${CARD_MARCH}-0`, cardId: CARD_MARCH, isSideways: false, isPowered: false, manaColor: undefined },
    ]);
  });

  it("lifts played cards into a visible positive-scale row above corner plates when plates meet at 550x720", () => {
    const narrow = { width: 550, height: 720 };
    expect(getTableMiddle(narrow).width).toBe(0);
    const cards = getPlayedCards([CARD_MARCH, CARD_RAGE], [], ME);
    const slots = getPlayedCardSlots(cards, narrow, "board");
    expect(slots).toHaveLength(cards.length);
    const baseHeight = getPlayedCardHeight(narrow);
    const baseWidth = baseHeight * CARD_ASPECT;
    const plateBandTop = narrow.height - getTableUnit(narrow) * 14;
    for (const slot of slots) {
      expect(slot.scale).toBeGreaterThan(0);
      const halfWidth = (baseWidth * slot.scale) / 2;
      const halfHeight = (baseHeight * slot.scale) / 2;
      expect(slot.x - halfWidth).toBeGreaterThanOrEqual(0);
      expect(slot.x + halfWidth).toBeLessThanOrEqual(narrow.width);
      expect(slot.y - halfHeight).toBeGreaterThanOrEqual(0);
      expect(slot.y + halfHeight).toBeLessThanOrEqual(plateBandTop + 0.01);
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

  it("tells skills you can use from skills you can turn down or flip back", () => {
    const use: LegalAction = { UseSkill: { skill_id: "arythea_burning_power" } };
    const turnDown: LegalAction = { ReturnInteractiveSkill: { skill_id: "arythea_ritual_of_pain" } };
    const flipBack: LegalAction = { FlipSkillBack: { skill_id: "krang_shamanic_ritual" } };
    const { usable, returnable, flippable } = extractSkillActions([use, turnDown, flipBack, "EndTurn"]);
    expect([...usable]).toEqual([["arythea_burning_power", use]]);
    expect([...returnable]).toEqual([["arythea_ritual_of_pain", turnDown]]);
    expect([...flippable]).toEqual([["krang_shamanic_ritual", flipBack]]);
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

describe("canvas typography", () => {
  it("matches --font-ui in styles/index.css so canvas and DOM text share the same stack", () => {
    const css = readFileSync(resolve(import.meta.dir, "../src/styles/index.css"), "utf8");
    const match = css.match(/--font-ui:\s*([^;]+);/);
    expect(match?.[1]?.trim()).toBe(PIXI_FONT_UI);
  });
});
