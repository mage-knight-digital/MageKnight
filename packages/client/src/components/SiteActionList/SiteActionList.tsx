/**
 * SiteActionList - what you can do here, in a small list beside your hero.
 *
 * Space opens and closes it. The same moves stand on the turn plate; this list
 * adds a key for each and the way to the site's rules.
 */

import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef } from "react";
import type { SiteActionInfo } from "../../rust/legalActionUtils";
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
  const items = useMemo(
    () =>
      hasSiteDetails
        ? [...buildSiteActionItems(siteInfo), DETAILS]
        : buildSiteActionItems(siteInfo),
    [siteInfo, hasSiteDetails],
  );

  const handleKeyDown = useCallback(
    (event: KeyboardEvent) => {
      const key = event.key.toLowerCase();
      if (key === "escape") {
        event.preventDefault();
        onClose();
        return;
      }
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

  // Centred on the hero, unless that would push an end of the list off the screen.
  const listRef = useRef<HTMLUListElement>(null);
  useLayoutEffect(() => {
    const list = listRef.current;
    if (!list) return;
    const halfHeight = list.offsetHeight / 2;
    const lowest = window.innerHeight - halfHeight - SCREEN_MARGIN;
    list.style.top = `${Math.max(halfHeight + SCREEN_MARGIN, Math.min(position.y, lowest))}px`;
  }, [position.y, items]);

  useEffect(() => {
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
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
