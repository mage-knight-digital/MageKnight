import { memo, useState, useCallback, useMemo, useEffect, useSyncExternalStore } from "react";
import { PixiFloatingHand, type CardClickInfo } from "./PixiFloatingHand";
import { PixiPlayArea } from "./PixiPlayArea";
import {
  countOwnTurns,
  getPlayedCardEffectBadges,
  getPlayedCards,
  withoutHeldCard,
  type PlayedCard,
} from "./playedCards";
import { HeroMat } from "../HeroMat";
import { describeNextPlace, UnitRow } from "./UnitRow";
import { TacticRow } from "./TacticRow";
import { computeHandCompaction, shouldShowExpandHandHint } from "./handFan";
import type { CardId, ManaColor, PlayableCard, SidewaysAs } from "@mage-knight/shared";
import { formatEntityName, TIME_OF_DAY_NIGHT } from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { useEscapeKey } from "../../hooks/useEscapeKey";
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
  extractDamageToUnitOptions,
  extractTacticOptions,
  extractUnitActions,
} from "../../rust/legalActionUtils";
import {
  getEffectiveCommandSlots,
  type ClientPlayer,
  type LegalAction,
} from "../../rust/types";
import { isEditableHotkeyTarget, matchesHotkey } from "../../utils/hotkeys";
import { getCardSpriteStyle, getUnitSpriteData } from "../../utils/cardAtlas";
import { loadWarmedSheetSource } from "../../utils/pixiTextureLoader";
import { OFFER_PANE_UNITS, warmOfferPaneSheets } from "../OfferView";
import { getParleyCardModes } from "../SiteParley";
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

export interface ActionableUnitsSummary {
  /** Number of distinct owned units with a legal ability activation or legal damage absorption right now. */
  readonly total: number;
  readonly abilityCount: number;
  readonly damageAbsorbCount: number;
}

/**
 * Count owned units that can legally act right now (activating a unit ability
 * or absorbing incoming combat damage during Assign Damage).
 */
export function countActionableReadyUnits(
  player: Pick<ClientPlayer, "units"> | null | undefined,
  legalActions: LegalAction[],
): ActionableUnitsSummary {
  if (!player || player.units.length === 0 || legalActions.length === 0) {
    return { total: 0, abilityCount: 0, damageAbsorbCount: 0 };
  }
  const ownedIds = new Set(player.units.map((unit) => unit.instanceId));
  const abilityIds = new Set<string>();
  for (const unitInstanceId of extractUnitActions(legalActions).keys()) {
    if (ownedIds.has(unitInstanceId)) abilityIds.add(unitInstanceId);
  }
  const damageIds = new Set<string>();
  for (const option of extractDamageToUnitOptions(legalActions)) {
    if (ownedIds.has(option.unitInstanceId)) damageIds.add(option.unitInstanceId);
  }
  const combined = new Set([...abilityIds, ...damageIds]);
  return {
    total: combined.size,
    abilityCount: abilityIds.size,
    damageAbsorbCount: damageIds.size,
  };
}

// Export hand view type for other components
export type { HandView };

export interface PlayerHandProps {
  /** The offers are on show, so the hand is put away. */
  isOfferViewVisible?: boolean;
  onOfferViewChange?: (isVisible: boolean) => void;
  /** When spectating an active opponent's turn, displays their read-only card backs, played cards, units, and HeroMat. */
  spectatedPlayer?: ClientPlayer | null;
}

const EMPTY_HAND: readonly CardId[] = [];
const EMPTY_PLAYED_CARDS: readonly PlayedCard[] = [];
const EMPTY_PLAYABLE_CARD_MAP = new Map<number, PlayableCard>();
const EMPTY_UNIT_ACTIVATIONS = new Map<string, readonly never[]>();
const EMPTY_DISALLOWED_UNIT_IDS: ReadonlySet<string> = new Set();

interface HandHoverStore {
  readonly subscribe: (listener: () => void) => () => void;
  readonly getSnapshot: () => boolean;
  readonly setHovered: (hovered: boolean) => void;
}

function createHandHoverStore(): HandHoverStore {
  let hovered = false;
  const listeners = new Set<() => void>();
  return {
    subscribe(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    getSnapshot() {
      return hovered;
    },
    setHovered(next) {
      if (hovered === next) return;
      hovered = next;
      for (const listener of listeners) {
        listener();
      }
    },
  };
}

function getServerHandHoverSnapshot(): boolean {
  return false;
}

/**
 * Isolated leaf for the bottom-center "Expand hand (1)" pill so hovering a hand
 * card hides/restores only this button without re-rendering PlayerHand, HeroMat,
 * TacticRow, PixiPlayArea, or PixiFloatingHand.
 */
const ExpandHandPill = memo(function ExpandHandPill({
  store,
  canShow,
  onExpand,
}: {
  readonly store: HandHoverStore;
  readonly canShow: boolean;
  readonly onExpand: () => void;
}) {
  const isHovered = useSyncExternalStore(
    store.subscribe,
    store.getSnapshot,
    getServerHandHoverSnapshot,
  );

  if (!canShow || isHovered) return null;

  return (
    <button
      type="button"
      className="hand-expand-pill"
      data-testid="expand-hand-pill"
      onClick={onExpand}
      title="Spread your hand side by side to read every card (1)"
    >
      Expand hand (1)
    </button>
  );
});

export const PlayerHand = memo(function PlayerHand({
  isOfferViewVisible = false,
  onOfferViewChange,
  spectatedPlayer = null,
}: PlayerHandProps = {}) {
  const { state, legalActions, epoch, events } = useGame();
  const myPlayer = useMyPlayer();
  const isSpectating = spectatedPlayer !== null;
  const player = spectatedPlayer ?? myPlayer;
  const isMyTurn = useIsMyTurn();
  const viewport = useViewport();
  const { state: cardInteractionState, dispatch: cardInteractionDispatch } = useCardInteraction();
  const [menuState, setMenuState] = useState<MenuState>({ type: "none" });
  const [handView, setHandView] = useState<HandView>("ready");
  const [handHoverStore] = useState<HandHoverStore>(() => createHandHoverStore());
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

  // Track whether we need tactic selection (for auto-navigation; never force tactics pane while spectating)
  const needsTacticSelection = !isSpectating && tacticOptions.length > 0;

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

  const isParleying = Boolean(
    isMyTurn &&
      player?.isInteracting &&
      state?.combat == null &&
      state?.pvpCombat == null &&
      !isOfferViewVisible,
  );
  const parleyCardModes = useMemo(
    () => (isParleying ? getParleyCardModes(cardActions) : undefined),
    [isParleying, cardActions],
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

  // Pre-warm the player's own unit sprite sheets so clicking the Units tab renders via warmed canvas immediately.
  const playerUnits = player?.units;
  useEffect(() => {
    if (!playerUnits || playerUnits.length === 0) return;
    const srcs = new Set<string>();
    for (const unit of playerUnits) {
      const sprite = getUnitSpriteData(unit.unitId);
      if (sprite?.src) srcs.add(sprite.src);
    }
    for (const src of srcs) {
      void loadWarmedSheetSource(src);
    }
  }, [playerUnits]);

  // Memoized hand array for stable reference across PixiJS renders (never expose opponent hand IDs while spectating)
  const handArray = useMemo(
    () => (isSpectating ? EMPTY_HAND : (player?.hand ?? EMPTY_HAND)),
    [isSpectating, player?.hand]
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
    // Block interaction if not player's turn or while spectating
    if (!isMyTurn || isSpectating) return;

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
  }, [isMyTurn, isSpectating, handArray, cardActions, activeMenuState, cardInteractionDispatch, epoch]);

  const handleOpenUnit = useCallback(
    (unitInstanceId: string | null) => {
      if (isMyTurn && !isSpectating) {
        setMenuState(unitInstanceId ? { type: "unit-action", unitInstanceId } : NO_MENU_STATE);
      }
    },
    [isMyTurn, isSpectating]
  );

  const handleHandHoverChange = useCallback((hoveredIndex: number | null) => {
    handHoverStore.setHovered(hoveredIndex !== null);
  }, [handHoverStore]);

  const handleExpandHand = useCallback(() => {
    setHandView("focus");
  }, []);

  const handleToggleOffers = useCallback(() => {
    onOfferViewChange?.(!isOfferViewVisible);
  }, [onOfferViewChange, isOfferViewVisible]);

  const handleWarmUnitOffers = useCallback(() => {
    if (stateOffers) warmOfferPaneSheets(OFFER_PANE_UNITS, stateOffers);
  }, [stateOffers]);

  const handleToggleDraftedAas = useCallback(() => {
    setShowDraftedAas((prev) => !prev);
  }, []);

  const handleCloseDraftedAas = useCallback(() => {
    setShowDraftedAas(false);
  }, []);

  const hasOpenDraftedAas = showDraftedAas && (player?.draftedAaCards?.length ?? 0) > 0;
  useRegisterOverlay(hasOpenDraftedAas);
  useEscapeKey(hasOpenDraftedAas, handleCloseDraftedAas);

  const effectiveCommandTokens = player ? getEffectiveCommandSlots(player) : 0;
  const playerUnitCount = player?.units.length ?? 0;
  const playerCommandTokens = player?.commandTokens ?? 0;
  const playerHandLimit = player?.handLimit ?? 0;
  const displayedHandCount = isSpectating ? (player?.handCount ?? 0) : handArray.length;
  const draftedAaCount = isSpectating ? 0 : (player?.draftedAaCards?.length ?? 0);
  const actionableUnits = useMemo(
    () =>
      isMyTurn && !isSpectating
        ? countActionableReadyUnits(player, legalActions)
        : { total: 0, abilityCount: 0, damageAbsorbCount: 0 },
    [isMyTurn, isSpectating, player, legalActions],
  );
  const fightingPlayerId = state?.combat
    ? (state.combat.activeCooperativeParticipantId ?? state.currentPlayerId)
    : null;
  const isViewingFightingPlayer = Boolean(state?.combat && player && player.id === fightingPlayerId);
  const combatDisallowedIds = isViewingFightingPlayer ? state?.combat?.disallowedUnitInstanceIds : undefined;
  const combatUnitsAllowed = state?.combat?.unitsAllowed ?? true;
  const hasActiveCombat = state?.combat != null;
  const playerMazeEntry = player?.mazeEntry;
  const unitRestrictionState = useMemo((): {
    readonly disallowedUnitIds: ReadonlySet<string>;
    readonly restrictionReason: string | undefined;
  } => {
    if (isViewingFightingPlayer && combatDisallowedIds && combatDisallowedIds.length > 0) {
      return {
        disallowedUnitIds: new Set(combatDisallowedIds),
        restrictionReason:
          combatUnitsAllowed === false
            ? "Units cannot be used in this combat."
            : "Only your chosen unit can be used in this combat.",
      };
    }
    if (!hasActiveCombat && playerMazeEntry != null && playerUnits && playerUnits.length > 0) {
      const chosenId = playerMazeEntry.chosenUnitInstanceId;
      const blockedIds = playerUnits
        .filter((unit) => unit.instanceId !== chosenId)
        .map((unit) => unit.instanceId);
      if (blockedIds.length > 0) {
        return {
          disallowedUnitIds: new Set(blockedIds),
          restrictionReason: chosenId
            ? "Only your chosen unit can be used in this Maze/Labyrinth."
            : "Units cannot be used in this Maze/Labyrinth.",
        };
      }
    }
    return {
      disallowedUnitIds: EMPTY_DISALLOWED_UNIT_IDS,
      restrictionReason: undefined,
    };
  }, [
    isViewingFightingPlayer,
    combatDisallowedIds,
    combatUnitsAllowed,
    hasActiveCombat,
    playerMazeEntry,
    playerUnits,
  ]);
  const allOwnedUnitsDisallowed =
    playerUnitCount > 0 &&
    unitRestrictionState.disallowedUnitIds.size > 0 &&
    Boolean(
      playerUnits?.every((unit) => unitRestrictionState.disallowedUnitIds.has(unit.instanceId)),
    );
  const showRestrictedUnitsBadge = actionableUnits.total === 0 && allOwnedUnitsDisallowed;
  const restrictionNote =
    allOwnedUnitsDisallowed && unitRestrictionState.restrictionReason
      ? ` ${unitRestrictionState.restrictionReason}`
      : "";
  const heroMatTabs = useMemo(() => {
    const nextUnitPlace = describeNextPlace(
      playerUnitCount,
      playerCommandTokens,
      effectiveCommandTokens,
    );
    const actionableNote =
      actionableUnits.total > 0
        ? actionableUnits.damageAbsorbCount > 0 && actionableUnits.abilityCount === 0
          ? ` ${actionableUnits.total} ${actionableUnits.total === 1 ? "unit can" : "units can"} absorb damage.`
          : ` ${actionableUnits.total} ${actionableUnits.total === 1 ? "unit is" : "units are"} ready to act.`
        : "";
    const unitsTabTitle = isSpectating
      ? `Spectating units: ${playerUnitCount} of ${effectiveCommandTokens} command tokens used (E).${restrictionNote}`
      : nextUnitPlace
        ? `Your units, ${playerUnitCount} of ${effectiveCommandTokens} command tokens used (E). ${nextUnitPlace}.${actionableNote}${restrictionNote}`
        : `Your units, ${playerUnitCount} of ${effectiveCommandTokens} command tokens used (E).${actionableNote}${restrictionNote}`;
    return (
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
          title={
            isSpectating
              ? `Spectating hand: ${displayedHandCount} cards, hand limit ${playerHandLimit} (W)`
              : `Your hand: ${displayedHandCount} cards, hand limit ${playerHandLimit} (W)`
          }
          onClick={() => showPane("cards")}
        >
          {`Hand ${displayedHandCount} / ${playerHandLimit}`}
        </button>
        <button
          type="button"
          className={
            actionableUnits.total > 0
              ? "hero-mat__tab hero-mat__tab--attention"
              : showRestrictedUnitsBadge
                ? "hero-mat__tab hero-mat__tab--restricted"
                : "hero-mat__tab"
          }
          data-testid="hero-mat-units-tab"
          aria-pressed={!isOfferViewVisible && carouselPane === "units" && handView !== "board"}
          title={unitsTabTitle}
          onClick={() => showPane("units")}
        >
          <span>{`Units ${playerUnitCount} of ${effectiveCommandTokens}`}</span>
          {actionableUnits.total > 0 && (
            <span
              className="hero-mat__tab-badge"
              data-testid="units-tab-ready-badge"
              aria-label={`${actionableUnits.total} ${actionableUnits.total === 1 ? "unit" : "units"} ready`}
            >
              {`${actionableUnits.total} ready`}
            </span>
          )}
          {showRestrictedUnitsBadge && (
            <span
              className="hero-mat__tab-badge hero-mat__tab-badge--restricted"
              data-testid="units-tab-restricted-badge"
              aria-label={unitRestrictionState.restrictionReason ?? "Units not allowed in this combat"}
            >
              No units
            </span>
          )}
        </button>
        <button
          type="button"
          className="hero-mat__tab"
          aria-pressed={isOfferViewVisible}
          title="Units, spells and advanced actions on offer (4)"
          onClick={handleToggleOffers}
          onMouseEnter={handleWarmUnitOffers}
          onFocus={handleWarmUnitOffers}
        >
          Offers
        </button>
        {draftedAaCount > 0 && (
          <button
            type="button"
            className="hero-mat__tab"
            data-testid="drafted-aas-toggle"
            aria-pressed={showDraftedAas}
            title="Your secret drafted Advanced Action cards"
            onClick={handleToggleDraftedAas}
          >
            {`Drafted AAs (${draftedAaCount})`}
          </button>
        )}
      </>
    );
  }, [
    isSpectating,
    needsTacticSelection,
    isOfferViewVisible,
    carouselPane,
    handView,
    showPane,
    displayedHandCount,
    playerHandLimit,
    playerUnitCount,
    playerCommandTokens,
    effectiveCommandTokens,
    actionableUnits,
    showRestrictedUnitsBadge,
    restrictionNote,
    unitRestrictionState.restrictionReason,
    handleToggleOffers,
    handleWarmUnitOffers,
    draftedAaCount,
    showDraftedAas,
    handleToggleDraftedAas,
  ]);

  const heldCardId = isSpectating ? null : getHeldPlayedCardId(cardInteractionState, epoch);
  const playArea = player?.playArea;
  const playerId = player?.id;
  const hasPlayedCardsInArea = Boolean(playArea && playArea.length > 0 && playerId);
  const playedCards = useMemo(
    () => (hasPlayedCardsInArea && playArea && playerId ? getPlayedCards(playArea, events, playerId) : EMPTY_PLAYED_CARDS),
    [hasPlayedCardsInArea, playArea, events, playerId]
  );
  const playedCardEffects = useMemo(
    () =>
      hasPlayedCardsInArea && playArea && playerId
        ? getPlayedCardEffectBadges(playArea, events, playerId)
        : undefined,
    [hasPlayedCardsInArea, playArea, events, playerId]
  );
  const cardsOnTable = useMemo(() => withoutHeldCard(playedCards, heldCardId), [playedCards, heldCardId]);

  // Early return after all hooks
  if (!player || !state) {
    return null;
  }

  const readyCardHeight = Math.round(viewport.height * CARD_FAN_BASE_SCALE);
  const readyCardWidth = Math.round(readyCardHeight * CARD_ASPECT);
  const canShowExpandHandPill =
    !isSpectating &&
    carouselPane === "cards" &&
    !isOfferViewVisible &&
    handView === "ready" &&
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
      <TacticRow
        viewMode={handView}
        isActive={!isSpectating && carouselPane === "tactics" && !isOfferViewVisible}
      />

      <PixiFloatingHand
        hand={handArray}
        playableCards={isSpectating ? EMPTY_PLAYABLE_CARD_MAP : playableCardMap}
        selectedIndex={isSpectating ? null : selectedCardIndex}
        onCardClick={handleCardClick}
        viewMode={handView}
        isActive={carouselPane === "cards" && !isOfferViewVisible}
        inCombat={state.combat != null}
        isParleying={!isSpectating && isParleying}
        parleyCardModes={isSpectating ? undefined : parleyCardModes}
        epoch={epoch}
        isNight={state.timeOfDay === TIME_OF_DAY_NIGHT}
        cardBackCount={isSpectating ? player.handCount : undefined}
        onHoverChange={handleHandHoverChange}
      />

      <ExpandHandPill
        store={handHoverStore}
        canShow={canShowExpandHandPill}
        onExpand={handleExpandHand}
      />

      {carouselPane === "units" && !isOfferViewVisible && (
        <UnitRow
          units={player.units}
          attachedBanners={player.attachedBanners}
          commandTokens={player.commandTokens}
          effectiveCommandTokens={effectiveCommandTokens}
          bondsOfLoyaltyUnitInstanceId={player.bondsOfLoyaltyUnitInstanceId}
          viewMode={handView}
          activations={isSpectating ? EMPTY_UNIT_ACTIVATIONS : unitActions}
          disallowedUnitIds={unitRestrictionState.disallowedUnitIds}
          disallowedReason={unitRestrictionState.restrictionReason}
          openUnitId={isSpectating ? null : openUnitId}
          onOpenChange={handleOpenUnit}
          inCombat={state.combat != null}
          isParleying={!isSpectating && isParleying}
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
        tabs={heroMatTabs}
        playerOverride={spectatedPlayer}
        isSpectating={isSpectating}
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
});
