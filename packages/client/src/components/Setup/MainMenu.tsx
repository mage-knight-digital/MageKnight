/**
 * Landing screen for Mage Knight: Solo Game, Create Game (online), Join Game,
 * plus secondary access to Local Hotseat.
 */

import { assetUrl } from "../../assets/assetPaths";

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
  return (
    <div className="setup-screen">
      <div
        className="setup-scene-bg"
        style={{ backgroundImage: `url(${assetUrl("sites/city_red.png")})` }}
        aria-hidden="true"
      />

      <header className="setup-spine">
        <div className="setup-spine__brand">
          <b>Mage Knight</b>
          <span>Council of the Void</span>
        </div>
        <div />
        <div className="setup-spine__context">
          <span className="setup-spine__context-label">Choose your mode</span>
        </div>
      </header>

      <main className="setup-beat setup-beat--enter setup-menu">
        <div className="setup-menu__hero">
          <p className="setup-eyebrow">Enter the Atlantean Empire</p>
          <h1 className="setup-menu__title">The Muster Awaits</h1>
          <p className="setup-menu__subtitle">
            Embark on a solitary conquest, open an online war-council room for friends, or join a
            party already gathering.
          </p>
        </div>

        <div className="setup-menu__choices" role="group" aria-label="Game modes">
          <button
            type="button"
            className="setup-menu__card"
            onClick={onSelectSolo}
          >
            <span className="setup-menu__card-eyebrow">1 Player · Immediate</span>
            <span className="setup-menu__card-title">Solo Game</span>
            <span className="setup-menu__card-desc">
              Pick a scenario and hero, then ride out immediately against the Dummy player&apos;s
              clock.
            </span>
            <span className="setup-menu__card-action">Begin Solo Muster →</span>
          </button>

          <button
            type="button"
            className="setup-menu__card setup-menu__card--featured"
            onClick={onSelectCreate}
          >
            <span className="setup-menu__card-eyebrow">2–4 Players · Online</span>
            <span className="setup-menu__card-title">Create Game</span>
            <span className="setup-menu__card-desc">
              Choose a multiplayer conquest, claim your hero, and share an invite link for friends
              to join.
            </span>
            <span className="setup-menu__card-action">Create Online Room →</span>
          </button>

          <button
            type="button"
            className="setup-menu__card"
            onClick={onSelectJoin}
          >
            <span className="setup-menu__card-eyebrow">Invite Link or Code</span>
            <span className="setup-menu__card-title">Join Game</span>
            <span className="setup-menu__card-desc">
              Enter a room code or paste an invite link to view taken heroes and claim an open seat.
            </span>
            <span className="setup-menu__card-action">Join Existing Room →</span>
          </button>
        </div>

        <div className="setup-menu__secondary">
          <button
            type="button"
            className="setup-button setup-button--ghost"
            onClick={onSelectHotseat}
          >
            Local Hotseat (Pass &amp; Play, 2–4 Players)
          </button>
        </div>
      </main>
    </div>
  );
}
