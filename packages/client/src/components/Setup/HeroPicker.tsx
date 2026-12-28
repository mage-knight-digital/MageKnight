/**
 * The parts shared by every screen where heroes are picked: the setup step,
 * joining a room, and the lobby.
 */

import type { FocusEvent } from "react";
import type { HeroId, TeamId } from "@mage-knight/shared";
import { TEAM_A, TEAM_B, TEAM_LABELS } from "@mage-knight/shared";
import { getManaIconUrl } from "../../assets/assetPaths";
import { HeroHexFace, HeroTile } from "./HeroTile";
import { MANA_LABEL, metaFor, openingSentences } from "./heroMeta";
import type { SeatRow } from "./seats";

const LORE_LENGTH = 280;

/** A click focuses a button too, but then the pointer already says what to show. */
function isKeyboardFocus(event: FocusEvent<HTMLElement>): boolean {
  return event.currentTarget.matches(":focus-visible");
}

interface HeroIntroProps {
  readonly heroId: HeroId;
  /** True when this hero is currently seated for the active player. */
  readonly isSeated?: boolean;
  /** True when the player is previewing an unseated hero before committing. */
  readonly showSelectionState?: boolean;
}

/** Who the hero is, with mechanical profile and selection status. */
export function HeroIntro({
  heroId,
  isSeated = false,
  showSelectionState = false,
}: HeroIntroProps) {
  const hero = metaFor(heroId);
  return (
    <section className="setup-feature setup-feature--hero" aria-label={`${hero.name} profile`}>
      <div className="setup-hero__head">
        {showSelectionState && (
          <p
            className={`setup-hero__state ${isSeated ? "is-chosen" : "is-preview"}`}
            data-testid="hero-selection-state"
          >
            {isSeated ? "Chosen hero" : "Previewing. Click portrait to choose."}
          </p>
        )}
        <h1 className="setup-feature__title">{hero.name}</h1>
        <p className="setup-party__title">{hero.title}</p>
      </div>

      <div className="setup-hero-profile" data-testid="hero-profile-strip">
        <dl className="setup-hero-profile__stats">
          <div className="setup-hero-profile__stat">
            <dt>Base armor</dt>
            <dd>{hero.baseArmor}</dd>
          </div>
          <div className="setup-hero-profile__stat">
            <dt>Hand limit</dt>
            <dd>{hero.handLimit}</dd>
          </div>
          <div className="setup-hero-profile__stat setup-hero-profile__stat--affinity">
            <dt>Affinity</dt>
            <dd className="setup-party__mana">
              <img src={getManaIconUrl(hero.mana, "glossy")} alt="" />
              <span>{MANA_LABEL[hero.mana]}</span>
            </dd>
          </div>
        </dl>

        <div className="setup-hero-profile__cards">
          <span className="setup-hero-profile__label">Signature cards</span>
          <ul className="setup-hero-profile__card-list">
            {hero.signatureCards.map((card) => (
              <li key={card.name} className="setup-hero-profile__card">
                <span>{card.name}</span>
                {card.expansionNote && (
                  <span className="setup-hero-profile__card-note">{card.expansionNote}</span>
                )}
              </li>
            ))}
          </ul>
        </div>

        <p className="setup-hero-profile__playstyle">{hero.playstyle}</p>
      </div>

      <p className="setup-feature__premise">{openingSentences(hero.flavor, LORE_LENGTH)}</p>
    </section>
  );
}

interface SeatListProps {
  readonly seats: readonly SeatRow[];
  readonly onPointAway?: () => void;
  /** Called when the keyboard leaves a seat. */
  readonly onBlur?: () => void;
}

export function SeatList({ seats, onPointAway, onBlur }: SeatListProps) {
  return (
    <ul className="setup-party__seats" aria-label="Players" onMouseLeave={onPointAway}>
      {seats.map(({ name, note, isActive, team, onSelect, onSelectTeam, onPointAt, onFocus, onClear }) => {
        const className = `setup-choice ${isActive ? "is-selected" : ""}`;
        const current = isActive ? "true" : undefined;
        const text = (
          <>
            <span className="setup-choice__name">{name}</span>
            <span className="setup-choice__note">{note}</span>
          </>
        );
        return (
          <li className="setup-party__seat" key={name}>
            <div className="setup-party__seat-row">
              {onSelect ? (
                <button
                  type="button"
                  className={className}
                  aria-current={current}
                  onClick={onSelect}
                  onMouseEnter={onPointAt}
                  onFocus={(event) => {
                    if (isKeyboardFocus(event)) onFocus?.();
                  }}
                  onBlur={onBlur}
                >
                  {text}
                </button>
              ) : (
                <div className={className} aria-current={current}>
                  {text}
                </div>
              )}
              {onClear && (
                <button
                  type="button"
                  className="setup-button setup-button--ghost setup-party__clear"
                  aria-label={`Clear ${name}'s hero`}
                  onClick={(event) => {
                    // This button goes away with the hero, so hand its focus to the seat.
                    event.currentTarget.parentElement?.querySelector("button")?.focus();
                    onClear();
                  }}
                >
                  Clear
                </button>
              )}
            </div>
            {team && onSelectTeam && (
              <div className="setup-party__team-toggle" role="group" aria-label={`Team for ${name}`}>
                {([TEAM_A, TEAM_B] as const).map((option: TeamId) => (
                  <button
                    key={option}
                    type="button"
                    className={`setup-toggle setup-toggle--compact ${team === option ? "is-selected" : ""}`}
                    aria-pressed={team === option}
                    onClick={() => onSelectTeam(option)}
                  >
                    {TEAM_LABELS[option]}
                  </button>
                ))}
              </div>
            )}
          </li>
        );
      })}
    </ul>
  );
}

interface HeroChoicesProps {
  readonly heroes: readonly HeroId[];
  /** The hero in each seat, in seat order. */
  readonly seats: readonly (string | null)[];
  /** The seat a click fills. Heroes in any other seat are taken. */
  readonly mySeatIndex: number;
  /** Nameplate line for a seated hero. */
  readonly seatNote: (seatIndex: number) => string | null;
  /** The hero actively hovered or keyboard-focused (null when resting). */
  readonly shownHeroId?: HeroId | null;
  readonly disabled?: boolean;
  readonly onPick: (heroId: HeroId) => void;
  /** The hero under the pointer, or null once it has left. */
  readonly onPointAt?: (heroId: HeroId | null) => void;
  /** The hero the keyboard is on, or null once it has moved away. */
  readonly onFocusHero?: (heroId: HeroId | null) => void;
}

export function HeroChoices({
  heroes,
  seats,
  mySeatIndex,
  seatNote,
  shownHeroId,
  disabled = false,
  onPick,
  onPointAt,
  onFocusHero,
}: HeroChoicesProps) {
  return (
    <HeroTile
      heroes={heroes}
      label="Heroes"
      renderHero={(heroId, _index, style) => {
        const seat = seats.indexOf(heroId);
        const isSeated = seat >= 0;
        const isTaken = isSeated && seat !== mySeatIndex;
        const isPreviewed = Boolean(shownHeroId && heroId === shownHeroId && !isSeated);
        const state = [
          isPreviewed ? "is-shown" : "",
          isSeated ? "is-seated" : "",
          isTaken ? "is-taken" : "",
        ]
          .filter(Boolean)
          .join(" ");
        return (
          <button
            key={heroId}
            type="button"
            className={`setup-hex ${state}`}
            style={style}
            disabled={disabled}
            aria-pressed={isSeated}
            aria-disabled={isTaken || undefined}
            onClick={() => {
              if (!isTaken) onPick(heroId);
            }}
            onMouseEnter={() => onPointAt?.(heroId)}
            onMouseLeave={() => onPointAt?.(null)}
            onFocus={(event) => {
              if (isKeyboardFocus(event)) onFocusHero?.(heroId);
            }}
            onBlur={() => onFocusHero?.(null)}
          >
            <HeroHexFace heroId={heroId} note={isSeated ? seatNote(seat) : null} />
          </button>
        );
      }}
    />
  );
}
