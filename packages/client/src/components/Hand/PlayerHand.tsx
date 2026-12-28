import { useState, useCallback, useMemo, useEffect } from "react";
import { PixiFloatingHand, type CardClickInfo } from "./PixiFloatingHand";
import { PixiPlayArea } from "./PixiPlayArea";
import { countOwnTurns, getPlayedCardEffectBadges, getPlayedCards, withoutHeldCard } from "./playedCards";
import { HeroMat } from "../HeroMat";
import { describeNextPlace, UnitRow } from "./UnitRow";
import { TacticRow } from "./TacticRow";
import { computeHandCompaction, shouldShowExpandHandHint } from "./handFan";
import type { CardId, ManaColor, PlayableCard, SidewaysAs } from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { useIsMyTurn } from "../../hooks/useIsMyTurn";
import { useViewport } from "../../hooks/useViewport";
import { useCardInteraction } from "../CardInteraction";
import { CARD_ASPECT } from "../CardInteraction/cardStageGeometry";
import { getHeldPlayedCardId } from "../CardInteraction/cardPlayAnswer";
import { CARD_FAN_BASE_SCALE } from "../../utils/cardFanLayout";
import {
  CARD_INTERACTION_STATE_COMPLETING,
  CARD_INTERACTION_STATE_EFFECT_CHOICE,
  CARD_INTERACTION_STATE_IDLE,
} from "../CardInteraction/types";
import { useRegisterOverlay } from "../../contexts/OverlayContext";
import {
  groupCardActions,
  extractTacticOptions,
  extractUnitActions,
} from "../../rust/legalActionUtils";
import { getEffectiveCommandSlots } from "../../rust/types";
import { isEditableHotkeyTarget, matchesHotkey } from "../../utils/hotkeys";
import { formatEntityName } from "@mage-knight/shared";
import { getCardSpriteStyle } from "../../utils/cardAtlas";
import { OFFER_PANE_UNITS, warmOfferPaneSheets } from "../OfferView";
import "../Overlays/DraftAtStartOverlay.css";

// Menu state types
type MenuState =
  | { type: "none" }
  | { type: "card-action"; cardIndex: number }
  | { type: "unit-action"; unitInstanceId: string };

const NO_MENU_STATE: MenuState = { type: "none" };

// Hand view modes
// board: hand put away, the whole map in view
// ready: hand fanned along the bottom edge, ready to play
// focus: hand laid out side by side, to study it
type HandView = "board" | "ready" | "focus";

// Carousel axis: tactics -> cards -> units
type CarouselPane = "tactics" | "cards" | "units";

// Export hand view type for other components
export type { HandView };

export interface PlayerHandProps {
  /** The offers are on show, so the hand is put away. */
  isOfferViewVisible?: boolean;
  onOfferViewChange?: (isVisible: boolean) => void;
}

export function PlayerHand({ isOfferViewVisible = false, onOfferViewChange }: PlayerHandProps = {}) {
  const { state, legalActions, epoch, events } = useGame();
  const player = useMyPlayer();
  const isMyTurn = useIsMyTurn();
  const viewport = useViewport();
  const { state: cardInteractionState, dispatch: cardInteractionDispatch } = useCardInteraction();
  const [menuState, setMenuState] = useState<MenuState>({ type: "none" });
  const [handView, setHandView] = useState<HandView>("ready");
  const [isHandCardHovered, setIsHandCardHovered] = useState(false);
  const [showDraftedAas, setShowDraftedAas] = useState(false);
  // Default to tactics - most game loads are at round start with tactic selection
  // Render-time synchronization moves to cards when no tactic is pending.
  const [carouselPane, setCarouselPane] = useState<CarouselPane>("tactics");

  // Register focus mode as an overlay to suppress hex tooltips
  useRegisterOverlay(handView === "focus");

  // Derive tactic options from legalActions
  const tacticOptions = useMemo(
    () => extractTacticOptions(legalActions),
    [legalActions]
  );

  // Track whether we need tactic selection (for auto-navigation)
  const needsTacticSelection = tacticOptions.length > 0;

  // Track previous tactic selection state to detect when selection completes
  const [prevNeedsTacticSelection, setPrevNeedsTacticSelection] =
    useState<boolean | null>(null);

  // Derive the carousel pane from tactic availability during render so the UI
  // changes in the same commit as legalActions.
  if (prevNeedsTacticSelection !== needsTacticSelection) {
    if (needsTacticSelection) {
      setCarouselPane("tactics");
      setHandView("ready");
    } else if (prevNeedsTacticSelection === true) {
      setCarouselPane("cards");
    }
    setPrevNeedsTacticSelection(needsTacticSelection);
  } else if (!needsTacticSelection && carouselPane === "tactics") {
    setCarouselPane("cards");
  }

  // A new turn starts with the hand, whatever was on show when the last one ended,
  // unless a new round requires tactic selection first.
  const ownTurns = useMemo(() => countOwnTurns(events, player?.id), [events, player?.id]);
  const [shownTurn, setShownTurn] = useState(ownTurns);
  if (shownTurn !== ownTurns) {
    setShownTurn(ownTurns);
    if (!needsTacticSelection && carouselPane === "units") setCarouselPane("cards");
  }

  const showPane = useCallback(
    (pane: CarouselPane) => {
      onOfferViewChange?.(false);
      setHandView("ready");
      setCarouselPane(pane);
      if (pane !== "units") {
        setMenuState((prev) => (prev.type === "unit-action" ? NO_MENU_STATE : prev));
      }
    },
    [onOfferViewChange]
  );

  // Keyboard controls:
  // 1/2/3 = study the hand, hold it ready, put it away. 4 = look at the offers.
  // Q/W/E = tactics, cards, units. The offers use Q/W/E for themselves.
  useEffect(() => {
    const showHand = (view: HandView) => {
      setHandView(view);
      onOfferViewChange?.(false);
    };

    const handleKeyDown = (e: KeyboardEvent) => {
      if (isEditableHotkeyTarget(e.target) || cardInteractionState.type !== CARD_INTERACTION_STATE_IDLE) return;

      if (matchesHotkey(e, ["1"], ["Digit1", "Numpad1"])) showHand("focus");
      else if (matchesHotkey(e, ["2"], ["Digit2", "Numpad2"])) showHand("ready");
      else if (matchesHotkey(e, ["3"], ["Digit3", "Numpad3"])) showHand("board");
      else if (matchesHotkey(e, ["4"], ["Digit4", "Numpad4"])) onOfferViewChange?.(true);
      else if (isOfferViewVisible) return;
      else if (matchesHotkey(e, ["q"], ["KeyQ"])) {
        if (needsTacticSelection) showPane("tactics");
      } else if (matchesHotkey(e, ["w"], ["KeyW"])) showPane("cards");
      else if (matchesHotkey(e, ["e"], ["KeyE"])) showPane("units");
    };

    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [needsTacticSelection, isOfferViewVisible, onOfferViewChange, showPane, cardInteractionState.type]);

  // Derive card action groups from legalActions
  const cardActions = useMemo(
    () => groupCardActions(legalActions),
    [legalActions]
  );

  // Get playable cards — convert CardActionGroup to a strictly typed PlayableCard map
  const playableCardMap = useMemo(() => {
    const map = new Map<number, PlayableCard>();
    for (const [handIndex, group] of cardActions) {
      const typedCardId = group.cardId as CardId;
      map.set(handIndex, {
        cardId: typedCardId,
        name: group.cardId,
        canPlayBasic: !!group.basic,
        canPlayPowered: group.powered.length > 0,
        requiredMana: (group.powered[0]?.manaColor ?? undefined) as ManaColor | undefined,
        basicEffectDescription: "",
        poweredEffectDescription: "",
        isSpell: false, // Rust doesn't distinguish — not needed for action dispatch
        canPlaySideways: group.sideways.length > 0,
        sidewaysOptions: group.sideways.map((s) => ({
          as: s.sidewaysAs as SidewaysAs,
          value: 1,
        })),
      });
    }
    return map;
  }, [cardActions]);

  // Pre-warm the Unit offer sprite sheet on game start so opening Offers renders immediately.
  const stateOffers = state?.offers;
  useEffect(() => {
    if (!stateOffers) return;
    warmOfferPaneSheets(OFFER_PANE_UNITS, stateOffers);
  }, [stateOffers]);

  // Memoized hand array for stable reference across PixiJS renders
  const handArray = useMemo(
    () => player?.hand ?? [],
    [player?.hand]
  );

  const playableIndices = useMemo(() => new Set(playableCardMap.keys()), [playableCardMap]);
  const handCompaction = useMemo(
    () => computeHandCompaction(handArray, playableIndices, handView),
    [handArray, playableIndices, handView],
  );

  // Derive unit activations from legalActions
  const unitActions = useMemo(
    () => extractUnitActions(legalActions),
    [legalActions]
  );

  const activeUnitActivations =
    menuState.type === "unit-action"
      ? (unitActions.get(menuState.unitInstanceId) ?? [])
      : [];

  const cardMenuShouldClose =
    cardInteractionState.type === CARD_INTERACTION_STATE_IDLE ||
    cardInteractionState.type === CARD_INTERACTION_STATE_COMPLETING ||
    cardInteractionState.type === CARD_INTERACTION_STATE_EFFECT_CHOICE;
  const isUnitsPaneShown = carouselPane === "units" && !isOfferViewVisible && handView !== "board";
  if (menuState.type === "unit-action" && !isUnitsPaneShown) {
    setMenuState(NO_MENU_STATE);
  }
  const unitMenuIsStillAvailable =
    menuState.type !== "unit-action" || (isUnitsPaneShown && activeUnitActivations.length > 0);
  const activeMenuState: MenuState =
    (cardMenuShouldClose && menuState.type === "card-action") ||
    !unitMenuIsStillAvailable
      ? NO_MENU_STATE
      : menuState;

  useRegisterOverlay(activeMenuState.type === "unit-action");

  const selectedCardIndex =
    activeMenuState.type === "card-action" ? activeMenuState.cardIndex : null;
  const openUnitId = activeMenuState.type === "unit-action" ? activeMenuState.unitInstanceId : null;

  const handleCardClick = useCallback((info: CardClickInfo) => {
    // Block interaction if not player's turn
    if (!isMyTurn) return;

    const { index } = info;
    const cardId = handArray[index];
    if (!cardId) return;

    const actions = cardActions.get(index);

    // Don't allow selecting non-playable cards
    if (!actions || actions.cardId !== cardId) {
      return;
    }

    if (activeMenuState.type === "card-action" && activeMenuState.cardIndex === index) {
      // Clicking same card again deselects
      setMenuState({ type: "none" });
      cardInteractionDispatch({ type: "CLOSE_MENU" });
    } else if (activeMenuState.type !== "card-action" || activeMenuState.cardIndex !== index) {
      // Show card action menu - dispatch to new unified system
      setMenuState({ type: "card-action", cardIndex: index });
      cardInteractionDispatch({
        type: "OPEN_MENU",
        cardId,
        cardIndex: index,
        snapshotEpoch: epoch,
        cardActions: actions,
      });
    }
  }, [isMyTurn, handArray, cardActions, activeMenuState, cardInteractionDispatch, epoch]);

  const handleOpenUnit = useCallback(
    (unitInstanceId: string | null) => {
      if (isMyTurn) setMenuState(unitInstanceId ? { type: "unit-action", unitInstanceId } : NO_MENU_STATE);
    },
    [isMyTurn]
  );

  const handleHandHoverChange = useCallback((hoveredIndex: number | null) => {
    setIsHandCardHovered(hoveredIndex !== null);
  }, []);

  const heldCardId = getHeldPlayedCardId(cardInteractionState, epoch);
  const playArea = player?.playArea;
  const playerId = player?.id;
  const playedCards = useMemo(
    () => (playArea && playerId ? getPlayedCards(playArea, events, playerId) : []),
    [playArea, events, playerId]
  );
  const playedCardEffects = useMemo(
    () => (playArea && playerId ? getPlayedCardEffectBadges(playArea, events, playerId) : undefined),
    [playArea, events, playerId]
  );
  const cardsOnTable = useMemo(() => withoutHeldCard(playedCards, heldCardId), [playedCards, heldCardId]);

  // Early return after all hooks
  if (!player || !state) {
    return null;
  }

  const effectiveCommandTokens = getEffectiveCommandSlots(player);
  const nextUnitPlace = describeNextPlace(
    player.units.length,
    player.commandTokens,
    effectiveCommandTokens,
  );
  const unitsTabTitle = nextUnitPlace
    ? `Your units, ${player.units.length} of ${effectiveCommandTokens} command tokens used (E). ${nextUnitPlace}.`
    : `Your units, ${player.units.length} of ${effectiveCommandTokens} command tokens used (E)`;

  const readyCardHeight = Math.round(viewport.height * CARD_FAN_BASE_SCALE);
  const readyCardWidth = Math.round(readyCardHeight * CARD_ASPECT);
  const showExpandHandPill =
    carouselPane === "cards" &&
    !isOfferViewVisible &&
    handView === "ready" &&
    !isHandCardHovered &&
    cardInteractionState.type === CARD_INTERACTION_STATE_IDLE &&
    shouldShowExpandHandHint(
      handArray.length,
      handCompaction.primaryIndices.length,
      readyCardWidth,
      handView,
      viewport,
      readyCardHeight,
    );

  return (
    <>
      <TacticRow viewMode={handView} isActive={carouselPane === "tactics" && !isOfferViewVisible} />

      <PixiFloatingHand
        hand={handArray}
        playableCards={playableCardMap}
        selectedIndex={selectedCardIndex}
        onCardClick={handleCardClick}
        viewMode={handView}
        isActive={carouselPane === "cards" && !isOfferViewVisible}
        inCombat={state.combat != null}
        epoch={epoch}
        onHoverChange={handleHandHoverChange}
      />

      {showExpandHandPill && (
        <button
          type="button"
          className="hand-expand-pill"
          data-testid="expand-hand-pill"
          onClick={() => setHandView("focus")}
          title="Spread your hand side by side to read every card (1)"
        >
          Expand hand (1)
        </button>
      )}

      {carouselPane === "units" && !isOfferViewVisible && (
        <UnitRow
          units={player.units}
          attachedBanners={player.attachedBanners}
          commandTokens={player.commandTokens}
          effectiveCommandTokens={effectiveCommandTokens}
          bondsOfLoyaltyUnitInstanceId={player.bondsOfLoyaltyUnitInstanceId}
          viewMode={handView}
          activations={unitActions}
          openUnitId={openUnitId}
          onOpenChange={handleOpenUnit}
        />
      )}

      <PixiPlayArea
        cards={cardsOnTable}
        effectBadges={playedCardEffects}
        viewMode={handView}
        isVisible={handView !== "focus" && !isOfferViewVisible}
        inCombat={state.combat != null}
      />

      <HeroMat
        tabs={
          <>
            {needsTacticSelection && (
              <button
                type="button"
                className="hero-mat__tab"
                aria-pressed={!isOfferViewVisible && carouselPane === "tactics" && handView !== "board"}
                title="The tactics to choose from (Q)"
                onClick={() => showPane("tactics")}
              >
                Tactics
              </button>
            )}
            <button
              type="button"
              className="hero-mat__tab"
              aria-pressed={!isOfferViewVisible && carouselPane === "cards" && handView !== "board"}
              title={`Your hand: ${handArray.length} cards, hand limit ${player.handLimit} (W)`}
              onClick={() => showPane("cards")}
            >
              {`Hand ${handArray.length} / ${player.handLimit}`}
            </button>
            <button
              type="button"
              className="hero-mat__tab"
              aria-pressed={!isOfferViewVisible && carouselPane === "units" && handView !== "board"}
              title={unitsTabTitle}
              onClick={() => showPane("units")}
            >
              {`Units ${player.units.length} of ${effectiveCommandTokens}`}
            </button>
            <button
              type="button"
              className="hero-mat__tab"
              aria-pressed={isOfferViewVisible}
              title="Units, spells and advanced actions on offer (4)"
              onClick={() => onOfferViewChange?.(!isOfferViewVisible)}
              onMouseEnter={() => warmOfferPaneSheets(OFFER_PANE_UNITS, state.offers)}
              onFocus={() => warmOfferPaneSheets(OFFER_PANE_UNITS, state.offers)}
            >
              Offers
            </button>
            {(player.draftedAaCards?.length ?? 0) > 0 && (
              <button
                type="button"
                className="hero-mat__tab"
                data-testid="drafted-aas-toggle"
                aria-pressed={showDraftedAas}
                title="Your secret drafted Advanced Action cards"
                onClick={() => setShowDraftedAas((prev) => !prev)}
              >
                {`Drafted AAs (${player.draftedAaCards?.length ?? 0})`}
              </button>
            )}
          </>
        }
      />

      {showDraftedAas && (player.draftedAaCards?.length ?? 0) > 0 && (
        <div
          className="draft-at-start-popover"
          data-testid="drafted-aas-popover"
          role="dialog"
          aria-label="Drafted Advanced Actions"
        >
          <div className="draft-at-start-popover__header">
            <span>{`Drafted AAs (${player.draftedAaCards?.length ?? 0})`}</span>
            <button
              type="button"
              className="draft-at-start-popover__close"
              onClick={() => setShowDraftedAas(false)}
            >
              Close
            </button>
          </div>
          <div className="draft-at-start__saved-row">
            {player.draftedAaCards?.map((cardId, idx) => {
              const spriteStyle = getCardSpriteStyle(cardId, 128);
              const label = formatEntityName(cardId);
              return spriteStyle ? (
                <div
                  key={`${cardId}-${idx}`}
                  className="draft-at-start__face"
                  role="img"
                  aria-label={label}
                  title={label}
                  style={spriteStyle}
                />
              ) : (
                <span key={`${cardId}-${idx}`} className="draft-at-start__name">
                  {label}
                </span>
              );
            })}
          </div>
        </div>
      )}
    </>
  );
}
