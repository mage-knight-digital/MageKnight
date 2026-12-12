/**
 * SiteActionList - what you can do here, in a small list beside your hero.
 *
 * Space opens and closes it. The same moves stand on the turn plate; this list
 * adds a key for each and the way to the site's rules.
 */

import { useCallback, useEffect, useMemo } from "react";
import type { SiteActionInfo } from "../../rust/legalActionUtils";
import { buildSiteActionItems, type SiteAction, type SiteActionItem } from "./siteActionItems";
import "./SiteActionList.css";

const DETAILS: SiteActionItem = {
  id: "details",
  label: "Read about this site",
  shortcut: "D",
  siteAction: { kind: "openDetails" },
};

export interface SiteActionListProps {
  siteInfo: SiteActionInfo;
  /** Screen position for the list, near the hero. */
  position: { x: number; y: number };
  onAction: (action: SiteAction) => void;
  onClose: () => void;
}

function isInsideButton(target: EventTarget | null): boolean {
  const candidate = target as { closest?: (selector: string) => unknown } | null;
  return typeof candidate?.closest === "function" && candidate.closest("button") !== null;
}

export function SiteActionList({ siteInfo, position, onAction, onClose }: SiteActionListProps) {
  const items = useMemo(() => [...buildSiteActionItems(siteInfo), DETAILS], [siteInfo]);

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

  useEffect(() => {
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [handleKeyDown]);

  return (
    <>
      <div className="site-action-list__backdrop" onClick={onClose} />
      <ul
        className="site-action-list"
        style={{ left: position.x, top: position.y }}
        onKeyDown={(event) => {
          if (event.key === " " && isInsideButton(event.target)) {
            event.stopPropagation();
            event.nativeEvent.stopPropagation();
          }
        }}
      >
        {items.map(({ id, label, shortcut, siteAction }) => (
          <li key={id}>
            <button type="button" className="site-action-list__item" onClick={() => onAction(siteAction)}>
              <span>{label}</span>
              <kbd className="site-action-list__key">{shortcut}</kbd>
            </button>
          </li>
        ))}
      </ul>
    </>
  );
}
