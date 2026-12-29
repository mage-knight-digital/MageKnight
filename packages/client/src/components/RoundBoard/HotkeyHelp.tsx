/**
 * HotkeyHelp - every key the table listens for.
 */

import { Fragment, useEffect, useId, useRef, useState } from "react";
import { useOptionalRegisterOverlay } from "../../contexts/OverlayContext";
import { useHeldKeyboard } from "../../hooks/useHeldKeyboard";
import { isUnhandledEscapeKey } from "../../utils/hotkeys";
import { observeElementsResize } from "../../utils/observeResize";
import { TERRAIN_COST_TABLE } from "../GameBoard/moveRiskPreview";
import "./HotkeyHelp.css";

interface KeyGroup {
  readonly title: string;
  readonly keys: readonly (readonly [key: string, meaning: string])[];
}

const KEY_GROUPS: readonly KeyGroup[] = [
  {
    title: "Your side of the table",
    keys: [
      ["1", "Hold your cards up to read them"],
      ["2", "Lower them to the edge of the table"],
      ["3", "Put them away to see the whole map"],
      ["Q", "The tactics, when there is one to choose"],
      ["W", "Your hand"],
      ["E", "Your units"],
    ],
  },
  {
    title: "Offers",
    keys: [
      ["4", "Open the offers"],
      ["Q", "Units on offer"],
      ["W", "Spells on offer"],
      ["E", "Advanced actions on offer"],
    ],
  },
  {
    title: "Map",
    keys: [
      ["Space", "What you can do at the site you stand on"],
      ["Arrows", "Move the map"],
      ["Scroll", "Zoom in and out"],
      ["Right drag", "Move the map"],
    ],
  },
  {
    title: "Your turn",
    keys: [
      ["Ctrl or ⌘ Z", "Take back your last move"],
      ["L", "Open the chronicle"],
      ["Esc", "Put a card back, or close what is open"],
    ],
  },
];

interface HotkeyHelpProps {
  isOpen: boolean;
  onClose: () => void;
}

function HotkeyHelpDialog({ onClose }: { readonly onClose: () => void }) {
  const titleId = useId();
  const heldKeyboard = useHeldKeyboard();
  const contentRef = useRef<HTMLDivElement | null>(null);
  const [canScrollDown, setCanScrollDown] = useState(false);
  useOptionalRegisterOverlay(true);

  // Close on Escape and block table shortcuts (Ctrl+Z, W, 1-4, L, etc.) behind the modal.
  useEffect(() => {
    const handleModalKeyDown = (e: KeyboardEvent) => {
      if (isUnhandledEscapeKey(e)) {
        e.preventDefault();
        e.stopPropagation();
        onClose();
        return;
      }
      // Keep Tab reaching React's synthetic handler in useHeldKeyboard; block everything else from window.
      if (e.key !== "Tab") {
        e.stopPropagation();
      }
    };

    const handleWindowKeyDown = (e: KeyboardEvent) => {
      if (isUnhandledEscapeKey(e)) {
        e.preventDefault();
        e.stopPropagation();
        onClose();
      }
    };

    const modal = heldKeyboard.ref.current;
    modal?.addEventListener("keydown", handleModalKeyDown);
    window.addEventListener("keydown", handleWindowKeyDown, true);
    return () => {
      modal?.removeEventListener("keydown", handleModalKeyDown);
      window.removeEventListener("keydown", handleWindowKeyDown, true);
    };
  }, [onClose, heldKeyboard.ref]);

  useEffect(() => {
    const el = contentRef.current;
    if (!el) return;
    const update = () => {
      const scrollable = el.scrollHeight - el.clientHeight - el.scrollTop > 4;
      setCanScrollDown((prev) => (prev === scrollable ? prev : scrollable));
    };
    update();
    el.addEventListener("scroll", update, { passive: true });
    const stopObserving = observeElementsResize([el], update);
    return () => {
      el.removeEventListener("scroll", update);
      stopObserving();
    };
  }, []);

  return (
    <div className="hotkey-help__overlay" onClick={onClose}>
      <div
        {...heldKeyboard}
        className="hotkey-help__modal"
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="hotkey-help__header">
          <h2 id={titleId} className="hotkey-help__title">Keys &amp; Terrain</h2>
          <button type="button" className="hotkey-help__close" onClick={onClose} aria-label="Close">
            &times;
          </button>
        </div>

        <div
          className="hotkey-help__content"
          ref={contentRef}
          data-can-scroll-down={canScrollDown ? "true" : undefined}
        >
          {KEY_GROUPS.map(({ title, keys }) => (
            <section key={title} className="hotkey-help__section">
              <h3 className="hotkey-help__section-title">{title}</h3>
              <dl className="hotkey-help__grid">
                {keys.map(([key, meaning]) => (
                  <Fragment key={key}>
                    <dt className="hotkey-help__key">{key}</dt>
                    <dd className="hotkey-help__desc">{meaning}</dd>
                  </Fragment>
                ))}
              </dl>
              {title === "Offers" && (
                <p className="hotkey-help__note">
                  While Offers is open, Q / W / E switch offer tabs instead of your side of the table.
                </p>
              )}
            </section>
          ))}
          <section
            className="hotkey-help__section hotkey-help__section--terrain"
            data-testid="hotkey-terrain-costs"
          >
            <h3 className="hotkey-help__section-title">Terrain Move Costs</h3>
            <ul className="hotkey-help__terrain-grid">
              {TERRAIN_COST_TABLE.map((entry) => (
                <li
                  key={entry.terrain}
                  className={
                    entry.differsByTimeOfDay
                      ? "hotkey-help__terrain-item hotkey-help__terrain-item--shift"
                      : "hotkey-help__terrain-item"
                  }
                >
                  <span className="hotkey-help__terrain-label">{entry.label}</span>
                  {entry.isImpassable ? (
                    <span className="hotkey-help__terrain-impassable">Impassable</span>
                  ) : entry.differsByTimeOfDay ? (
                    <span className="hotkey-help__terrain-cost">
                      Day {entry.dayCost} / Night {entry.nightCost}
                    </span>
                  ) : (
                    <span className="hotkey-help__terrain-cost">{entry.dayCost} Move</span>
                  )}
                </li>
              ))}
            </ul>
            <p className="hotkey-help__note">
              Explore a new map tile: 2 Move (free when an effect grants Free Explore).
            </p>
          </section>
        </div>
      </div>
    </div>
  );
}

export function HotkeyHelp({ isOpen, onClose }: HotkeyHelpProps) {
  if (!isOpen) return null;
  return <HotkeyHelpDialog onClose={onClose} />;
}
