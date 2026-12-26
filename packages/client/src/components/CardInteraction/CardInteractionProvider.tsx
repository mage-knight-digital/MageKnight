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
  CARD_INTERACTION_SELECT_SIDEWAYS,
  CARD_INTERACTION_SELECT_CHOICE,
  CARD_INTERACTION_ENGINE_CHOICE_REQUIRED,
  CARD_INTERACTION_ACTION_COMPLETED,
  CARD_INTERACTION_STATE_ACTION_SELECT,
  CARD_INTERACTION_STATE_COMPLETING,
  CARD_INTERACTION_STATE_EFFECT_CHOICE,
} from "./types";
import { CardInteractionContext } from "./CardInteractionContext";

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
        cardActions: state.cardActions,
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
