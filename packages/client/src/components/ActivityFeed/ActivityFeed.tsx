import { memo, useState, useEffect, useLayoutEffect, useRef, useCallback, useMemo, type CSSProperties } from "react";
import {
  formatEntityName,
  narrateRustEvent,
  parseManaPaymentText,
  type ActivityMessage,
  type NarrationPlayer,
} from "@mage-knight/shared";
import { useOptionalOverlay } from "../../contexts/OverlayContext";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { useViewport } from "../../hooks/useViewport";
import { useCombatEnemyControlsBottom } from "../../utils/combatLayoutSync";
import "./ActivityFeed.css";

const MAX_MESSAGES = 50;
const COMBAT_CHRONICLE_MIN_HEIGHT = 68;
const COMBAT_CHRONICLE_CLEARANCE = 12;

const CHRONICLE_PANEL_ID = "activity-feed-chronicle" as const;
const CHRONICLE_TOGGLE_LABEL = "Chronicle" as const;
const CHRONICLE_EXPANDED_LABEL = "Chronicle (L)" as const;
const CHRONICLE_EMPTY = "Nothing to report yet." as const;

/** Compute a combat-safe max-height for the expanded Chronicle so it never occludes enemy buttons. */
export function computeCombatChronicleMaxHeight(
  toggleTopY: number,
  enemyControlsBottomY: number | null,
): number | undefined {
  if (enemyControlsBottomY === null || enemyControlsBottomY <= 0 || toggleTopY <= 0) {
    return undefined;
  }
  return Math.max(
    COMBAT_CHRONICLE_MIN_HEIGHT,
    Math.floor(toggleTopY - enemyControlsBottomY - COMBAT_CHRONICLE_CLEARANCE),
  );
}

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

export const ActivityFeed = memo(function ActivityFeed() {
  const { state, events } = useGame();
  const myPlayer = useMyPlayer();
  const overlay = useOptionalOverlay();
  const viewport = useViewport();
  const [collapsed, setCollapsed] = useState(true);
  const [combatMaxHeight, setCombatMaxHeight] = useState<number | undefined>(undefined);
  const asideRef = useRef<HTMLElement>(null);
  const messagesContainerRef = useRef<HTMLDivElement>(null);
  const inCombat = state?.combat != null;
  const combatEnemyBottomY = useCombatEnemyControlsBottom(!collapsed && inCombat);
  // GameView registers activeCombat as a baseline overlay (+1) to suppress map hex tooltips.
  // Chronicle should still dismiss on Escape during combat unless a higher modal/panel is open.
  const baselineOverlayCount = inCombat ? 1 : 0;
  const hasModalAboveTable =
    (overlay?.overlayCount ?? 0) > baselineOverlayCount ||
    Boolean(overlay?.hasDismissiblePanel);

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

  const pendingOptions = myPlayer?.pending?.options;
  const pendingManaLabel = useMemo(
    () => getPendingManaPaymentLabel(pendingOptions, events),
    [pendingOptions, events],
  );

  useEffect(() => {
    const el = messagesContainerRef.current;
    if (!el) return;
    requestAnimationFrame(() => {
      el.scrollTop = el.scrollHeight;
    });
  }, [messages, pendingManaLabel, collapsed]);

  // Measure enemy controls bottom in combat so expanding the Chronicle never covers enemy buttons.
  useLayoutEffect(() => {
    if (collapsed || !inCombat) return;
    const aside = asideRef.current;
    if (!aside) return;
    const toggleTop = aside.getBoundingClientRect().top;
    const next = computeCombatChronicleMaxHeight(toggleTop, combatEnemyBottomY);
    setCombatMaxHeight((prev) => (prev === next ? prev : next));
  }, [collapsed, inCombat, combatEnemyBottomY, viewport.width, viewport.height]);

  useEffect(() => {
    function onKeyDown(e: KeyboardEvent) {
      const hasDetailDialog =
        typeof document !== "undefined" &&
        document.querySelector(".enemy-detail-backdrop, .hotkey-help__overlay") !== null;
      if (e.key === "Escape" && !collapsed && !e.defaultPrevented && !hasModalAboveTable && !hasDetailDialog) {
        e.preventDefault();
        setCollapsed(true);
        return;
      }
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
  }, [collapsed, hasModalAboveTable]);

  // Clicking outside an expanded Chronicle collapses it so it never blocks the table or combat.
  useEffect(() => {
    if (collapsed) return;
    const onPointerDown = (e: MouseEvent) => {
      const target = e.target;
      if (target instanceof Node && asideRef.current?.contains(target)) return;
      setCollapsed(true);
    };
    document.addEventListener("mousedown", onPointerDown, true);
    return () => document.removeEventListener("mousedown", onPointerDown, true);
  }, [collapsed]);

  const toggle = useCallback(() => setCollapsed((c) => !c), []);

  const latestMessage = pendingManaLabel ?? messages.at(-1)?.text ?? "";
  const asideClassName = [
    "activity-feed",
    collapsed && "activity-feed--collapsed",
    inCombat && "activity-feed--combat",
  ]
    .filter(Boolean)
    .join(" ");
  const activeCombatMaxHeight = !collapsed && inCombat ? combatMaxHeight : undefined;
  const messagesStyle: CSSProperties | undefined =
    activeCombatMaxHeight !== undefined ? { maxHeight: `${activeCombatMaxHeight}px` } : undefined;

  return (
    <aside ref={asideRef} className={asideClassName} aria-label="Game chronicle">
      <button
        type="button"
        className="activity-feed__toggle"
        onClick={toggle}
        aria-expanded={!collapsed}
        aria-controls={CHRONICLE_PANEL_ID}
        aria-label={
          !collapsed
            ? CHRONICLE_EXPANDED_LABEL
            : latestMessage
              ? `${CHRONICLE_TOGGLE_LABEL}: ${latestMessage}`
              : CHRONICLE_TOGGLE_LABEL
        }
        title={collapsed ? "Open the chronicle (L)" : "Close the chronicle (L or Esc)"}
      >
        {collapsed ? (
          <span
            className={
              pendingManaLabel
                ? "activity-feed__latest activity-feed__latest--pending"
                : "activity-feed__latest"
            }
          >
            {latestMessage || CHRONICLE_TOGGLE_LABEL}
          </span>
        ) : (
          <span className="activity-feed__header-label" data-testid="chronicle-expanded-title">
            <span className="activity-feed__title">{CHRONICLE_EXPANDED_LABEL}</span>
            {messages.length > 0 && (
              <span className="activity-feed__count" data-testid="chronicle-entry-count">
                {messages.length}
              </span>
            )}
          </span>
        )}
        <svg
          className={
            collapsed
              ? "activity-feed__chevron"
              : "activity-feed__chevron activity-feed__chevron--open"
          }
          viewBox="0 0 12 12"
          aria-hidden="true"
          data-testid="chronicle-chevron"
        >
          <path
            d="M2.5 7.5 6 4l3.5 3.5"
            fill="none"
            stroke="currentColor"
            strokeWidth="1.6"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
      </button>
      <div
        id={CHRONICLE_PANEL_ID}
        className="activity-feed__messages"
        style={messagesStyle}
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
});
