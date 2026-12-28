/**
 * Landing screen for Mage Knight: Solo Game, Create Game (online), Join Game,
 * and Local Hotseat, listed beside the castle from the game's own day board.
 */

import { MenuScene } from "./MenuScene";

interface MainMenuProps {
  readonly onSelectSolo: () => void;
  readonly onSelectCreate: () => void;
  readonly onSelectJoin: () => void;
  readonly onSelectHotseat: () => void;
}

export function MainMenu({
  onSelectSolo,
  onSelectCreate,
  onSelectJoin,
  onSelectHotseat,
}: MainMenuProps) {
  const choices = [
    {
      title: "Solo Game",
      description: "Play alone against the Dummy player.",
      onSelect: onSelectSolo,
      isPrimary: true,
    },
    {
      title: "Create Game",
      description: "Open an online room for 2–5 players.",
      onSelect: onSelectCreate,
      isPrimary: false,
    },
    {
      title: "Join Game",
      description: "Enter a room code or paste an invite link.",
      onSelect: onSelectJoin,
      isPrimary: false,
    },
    {
      title: "Local Hotseat",
      description: "Pass and play for 2–5 on one device.",
      onSelect: onSelectHotseat,
      isPrimary: false,
    },
  ];

  return (
    <MenuScene title="Mage Knight">
      <ul className="setup-menu__choices" aria-label="Game modes">
        {choices.map(({ title, description, onSelect, isPrimary }) => (
          <li key={title}>
            <button
              type="button"
              className={`setup-menu__choice${isPrimary ? " setup-menu__choice--primary" : ""}`}
              onClick={onSelect}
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
    </MenuScene>
  );
}
