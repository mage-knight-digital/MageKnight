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
import { isEditableHotkeyTarget, isUnhandledEscapeKey } from "../../utils/hotkeys";
import { observeElementsResize } from "../../utils/observeResize";
import "./ActivityFeed.css";

const MAX_MESSAGES = 50;
const COMBAT_CHRONICLE_MIN_HEIGHT = 68;
const CHRONICLE_MIN_HEIGHT = 88;
const CHRONICLE_TOP_CLEARANCE = 12;
const CHRONICLE_VIEWPORT_TOP_MIN = 8;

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
    Math.floor(toggleTopY - enemyControlsBottomY - CHRONICLE_TOP_CLEARANCE),
  );
}

/**
 * Compute dynamic max-height for the expanded Chronicle across both Exploration and Combat
 * so `.activity-feed__messages` never overlaps `ManaSourceOverlay`, combat enemy plates,
 * or clips past the top viewport edge.
 */
export function computeChronicleMaxHeight(params: {
  readonly toggleTopY: number;
  readonly sourceBottomY?: number | null;
  readonly combatEnemyBottomY?: number | null;
}): number | undefined {
  const { toggleTopY, sourceBottomY, combatEnemyBottomY } = params;
  if (toggleTopY <= 0) return undefined;
  const sourceFloor = sourceBottomY && sourceBottomY > 0 ? sourceBottomY + CHRONICLE_TOP_CLEARANCE : CHRONICLE_VIEWPORT_TOP_MIN;
  const combatFloor =
    combatEnemyBottomY && combatEnemyBottomY > 0
      ? combatEnemyBottomY + CHRONICLE_TOP_CLEARANCE
      : CHRONICLE_VIEWPORT_TOP_MIN;
  const ceilingY = Math.max(CHRONICLE_VIEWPORT_TOP_MIN, sourceFloor, combatFloor);
  const minHeight = combatEnemyBottomY && combatEnemyBottomY > 0 ? COMBAT_CHRONICLE_MIN_HEIGHT : CHRONICLE_MIN_HEIGHT;
  return Math.max(minHeight, Math.floor(toggleTopY - ceilingY));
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
  const [dynamicMaxHeight, setDynamicMaxHeight] = useState<number | undefined>(undefined);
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

  // Measure top-HUD & enemy controls bottom whenever expanded so Chronicle never overlaps
  // ManaSourceOverlay in Exploration/Parley or enemy buttons in Combat.
  useLayoutEffect(() => {
    if (collapsed) return;
    const aside = asideRef.current;
    if (!aside) return;

    const updateMaxHeight = () => {
      const toggleTop = aside.getBoundingClientRect().top;
      const sourceRect = document.querySelector(".mana-source-overlay")?.getBoundingClientRect();
      const sourceBottom = sourceRect && sourceRect.height > 0 ? Math.ceil(sourceRect.bottom) : 0;
      const next = computeChronicleMaxHeight({
        toggleTopY: toggleTop,
        sourceBottomY: sourceBottom,
        combatEnemyBottomY: inCombat ? combatEnemyBottomY : null,
      });
      setDynamicMaxHeight((prev) => (prev === next ? prev : next));
    };

    updateMaxHeight();
    const stopObserving = observeElementsResize(
      [
        aside,
        document.querySelector(".turn-plate"),
        document.querySelector(".mana-source-overlay"),
      ],
      updateMaxHeight,
    );
    return stopObserving;
  }, [collapsed, inCombat, combatEnemyBottomY, viewport.width, viewport.height]);

  useEffect(() => {
    function onKeyDown(e: KeyboardEvent) {
      const hasDetailDialog =
        typeof document !== "undefined" &&
        document.querySelector(
          ".enemy-detail-backdrop, .hotkey-help__overlay, .debug-panel, .unit-ability-menu, .draft-at-start-popover",
        ) !== null;
      const isModalOpen = hasModalAboveTable || hasDetailDialog;
      if (isUnhandledEscapeKey(e) && !collapsed && !isModalOpen) {
        e.preventDefault();
        setCollapsed(true);
        return;
      }
      if (
        (e.key === "l" || e.key === "L") &&
        !e.ctrlKey &&
        !e.metaKey &&
        !e.altKey &&
        !isModalOpen &&
        !isEditableHotkeyTarget(e.target)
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
  const activeMaxHeight = !collapsed ? dynamicMaxHeight : undefined;
  const messagesStyle: CSSProperties | undefined =
    activeMaxHeight !== undefined ? { maxHeight: `${activeMaxHeight}px` } : undefined;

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
