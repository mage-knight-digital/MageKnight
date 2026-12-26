/**
 * Pre-game online lobby waiting screen.
 *
 * Says who the game is waiting for, offers the invite link while a seat is
 * open, and lets the local player change hero on the same tile they picked from
 * until every seat is ready and the server starts the game.
 */

import { useCallback, useEffect, useRef, useState } from "react";
import type { HeroId, TeamId } from "@mage-knight/shared";
import {
  RAMPAGE_VARIANT_DISPLAY_NAMES,
  RAMPAGE_VARIANT_NONE,
  TEAM_A,
  TEAM_B,
  TEAM_LABELS,
  VARIANT_LABEL_ACTION_UPGRADES,
  VARIANT_LABEL_AMBUSH_FULL,
  VARIANT_LABEL_DRAFT_AT_START,
  VARIANT_LABEL_AUCTION_HEROES,
  VARIANT_LABEL_GHOSTLY_ATTACKS,
  VARIANT_LABEL_ENVY_AND_PITY,
  VARIANT_LABEL_MAGICAL_SEALS,
  formatEnvyAndPityLabel,
  formatMagicalSealsLabel,
  VARIANT_LABEL_RANDOM_CITIES,
  VARIANT_LABEL_RANDOM_TILE_ORIENTATION,
  VARIANT_INTERACTIVE_COMBAT_LABEL,
  VARIANT_PURSUIT_LABEL,
  formatCustomMapSummary,
  formatDayNightSequenceSummary,
  formatFriendlyVariantLabels,
  getAvailableHeroes,
  getNonStandardDayNightSequence,
  getScenarioExpansions,
} from "@mage-knight/shared";
import type { ConnectionStatus, LobbyState } from "../../rust";
import { buildShareableGameUrl } from "../../rust";
import { writeToClipboard } from "../../utils/clipboard";
import { HeroChoices, SeatList } from "./HeroPicker";
import { getScenarioDisplayTitle } from "./heroMeta";
import { onlineSeatNote, onlineSeatRows } from "./seats";

interface LobbyScreenProps {
  readonly lobby: LobbyState;
  readonly myPlayerId: string;
  readonly connectionStatus: ConnectionStatus | null;
  readonly errorMessage: string | null;
  readonly onSelectHero: (heroId: HeroId) => void;
  readonly onSelectTeam?: (team: TeamId) => void;
  readonly onLeave: () => void;
}

const COPY_RESET_MS = 2000;

function connectionLabel(status: ConnectionStatus | null): string {
  switch (status) {
    case "connected":
      return "Connected";
    case "reconnecting":
      return "Reconnecting";
    case "connecting":
    case null:
      return "Connecting";
    case "error":
      return "Connection error";
    case "disconnected":
      return "Disconnected";
  }
}

/** In words, because the title typeface draws the figure 1 like a capital I. */
const COUNT_WORDS = ["no", "one", "two", "three", "four", "five"] as const;

function isLobbyTeamsBalanced(lobby: LobbyState): boolean {
  const assigned = lobby.slots.map((slot) => slot.team).filter((t): t is TeamId => t !== undefined);
  if (assigned.length === 0) return true;
  if (assigned.length !== 4) return false;
  const teamA = assigned.filter((t) => t === TEAM_A).length;
  const teamB = assigned.filter((t) => t === TEAM_B).length;
  return teamA === 2 && teamB === 2;
}

function getWaitingMessage(lobby: LobbyState, openSeats: number): string {
  if (openSeats > 0) {
    return `Waiting for ${COUNT_WORDS[openSeats] ?? openSeats} more ${openSeats === 1 ? "player" : "players"}`;
  }
  // The last ready confirmation starts the game, so here at least one player is still choosing, teams are imbalanced, or teams are unconfirmed.
  if (!lobby.auctionHeroes) {
    const choosing = lobby.slots.filter((slot) => slot.heroId === null).length;
    if (choosing > 0) {
      return `Waiting for ${COUNT_WORDS[choosing] ?? choosing} ${choosing === 1 ? "player" : "players"} to pick a hero`;
    }
  }
  if (!isLobbyTeamsBalanced(lobby)) {
    return "Waiting for balanced teams (2 vs 2)";
  }
  const isTeamLobby = lobby.slots.some((slot) => slot.team !== undefined);
  if (isTeamLobby) {
    const unconfirmed = lobby.slots.filter((slot) => !slot.teamConfirmed).length;
    if (unconfirmed > 0) {
      return `Waiting for ${COUNT_WORDS[unconfirmed] ?? unconfirmed} ${unconfirmed === 1 ? "player" : "players"} to confirm teams`;
    }
  }
  return "Starting game";
}

export function LobbyScreen({
  lobby,
  myPlayerId,
  connectionStatus,
  errorMessage,
  onSelectHero,
  onSelectTeam,
  onLeave,
}: LobbyScreenProps) {
  const [copied, setCopied] = useState(false);
  const copyTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => {
    return () => {
      if (copyTimerRef.current) {
        clearTimeout(copyTimerRef.current);
      }
    };
  }, []);

  const shareUrl =
    typeof window !== "undefined"
      ? buildShareableGameUrl(lobby.gameId, window.location.origin, window.location.search)
      : `/game/${lobby.gameId}`;

  const handleCopyLink = useCallback(async () => {
    const result = await writeToClipboard(shareUrl);
    if (result.ok) {
      setCopied(true);
      if (copyTimerRef.current) {
        clearTimeout(copyTimerRef.current);
      }
      copyTimerRef.current = setTimeout(() => {
        setCopied(false);
        copyTimerRef.current = null;
      }, COPY_RESET_MS);
    }
  }, [shareUrl]);

  const mySlotIndex = lobby.slots.findIndex((slot) => slot.playerId === myPlayerId);
  const myTeam = lobby.slots[mySlotIndex]?.team;
  const myTeamConfirmed = Boolean(lobby.slots[mySlotIndex]?.teamConfirmed);
  const isTeamLobby = lobby.slots.some((slot) => slot.team !== undefined);
  const hasHero = Boolean(lobby.slots[mySlotIndex]?.heroId);
  const openSeats = lobby.slots.filter((slot) => slot.playerId === null).length;
  const isConnected = connectionStatus === "connected";
  const nonStandardDayNight = getNonStandardDayNightSequence(lobby.dayNightSequence);
  const friendlyLabels = formatFriendlyVariantLabels(lobby.friendlyVariants);
  const customMapSummary = lobby.customMap ? formatCustomMapSummary(lobby.customMap) : "";

  return (
    <div className="setup-screen">
      <header className="setup-spine">
        <div className="setup-spine__brand">
          <b>Mage Knight</b>
          <span>Online Lobby</span>
        </div>
        <p className="setup-spine__room">
          Room <b>{lobby.gameId}</b>
        </p>
        <div className="setup-spine__context">
          <span className="setup-spine__context-value">
            {getScenarioDisplayTitle(lobby.scenarioId)}
            {lobby.balancedDevelopment ? " · Balanced Development" : ""}
            {lobby.randomCities ? ` · ${VARIANT_LABEL_RANDOM_CITIES}` : ""}
            {lobby.randomTileOrientation ? ` · ${VARIANT_LABEL_RANDOM_TILE_ORIENTATION}` : ""}
            {lobby.ambushVariant ? ` · ${VARIANT_LABEL_AMBUSH_FULL}` : ""}
            {lobby.pursuitVariant ? ` · ${VARIANT_PURSUIT_LABEL}` : ""}
            {lobby.actionUpgrades ? ` · ${VARIANT_LABEL_ACTION_UPGRADES}` : ""}
            {lobby.interactiveCombatEnabled ? ` · ${VARIANT_INTERACTIVE_COMBAT_LABEL}` : ""}
            {lobby.rampageVariant && lobby.rampageVariant !== RAMPAGE_VARIANT_NONE
              ? ` · ${RAMPAGE_VARIANT_DISPLAY_NAMES[lobby.rampageVariant]}`
              : ""}
            {lobby.draftAtStart ? ` · ${VARIANT_LABEL_DRAFT_AT_START}` : ""}
            {lobby.cityLevel !== undefined ? ` · City Level ${lobby.cityLevel}` : ""}
            {lobby.startingLevel !== undefined
              ? ` · Higher-Level Start (L${lobby.startingLevel}${
                  lobby.higherLevelInfluencePerLevel !== undefined
                    ? `, ${lobby.higherLevelInfluencePerLevel} Inf/lvl`
                    : ""
                })`
              : ""}
            {lobby.variants?.magicalSeals
              ? ` · ${VARIANT_LABEL_MAGICAL_SEALS} (${formatMagicalSealsLabel(lobby.variants.magicalSeals)})`
              : ""}
            {lobby.variants?.ghostlyAttacks ? ` · ${VARIANT_LABEL_GHOSTLY_ATTACKS}` : ""}
            {lobby.megapolis
              ? ` · ${lobby.megapolis.count === 2 ? "Two Megapolises" : "Megapolis"} (L${lobby.megapolis.level}${
                  lobby.megapolis.count === 2 && lobby.megapolis.secondLevel !== undefined
                    ? ` / L${lobby.megapolis.secondLevel}`
                    : ""
                })`
              : ""}
            {friendlyLabels.length > 0 ? ` · ${friendlyLabels.join(" · ")}` : ""}
            {customMapSummary ? ` · ${customMapSummary}` : ""}
          </span>
          <span
            className={`setup-lobby__connection ${isConnected ? "is-connected" : ""}`}
            aria-live="polite"
          >
            {connectionLabel(connectionStatus)}
          </span>
          <button type="button" className="setup-button setup-button--ghost" onClick={onLeave}>
            Leave
          </button>
        </div>
      </header>

      <main className="setup-beat setup-beat--enter setup-party setup-party--shared setup-lobby">
        <SeatList seats={onlineSeatRows(lobby.slots, mySlotIndex)} />

        <section className="setup-feature">
          <div role="status">
            <h1 className="setup-feature__title">
              {lobby.auctionHeroes
                ? getWaitingMessage(lobby, openSeats)
                : !hasHero
                  ? "Pick your hero"
                  : isTeamLobby && !myTeamConfirmed
                    ? "Confirm your team"
                    : getWaitingMessage(lobby, openSeats)}
            </h1>
          </div>
          {errorMessage && (
            <div className="setup-alert" role="alert">
              {errorMessage}
            </div>
          )}
          <p className="setup-feature__premise">
            {lobby.auctionHeroes
              ? isTeamLobby
                ? "The hero auction starts automatically once every seat is filled, teams are balanced (2 vs 2), and everyone has confirmed their team."
                : "The hero auction starts automatically once every seat is filled."
              : isTeamLobby
                ? "The game starts by itself once everyone has a hero, teams are balanced (2 vs 2), and everyone has confirmed their team. Until then you can switch to any open hero or team."
                : "The game starts by itself once everyone has a hero. Until then you can switch to any hero nobody has taken."}
          </p>
          {isTeamLobby && myTeam && onSelectTeam && (
            <div className="setup-feature__option">
              <span className="setup-feature__option-label">Your team (2 vs 2 required to start)</span>
              {([TEAM_A, TEAM_B] as const).map((option) => (
                <button
                  key={option}
                  type="button"
                  className={`setup-toggle ${myTeam === option ? "is-selected" : ""}`}
                  aria-pressed={myTeam === option}
                  disabled={!isConnected}
                  onClick={() => onSelectTeam(option)}
                >
                  {TEAM_LABELS[option]}
                </button>
              ))}
              {myTeamConfirmed ? (
                <span className="setup-feature__option-status">Confirmed</span>
              ) : (
                <button
                  type="button"
                  className="setup-button setup-button--primary"
                  disabled={!isConnected}
                  onClick={() => onSelectTeam(myTeam)}
                >
                  {`Confirm ${TEAM_LABELS[myTeam]}`}
                </button>
              )}
            </div>
          )}
          {(nonStandardDayNight || customMapSummary || lobby.auctionHeroes || lobby.variants?.magicalSeals || lobby.variants?.ghostlyAttacks || lobby.variants?.envyAndPity) && (
            <dl className="setup-feature__facts">
              {lobby.auctionHeroes && (
                <div>
                  <dt>Variant</dt>
                  <dd>{VARIANT_LABEL_AUCTION_HEROES}</dd>
                </div>
              )}
              {lobby.variants?.magicalSeals && (
                <div>
                  <dt>Variant</dt>
                  <dd>
                    {VARIANT_LABEL_MAGICAL_SEALS} ({formatMagicalSealsLabel(lobby.variants.magicalSeals)})
                  </dd>
                </div>
              )}
              {lobby.variants?.ghostlyAttacks && (
                <div>
                  <dt>Variant</dt>
                  <dd>{VARIANT_LABEL_GHOSTLY_ATTACKS}</dd>
                </div>
              )}
              {lobby.variants?.envyAndPity && (
                <div>
                  <dt>Variant</dt>
                  <dd>
                    {VARIANT_LABEL_ENVY_AND_PITY} ({formatEnvyAndPityLabel(lobby.variants.envyAndPity)})
                  </dd>
                </div>
              )}
              {nonStandardDayNight && (
                <div>
                  <dt>Cycle</dt>
                  <dd>{formatDayNightSequenceSummary(nonStandardDayNight)}</dd>
                </div>
              )}
              {customMapSummary && (
                <div>
                  <dt>Map</dt>
                  <dd>{customMapSummary}</dd>
                </div>
              )}
            </dl>
          )}
          {openSeats > 0 && (
            <div className="setup-lobby__invite">
              <div className="setup-field">
                <label htmlFor="lobby-invite-link">Invite link</label>
                <input
                  id="lobby-invite-link"
                  type="text"
                  value={shareUrl}
                  readOnly
                  onFocus={(event) => event.currentTarget.select()}
                />
              </div>
              <button
                type="button"
                className="setup-button setup-button--primary"
                onClick={handleCopyLink}
              >
                <span aria-live="polite">{copied ? "Copied" : "Copy link"}</span>
              </button>
            </div>
          )}
        </section>

        {!lobby.auctionHeroes && (
          <HeroChoices
            heroes={getAvailableHeroes(
              getScenarioExpansions(lobby.scenarioId, lobby.enabledExpansions)
            )}
            seats={lobby.slots.map((slot) => slot.heroId)}
            mySeatIndex={mySlotIndex}
            seatNote={(seat) => onlineSeatNote(seat, mySlotIndex)}
            disabled={!isConnected}
            onPick={onSelectHero}
          />
        )}
      </main>
    </div>
  );
}
