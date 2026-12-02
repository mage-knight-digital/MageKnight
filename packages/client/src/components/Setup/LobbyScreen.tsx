/**
 * Pre-game online lobby waiting screen.
 *
 * Displays the shareable invite link + copy button, all player slots (filled and
 * open), selected heroes, waiting count, and lets the local player pick or
 * change their hero until all slots are ready and the server starts the game.
 */

import { useCallback, useEffect, useRef, useState } from "react";
import type { HeroId } from "@mage-knight/shared";
import { getAvailableHeroes } from "@mage-knight/shared";
import { assetUrl, getHeroTokenUrl } from "../../assets/assetPaths";
import type { ConnectionStatus, LobbySlot, LobbyState } from "../../rust";
import { buildShareableGameUrl } from "../../rust";
import { getHeroDisplayName, getScenarioDisplayTitle, metaFor } from "./heroMeta";

interface LobbyScreenProps {
  readonly lobby: LobbyState;
  readonly myPlayerId: string;
  readonly connectionStatus: ConnectionStatus | null;
  readonly errorMessage: string | null;
  readonly onSelectHero: (heroId: HeroId) => void;
  readonly onLeave: () => void;
}

const COPY_RESET_MS = 2000;

function connectionLabel(status: ConnectionStatus | null): string {
  switch (status) {
    case "connected":
      return "Connected";
    case "reconnecting":
      return "Reconnecting...";
    case "connecting":
    case null:
      return "Connecting...";
    case "error":
      return "Connection error";
    case "disconnected":
      return "Disconnected";
  }
}

function slotStatusText(slot: LobbySlot, isMine: boolean): string {
  if (!slot.playerId) return "Waiting for player...";
  if (!slot.heroId) return isMine ? "Pick your hero below" : "Choosing hero...";
  return isMine ? "Ready · You" : "Ready";
}

function getWaitingMessage(lobby: LobbyState): string {
  const openCount = lobby.slots.filter((slot) => slot.playerId === null).length;
  if (openCount > 0) {
    return `Waiting for ${openCount} more ${openCount === 1 ? "player" : "players"}...`;
  }
  const unpickedCount = lobby.slots.filter((slot) => slot.heroId === null).length;
  if (unpickedCount > 0) {
    return `Waiting for ${unpickedCount} ${unpickedCount === 1 ? "player" : "players"} to pick a hero...`;
  }
  return "All Mage Knights ready — starting game...";
}

function copyTextFallback(text: string): boolean {
  try {
    const textarea = document.createElement("textarea");
    textarea.value = text;
    textarea.style.position = "fixed";
    textarea.style.opacity = "0";
    document.body.appendChild(textarea);
    textarea.focus();
    textarea.select();
    const ok = document.execCommand("copy");
    document.body.removeChild(textarea);
    return ok;
  } catch {
    return false;
  }
}

export function LobbyScreen({
  lobby,
  myPlayerId,
  connectionStatus,
  errorMessage,
  onSelectHero,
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
    let success = false;
    if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
      try {
        await navigator.clipboard.writeText(shareUrl);
        success = true;
      } catch {
        success = copyTextFallback(shareUrl);
      }
    } else {
      success = copyTextFallback(shareUrl);
    }

    if (success) {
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
  const myHeroId = mySlotIndex >= 0 ? lobby.slots[mySlotIndex]?.heroId ?? null : null;
  const readyCount = lobby.slots.filter((slot) => slot.ready).length;
  const waitingMessage = getWaitingMessage(lobby);
  const scenarioTitle = getScenarioDisplayTitle(lobby.scenarioId);
  const isConnected = connectionStatus === "connected";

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
          <span>Online Lobby</span>
        </div>

        <div className="setup-lobby__room-pill" aria-label={`Room code ${lobby.gameId}`}>
          <span className="setup-lobby__room-label">Room</span>
          <strong className="setup-lobby__room-code">{lobby.gameId}</strong>
        </div>

        <div className="setup-spine__context">
          <span className="setup-spine__context-value">{scenarioTitle}</span>
          <span
            className={`setup-lobby__conn ${isConnected ? "is-connected" : ""}`}
            aria-live="polite"
          >
            {connectionLabel(connectionStatus)}
          </span>
          <button
            type="button"
            className="setup-button setup-button--ghost setup-button--compact"
            onClick={onLeave}
          >
            Leave
          </button>
        </div>
      </header>

      <main className="setup-beat setup-beat--enter setup-lobby">
        <section className="setup-lobby__header">
          <div className="setup-lobby__status-block">
            <p className="setup-eyebrow">
              {readyCount} of {lobby.playerCount} knights ready
            </p>
            <h1 className="setup-lobby__title">{waitingMessage}</h1>
            <p className="setup-lobby__subtitle">
              The scenario begins automatically as soon as every seat is filled with a hero.
            </p>
          </div>

          <div className="setup-lobby__invite" aria-label="Invite friends">
            <span className="setup-lobby__invite-label">Shareable Invite Link</span>
            <div className="setup-lobby__invite-row">
              <input
                type="text"
                className="setup-lobby__invite-input"
                value={shareUrl}
                readOnly
                aria-label="Shareable game link"
                onFocus={(event) => event.currentTarget.select()}
              />
              <button
                type="button"
                className="setup-button setup-button--primary"
                onClick={handleCopyLink}
              >
                <span aria-live="polite">{copied ? "Copied!" : "Copy Link"}</span>
              </button>
            </div>
          </div>
        </section>

        {errorMessage && (
          <div className="setup-alert" role="alert">
            {errorMessage}
          </div>
        )}

        <section className="setup-seats setup-lobby__seats" aria-label="Lobby player slots">
          {lobby.slots.map((slot, index) => {
            const isMine = slot.playerId !== null && slot.playerId === myPlayerId;
            const heroName = slot.heroId ? getHeroDisplayName(slot.heroId) : null;
            return (
              <div
                key={`lobby-slot-${index}`}
                className={`setup-seat ${slot.heroId ? "is-filled" : ""} ${
                  isMine ? "is-active" : ""
                }`}
              >
                <span className="setup-seat__no">
                  Player {index + 1}
                  {isMine ? " · You" : ""}
                </span>
                <span className="setup-seat__art">
                  {slot.heroId ? (
                    <img
                      className="setup-seat__token"
                      src={getHeroTokenUrl(slot.heroId)}
                      alt={heroName ?? slot.heroId}
                    />
                  ) : (
                    <span className="setup-seat__empty" aria-hidden="true">
                      <LobbyVacantGlyph />
                    </span>
                  )}
                </span>
                <span className={`setup-seat__name ${slot.heroId ? "" : "is-vacant"}`}>
                  {heroName ?? (slot.playerId ? "Choosing..." : "Open seat")}
                </span>
                <span className="setup-seat__role">{slotStatusText(slot, isMine)}</span>
              </div>
            );
          })}
        </section>

        <section className="setup-lobby__picker" aria-label="Your hero selection">
          <div className="setup-muster__bar">
            <span className="setup-muster__status">
              {myHeroId ? (
                <>
                  <b>You are {getHeroDisplayName(myHeroId)}.</b> Select another open hero below to
                  switch while waiting.
                </>
              ) : (
                <>
                  <b>Choose your hero.</b> Select any unclaimed hero below to ready up.
                </>
              )}
            </span>
            <span className="setup-lobby__ready-count">
              {readyCount} / {lobby.playerCount} ready
            </span>
          </div>

          <div className="setup-strip" role="listbox" aria-label="Available heroes">
            {getAvailableHeroes([]).map((heroId) => {
              const meta = metaFor(heroId);
              const takenSlotIdx = lobby.slots.findIndex((slot) => slot.heroId === heroId);
              const takenByOther = takenSlotIdx >= 0 && takenSlotIdx !== mySlotIndex;
              const isMine = takenSlotIdx >= 0 && takenSlotIdx === mySlotIndex;
              return (
                <button
                  key={heroId}
                  type="button"
                  disabled={takenByOther || !isConnected}
                  className={`setup-strip__hero ${isMine ? "is-spot" : ""} ${
                    takenByOther ? "is-disabled" : ""
                  }`}
                  onClick={() => onSelectHero(heroId)}
                  aria-selected={isMine}
                >
                  <span className="setup-strip__fig">
                    <img src={getHeroTokenUrl(heroId)} alt="" />
                    <span className="setup-strip__name">{meta.name}</span>
                  </span>
                  {takenByOther && (
                    <span className="setup-strip__badge">P{takenSlotIdx + 1}</span>
                  )}
                  {isMine && <span className="setup-strip__badge">You</span>}
                </button>
              );
            })}
          </div>
        </section>
      </main>
    </div>
  );
}

function LobbyVacantGlyph() {
  return (
    <svg viewBox="0 0 24 24" fill="none">
      <circle cx="12" cy="8.5" r="3.6" stroke="currentColor" strokeWidth="1.6" />
      <path
        d="M5 20c0-3.9 3.1-6.4 7-6.4s7 2.5 7 6.4"
        stroke="currentColor"
        strokeWidth="1.6"
        strokeLinecap="round"
      />
    </svg>
  );
}
