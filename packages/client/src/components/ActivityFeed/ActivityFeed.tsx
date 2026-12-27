import { useState, useEffect, useRef, useCallback, useMemo } from "react";
import {
  formatEntityName,
  narrateRustEvent,
  parseManaPaymentText,
  type ActivityMessage,
  type NarrationPlayer,
} from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import "./ActivityFeed.css";

const MAX_MESSAGES = 50;

const CHRONICLE_PANEL_ID = "activity-feed-chronicle" as const;
const CHRONICLE_TOGGLE_LABEL = "Chronicle" as const;
const CHRONICLE_EMPTY = "Nothing to report yet." as const;

function getPendingManaPaymentLabel(
  options: readonly string[] | undefined,
  events: readonly Record<string, unknown>[],
): string | null {
  if (!options || options.length === 0) return null;
  if (!options.every((opt) => parseManaPaymentText(opt) !== null)) return null;
  // mk-engine emits `cardPlayed` in pre_events before payment choice resolves
  // (event_synthesis.rs); show a live pending line without mutating canonical events.
  for (let i = events.length - 1; i >= 0; i -= 1) {
    const ev = events[i];
    if (ev && ev["type"] === "cardPlayed") {
      const rawCardId = ev["card_id"] ?? ev["cardId"];
      if (typeof rawCardId === "string" && rawCardId.length > 0) {
        return `Choosing mana for ${formatEntityName(rawCardId)}…`;
      }
      break;
    }
    if (ev && ev["type"] === "turnStarted") break;
  }
  return "Choosing mana source…";
}

export function ActivityFeed() {
  const { state, events } = useGame();
  const myPlayer = useMyPlayer();
  const [collapsed, setCollapsed] = useState(true);
  const messagesContainerRef = useRef<HTMLDivElement>(null);

  const players: NarrationPlayer[] = useMemo(() => {
    if (!state) return [];
    return state.players.map((p) => ({ id: p.id, hero: p.hero }));
  }, [state]);

  const messages: ActivityMessage[] = useMemo(() => {
    if (events.length === 0 || players.length === 0) return [];
    const result: ActivityMessage[] = [];
    for (const event of events) {
      const msg = narrateRustEvent(event, players);
      if (msg) result.push(msg);
    }
    return result.slice(-MAX_MESSAGES);
  }, [events, players]);

  const pendingManaLabel = useMemo(
    () => getPendingManaPaymentLabel(myPlayer?.pending?.options, events),
    [myPlayer?.pending?.options, events],
  );

  useEffect(() => {
    const el = messagesContainerRef.current;
    if (!el) return;
    requestAnimationFrame(() => {
      el.scrollTop = el.scrollHeight;
    });
  }, [messages, pendingManaLabel, collapsed]);

  useEffect(() => {
    function onKeyDown(e: KeyboardEvent) {
      if (
        e.key === "l" &&
        !e.ctrlKey &&
        !e.metaKey &&
        !e.altKey &&
        !(e.target instanceof HTMLInputElement) &&
        !(e.target instanceof HTMLTextAreaElement)
      ) {
        setCollapsed((c) => !c);
      }
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const toggle = useCallback(() => setCollapsed((c) => !c), []);

  const latestMessage = pendingManaLabel ?? messages.at(-1)?.text ?? "";

  return (
    <aside className={collapsed ? "activity-feed activity-feed--collapsed" : "activity-feed"} aria-label="Game chronicle">
      <button
        type="button"
        className="activity-feed__toggle"
        onClick={toggle}
        aria-expanded={!collapsed}
        aria-controls={CHRONICLE_PANEL_ID}
        aria-label={latestMessage ? `${CHRONICLE_TOGGLE_LABEL}: ${latestMessage}` : CHRONICLE_TOGGLE_LABEL}
        title={collapsed ? "Open the chronicle (L)" : "Close the chronicle (L)"}
      >
        <span
          className={
            pendingManaLabel
              ? "activity-feed__latest activity-feed__latest--pending"
              : "activity-feed__latest"
          }
        >
          {latestMessage || CHRONICLE_TOGGLE_LABEL}
        </span>
      </button>
      <div
        id={CHRONICLE_PANEL_ID}
        className="activity-feed__messages"
        ref={messagesContainerRef}
        role="log"
        aria-live="polite"
        aria-relevant="additions"
      >
        {messages.length === 0 ? (
          <div className="activity-feed__empty">{CHRONICLE_EMPTY}</div>
        ) : (
          messages.map((msg, i) => {
            const classes = [
              "activity-feed__msg",
              msg.isTurnBoundary && "activity-feed__msg--boundary",
              `activity-feed__msg--${msg.category}`,
            ]
              .filter(Boolean)
              .join(" ");
            return (
              <div key={i} className={classes}>
                {msg.text}
              </div>
            );
          })
        )}
        {pendingManaLabel && (
          <div className="activity-feed__msg activity-feed__msg--pending">
            {pendingManaLabel}
          </div>
        )}
      </div>
    </aside>
  );
}
