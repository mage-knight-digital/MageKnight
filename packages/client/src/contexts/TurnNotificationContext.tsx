/**
 * Turn Notification Context
 *
 * Provides turn change notifications by listening to game events.
 * Displays toast-style notifications when:
 * - A turn starts (e.g., "Your turn" or "Arythea's turn")
 * - A round ends
 */

import {
  createContext,
  useContext,
  useState,
  useEffect,
  useCallback,
  useMemo,
  useRef,
  type ReactNode,
} from "react";
import { formatEntityName, parseDarknessCheckEvent } from "@mage-knight/shared";
import { useGame } from "../hooks/useGame";
import {
  PVP_OUTCOME_VICTORY_BY_RETREAT,
  PVP_PHASE_MELEE,
  PVP_PHASE_RANGED_SIEGE,
  RUST_EVENT_DARKNESS_CHECK,
  RUST_EVENT_GAME_STARTED,
  RUST_EVENT_PVP_ATTACK_CANCELLED,
  RUST_EVENT_PVP_COMBAT_ENDED,
  RUST_EVENT_PVP_DAMAGE_ASSIGNED,
  RUST_EVENT_ROUND_ENDED,
  RUST_EVENT_TURN_ENDED,
  RUST_EVENT_TURN_STARTED,
  type ClientGameState,
} from "../rust";
import "./TurnNotificationToast.css";

/** Duration in ms before toast auto-dismisses */
const TOAST_DURATION = 3000;

/** Notification type for turn changes */
export const NOTIFICATION_TURN_CHANGE = "turn-change" as const;
/** Notification type for round endings */
export const NOTIFICATION_ROUND_END = "round-end" as const;
/** Notification type for permanent nightfall in Darkness is Coming */
export const NOTIFICATION_DARKNESS_FALLEN = "darkness-fallen" as const;
/** Notification type for PvP combat outcome (retreat victory or draw) */
export const NOTIFICATION_PVP_OUTCOME = "pvp-outcome" as const;
/** Notification type for PvP combat alerts (knockout or cancelled attack) */
export const NOTIFICATION_PVP_ALERT = "pvp-alert" as const;

export type NotificationType =
  | typeof NOTIFICATION_TURN_CHANGE
  | typeof NOTIFICATION_ROUND_END
  | typeof NOTIFICATION_DARKNESS_FALLEN
  | typeof NOTIFICATION_PVP_OUTCOME
  | typeof NOTIFICATION_PVP_ALERT;

export interface DerivedTurnNotification {
  readonly message: string;
  readonly type: NotificationType;
}

interface TurnNotification {
  /** Unique ID for the notification */
  id: number;
  /** Message to display */
  message: string;
  /** Type affects styling */
  type: NotificationType;
}

interface TurnNotificationContextValue {
  /** Current notification (if any) */
  notification: TurnNotification | null;
  /** Manually dismiss the notification */
  dismiss: () => void;
}

const TurnNotificationContext =
  createContext<TurnNotificationContextValue | null>(null);

let notificationId = 0;

function asEventRecord(event: unknown): Record<string, unknown> | null {
  if (typeof event !== "object" || event === null) return null;
  return event as Record<string, unknown>;
}

function readStringField(
  record: Record<string, unknown>,
  snakeKey: string,
  camelKey: string
): string | undefined {
  const value = record[snakeKey] ?? record[camelKey];
  return typeof value === "string" && value.length > 0 ? value : undefined;
}

function readBoolField(
  record: Record<string, unknown>,
  snakeKey: string,
  camelKey: string
): boolean {
  return record[snakeKey] === true || record[camelKey] === true;
}

function readHeroName(state: ClientGameState, playerId: string | undefined, fallback: string): string {
  if (!playerId) return fallback;
  const target = state.players.find((p) => p.id === playerId);
  return target?.hero ? formatEntityName(target.hero) : playerId;
}

function formatHexCoord(value: unknown): string | undefined {
  if (typeof value !== "object" || value === null) return undefined;
  const rec = value as Record<string, unknown>;
  if (typeof rec["q"] === "number" && typeof rec["r"] === "number") {
    return `(${rec["q"]}, ${rec["r"]})`;
  }
  return undefined;
}

function formatTurnChangeMessage(
  targetPlayerId: string,
  state: ClientGameState,
  myPlayerId: string
): string {
  if (targetPlayerId === myPlayerId) {
    return "Your turn";
  }
  const nextPlayer = state.players.find((p) => p.id === targetPlayerId);
  const heroName = nextPlayer?.hero ? formatEntityName(nextPlayer.hero) : targetPlayerId;
  return `${heroName}'s turn`;
}

/**
 * Derive a toast notification from a batch of newly arrived Rust events.
 */
export function deriveTurnNotification(
  newEvents: readonly unknown[],
  state: ClientGameState,
  myPlayerId: string
): DerivedTurnNotification | null {
  if (newEvents.length === 0) {
    return null;
  }

  // Skip initial game boot event batch so we don't overlap the opening intro sequence
  for (const raw of newEvents) {
    const rec = asEventRecord(raw);
    if (rec?.["type"] === RUST_EVENT_GAME_STARTED) {
      return null;
    }
  }

  // Darkness is Coming round-transition check takes priority over turnStarted in the same batch
  for (let i = newEvents.length - 1; i >= 0; i--) {
    const rec = asEventRecord(newEvents[i]);
    if (!rec || rec["type"] !== RUST_EVENT_DARKNESS_CHECK) continue;
    const { diceLabel, darknessFallen } = parseDarknessCheckEvent(rec);
    if (darknessFallen) {
      return {
        message: `Darkness has fallen!${diceLabel} — Eternal Night begins`,
        type: NOTIFICATION_DARKNESS_FALLEN,
      };
    }
    return {
      message: `Darkness Check${diceLabel} — Day continues`,
      type: NOTIFICATION_ROUND_END,
    };
  }

  // PvP combat outcome takes priority over subsequent turn transitions.
  for (let i = newEvents.length - 1; i >= 0; i--) {
    const rec = asEventRecord(newEvents[i]);
    if (!rec || rec["type"] !== RUST_EVENT_PVP_COMBAT_ENDED) continue;
    const outcome = rec["outcome"];
    if (outcome === PVP_OUTCOME_VICTORY_BY_RETREAT) {
      const victorName = readHeroName(
        state,
        readStringField(rec, "victor_id", "victorId"),
        "Victor"
      );
      const loserName = readHeroName(
        state,
        readStringField(rec, "loser_id", "loserId"),
        "Opponent"
      );
      const rawFame = rec["fame_gained"] ?? rec["fameGained"];
      const fameGained = typeof rawFame === "number" && Number.isFinite(rawFame) ? rawFame : 0;
      const keepSuffix = readBoolField(rec, "keep_transferred", "keepTransferred")
        ? " and captured the Keep"
        : "";
      const fameSuffix = fameGained > 0 ? ` (+${fameGained} Fame)` : "";
      return {
        message: `PvP Victory: ${victorName} drove back ${loserName}${keepSuffix}${fameSuffix}`,
        type: NOTIFICATION_PVP_OUTCOME,
      };
    }
    const withdrew = formatHexCoord(rec["aggressor_withdrew_to"] ?? rec["aggressorWithdrewTo"]);
    return {
      message: withdrew
        ? `PvP Draw — aggressor withdrew to ${withdrew}`
        : "PvP combat ended in a draw",
      type: NOTIFICATION_PVP_OUTCOME,
    };
  }

  // PvP alerts: cancelled attack or hero knockout.
  for (let i = newEvents.length - 1; i >= 0; i--) {
    const rec = asEventRecord(newEvents[i]);
    if (!rec) continue;
    if (rec["type"] === RUST_EVENT_PVP_ATTACK_CANCELLED) {
      const attackerName = readHeroName(
        state,
        readStringField(rec, "attacker_id", "attackerId"),
        "Attacker"
      );
      const blockerName = readHeroName(
        state,
        readStringField(rec, "blocker_id", "blockerId"),
        "Defender"
      );
      const phase =
        rec["phase"] === PVP_PHASE_RANGED_SIEGE
          ? "Ranged/Siege"
          : rec["phase"] === PVP_PHASE_MELEE
            ? "Melee"
            : "PvP";
      return {
        message: `${blockerName} cancelled ${attackerName}'s ${phase} attack`,
        type: NOTIFICATION_PVP_ALERT,
      };
    }
    if (
      rec["type"] === RUST_EVENT_PVP_DAMAGE_ASSIGNED &&
      readBoolField(rec, "knocked_out", "knockedOut")
    ) {
      const attackerName = readHeroName(
        state,
        readStringField(rec, "attacker_id", "attackerId"),
        "Attacker"
      );
      const blockerName = readHeroName(
        state,
        readStringField(rec, "blocker_id", "blockerId"),
        "Defender"
      );
      return {
        message: `${blockerName} was knocked out by ${attackerName}!`,
        type: NOTIFICATION_PVP_ALERT,
      };
    }
  }

  // Prefer explicit Rust "turnStarted" (latest in batch wins, e.g. after dummy player turn)
  for (let i = newEvents.length - 1; i >= 0; i--) {
    const rec = asEventRecord(newEvents[i]);
    if (!rec) continue;
    if (rec["type"] === RUST_EVENT_TURN_STARTED) {
      const nextPlayerId = readStringField(rec, "player_id", "playerId");
      if (nextPlayerId) {
        return {
          message: formatTurnChangeMessage(nextPlayerId, state, myPlayerId),
          type: NOTIFICATION_TURN_CHANGE,
        };
      }
    }
  }

  // Fallback to Rust "turnEnded" when turn has transitioned
  for (let i = newEvents.length - 1; i >= 0; i--) {
    const rec = asEventRecord(newEvents[i]);
    if (!rec) continue;
    const eventType = rec["type"];

    if (eventType === RUST_EVENT_TURN_ENDED) {
      const endedPlayerId = readStringField(rec, "player_id", "playerId");
      const endingPlayer = endedPlayerId
        ? state.players.find((p) => p.id === endedPlayerId)
        : undefined;
      if (state.currentPlayerId === endedPlayerId && endingPlayer?.pending != null) {
        return null;
      }
      if (state.currentPlayerId) {
        return {
          message: formatTurnChangeMessage(state.currentPlayerId, state, myPlayerId),
          type: NOTIFICATION_TURN_CHANGE,
        };
      }
    }
  }

  // Round-end notification when no turnStarted accompanied roundEnded
  for (let i = newEvents.length - 1; i >= 0; i--) {
    const rec = asEventRecord(newEvents[i]);
    if (!rec) continue;
    if (rec["type"] === RUST_EVENT_ROUND_ENDED) {
      const round = rec["round"];
      return {
        message: typeof round === "number" ? `Round ${round} ended` : "Round ended",
        type: NOTIFICATION_ROUND_END,
      };
    }
  }

  return null;
}

export function TurnNotificationProvider({ children }: { children: ReactNode }) {
  const { state, events, myPlayerId } = useGame();
  const [notification, setNotification] = useState<TurnNotification | null>(
    null
  );
  const lastProcessedEventCount = useRef(0);
  const dismissTimeoutRef = useRef<number | null>(null);

  // Dismiss the notification
  const dismiss = useCallback(() => {
    setNotification(null);
    if (dismissTimeoutRef.current !== null) {
      clearTimeout(dismissTimeoutRef.current);
      dismissTimeoutRef.current = null;
    }
  }, []);

  // Process new events to show turn notifications
  useEffect(() => {
    if (events.length < lastProcessedEventCount.current) {
      lastProcessedEventCount.current = 0;
    }
    if (!state || events.length === lastProcessedEventCount.current) {
      return;
    }

    const newEvents = events.slice(lastProcessedEventCount.current);
    lastProcessedEventCount.current = events.length;

    const derived = deriveTurnNotification(newEvents, state, myPlayerId);
    if (!derived) {
      return;
    }

    if (dismissTimeoutRef.current !== null) {
      clearTimeout(dismissTimeoutRef.current);
    }

    const newNotification: TurnNotification = {
      id: ++notificationId,
      message: derived.message,
      type: derived.type,
    };
    setNotification(newNotification);

    dismissTimeoutRef.current = window.setTimeout(() => {
      setNotification((current) =>
        current?.id === newNotification.id ? null : current
      );
      dismissTimeoutRef.current = null;
    }, TOAST_DURATION);
  }, [events, state, myPlayerId]);

  // Cleanup timeout on unmount
  useEffect(() => {
    return () => {
      if (dismissTimeoutRef.current !== null) {
        clearTimeout(dismissTimeoutRef.current);
      }
    };
  }, []);

  const value = useMemo(
    () => ({
      notification,
      dismiss,
    }),
    [notification, dismiss]
  );

  return (
    <TurnNotificationContext.Provider value={value}>
      {children}
      {/* Render the toast directly in the provider */}
      <TurnNotificationToast />
    </TurnNotificationContext.Provider>
  );
}

export function useTurnNotification(): TurnNotificationContextValue {
  const context = useContext(TurnNotificationContext);
  if (!context) {
    throw new Error(
      "useTurnNotification must be used within a TurnNotificationProvider"
    );
  }
  return context;
}

/**
 * Toast component for displaying turn notifications
 */
function TurnNotificationToast() {
  const { notification, dismiss } = useTurnNotification();

  if (!notification) {
    return null;
  }

  return (
    <div
      className={`turn-notification-toast turn-notification-toast--${notification.type}`}
      onClick={dismiss}
      data-testid="turn-notification-toast"
    >
      <span className="turn-notification-toast__message">
        {notification.message}
      </span>
    </div>
  );
}
