/**
 * CardInteractionProvider
 *
 * Provider component for card interaction state machine.
 * Uses useReducer for predictable state transitions following the state machine.
 *
 * This file is separate from CardInteractionContext.ts to allow HMR updates
 * to this file without changing the context identity.
 */

import { useMemo, useReducer, type ReactNode } from "react";
import {
  type CardInteractionState,
  type CardInteractionAction,
  INITIAL_STATE,
  CARD_INTERACTION_OPEN_MENU,
  CARD_INTERACTION_CLOSE_MENU,
  CARD_INTERACTION_SELECT_BASIC,
  CARD_INTERACTION_SELECT_POWERED,
  CARD_INTERACTION_SELECT_SIDEWAYS,
  CARD_INTERACTION_SELECT_MANA_SOURCE,
  CARD_INTERACTION_BACK_TO_ACTION_SELECT,
  CARD_INTERACTION_SELECT_CHOICE,
  CARD_INTERACTION_ENGINE_CHOICE_REQUIRED,
  CARD_INTERACTION_ACTION_COMPLETED,
  CARD_INTERACTION_STATE_ACTION_SELECT,
  CARD_INTERACTION_STATE_COMPLETING,
  CARD_INTERACTION_STATE_EFFECT_CHOICE,
  CARD_INTERACTION_STATE_MANA_SELECT,
} from "./types";
import { CardInteractionContext } from "./CardInteractionContext";
import { MANA_BLACK, type ManaColor } from "@mage-knight/shared";

// ============================================================================
// Reducer
// ============================================================================

function cardInteractionReducer(
  state: CardInteractionState,
  action: CardInteractionAction
): CardInteractionState {
  switch (action.type) {
    case CARD_INTERACTION_OPEN_MENU: {
      return {
        type: CARD_INTERACTION_STATE_ACTION_SELECT,
        cardId: action.cardId,
        cardIndex: action.cardIndex,
        snapshotEpoch: action.snapshotEpoch,
        playability: action.playability,
        cardActions: action.cardActions,
      };
    }

    case CARD_INTERACTION_CLOSE_MENU: {
      return INITIAL_STATE;
    }

    case CARD_INTERACTION_SELECT_BASIC: {
      if (state.type !== CARD_INTERACTION_STATE_ACTION_SELECT) {
        console.warn("[CardInteraction] SELECT_BASIC in wrong state:", state.type);
        return state;
      }
      return {
        type: CARD_INTERACTION_STATE_COMPLETING,
        cardId: state.cardId,
        cardIndex: state.cardIndex,
        snapshotEpoch: state.snapshotEpoch,
        playability: state.playability,
        cardActions: state.cardActions,
      };
    }

    case CARD_INTERACTION_SELECT_POWERED: {
      if (state.type !== CARD_INTERACTION_STATE_ACTION_SELECT) {
        console.warn("[CardInteraction] SELECT_POWERED in wrong state:", state.type);
        return state;
      }

      const isSpell = state.playability.isSpell;
      const requiredMana = state.playability.requiredMana;

      if (isSpell && action.blackSources && action.blackSources.length > 0) {
        // Spell: Start two-step mana selection with black mana first
        return {
          type: CARD_INTERACTION_STATE_MANA_SELECT,
          cardId: state.cardId,
          cardIndex: state.cardIndex,
          snapshotEpoch: state.snapshotEpoch,
          playability: state.playability,
          cardActions: state.cardActions,
          requiredColor: MANA_BLACK,
          availableSources: action.blackSources,
          spellStep: "black",
        };
      }

      if (action.availableSources.length === 0) {
        // No mana sources needed (shouldn't happen for powered, but handle gracefully)
        return {
          type: CARD_INTERACTION_STATE_COMPLETING,
          cardId: state.cardId,
          cardIndex: state.cardIndex,
          snapshotEpoch: state.snapshotEpoch,
          playability: state.playability,
          cardActions: state.cardActions,
        };
      }

      if (action.availableSources.length === 1 && !isSpell) {
        // Single source for non-spell: auto-select and go to completing
        // The selected source will be passed via the action handler
        return {
          type: CARD_INTERACTION_STATE_COMPLETING,
          cardId: state.cardId,
          cardIndex: state.cardIndex,
          snapshotEpoch: state.snapshotEpoch,
          playability: state.playability,
          cardActions: state.cardActions,
        };
      }

      // Multiple sources for action card: show mana selection
      return {
        type: CARD_INTERACTION_STATE_MANA_SELECT,
        cardId: state.cardId,
        cardIndex: state.cardIndex,
        snapshotEpoch: state.snapshotEpoch,
        playability: state.playability,
        cardActions: state.cardActions,
        requiredColor: requiredMana as ManaColor,
        availableSources: action.availableSources,
      };
    }

    case CARD_INTERACTION_SELECT_SIDEWAYS: {
      if (state.type !== CARD_INTERACTION_STATE_ACTION_SELECT) {
        console.warn("[CardInteraction] SELECT_SIDEWAYS in wrong state:", state.type);
        return state;
      }
      return {
        type: CARD_INTERACTION_STATE_COMPLETING,
        cardId: state.cardId,
        cardIndex: state.cardIndex,
        snapshotEpoch: state.snapshotEpoch,
        playability: state.playability,
        cardActions: state.cardActions,
      };
    }

    case CARD_INTERACTION_SELECT_MANA_SOURCE: {
      if (state.type !== CARD_INTERACTION_STATE_MANA_SELECT) {
        console.warn("[CardInteraction] SELECT_MANA_SOURCE in wrong state:", state.type);
        return state;
      }

      if (state.spellStep === "black") {
        // Spell: black mana selected, now need color mana
        // Note: availableSources for color step will be set by the component
        // that has access to game state. For now we transition but expect
        // the component to update availableSources.
        return {
          type: CARD_INTERACTION_STATE_MANA_SELECT,
          cardId: state.cardId,
          cardIndex: state.cardIndex,
          snapshotEpoch: state.snapshotEpoch,
          playability: state.playability,
          cardActions: state.cardActions,
          requiredColor: state.playability.requiredMana as ManaColor,
          availableSources: [], // Will be populated by component
          spellStep: "color",
          blackSource: action.source,
        };
      }

      // Either spell color step or action card: complete the selection
      return {
        type: CARD_INTERACTION_STATE_COMPLETING,
        cardId: state.cardId,
        cardIndex: state.cardIndex,
        snapshotEpoch: state.snapshotEpoch,
        playability: state.playability,
        cardActions: state.cardActions,
      };
    }

    case CARD_INTERACTION_BACK_TO_ACTION_SELECT: {
      if (state.type !== CARD_INTERACTION_STATE_MANA_SELECT) {
        console.warn("[CardInteraction] BACK_TO_ACTION_SELECT in wrong state:", state.type);
        return state;
      }

      if (state.spellStep === "color") {
        // Spell color step: go back to black step
        return {
          type: CARD_INTERACTION_STATE_MANA_SELECT,
          cardId: state.cardId,
          cardIndex: state.cardIndex,
          snapshotEpoch: state.snapshotEpoch,
          playability: state.playability,
          cardActions: state.cardActions,
          requiredColor: MANA_BLACK,
          availableSources: [], // Will be populated by component
          spellStep: "black",
        };
      }

      // Black step or action card: go back to action select
      return {
        type: CARD_INTERACTION_STATE_ACTION_SELECT,
        cardId: state.cardId,
        cardIndex: state.cardIndex,
        snapshotEpoch: state.snapshotEpoch,
        playability: state.playability,
        cardActions: state.cardActions,
      };
    }

    case CARD_INTERACTION_SELECT_CHOICE: {
      if (state.type !== CARD_INTERACTION_STATE_EFFECT_CHOICE) {
        console.warn("[CardInteraction] SELECT_CHOICE in wrong state:", state.type);
        return state;
      }
      // The answer may be another question (Improvisation asks twice), so the
      // card stays up until a newer snapshot says which.
      return {
        type: CARD_INTERACTION_STATE_COMPLETING,
        cardId: state.cardId,
        cardIndex: state.cardIndex,
        snapshotEpoch: action.snapshotEpoch,
        playability: state.playability,
        cardActions: state.cardActions,
        isAnswer: true,
      };
    }

    case CARD_INTERACTION_ENGINE_CHOICE_REQUIRED: {
      if (state.type !== CARD_INTERACTION_STATE_COMPLETING) {
        console.warn("[CardInteraction] ENGINE_CHOICE_REQUIRED in wrong state:", state.type);
        return state;
      }
      return {
        type: CARD_INTERACTION_STATE_EFFECT_CHOICE,
        cardId: state.cardId,
        cardIndex: state.cardIndex,
        snapshotEpoch: state.snapshotEpoch,
        playability: state.playability,
        cardActions: state.cardActions,
        pendingChoice: action.pendingChoice,
      };
    }

    case CARD_INTERACTION_ACTION_COMPLETED: {
      return INITIAL_STATE;
    }

    default: {
      // TypeScript exhaustiveness check - void to suppress unused variable warning
      const exhaustiveCheck: never = action;
      void exhaustiveCheck;
      return state;
    }
  }
}

// ============================================================================
// Provider Component
// ============================================================================

interface CardInteractionProviderProps {
  readonly children: ReactNode;
}

export function CardInteractionProvider({ children }: CardInteractionProviderProps) {
  const [state, dispatch] = useReducer(cardInteractionReducer, INITIAL_STATE);
  const value = useMemo(() => ({ state, dispatch }), [state, dispatch]);

  return (
    <CardInteractionContext.Provider value={value}>
      {children}
    </CardInteractionContext.Provider>
  );
}
