/**
 * UnifiedCardMenu - Main unified card interaction component
 *
 * Renders the appropriate pie menu based on card interaction state:
 * - action-select: Basic/Powered/Sideways options
 * - mana-select: Mana source selection (for powered effects)
 * - effect-choice: Engine choice selection (when card returns pendingChoice)
 *
 * The card stays in center throughout all states, providing a seamless
 * interaction experience.
 */

import { useCallback, useMemo, useEffect } from "react";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { hasAction, extractChoiceOptions } from "../../rust/legalActionUtils";
import { useRegisterOverlay } from "../../contexts/OverlayContext";
import { useCardMenuPosition } from "../../context/CardMenuPositionContext";
import { playSound } from "../../utils/audioManager";
import { useCardInteraction } from "./useCardInteraction";
import { PieMenuRenderer } from "./PieMenuRenderer";
import { selectCardPlay } from "./cardPlaySelection";
import { CARD_INTERACTION_CLOSE_MENU, CARD_INTERACTION_STATE_ACTION_SELECT, CARD_INTERACTION_STATE_MANA_SELECT } from "./types";
import {
  buildActionSelectConfig,
  buildEffectChoiceConfig,
  type ActionSelectWedge,
  type EffectChoiceWedge,
} from "./wedgeConfigs";

// ============================================================================
// Constants - must match PixiFloatingHand calculations
// ============================================================================

const CARD_ASPECT = 0.667;
const CARD_FAN_BASE_SCALE = 0.25;
const MENU_CARD_SCALE = 1.4;

// ============================================================================
// Component
// ============================================================================

export function UnifiedCardMenu() {
  const { state: gameState, sendAction, legalActions, epoch } = useGame();
  const player = useMyPlayer();
  const { state: interactionState, dispatch } = useCardInteraction();
  const { setPosition, visualScale } = useCardMenuPosition();

  // Register as overlay when menu is open
  const isMenuOpen = interactionState.type !== "idle";
  useRegisterOverlay(isMenuOpen);

  // Determine if we're in combat
  const isInCombat = gameState?.combat !== null;

  // Can undo (for effect choice state) — derive from legalActions
  const canUndo = hasAction(legalActions, "Undo");

  // A menu belongs to the snapshot that supplied its actions.
  useEffect(() => {
    if ((interactionState.type === CARD_INTERACTION_STATE_ACTION_SELECT || interactionState.type === CARD_INTERACTION_STATE_MANA_SELECT) &&
        interactionState.snapshotEpoch !== epoch) {
      dispatch({ type: CARD_INTERACTION_CLOSE_MENU });
    }
  }, [interactionState, epoch, dispatch]);

  // Save position for ChoiceSelection fallback (during transition)
  useEffect(() => {
    if (
      interactionState.type !== "idle" &&
      "sourceRect" in interactionState
    ) {
      const rect = interactionState.sourceRect;
      setPosition({ x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 });
    }
  }, [interactionState, setPosition]);

  // Derive choice options from legalActions (must be before the useEffect that references it)
  const choiceOptions = useMemo(() => extractChoiceOptions(legalActions), [legalActions]);

  // Watch for pending choices from the Rust engine or complete the action.
  // We use choiceOptions (derived from legalActions) rather than player.pending
  // because legalActions update atomically with server responses, avoiding races
  // where stale player.pending re-triggers the effect-choice state.
  useEffect(() => {
    if (interactionState.type === "completing") {
      if (choiceOptions.length > 0 && player?.pending) {
        // Server responded with new choice options — transition to effect-choice
        dispatch({
          type: "ENGINE_CHOICE_REQUIRED",
          pendingChoice: player.pending,
        });
      } else if (choiceOptions.length === 0 && !player?.pending) {
        // No pending and no choice actions — action fully completed
        dispatch({ type: "ACTION_COMPLETED" });
      }
      // Otherwise: still waiting for server response (stale state), do nothing
    }
  }, [interactionState.type, choiceOptions.length, player?.pending, dispatch]);

  // Handle cancel
  const handleCancel = useCallback(() => {
    if (interactionState.type === "mana-select") {
      dispatch({ type: "BACK_TO_ACTION_SELECT" });
    } else if (interactionState.type === "effect-choice" && canUndo) {
      sendAction("Undo");
      dispatch({ type: "ACTION_COMPLETED" });
    } else {
      dispatch({ type: "CLOSE_MENU" });
    }
  }, [interactionState.type, canUndo, dispatch, sendAction]);

  // Handle action selection
  const handleActionSelect = useCallback(
    (_wedgeId: string, wedge: ActionSelectWedge) => {
      if (interactionState.type !== "action-select") return;
      const selection = selectCardPlay(interactionState, wedge, epoch);
      if (!selection) {
        dispatch({ type: CARD_INTERACTION_CLOSE_MENU });
        return;
      }

      playSound("cardPlay");
      sendAction(selection.action, selection.epoch);

      if (wedge.actionType === "basic") {
        dispatch({ type: "SELECT_BASIC" });
      } else if (wedge.actionType === "powered") {
        dispatch({ type: "SELECT_BASIC" }); // Mana payment is encoded in the action.
      } else if (wedge.actionType === "sideways" && wedge.sidewaysAs) {
        dispatch({ type: "SELECT_SIDEWAYS", as: wedge.sidewaysAs });
      }
    },
    [interactionState, dispatch, sendAction, epoch]
  );

  // Handle effect choice selection — send the actual LegalAction from legalActions
  const handleChoiceSelect = useCallback(
    (_wedgeId: string, wedge: EffectChoiceWedge) => {
      if (interactionState.type !== "effect-choice") return;

      playSound("cardPlay");

      // Find the actual legal action for this choice index
      const option = choiceOptions.find(o => o.choiceIndex === wedge.choiceIndex);
      if (option) {
        sendAction(option.action);
      }
      dispatch({ type: "SELECT_CHOICE", choiceIndex: wedge.choiceIndex });
    },
    [interactionState.type, dispatch, sendAction, choiceOptions]
  );

  // Build wedge config based on state
  const menuConfig = useMemo(() => {
    if (interactionState.type === "action-select") {
      return {
        type: "action" as const,
        config: buildActionSelectConfig(
          interactionState.playability,
          isInCombat,
          interactionState.cardActions.powered
        ),
      };
    }

    if (interactionState.type === "effect-choice") {
      return {
        type: "choice" as const,
        config: buildEffectChoiceConfig(interactionState.pendingChoice, canUndo),
      };
    }

    return null;
  }, [interactionState, isInCombat, canUndo]);

  // Handle wedge selection
  const handleSelect = useCallback(
    (id: string) => {
      if (!menuConfig) return;

      if (menuConfig.type === "action") {
        const wedge = menuConfig.config.wedges.find((w) => w.id === id);
        if (wedge && !wedge.disabled) {
          handleActionSelect(id, wedge);
        }
      } else if (menuConfig.type === "choice") {
        const wedge = menuConfig.config.wedges.find((w) => w.id === id);
        if (wedge) {
          handleChoiceSelect(id, wedge);
        }
      }
    },
    [menuConfig, handleActionSelect, handleChoiceSelect]
  );

  // Menu position: screen center (card animates to center when menu opens)
  const menuPosition = useMemo(() => {
    if (interactionState.type === "idle") return undefined;
    return { x: window.innerWidth / 2, y: window.innerHeight / 2 };
  }, [interactionState.type]);

  // Calculate sizes based on viewport and card
  // Must match PixiFloatingHand's actual card size, which varies by view mode
  // visualScale is set by PixiFloatingHand: 1.0 for ready mode, ~2.0 for focus mode
  const sizes = useMemo(() => {
    const screenHeight = window.innerHeight;
    const screenWidth = window.innerWidth;
    const vmin = Math.min(screenWidth, screenHeight);
    // Base card size is what ready mode uses
    const baseCardHeight = screenHeight * CARD_FAN_BASE_SCALE * MENU_CARD_SCALE;
    // Scale up for focus mode (visualScale > 1)
    const cardHeight = Math.round(baseCardHeight * visualScale);
    const cardWidth = Math.round(cardHeight * CARD_ASPECT);
    // Card covers a circular area roughly equal to its half-diagonal
    const cardCoverRadius = Math.max(cardWidth, cardHeight) / 2;
    // Outer radius: extend past the card with visible wedge area
    // Scale the wedge thickness with visualScale so it stays proportional
    const wedgeVisibleThickness = Math.max(90, vmin * 0.13) * visualScale;
    const outerRadius = cardCoverRadius + wedgeVisibleThickness;
    // Font sizes scale with viewport and visualScale
    const labelFontSize = Math.round(Math.max(16, vmin * 0.018) * visualScale);
    const sublabelFontSize = Math.round(Math.max(12, vmin * 0.012) * visualScale);
    return { outerRadius, cardCoverRadius, labelFontSize, sublabelFontSize, cardWidth, cardHeight };
  }, [visualScale]);

  // Don't render if idle or completing
  if (
    interactionState.type === "idle" ||
    interactionState.type === "completing" ||
    !menuConfig
  ) {
    return null;
  }

  // For effect-choice state, we need to render the card in the center since it's no longer in the hand
  const showCenterCard = interactionState.type === "effect-choice";
  const centerCardId = showCenterCard ? interactionState.cardId : undefined;

  return (
    <PieMenuRenderer
      wedges={menuConfig.config.wedges}
      onSelect={handleSelect}
      onCancel={handleCancel}
      position={menuPosition}
      outerRadius={sizes.outerRadius}
      innerRadius={0}
      labelInnerRadius={sizes.cardCoverRadius}
      labelFontSize={sizes.labelFontSize}
      sublabelFontSize={sizes.sublabelFontSize}
      overlayOpacity={isInCombat ? 0.4 : 0.7}
      centerLabel={
        menuConfig.type === "choice"
          ? menuConfig.config.centerLabel
          : undefined
      }
      centerCardId={centerCardId}
      cardWidth={sizes.cardWidth}
      cardHeight={sizes.cardHeight}
    />
  );
}
