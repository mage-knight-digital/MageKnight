/**
 * Landing screen for Mage Knight: Solo Game, Create Game (online), Join Game,
 * and Local Hotseat, listed beside the castle from the game's own day board.
 */

import type { CSSProperties } from "react";
import { playSound } from "../../utils/audioManager";
import { MenuScene } from "./MenuScene";

interface MainMenuProps {
  readonly onSelectSolo: () => void;
  readonly onSelectCreate: () => void;
  readonly onSelectJoin: () => void;
  readonly onSelectHotseat: () => void;
  readonly onPrefetchSetup?: () => void;
  readonly onPrefetchJoin?: () => void;
  /** Render only the choice list when hosted inside a persistent MenuScene (keeps vista anchored on Menu ↔ Join). */
  readonly embedded?: boolean;
}

export function MainMenu({
  onSelectSolo,
  onSelectCreate,
  onSelectJoin,
  onSelectHotseat,
  onPrefetchSetup,
  onPrefetchJoin,
  embedded = false,
}: MainMenuProps) {
  const choices = [
    {
      title: "Solo Game",
      description: "Play alone against the Dummy player.",
      onSelect: onSelectSolo,
      onPrefetch: onPrefetchSetup,
      isPrimary: true,
    },
    {
      title: "Create Game",
      description: "Open an online room for 2–5 players.",
      onSelect: onSelectCreate,
      onPrefetch: onPrefetchSetup,
      isPrimary: false,
    },
    {
      title: "Join Game",
      description: "Enter a room code or paste an invite link.",
      onSelect: onSelectJoin,
      onPrefetch: onPrefetchJoin,
      isPrimary: false,
    },
    {
      title: "Local Hotseat",
      description: "Pass and play for 2–5 on one device.",
      onSelect: onSelectHotseat,
      onPrefetch: onPrefetchSetup,
      isPrimary: false,
    },
  ];

  const choiceList = (
    <ul className="setup-menu__choices" aria-label="Game modes">
      {choices.map(({ title, description, onSelect, onPrefetch, isPrimary }, index) => (
        <li
          key={title}
          className="setup-menu__choice-item"
          style={{ "--choice-index": index } as CSSProperties}
        >
          <button
            type="button"
            className={`setup-menu__choice${isPrimary ? " setup-menu__choice--primary" : ""}`}
            onClick={() => {
              playSound("uiClick");
              onSelect();
            }}
            onMouseEnter={onPrefetch}
            onFocus={onPrefetch}
          >
            <span className="setup-menu__choice-head">
              <span className="setup-menu__choice-title">{title}</span>
              <span className="setup-menu__choice-arrow" aria-hidden="true" />
            </span>
            <span className="setup-menu__choice-desc">{description}</span>
          </button>
        </li>
      ))}
    </ul>
  );

  if (embedded) {
    return choiceList;
  }

  return <MenuScene title="Mage Knight">{choiceList}</MenuScene>;
}
