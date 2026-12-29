/**
 * SiteActionList - what you can do here, in a small list beside your hero.
 *
 * Space opens and closes it. The same moves stand on the turn plate; this list
 * adds a key for each and the way to the site's rules.
 */

import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef } from "react";
import { useOptionalRegisterOverlay } from "../../contexts/OverlayContext";
import type { SiteActionInfo } from "../../rust/legalActionUtils";
import { isUnhandledEscapeKey } from "../../utils/hotkeys";
import { observeElementsResize } from "../../utils/observeResize";
import { buildSiteActionItems, type SiteAction, type SiteActionItem } from "./siteActionItems";
import "./SiteActionList.css";

const DETAILS: SiteActionItem = {
  id: "details",
  label: "Read about this site",
  shortcut: "D",
  siteAction: { kind: "openDetails" },
};

/** Pixels kept free between the list and the edge of the screen. */
const SCREEN_MARGIN = 8;
/** Horizontal separation when flipping the menu to the hero's left side. */
const FLIP_OFFSET_PX = 16;

export interface ClampedSiteActionListPosition {
  readonly left: number;
  readonly top: number;
}

/**
 * Clamp SiteActionList inside `[margin, W - width - margin] × [halfH + margin, H - halfH - margin]`,
 * flipping to the hero's left when placing it on the right would overflow the right edge.
 */
export function computeSiteActionListPosition(params: {
  readonly position: { readonly x: number; readonly y: number };
  readonly listSize: { readonly width: number; readonly height: number };
  readonly viewport: { readonly width: number; readonly height: number };
  readonly margin?: number;
}): ClampedSiteActionListPosition {
  const { position, listSize, viewport, margin = SCREEN_MARGIN } = params;
  const maxLeft = Math.max(margin, viewport.width - listSize.width - margin);
  const desiredLeft =
    position.x + listSize.width <= viewport.width - margin
      ? position.x
      : position.x - listSize.width - FLIP_OFFSET_PX;
  const left = Math.round(Math.max(margin, Math.min(desiredLeft, maxLeft)));

  const halfHeight = listSize.height / 2;
  const minTop = halfHeight + margin;
  const maxTop = Math.max(minTop, viewport.height - halfHeight - margin);
  const top = Math.round(Math.max(minTop, Math.min(position.y, maxTop)));

  return { left, top };
}

export interface SiteActionListProps {
  siteInfo: SiteActionInfo;
  /** Optional explanation when site interaction is currently blocked (e.g. reputation `-7` / `X`). */
  blockedReason?: string | null;
  /** Whether the player's current hex has a site whose details panel can be opened. */
  hasSiteDetails?: boolean;
  /** Screen position for the list, near the hero. */
  position: { x: number; y: number };
  onAction: (action: SiteAction) => void;
  onClose: () => void;
}

function isInsideButton(target: EventTarget | null): boolean {
  const candidate = target as { closest?: (selector: string) => unknown } | null;
  return typeof candidate?.closest === "function" && candidate.closest("button") !== null;
}

export const SiteActionList = memo(function SiteActionList({
  siteInfo,
  blockedReason = null,
  hasSiteDetails = true,
  position,
  onAction,
  onClose,
}: SiteActionListProps) {
  useOptionalRegisterOverlay(true);

  const items = useMemo(
    () =>
      hasSiteDetails
        ? [...buildSiteActionItems(siteInfo), DETAILS]
        : buildSiteActionItems(siteInfo),
    [siteInfo, hasSiteDetails],
  );

  const handleKeyDown = useCallback(
    (event: KeyboardEvent) => {
      if (isUnhandledEscapeKey(event)) {
        event.preventDefault();
        event.stopPropagation();
        onClose();
        return;
      }
      const key = event.key.toLowerCase();
      if (key === " ") {
        if (isInsideButton(event.target)) {
          return;
        }
        event.preventDefault();
        onClose();
        return;
      }
      const item = items.find(({ shortcut }) => shortcut.toLowerCase() === key);
      if (item) {
        event.preventDefault();
        onAction(item.siteAction);
      }
    },
    [items, onAction, onClose]
  );

  // Clamp horizontally (flipping left near right edge) and vertically on mount & resize.
  const listRef = useRef<HTMLUListElement>(null);
  useLayoutEffect(() => {
    const list = listRef.current;
    if (!list) return;
    const syncPosition = () => {
      const rect = list.getBoundingClientRect();
      const width = list.offsetWidth || Math.ceil(rect.width);
      const height = list.offsetHeight || Math.ceil(rect.height);
      const clamped = computeSiteActionListPosition({
        position,
        listSize: { width, height },
        viewport: { width: window.innerWidth, height: window.innerHeight },
      });
      list.style.left = `${clamped.left}px`;
      list.style.top = `${clamped.top}px`;
    };

    syncPosition();
    let rafId: number | null = null;
    const handleResize = () => {
      if (rafId !== null) return;
      rafId = window.requestAnimationFrame(() => {
        rafId = null;
        syncPosition();
      });
    };
    window.addEventListener("resize", handleResize, { passive: true });
    const stopObserving = observeElementsResize([list], syncPosition);
    return () => {
      if (rafId !== null) window.cancelAnimationFrame(rafId);
      window.removeEventListener("resize", handleResize);
      stopObserving();
    };
  }, [position, items]);

  useEffect(() => {
    window.addEventListener("keydown", handleKeyDown, true);
    return () => window.removeEventListener("keydown", handleKeyDown, true);
  }, [handleKeyDown]);

  return (
    <>
      <div className="site-action-list__backdrop" onClick={onClose} />
      <ul
        ref={listRef}
        className="site-action-list"
        style={{ left: position.x, top: position.y }}
        onKeyDown={(event) => {
          if (event.key === " " && isInsideButton(event.target)) {
            event.stopPropagation();
            event.nativeEvent.stopPropagation();
          }
        }}
      >
        {blockedReason && (
          <li className="site-action-list__note" role="status" data-testid="site-action-list-blocked-note">
            {blockedReason}
          </li>
        )}
        {items.map(({ id, label, shortcut, detail, siteAction }) => (
          <li key={id}>
            <button
              type="button"
              className="site-action-list__item"
              title={detail}
              onClick={() => onAction(siteAction)}
            >
              <span className="site-action-list__text">
                <span>{label}</span>
                {detail && (
                  <span className="site-action-list__detail" data-testid={`site-action-detail-${id}`}>
                    {detail}
                  </span>
                )}
              </span>
              <kbd className="site-action-list__key">{shortcut}</kbd>
            </button>
          </li>
        ))}
      </ul>
    </>
  );
});
