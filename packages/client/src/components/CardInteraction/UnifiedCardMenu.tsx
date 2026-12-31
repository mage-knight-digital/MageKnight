/**
 * UnifiedCardMenu - playing the card you are holding up.
 *
 * The hand carries the card to the stage (see cardStageGeometry). This lays
 * buttons over the two effects printed on it and stands its sideways plays
 * beside it. If the play then asks a question, the card stays up with the
 * answers next to it.
 */

import { memo, useCallback, useEffect, useMemo, type CSSProperties, type ReactNode } from "react";
import {
  COMBAT_PHASE_ASSIGN_DAMAGE,
  COMBAT_PHASE_ATTACK,
  COMBAT_PHASE_BLOCK,
  COMBAT_PHASE_RANGED_SIEGE,
  formatEntityName,
  MANA_BLACK,
  MANA_GOLD,
  PLAY_SIDEWAYS_AS_INFLUENCE,
  TIME_OF_DAY_DAY,
  type BasicManaColor,
  type SidewaysAs,
} from "@mage-knight/shared";
import { ACTION_UNDO, type CardId, type ClientGameState, type ClientPlayer } from "../../rust/types";
import { useGame } from "../../hooks/useGame";
import { useHeldKeyboard } from "../../hooks/useHeldKeyboard";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { useViewport } from "../../hooks/useViewport";
import { useWarmedSpriteCanvas } from "../../hooks/useWarmedSpriteCanvas";
import { extractChoiceOptions, hasAction, type ChoiceOption } from "../../rust/legalActionUtils";
import { useRegisterOverlay } from "../../contexts/OverlayContext";
import { playSound } from "../../utils/audioManager";
import { useCombatEnemyControlsBottom } from "../../utils/combatLayoutSync";
import { isUnhandledEscapeKey } from "../../utils/hotkeys";
import {
  CARD_CATEGORY_WOUND,
  getCardCategory,
  getCardManaColors,
  getCardSpriteData,
  getCardSpriteStyle,
} from "../../utils/cardAtlas";
import { ChoicePlates, getAutoResolvableSingleChoice, getChoiceQuestion } from "../ChoicePlates";
import { ManaPiece } from "../ManaPiece";
import {
  TableGlyph,
  TABLE_GLYPH_ATTACK,
  TABLE_GLYPH_BLOCK,
  TABLE_GLYPH_INFLUENCE,
  TABLE_GLYPH_MOVE,
  type TableGlyphName,
} from "../TableGlyph";
import { buildCardPlayOptions, type CardPlayOption } from "./cardPlayOptions";
import { resolvePlayAnswer } from "./cardPlayAnswer";
import { selectCardPlay } from "./cardPlaySelection";
import {
  CARD_ASPECT,
  getCardPanels,
  getCardStageAsideLayout,
  getCardStageRect,
  resolveChoiceAsideBottomClearance,
  type CardPanel,
} from "./cardStageGeometry";
import { useCardInteraction } from "./useCardInteraction";
import {
  CARD_INTERACTION_ACTION_COMPLETED,
  CARD_INTERACTION_CLOSE_MENU,
  CARD_INTERACTION_ENGINE_CHOICE_REQUIRED,
  CARD_INTERACTION_SELECT_BASIC,
  CARD_INTERACTION_SELECT_CHOICE,
  CARD_INTERACTION_SELECT_SIDEWAYS,
  CARD_INTERACTION_STATE_ACTION_SELECT,
  CARD_INTERACTION_STATE_COMPLETING,
  CARD_INTERACTION_STATE_EFFECT_CHOICE,
  CARD_INTERACTION_STATE_IDLE,
  CARD_STAGE_POINTER_DISMISS_EVENT,
} from "./types";
import "./UnifiedCardMenu.css";

const UNANSWERED_PLAY_MS = 5000;
const NOT_PLAYABLE_NOW = "Can't use now";
const NOT_USABLE_DURING_PARLEY = "Not usable during parley";
const POWERED_NOT_PLAYABLE_NOW = "Can't power now";
/** A sideways card beside the stage is this share of the held card's height. */
const SIDEWAYS_CARD_SHARE = 0.3;

const SIDEWAYS_LABELS: Record<SidewaysAs, { readonly label: string; readonly glyph: TableGlyphName }> = {
  move: { label: "+1 Move", glyph: TABLE_GLYPH_MOVE },
  influence: { label: "+1 Influence", glyph: TABLE_GLYPH_INFLUENCE },
  attack: { label: "+1 Attack", glyph: TABLE_GLYPH_ATTACK },
  block: { label: "+1 Block", glyph: TABLE_GLYPH_BLOCK },
};

function hasUsableMana(state: ClientGameState | null, player: ClientPlayer | null): boolean {
  if (!player) return false;
  if (player.manaTokens.length > 0) return true;
  if (player.stolenManaDie && !player.stolenManaDie.isUsed) return true;
  const crystalTotal = player.crystals.red + player.crystals.blue + player.crystals.green + player.crystals.white;
  if (crystalTotal > 0) return true;
  if (!state || player.usedManaFromSource) return false;
  const isDay = state.timeOfDay === TIME_OF_DAY_DAY;
  return state.source.dice.some((die) => {
    if (die.isDepleted || die.takenByPlayerId !== null) return false;
    if (die.color === MANA_GOLD) return isDay;
    if (die.color === MANA_BLACK) return !isDay;
    return true;
  });
}

function hasUsableManaColor(
  state: ClientGameState | null,
  player: ClientPlayer | null,
  color: BasicManaColor,
): boolean {
  if (!player) return false;
  const isDay = state ? state.timeOfDay === TIME_OF_DAY_DAY : true;
  if (player.crystals[color] > 0) return true;
  if (player.manaTokens.some((token) => token.color === color || (isDay && token.color === MANA_GOLD))) {
    return true;
  }
  if (
    player.stolenManaDie &&
    !player.stolenManaDie.isUsed &&
    (player.stolenManaDie.color === color || (isDay && player.stolenManaDie.color === MANA_GOLD))
  ) {
    return true;
  }
  if (!state || player.usedManaFromSource) return false;
  return state.source.dice.some(
    (die) =>
      !die.isDepleted &&
      die.takenByPlayerId === null &&
      (die.color === color || (isDay && die.color === MANA_GOLD)),
  );
}

export function getBasicDisabledReason(
  state: ClientGameState | null,
  player?: ClientPlayer | null,
): string {
  const phase = state?.combat?.phase;
  if (phase === COMBAT_PHASE_RANGED_SIEGE) return "Ranged & Siege only";
  if (phase === COMBAT_PHASE_BLOCK) return "Block phase only";
  if (phase === COMBAT_PHASE_ASSIGN_DAMAGE) return "Not during damage";
  if (phase === COMBAT_PHASE_ATTACK) return "Attack phase only";
  if (player?.isInteracting && !state?.combat && !state?.pvpCombat) {
    return NOT_USABLE_DURING_PARLEY;
  }
  return NOT_PLAYABLE_NOW;
}

export function getPoweredDisabledReason(
  state: ClientGameState | null,
  player: ClientPlayer | null,
  basicIsLegal: boolean,
  cardId?: CardId,
): string {
  if (!basicIsLegal) return getBasicDisabledReason(state, player);
  if (state && state.source.dice.length > 0) {
    const requiredColors = cardId ? getCardManaColors(cardId) : [];
    if (requiredColors.length > 0) {
      if (!requiredColors.some((color) => hasUsableManaColor(state, player, color))) {
        return `Needs ${requiredColors.join(" or ")} mana`;
      }
      return state.combat ? getBasicDisabledReason(state) : POWERED_NOT_PLAYABLE_NOW;
    }
    if (!hasUsableMana(state, player)) return "Needs mana";
    return state.combat ? getBasicDisabledReason(state) : "No matching mana";
  }
  return POWERED_NOT_PLAYABLE_NOW;
}

function panelStyle(panel: CardPanel): CSSProperties {
  return {
    top: `${panel.top}%`,
    left: `${panel.left}%`,
    width: `${panel.width}%`,
    height: `${panel.height}%`,
  };
}

function describePayment(manaColor: BasicManaColor | null | undefined): string {
  return manaColor ? `with ${manaColor} mana` : "for free";
}

function getAnswers(choices: readonly ChoiceOption[], texts: readonly string[]) {
  return choices.map((choice) => ({
    ...choice,
    id: String(choice.choiceIndex),
    text: texts[choice.choiceIndex] ?? `Option ${choice.choiceIndex + 1}`,
  }));
}

/** The table stays in view around the raised card, but out of reach. */
function CardStage({ label, children }: { readonly label: string; readonly children: ReactNode }) {
  const heldKeyboard = useHeldKeyboard();
  return (
    <div {...heldKeyboard} className="card-stage" role="dialog" aria-label={label}>
      {children}
    </div>
  );
}

interface WarmedCardSpriteProps {
  readonly cardId: CardId;
  readonly height: number;
  readonly className: string;
  readonly ariaHidden?: boolean;
}

function WarmedCardSprite({ cardId, height, className, ariaHidden }: WarmedCardSpriteProps) {
  const spriteData = getCardSpriteData(cardId);
  const { useWarmedCanvas, spriteSrc, displayWidth, canvasRef } = useWarmedSpriteCanvas(
    spriteData,
    cardId,
    height,
    CARD_ASPECT,
  );

  if (useWarmedCanvas) {
    return (
      <span
        className={className}
        style={{ width: displayWidth, height }}
        data-sprite-src={spriteSrc}
        aria-hidden={ariaHidden}
      >
        <canvas ref={canvasRef} className="card-stage__canvas" />
      </span>
    );
  }

  return (
    <span
      className={className}
      style={getCardSpriteStyle(cardId, height) ?? undefined}
      aria-hidden={ariaHidden}
    />
  );
}

export const UnifiedCardMenu = memo(function UnifiedCardMenu() {
  const { state, sendAction, legalActions, epoch } = useGame();
  const player = useMyPlayer();
  const { state: interactionState, dispatch } = useCardInteraction();
  const viewport = useViewport();
  const isStageVisible =
    interactionState.type === CARD_INTERACTION_STATE_ACTION_SELECT ||
    interactionState.type === CARD_INTERACTION_STATE_EFFECT_CHOICE ||
    (interactionState.type === CARD_INTERACTION_STATE_COMPLETING && interactionState.isAnswer === true);
  const inCombat = state?.combat != null;
  // Wave 4 P2 follow-up: observe data-enemy-controls-bottom live so resizing while ChoicePlates
  // or CardStage is already open immediately updates beside clearance.
  const combatEnemyBottomY = useCombatEnemyControlsBottom(isStageVisible && inCombat);

  useRegisterOverlay(interactionState.type !== CARD_INTERACTION_STATE_IDLE);

  const canUndo = hasAction(legalActions, ACTION_UNDO);
  const choiceOptions = useMemo(() => extractChoiceOptions(legalActions), [legalActions]);

  // A held card belongs to the snapshot that supplied its actions.
  useEffect(() => {
    if (
      interactionState.type === CARD_INTERACTION_STATE_ACTION_SELECT &&
      interactionState.snapshotEpoch !== epoch
    ) {
      dispatch({ type: CARD_INTERACTION_CLOSE_MENU });
    }
  }, [interactionState, epoch, dispatch]);

  // Once a play is sent, either the rules ask a question or the play is over.
  // Fire cardPlay SFX strictly ONCE on committed CARD_INTERACTION_ACTION_COMPLETED
  // (never on initial play click, intermediate choice steps, cancel, or Undo).
  useEffect(() => {
    const answer = resolvePlayAnswer(interactionState, {
      epoch,
      hasChoices: choiceOptions.length > 0,
      pending: player?.pending ?? null,
    });
    if (!answer) return;
    if (answer.type === CARD_INTERACTION_ACTION_COMPLETED) {
      playSound("cardPlay");
    }
    dispatch(answer);
    if (answer.type !== CARD_INTERACTION_ENGINE_CHOICE_REQUIRED) return;

    const autoChoice = getAutoResolvableSingleChoice(
      getAnswers(choiceOptions, answer.pendingChoice.options),
      canUndo,
    );
    if (!autoChoice) return;
    if (sendAction(autoChoice.action, epoch) === false) return;
    dispatch({ type: CARD_INTERACTION_SELECT_CHOICE, choiceIndex: autoChoice.choiceIndex, snapshotEpoch: epoch });
  }, [interactionState, epoch, choiceOptions, player?.pending, canUndo, dispatch, sendAction]);

  // If keyboard Undo or another update clears the pending choice while the card is held up, release it.
  useEffect(() => {
    if (interactionState.type === CARD_INTERACTION_STATE_EFFECT_CHOICE && (!player?.pending || choiceOptions.length === 0)) {
      dispatch({ type: CARD_INTERACTION_ACTION_COMPLETED });
    }
  }, [interactionState.type, player?.pending, choiceOptions.length, dispatch]);

  // A play the server never answers must not hold the hand hostage. Each new
  // completing epoch gets its own full timeout window.
  const completingEpoch = interactionState.type === CARD_INTERACTION_STATE_COMPLETING ? interactionState.snapshotEpoch : null;
  useEffect(() => {
    if (completingEpoch === null) return;
    const timeout = setTimeout(() => dispatch({ type: CARD_INTERACTION_ACTION_COMPLETED }), UNANSWERED_PLAY_MS);
    return () => clearTimeout(timeout);
  }, [completingEpoch, dispatch]);

  const handleUndo = useCallback((shouldPlayUndoSound = true) => {
    if (sendAction(ACTION_UNDO, epoch) === false) return;
    if (shouldPlayUndoSound) playSound("uiUndo");
    dispatch({ type: CARD_INTERACTION_ACTION_COMPLETED });
  }, [sendAction, dispatch, epoch]);

  const handleUndoFromButton = useCallback(() => {
    handleUndo(false);
  }, [handleUndo]);

  const handleCancel = useCallback((restoreFocus = true) => {
    if (interactionState.type === CARD_INTERACTION_STATE_ACTION_SELECT) {
      if (!restoreFocus && typeof window !== "undefined") {
        window.dispatchEvent(new CustomEvent(CARD_STAGE_POINTER_DISMISS_EVENT));
      }
      dispatch({ type: CARD_INTERACTION_CLOSE_MENU });
    } else if (interactionState.type === CARD_INTERACTION_STATE_EFFECT_CHOICE && canUndo) {
      handleUndo(true);
    }
  }, [interactionState.type, canUndo, dispatch, handleUndo]);

  useEffect(() => {
    if (interactionState.type === CARD_INTERACTION_STATE_IDLE) return;
    const handleKeyDown = (event: KeyboardEvent) => {
      if (isUnhandledEscapeKey(event)) {
        event.preventDefault();
        event.stopPropagation();
        handleCancel(true);
      }
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [interactionState.type, handleCancel]);

  const handlePlay = useCallback(
    (option: CardPlayOption) => {
      const selection = selectCardPlay(interactionState, option, epoch);
      if (!selection) {
        dispatch({ type: CARD_INTERACTION_CLOSE_MENU });
        return;
      }
      if (sendAction(selection.action, selection.epoch) === false) return;
      playSound("uiClick");
      // Payment is part of the action, so a powered play completes like a basic one.
      dispatch(
        option.sidewaysAs
          ? { type: CARD_INTERACTION_SELECT_SIDEWAYS, as: option.sidewaysAs }
          : { type: CARD_INTERACTION_SELECT_BASIC }
      );
    },
    [interactionState, dispatch, sendAction, epoch]
  );

  const handleChoice = useCallback(
    (id: string) => {
      const option = choiceOptions.find((entry) => String(entry.choiceIndex) === id);
      if (!option) return;
      if (sendAction(option.action, epoch) === false) return;
      dispatch({ type: CARD_INTERACTION_SELECT_CHOICE, choiceIndex: option.choiceIndex, snapshotEpoch: epoch });
    },
    [choiceOptions, sendAction, dispatch, epoch]
  );

  const isCompletingAnswer =
    interactionState.type === CARD_INTERACTION_STATE_COMPLETING && interactionState.isAnswer === true;

  if (
    interactionState.type !== CARD_INTERACTION_STATE_ACTION_SELECT &&
    interactionState.type !== CARD_INTERACTION_STATE_EFFECT_CHOICE &&
    !isCompletingAnswer
  ) {
    return null;
  }

  const { cardId } = interactionState;
  const cardName = formatEntityName(cardId);
  const stage = getCardStageRect(viewport, { inCombat });
  let bottomClearance = 12;
  let minAsideTop: number | undefined;
  if (typeof document !== "undefined") {
    const toggle = document.querySelector(".activity-feed__toggle");
    const plate = document.querySelector(".turn-plate");
    const topEl = toggle ?? plate;
    if (topEl) {
      const rect = topEl.getBoundingClientRect();
      if (rect.height > 0 && rect.top < viewport.height) {
        bottomClearance = Math.max(bottomClearance, Math.ceil(viewport.height - rect.top + 12));
      }
    }
    if (inCombat) {
      let resolvedBottom = combatEnemyBottomY;
      if (resolvedBottom === null) {
        const combatEl = document.querySelector('[data-testid="combat-overlay"]');
        const rawBottom = combatEl?.getAttribute("data-enemy-controls-bottom");
        const parsedBottom = rawBottom ? Number(rawBottom) : NaN;
        if (Number.isFinite(parsedBottom) && parsedBottom > 0) {
          resolvedBottom = parsedBottom;
        }
      }
      if (resolvedBottom !== null && resolvedBottom > 0) {
        minAsideTop = resolvedBottom + 8;
      }
    }
  }

  const buildAsideMeta = (minHeight?: number, overrideBottomClearance?: number) => {
    const layout = getCardStageAsideLayout(
      viewport,
      stage,
      overrideBottomClearance ?? bottomClearance,
      {
        minHeight,
        minTop: minAsideTop,
      },
    );
    const className = [
      "card-stage__beside",
      inCombat && "card-stage__beside--combat",
      layout.placement === "above" && "card-stage__beside--above",
      layout.isNarrow && "card-stage__beside--narrow",
      layout.isShort && "card-stage__beside--short",
    ]
      .filter(Boolean)
      .join(" ");
    const style: CSSProperties =
      layout.placement === "beside"
        ? { left: layout.left, top: layout.top, maxWidth: layout.maxWidth, maxHeight: layout.maxHeight }
        : { left: layout.left, top: layout.top, width: layout.maxWidth, height: layout.maxHeight };
    return { layout, className, style };
  };

  if (isCompletingAnswer) {
    return (
      <CardStage label={cardName}>
        <div className="card-stage__card" style={{ ...stage }}>
          <WarmedCardSprite cardId={cardId} height={stage.height} className="card-stage__face" />
        </div>
      </CardStage>
    );
  }

  if (interactionState.type === CARD_INTERACTION_STATE_EFFECT_CHOICE) {
    const pendingChoice = player?.pending ?? interactionState.pendingChoice;
    const answers = getAnswers(choiceOptions, pendingChoice.options);
    // CardStage is a z-index 400 modal over TurnPlate (z-index 160); extend down to 24px
    // above viewport bottom in combat or whenever TurnPlate clearance leaves < 280px
    // so options and pinned Undo never clip on 1280x720, 1024x768, 960x640, or 1280x600.
    const choiceBottomClearance = resolveChoiceAsideBottomClearance({
      viewportHeight: viewport.height,
      stageTop: stage.top,
      bottomClearance,
      minAsideTop,
      inCombat,
    });
    const { className: asideClassName, style: asideStyle } = buildAsideMeta(
      undefined,
      choiceBottomClearance,
    );
    return (
      <CardStage label={cardName}>
        <div className="card-stage__card" style={{ ...stage }}>
          <WarmedCardSprite cardId={cardId} height={stage.height} className="card-stage__face" />
        </div>
        <div className={asideClassName} style={asideStyle}>
          <ChoicePlates
            question={getChoiceQuestion(pendingChoice.label, answers)}
            plates={answers}
            onSelect={handleChoice}
            onUndo={canUndo ? handleUndoFromButton : undefined}
          />
        </div>
      </CardStage>
    );
  }

  const options = buildCardPlayOptions(interactionState.cardActions);
  const category = getCardCategory(cardId);
  const panels = getCardPanels(category);
  const printsEffects = category !== CARD_CATEGORY_WOUND;
  const roughAside = buildAsideMeta(128).layout;
  const baseSidewaysWidth = Math.round(stage.height * SIDEWAYS_CARD_SHARE);
  const sidewaysWidth =
    roughAside.placement === "above"
      ? Math.min(baseSidewaysWidth, Math.max(80, Math.floor((roughAside.maxWidth - 16) / 2)))
      : Math.min(baseSidewaysWidth, Math.max(80, roughAside.maxWidth - 24));
  const sidewaysHeight = Math.round(sidewaysWidth * CARD_ASPECT);
  const estimatedSidewaysPanelHeight =
    options.sideways.length > 0
      ? 18 + 24 + options.sideways.length * (sidewaysHeight + 8)
      : 0;
  const { className: asideClassName, style: asideStyle } = buildAsideMeta(
    estimatedSidewaysPanelHeight || undefined,
  );

  return (
    <CardStage label={`Play ${cardName}`}>
      <button
        type="button"
        className="card-stage__away"
        onClick={(event) => handleCancel(event.detail === 0)}
        aria-label={`Put ${cardName} back`}
      />

      <div className="card-stage__card card-stage__card--landing" style={{ ...stage }}>
        {printsEffects && (
          <>
            <button
              type="button"
              className="card-stage__panel card-stage__panel--basic"
              style={panelStyle(panels.basic)}
              disabled={!options.basic.isLegal}
              onClick={() => handlePlay(options.basic)}
              aria-label="Play the basic effect"
            >
              {!options.basic.isLegal && (
                <span className="card-stage__reason" data-testid="card-stage-basic-reason">
                  {getBasicDisabledReason(state, player)}
                </span>
              )}
            </button>

            {options.powered.length === 1 ? (
              options.powered.map((option) => (
                <button
                  key={option.id}
                  type="button"
                  className="card-stage__panel card-stage__panel--powered"
                  style={panelStyle(panels.powered)}
                  disabled={!option.isLegal}
                  onClick={() => handlePlay(option)}
                  aria-label={option.isLegal ? `Play the powered effect ${describePayment(option.manaColor)}` : "Powered effect"}
                >
                  {!option.isLegal && (
                    <span className="card-stage__reason" data-testid="card-stage-powered-reason">
                      {getPoweredDisabledReason(state, player, options.basic.isLegal, cardId)}
                    </span>
                  )}
                </button>
              ))
            ) : (
              // Cards that take any basic color ask which one, on the panel it powers.
              <div className="card-stage__payments" style={panelStyle(panels.powered)} role="group" aria-label="Play the powered effect with">
                {options.powered.map((option) => (
                  <button
                    key={option.id}
                    type="button"
                    className="card-stage__payment"
                    onClick={() => handlePlay(option)}
                    aria-label={option.manaColor ? `${option.manaColor} mana` : "No mana"}
                  >
                    {option.manaColor ? <ManaPiece color={option.manaColor} /> : "Free"}
                  </button>
                ))}
              </div>
            )}
          </>
        )}
      </div>

      {options.sideways.length > 0 && (
        <div className={asideClassName} style={asideStyle}>
          <div className="card-stage__sideways">
            <p className="card-stage__sideways-title">Or turn it sideways</p>
            {options.sideways.map((option) => {
              const sideways = option.sidewaysAs && SIDEWAYS_LABELS[option.sidewaysAs];
              if (!sideways) return null;
              const isParleyInfluenceSideways =
                Boolean(player?.isInteracting) &&
                !inCombat &&
                state?.pvpCombat == null &&
                option.sidewaysAs === PLAY_SIDEWAYS_AS_INFLUENCE;
              return (
                <button
                  key={option.id}
                  type="button"
                  className={
                    isParleyInfluenceSideways
                      ? "card-stage__sideways-play card-stage__sideways-play--parley"
                      : "card-stage__sideways-play"
                  }
                  data-parley-sideways={isParleyInfluenceSideways ? "true" : undefined}
                  style={{ width: sidewaysWidth, height: sidewaysHeight }}
                  onClick={() => handlePlay(option)}
                >
                  <WarmedCardSprite
                    cardId={cardId}
                    height={sidewaysWidth}
                    className="card-stage__sideways-card"
                    ariaHidden
                  />
                  <span className="card-stage__sideways-label">
                    <TableGlyph name={sideways.glyph} />
                    {sideways.label}
                  </span>
                </button>
              );
            })}
          </div>
        </div>
      )}
    </CardStage>
  );
});
