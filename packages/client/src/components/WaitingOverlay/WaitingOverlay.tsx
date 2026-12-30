import { memo, useEffect, useState, type CSSProperties } from "react";
import type { HeroId } from "@mage-knight/shared";
import { getHeroTokenUrl } from "../../assets/assetPaths";
import { useGame } from "../../hooks/useGame";
import { useIsMyTurn } from "../../hooks/useIsMyTurn";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { useTopHudGap } from "../../hooks/useTopHudGap";
import { observeElementsResize } from "../../utils/observeResize";
import {
  resolveSpectatorContext,
  SPECTATOR_VIEW_MY_HAND,
  SPECTATOR_VIEW_WATCHING,
  type SpectatorViewMode,
} from "./spectatorState";
import "./WaitingOverlay.css";

const NARROW_DOCK_GAP_PX = 460;
const TALLY_DOCK_GAP_PX = 520;
const DOCK_MAX_WIDTH_PX = 560;
const DOCK_MIN_WIDTH_PX = 240;

export interface TurnSpectatorDockProps {
  readonly spectatorViewMode?: SpectatorViewMode;
  readonly onSpectatorViewModeChange?: (mode: SpectatorViewMode) => void;
  readonly hasNewOpponentPlay?: boolean;
  readonly isOfferViewVisible?: boolean;
}

/**
 * Non-blocking top-center Turn Spectator Dock shown while another player acts.
 * Keeps the board at 100% brightness and full pan/zoom/scouting interactivity,
 * and lets the waiting player toggle between Watching <Hero> and My Hand.
 */
export const TurnSpectatorDock = memo(function TurnSpectatorDock({
  spectatorViewMode = SPECTATOR_VIEW_WATCHING,
  onSpectatorViewModeChange,
  hasNewOpponentPlay = false,
  isOfferViewVisible = false,
}: TurnSpectatorDockProps = {}) {
  const { state, legalActions } = useGame();
  const isMyTurn = useIsMyTurn();
  const myPlayer = useMyPlayer();
  const context = resolveSpectatorContext(state, myPlayer, isMyTurn, legalActions);
  const inCombat = state?.combat != null;
  const { gap } = useTopHudGap(context.isWaiting);
  const [combatTrackBottom, setCombatTrackBottom] = useState(0);

  // Drop cleanly below CombatPhaseTrack whenever a spectated combat occupies the top gap.
  // LazyCombatStage may mount `.phase-track` asynchronously, so observe DOM insertion until found.
  useEffect(() => {
    if (!context.isWaiting || !inCombat || typeof document === "undefined") {
      return;
    }
    let stopResize: () => void = () => {};
    let observedTrack: Element | null = null;
    const measureTrack = () => {
      const track = document.querySelector(".phase-track");
      if (!track) {
        setCombatTrackBottom(0);
        return;
      }
      const rect = track.getBoundingClientRect();
      setCombatTrackBottom(rect.height > 0 ? Math.ceil(rect.bottom) : 0);
    };
    const attachResizeIfNeeded = () => {
      const track = document.querySelector(".phase-track");
      if (track && track !== observedTrack) {
        stopResize();
        observedTrack = track;
        stopResize = observeElementsResize([track], measureTrack);
      }
      measureTrack();
    };
    attachResizeIfNeeded();

    let domObserver: MutationObserver | null = null;
    if (!observedTrack && typeof MutationObserver === "function" && document.body) {
      domObserver = new MutationObserver(() => {
        attachResizeIfNeeded();
        if (observedTrack) {
          domObserver?.disconnect();
          domObserver = null;
        }
      });
      domObserver.observe(document.body, { childList: true, subtree: true });
    }

    window.addEventListener("resize", measureTrack, { passive: true });
    return () => {
      domObserver?.disconnect();
      stopResize();
      window.removeEventListener("resize", measureTrack);
    };
  }, [context.isWaiting, inCombat]);

  if (!context.isWaiting) {
    return null;
  }

  const isNarrow = gap.width < NARROW_DOCK_GAP_PX;
  const showInlineTally =
    !isNarrow &&
    !inCombat &&
    gap.width >= TALLY_DOCK_GAP_PX &&
    context.inlineTally.length > 0;
  const topOffset = inCombat && combatTrackBottom > 0 ? combatTrackBottom + 4 : 0;
  const maxWidth = Math.min(DOCK_MAX_WIDTH_PX, Math.max(DOCK_MIN_WIDTH_PX, gap.width - 16));

  const dockStyle: CSSProperties = {
    left: `${gap.center}px`,
    top: `${topOffset}px`,
    maxWidth: `${maxWidth}px`,
    ...(context.heroAccentColor
      ? ({ "--spectator-hero-accent": context.heroAccentColor } as CSSProperties)
      : {}),
  };

  const dockClassName = [
    "waiting-overlay",
    "spectator-dock",
    isNarrow && "spectator-dock--narrow",
    inCombat && "spectator-dock--below-combat",
    isOfferViewVisible && "spectator-dock--behind-offers",
  ]
    .filter(Boolean)
    .join(" ");

  const isWatching = spectatorViewMode === SPECTATOR_VIEW_WATCHING;
  const showDetailedMessage =
    context.isWaitingForOverseer ||
    Boolean(state?.pvpCombat) ||
    Boolean(state?.pendingCooperativeAssault) ||
    Boolean(state?.pendingVolkareCoop);
  const titleText = showDetailedMessage
    ? context.waitingMessage
    : isNarrow
      ? context.heroDisplayName
      : `${context.heroDisplayName}'s Turn`;

  return (
    <aside
      className={dockClassName}
      style={dockStyle}
      data-testid="turn-spectator-dock"
      data-spectator-mode={context.canSpectateOpponent ? spectatorViewMode : undefined}
      role="status"
      aria-live="polite"
      aria-label={context.waitingMessage}
    >
      {!showDetailedMessage && (
        <span className="visually-hidden">{context.waitingMessage}</span>
      )}

      <div className="spectator-dock__identity">
        {context.activePlayer && (
          <span className="spectator-dock__portrait" aria-hidden="true">
            <img
              src={getHeroTokenUrl(context.activePlayer.hero as HeroId)}
              alt=""
            />
          </span>
        )}
        <span className="spectator-dock__live-dot" aria-hidden="true" />
        <span className="spectator-dock__title waiting-overlay__message">{titleText}</span>
        {context.statusBadge && !context.isWaitingForOverseer && (
          <span className="spectator-dock__badge" data-testid="spectator-status-badge">
            {context.statusBadge}
          </span>
        )}
      </div>

      {showInlineTally && (
        <div className="spectator-dock__tally" data-testid="spectator-inline-tally">
          {context.inlineTally.map((item) => (
            <span key={item} className="spectator-dock__tally-item">
              {item}
            </span>
          ))}
        </div>
      )}

      {context.canSpectateOpponent && (
        <div
          className="spectator-dock__switcher"
          role="group"
          aria-label="Tabletop view"
          data-testid="spectator-view-toggle"
        >
          <button
            type="button"
            className="spectator-dock__switch-btn"
            data-testid="spectator-watch-btn"
            aria-pressed={isWatching}
            onClick={() => onSpectatorViewModeChange?.(SPECTATOR_VIEW_WATCHING)}
          >
            {isNarrow ? "Watch" : `Watching ${context.heroDisplayName}`}
            {!isWatching && hasNewOpponentPlay && (
              <span
                className="spectator-dock__activity-dot"
                data-testid="spectator-activity-dot"
                aria-hidden="true"
              />
            )}
          </button>
          <button
            type="button"
            className="spectator-dock__switch-btn"
            data-testid="spectator-my-hand-btn"
            aria-pressed={!isWatching}
            onClick={() => onSpectatorViewModeChange?.(SPECTATOR_VIEW_MY_HAND)}
          >
            {isNarrow ? "Mine" : "My Hand"}
          </button>
        </div>
      )}
    </aside>
  );
});

/** Backwards-compatible alias for `TurnSpectatorDock`. */
export const WaitingOverlay = TurnSpectatorDock;
