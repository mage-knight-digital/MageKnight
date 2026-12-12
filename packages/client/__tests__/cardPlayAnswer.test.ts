import { describe, expect, it } from "bun:test";
import { CARD_MARCH, type PlayableCard } from "@mage-knight/shared";
import { resolvePlayAnswer } from "../src/components/CardInteraction/cardPlayAnswer";
import {
  CARD_INTERACTION_ACTION_COMPLETED,
  CARD_INTERACTION_ENGINE_CHOICE_REQUIRED,
  type CardInteractionState,
  type RustPendingInfo,
} from "../src/components/CardInteraction/types";

const SENT_AT_EPOCH = 7;

const sentPlay: CardInteractionState = {
  type: "completing",
  cardId: CARD_MARCH,
  cardIndex: 0,
  snapshotEpoch: SENT_AT_EPOCH,
  playability: {} as PlayableCard,
  cardActions: { handIndex: 0, cardId: CARD_MARCH, powered: [], sideways: [] },
  sourceRect: {} as DOMRect,
};

const question: RustPendingInfo = { kind: "choice", label: "Choose an option", options: ["Move 3"] };

describe("resolvePlayAnswer", () => {
  it("waits while the snapshot is the one the play was made from", () => {
    // This snapshot has no question in it, which used to read as "the play is over".
    expect(resolvePlayAnswer(sentPlay, { epoch: SENT_AT_EPOCH, hasChoices: false, pending: null })).toBeNull();
  });

  it("asks the question the newer snapshot carries", () => {
    expect(resolvePlayAnswer(sentPlay, { epoch: SENT_AT_EPOCH + 1, hasChoices: true, pending: question })).toEqual({
      type: CARD_INTERACTION_ENGINE_CHOICE_REQUIRED,
      pendingChoice: question,
    });
  });

  it("lets the card go when nothing is asked, or when another screen asks it", () => {
    for (const pending of [null, { ...question, kind: "decompose" }]) {
      expect(resolvePlayAnswer(sentPlay, { epoch: SENT_AT_EPOCH + 1, hasChoices: false, pending })).toEqual({
        type: CARD_INTERACTION_ACTION_COMPLETED,
      });
    }
  });

  it("says nothing while no play is under way", () => {
    expect(resolvePlayAnswer({ type: "idle" }, { epoch: 1, hasChoices: true, pending: question })).toBeNull();
  });
});
