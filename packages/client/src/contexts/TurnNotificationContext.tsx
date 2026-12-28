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
import {
  HERO_NAMES,
  TIME_OF_DAY_NIGHT,
  formatEntityName,
  parseDarknessCheckEvent,
} from "@mage-knight/shared";
import { useGame } from "../hooks/useGame";
import { formatPlayerHeroName, formatPvpPhaseLabel } from "../components/Pvp/pvpDisplayUtils";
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

/** Duration in ms before standard toast auto-dismisses */
const TOAST_DURATION = 3000;
/** Longer reading duration for Day/Night round transitions and final-turn alerts */
const ROUND_TRANSITION_DURATION = 4800;
const DUMMY_ANNOUNCER_ID = "__dummy__" as const;

/** Notification type for turn changes */
export const NOTIFICATION_TURN_CHANGE = "turn-change" as const;
/** Notification type for round endings and Day/Night transitions */
export const NOTIFICATION_ROUND_END = "round-end" as const;
/** Notification type for final-turn announcement alerts */
export const NOTIFICATION_FINAL_TURN = "final-turn" as const;
/** Notification type for permanent nightfall in Darkness is Coming */
export const NOTIFICATION_DARKNESS_FALLEN = "darkness-fallen" as const;
/** Notification type for PvP combat outcome (retreat victory or draw) */
export const NOTIFICATION_PVP_OUTCOME = "pvp-outcome" as const;
/** Notification type for PvP combat alerts (knockout or cancelled attack) */
export const NOTIFICATION_PVP_ALERT = "pvp-alert" as const;

export type NotificationType =
  | typeof NOTIFICATION_TURN_CHANGE
  | typeof NOTIFICATION_ROUND_END
  | typeof NOTIFICATION_FINAL_TURN
  | typeof NOTIFICATION_DARKNESS_FALLEN
  | typeof NOTIFICATION_PVP_OUTCOME
  | typeof NOTIFICATION_PVP_ALERT;

export interface DerivedTurnNotification {
  readonly message: string;
  readonly detail?: string;
  readonly type: NotificationType;
}

interface TurnNotification {
  /** Unique ID for the notification */
  id: number;
  /** Message to display */
  message: string;
  /** Optional 1-line rules reminder or alert context */
  detail?: string;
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
      const victorName = formatPlayerHeroName(
        state.players,
        readStringField(rec, "victor_id", "victorId"),
        "Victor"
      );
      const loserName = formatPlayerHeroName(
        state.players,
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
      const attackerName = formatPlayerHeroName(
        state.players,
        readStringField(rec, "attacker_id", "attackerId"),
        "Attacker"
      );
      const blockerName = formatPlayerHeroName(
        state.players,
        readStringField(rec, "blocker_id", "blockerId"),
        "Defender"
      );
      const rawPhase = rec["phase"];
      const phase =
        rawPhase === PVP_PHASE_RANGED_SIEGE || rawPhase === PVP_PHASE_MELEE
          ? formatPvpPhaseLabel(rawPhase)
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
      const attackerName = formatPlayerHeroName(
        state.players,
        readStringField(rec, "attacker_id", "attackerId"),
        "Attacker"
      );
      const blockerName = formatPlayerHeroName(
        state.players,
        readStringField(rec, "blocker_id", "blockerId"),
        "Defender"
      );
      return {
        message: `${blockerName} was knocked out by ${attackerName}!`,
        type: NOTIFICATION_PVP_ALERT,
      };
    }
  }

  // Round transition takes priority over turnStarted/turnEnded in the same batch
  // (e.g., solo Day -> Night emits [turnEnded, roundEnded, turnStarted] together).
  for (let i = newEvents.length - 1; i >= 0; i--) {
    const rec = asEventRecord(newEvents[i]);
    if (!rec || rec["type"] !== RUST_EVENT_ROUND_ENDED) continue;
    const endedRound = rec["round"];
    if (!state.gameEnded && typeof endedRound === "number" && state.round > endedRound) {
      const roundSpan = state.totalRounds ? `Round ${state.round} of ${state.totalRounds}` : `Round ${state.round}`;
      if (state.timeOfDay === TIME_OF_DAY_NIGHT) {
        return {
          message: `Night falls: ${roundSpan}`,
          detail: "Forest costs 5, Desert costs 3. Black mana is active and gold mana is depleted.",
          type: NOTIFICATION_ROUND_END,
        };
      }
      return {
        message: `Day breaks: ${roundSpan}`,
        detail: "Forest costs 3, Desert costs 5. Gold mana is wild and garrisons reveal at range 1.",
        type: NOTIFICATION_ROUND_END,
      };
    }
    return {
      message: typeof endedRound === "number" ? `Round ${endedRound} ended` : "Round ended",
      type: NOTIFICATION_ROUND_END,
    };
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

  return null;
}

/**
 * Derive an immediate final-turn alert whenever `endOfRoundAnnouncedBy` transitions
 * from `null` to a non-null announcer mid-round.
 */
export function deriveFinalTurnNotification(
  prevAnnouncedBy: string | null,
  state: ClientGameState,
  myPlayerId: string,
): DerivedTurnNotification | null {
  const nextAnnouncedBy = state.endOfRoundAnnouncedBy;
  if (prevAnnouncedBy !== null || nextAnnouncedBy === null || state.gameEnded) {
    return null;
  }
  if (nextAnnouncedBy === DUMMY_ANNOUNCER_ID) {
    const dummyHero = state.dummyPlayer?.hero;
    const dummyName = dummyHero ? HERO_NAMES[dummyHero] ?? formatEntityName(dummyHero) : "player";
    return {
      message: "Final turn of the round",
      detail: `Dummy ${dummyName} ran out of cards`,
      type: NOTIFICATION_FINAL_TURN,
    };
  }
  if (nextAnnouncedBy === myPlayerId) {
    return {
      message: "Final turn of the round",
      detail: "You announced end of round",
      type: NOTIFICATION_FINAL_TURN,
    };
  }
  const announcer = state.players.find((p) => p.id === nextAnnouncedBy);
  const heroName = announcer ? HERO_NAMES[announcer.hero] ?? formatEntityName(announcer.hero) : nextAnnouncedBy;
  return {
    message: "Final turn of the round",
    detail: `${heroName} announced end of round`,
    type: NOTIFICATION_FINAL_TURN,
  };
}

export function TurnNotificationProvider({ children }: { children: ReactNode }) {
  const { state, events, myPlayerId } = useGame();
  const [notification, setNotification] = useState<TurnNotification | null>(
    null
  );
  const lastProcessedEventCount = useRef(0);
  const prevAnnouncedByRef = useRef<string | null>(null);
  const dismissTimeoutRef = useRef<number | null>(null);

  // Dismiss the notification
  const dismiss = useCallback(() => {
    setNotification(null);
    if (dismissTimeoutRef.current !== null) {
      clearTimeout(dismissTimeoutRef.current);
      dismissTimeoutRef.current = null;
    }
  }, []);

  // Process new events and end-of-round announcements to show turn notifications
  useEffect(() => {
    if (!state) {
      prevAnnouncedByRef.current = null;
      return;
    }
    if (events.length < lastProcessedEventCount.current) {
      lastProcessedEventCount.current = 0;
      prevAnnouncedByRef.current = null;
    }

    const prevAnnouncedBy = prevAnnouncedByRef.current;
    prevAnnouncedByRef.current = state.endOfRoundAnnouncedBy;

    const newEvents =
      events.length > lastProcessedEventCount.current
        ? events.slice(lastProcessedEventCount.current)
        : [];
    lastProcessedEventCount.current = events.length;

    const eventDerived = deriveTurnNotification(newEvents, state, myPlayerId);
    const finalTurnDerived = deriveFinalTurnNotification(prevAnnouncedBy, state, myPlayerId);
    const derived =
      eventDerived?.type === NOTIFICATION_ROUND_END ||
      eventDerived?.type === NOTIFICATION_DARKNESS_FALLEN
        ? eventDerived
        : (finalTurnDerived ?? eventDerived);

    if (!derived) {
      return;
    }

    if (dismissTimeoutRef.current !== null) {
      clearTimeout(dismissTimeoutRef.current);
    }

    const newNotification: TurnNotification = {
      id: ++notificationId,
      message: derived.message,
      ...(derived.detail ? { detail: derived.detail } : {}),
      type: derived.type,
    };
    setNotification(newNotification);

    const duration =
      derived.type === NOTIFICATION_ROUND_END || derived.type === NOTIFICATION_FINAL_TURN
        ? ROUND_TRANSITION_DURATION
        : TOAST_DURATION;
    dismissTimeoutRef.current = window.setTimeout(() => {
      setNotification((current) =>
        current?.id === newNotification.id ? null : current
      );
      dismissTimeoutRef.current = null;
    }, duration);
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
      role="status"
      data-testid="turn-notification-toast"
    >
      <span className="turn-notification-toast__message">
        {notification.message}
      </span>
      {notification.detail && (
        <span className="turn-notification-toast__detail" data-testid="turn-notification-detail">
          {notification.detail}
        </span>
      )}
    </div>
  );
}
