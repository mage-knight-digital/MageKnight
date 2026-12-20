/**
 * ControlOverOffersDecision — solo Lost Legion variant prompt before round-end offer refresh.
 *
 * Displays the current Spell and Advanced Action offers (index 0 = top/newest,
 * last index = bottom/oldest). The bottom-most cards are always removed; when an
 * offer has 3 cards, the player may optionally also remove its middle card.
 */

import { useCallback, useMemo, useState } from "react";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import {
  extractControlOverOffersOptions,
  type ControlOverOffersOption,
} from "../../rust/legalActionUtils";
import {
  PENDING_KIND_CONTROL_OVER_OFFERS,
  type CardId,
  type ClientOffers,
  type ClientPlayer,
  type LegalAction,
} from "../../rust/types";
import { formatEntityName } from "@mage-knight/shared";
import { getCardSpriteStyle } from "../../utils/cardAtlas";
import { TableQuestion } from "../TableQuestion";
import "./ControlOverOffersDecision.css";

const OFFER_CARD_HEIGHT = 156;
const FULL_OFFER_SIZE = 3;

export interface ControlOverOffersViewModel {
  readonly isActive: boolean;
  readonly title: string;
  readonly hasDummy: boolean;
  readonly spells: readonly CardId[];
  readonly advancedActions: readonly CardId[];
  readonly canRemoveMiddleSpell: boolean;
  readonly canRemoveMiddleAa: boolean;
  readonly options: readonly ControlOverOffersOption[];
}

export function buildControlOverOffersModel(
  player: ClientPlayer | null,
  offers: ClientOffers | null | undefined,
  hasDummy: boolean,
  legalActions: readonly LegalAction[]
): ControlOverOffersViewModel {
  const pending = player?.pending;
  const options = extractControlOverOffersOptions(legalActions);
  const isActive =
    pending?.kind === PENDING_KIND_CONTROL_OVER_OFFERS && options.length > 0;
  const canRemoveMiddleAa = options.some((opt) => opt.removeMiddleAa);
  const canRemoveMiddleSpell = options.some((opt) => opt.removeMiddleSpell);

  return {
    isActive,
    title: pending?.label || "Control Over the Offers",
    hasDummy,
    spells: offers?.spells ?? [],
    advancedActions: offers?.advancedActions ?? [],
    canRemoveMiddleSpell,
    canRemoveMiddleAa,
    options,
  };
}

function slotRole(index: number, count: number): "top" | "middle" | "bottom" {
  if (index === count - 1) return "bottom";
  if (count >= FULL_OFFER_SIZE && index === 1) return "middle";
  return "top";
}

function OfferColumn({
  title,
  cards,
  canRemoveMiddle,
  removeMiddle,
  onToggleMiddle,
  dummyBottomNote,
  testIdPrefix,
}: {
  readonly title: string;
  readonly cards: readonly CardId[];
  readonly canRemoveMiddle: boolean;
  readonly removeMiddle: boolean;
  readonly onToggleMiddle: () => void;
  readonly dummyBottomNote: string;
  readonly testIdPrefix: string;
}) {
  return (
    <section className="control-offers__column" aria-label={title}>
      <h3 className="control-offers__column-title">{title}</h3>
      <div className="control-offers__cards">
        {cards.map((cardId, index) => {
          const role = slotRole(index, cards.length);
          const spriteStyle = getCardSpriteStyle(cardId, OFFER_CARD_HEIGHT);
          const cardName = formatEntityName(cardId);
          const isMarkedForRemoval =
            role === "bottom" || (role === "middle" && removeMiddle);
          const statusLabel =
            role === "top"
              ? "Kept"
              : role === "bottom"
                ? `Removed (${dummyBottomNote})`
                : !canRemoveMiddle
                  ? "Kept"
                  : removeMiddle
                    ? "Will remove (to deck bottom)"
                    : "Kept (click to remove)";

          const content = (
            <>
              <div
                className={`control-offers__card-art ${isMarkedForRemoval ? "is-removing" : ""}`}
                style={spriteStyle ?? undefined}
                aria-hidden={spriteStyle !== null}
              >
                {spriteStyle === null && (
                  <span className="control-offers__card-fallback">{cardName}</span>
                )}
              </div>
              <span className="control-offers__card-name">{cardName}</span>
              <span className="control-offers__slot-label">{statusLabel}</span>
            </>
          );

          if (role === "middle" && canRemoveMiddle) {
            return (
              <button
                key={`${cardId}-${index}`}
                type="button"
                className={`control-offers__slot control-offers__slot--toggle ${removeMiddle ? "is-removing" : ""}`}
                onClick={onToggleMiddle}
                aria-pressed={removeMiddle}
                data-testid={`${testIdPrefix}-middle-toggle`}
              >
                {content}
              </button>
            );
          }

          return (
            <div
              key={`${cardId}-${index}`}
              className={`control-offers__slot ${isMarkedForRemoval ? "is-removing" : ""}`}
              data-testid={`${testIdPrefix}-slot-${role}`}
            >
              {content}
            </div>
          );
        })}
      </div>
    </section>
  );
}

export interface ControlOverOffersViewProps {
  readonly model: ControlOverOffersViewModel;
  readonly epoch: number;
  readonly onDispatch: (action: LegalAction, actionEpoch: number) => void;
}

export function ControlOverOffersView({
  model,
  epoch,
  onDispatch,
}: ControlOverOffersViewProps) {
  if (!model.isActive) {
    return null;
  }

  // Key on epoch so local toggle state resets cleanly on every new prompt, resync, or reconnect.
  return (
    <ControlOverOffersDialog
      key={epoch}
      model={model}
      epoch={epoch}
      onDispatch={onDispatch}
    />
  );
}

function ControlOverOffersDialog({
  model,
  epoch,
  onDispatch,
}: ControlOverOffersViewProps) {
  const [removeMiddleAa, setRemoveMiddleAa] = useState(false);
  const [removeMiddleSpell, setRemoveMiddleSpell] = useState(false);

  const effectiveAa = model.canRemoveMiddleAa && removeMiddleAa;
  const effectiveSpell = model.canRemoveMiddleSpell && removeMiddleSpell;
  const matchingOption = model.options.find(
    (opt) =>
      opt.removeMiddleAa === effectiveAa &&
      opt.removeMiddleSpell === effectiveSpell
  );

  const spellBottomNote = model.hasDummy ? "Dummy crystal" : "to deck bottom";
  const aaBottomNote = model.hasDummy ? "Dummy deck" : "to deck bottom";

  const handleConfirm = () => {
    if (!matchingOption) return;
    setRemoveMiddleAa(false);
    setRemoveMiddleSpell(false);
    onDispatch(matchingOption.action, epoch);
  };

  return (
    <TableQuestion isSpread testId="control-over-offers-overlay">
      <div className="control-offers" role="dialog" aria-label={model.title}>
        <header className="control-offers__header">
          <h2 className="control-offers__title">{model.title}</h2>
          <p className="control-offers__note">
            Bottom cards are always removed. Optionally toggle the middle card of
            one or both offers before new cards are revealed.
          </p>
        </header>

        <div className="control-offers__columns">
          <OfferColumn
            title="Spell Offer"
            cards={model.spells}
            canRemoveMiddle={model.canRemoveMiddleSpell}
            removeMiddle={effectiveSpell}
            onToggleMiddle={() => setRemoveMiddleSpell((prev) => !prev)}
            dummyBottomNote={spellBottomNote}
            testIdPrefix="control-offers-spell"
          />
          <OfferColumn
            title="Advanced Action Offer"
            cards={model.advancedActions}
            canRemoveMiddle={model.canRemoveMiddleAa}
            removeMiddle={effectiveAa}
            onToggleMiddle={() => setRemoveMiddleAa((prev) => !prev)}
            dummyBottomNote={aaBottomNote}
            testIdPrefix="control-offers-aa"
          />
        </div>

        <footer className="control-offers__footer">
          <button
            type="button"
            className="choice-plates__plate choice-plates__plate--confirm control-offers__confirm"
            disabled={!matchingOption}
            onClick={handleConfirm}
            data-testid="control-offers-confirm-btn"
          >
            Confirm Offer Refresh
          </button>
        </footer>
      </div>
    </TableQuestion>
  );
}

export function ControlOverOffersDecision() {
  const { state, sendAction, legalActions, epoch } = useGame();
  const player = useMyPlayer();

  const model = useMemo(
    () =>
      buildControlOverOffersModel(
        player,
        state?.offers,
        state?.dummyPlayer != null,
        legalActions
      ),
    [player, state?.offers, state?.dummyPlayer, legalActions]
  );

  const handleDispatch = useCallback(
    (action: LegalAction, actionEpoch: number) => {
      sendAction(action, actionEpoch);
    },
    [sendAction]
  );

  return (
    <ControlOverOffersView
      model={model}
      epoch={epoch}
      onDispatch={handleDispatch}
    />
  );
}
