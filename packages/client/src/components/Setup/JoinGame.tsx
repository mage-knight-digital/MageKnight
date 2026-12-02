/**
 * Join Game flow — supports opening a direct `/game/<id>` invite link or
 * manually entering a room code / URL, viewing taken heroes, and claiming an
 * open seat.
 */

import { useCallback, useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import type { HeroId } from "@mage-knight/shared";
import { getAvailableHeroes } from "@mage-knight/shared";
import { assetUrl, getHeroTokenUrl } from "../../assets/assetPaths";
import type { LobbyState, OnlineSessionParams } from "../../rust";
import {
  ERR_HERO_ALREADY_TAKEN,
  LOBBY_STATUS_STARTED,
  OnlineRoomApiError,
  fetchOnlineRoomLobby,
  formatOnlineError,
  joinOnlineRoom,
  parseGameCodeInput,
  saveOnlineSession,
} from "../../rust";
import {
  MANA_COLOR,
  MANA_LABEL,
  getHeroDisplayName,
  getScenarioDisplayTitle,
  metaFor,
} from "./heroMeta";

const LOBBY_POLL_INTERVAL_MS = 3000;

interface JoinGameProps {
  readonly serverUrl: string;
  readonly initialGameId?: string;
  readonly initialError?: string | null;
  /** Optional preloaded lobby (useful for deterministic tests). */
  readonly initialLobby?: LobbyState | null;
  readonly onJoined: (session: OnlineSessionParams) => void;
  readonly onBackToMenu: () => void;
}

export function JoinGame({
  serverUrl,
  initialGameId,
  initialError = null,
  initialLobby = null,
  onJoined,
  onBackToMenu,
}: JoinGameProps) {
  const initialParsedCode = initialGameId ? parseGameCodeInput(initialGameId) : null;
  const [codeInput, setCodeInput] = useState(initialGameId ?? "");
  const [lobby, setLobby] = useState<LobbyState | null>(initialLobby);
  const [selectedHero, setSelectedHero] = useState<HeroId | null>(null);
  const [previewHeroId, setPreviewHeroId] = useState<HeroId | null>(null);
  const [isLookingUp, setIsLookingUp] = useState(Boolean(initialParsedCode && !initialLobby));
  const [isJoining, setIsJoining] = useState(false);
  const [error, setError] = useState<string | null>(
    initialError ?? (initialGameId && !initialParsedCode ? "Invalid room code in link." : null)
  );
  const selectedHeroRef = useRef<HeroId | null>(selectedHero);
  const mountedRef = useRef(true);

  useEffect(() => {
    selectedHeroRef.current = selectedHero;
  }, [selectedHero]);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const lookupRoom = useCallback(
    async (rawCode: string) => {
      const parsedCode = parseGameCodeInput(rawCode);
      if (!parsedCode) {
        setError("Enter a valid room code or invite link (e.g. ABC123).");
        return;
      }

      setIsLookingUp(true);
      setError(null);
      try {
        const fetched = await fetchOnlineRoomLobby(serverUrl, parsedCode);
        setLobby(fetched);
        setSelectedHero(null);
        setPreviewHeroId(null);
      } catch (err) {
        if (err instanceof OnlineRoomApiError) {
          setError(err.message);
        } else {
          setError(formatOnlineError(undefined));
        }
      } finally {
        setIsLookingUp(false);
      }
    },
    [serverUrl]
  );

  // When opened via `/game/<id>` link, fetch lobby immediately.
  useEffect(() => {
    if (!initialGameId || initialLobby) return;
    const parsedCode = parseGameCodeInput(initialGameId);
    if (!parsedCode) return;

    let cancelled = false;
    void fetchOnlineRoomLobby(serverUrl, parsedCode)
      .then((fetched) => {
        if (cancelled) return;
        setLobby(fetched);
        setSelectedHero(null);
        setPreviewHeroId(null);
      })
      .catch((err) => {
        if (cancelled) return;
        if (err instanceof OnlineRoomApiError) {
          setError(err.message);
        } else {
          setError(formatOnlineError(undefined));
        }
      })
      .finally(() => {
        if (!cancelled) {
          setIsLookingUp(false);
        }
      });

    return () => {
      cancelled = true;
    };
  }, [initialGameId, initialLobby, serverUrl]);

  // Poll lobby state while picking a hero so taken heroes update live.
  const activeLobbyId = lobby?.gameId ?? null;
  const activeLobbyStatus = lobby?.status ?? null;
  useEffect(() => {
    if (!activeLobbyId || activeLobbyStatus === LOBBY_STATUS_STARTED || isJoining) {
      return;
    }

    let cancelled = false;
    const interval = setInterval(async () => {
      try {
        const updated = await fetchOnlineRoomLobby(serverUrl, activeLobbyId);
        if (cancelled) return;
        setLobby(updated);
        const currentHero = selectedHeroRef.current;
        if (currentHero && updated.slots.some((slot) => slot.heroId === currentHero)) {
          setSelectedHero(null);
          setError(formatOnlineError(ERR_HERO_ALREADY_TAKEN));
        }
      } catch {
        // Ignore transient poll errors while waiting to join.
      }
    }, LOBBY_POLL_INTERVAL_MS);

    return () => {
      cancelled = true;
      clearInterval(interval);
    };
  }, [activeLobbyId, activeLobbyStatus, isJoining, serverUrl]);

  const handleCodeSubmit = useCallback(
    (event: FormEvent) => {
      event.preventDefault();
      void lookupRoom(codeInput);
    },
    [codeInput, lookupRoom]
  );

  const handleResetToCodeEntry = useCallback(() => {
    setLobby(null);
    setSelectedHero(null);
    setPreviewHeroId(null);
    setError(null);
  }, []);

  const handleJoinSubmit = useCallback(async () => {
    if (!lobby || !selectedHero || isJoining) return;
    setIsJoining(true);
    setError(null);
    try {
      const resp = await joinOnlineRoom(serverUrl, lobby.gameId);
      if (!mountedRef.current) return;
      saveOnlineSession({
        gameId: resp.gameId,
        playerId: resp.playerId,
        sessionToken: resp.sessionToken,
      });
      onJoined({
        gameId: resp.gameId,
        playerId: resp.playerId,
        sessionToken: resp.sessionToken,
        initialLobby: resp.lobby,
        initialHeroSelection: selectedHero,
      });
    } catch (err) {
      if (!mountedRef.current) return;
      if (err instanceof OnlineRoomApiError) {
        setError(err.message);
      } else {
        setError(formatOnlineError(undefined));
      }
      // Refresh lobby snapshot so caller sees updated taken heroes / status.
      try {
        const refreshed = await fetchOnlineRoomLobby(serverUrl, lobby.gameId);
        if (!mountedRef.current) return;
        setLobby(refreshed);
      } catch {
        // Keep current error message if refresh also fails.
      }
    } finally {
      if (mountedRef.current) {
        setIsJoining(false);
      }
    }
  }, [isJoining, lobby, onJoined, selectedHero, serverUrl]);

  const takenHeroMap = useMemo(() => {
    const map = new Map<string, number>();
    if (!lobby) return map;
    lobby.slots.forEach((slot, index) => {
      if (slot.heroId) {
        map.set(slot.heroId, index);
      }
    });
    return map;
  }, [lobby]);

  const firstOpenSeatIndex = useMemo(() => {
    if (!lobby) return -1;
    return lobby.slots.findIndex((slot) => slot.playerId === null);
  }, [lobby]);

  const availableHeroes = useMemo(() => getAvailableHeroes([]), []);

  const defaultSpotlightId = useMemo<HeroId>(() => {
    if (selectedHero && !takenHeroMap.has(selectedHero)) return selectedHero;
    const free = availableHeroes.find((heroId) => !takenHeroMap.has(heroId));
    return free ?? availableHeroes[0]!;
  }, [availableHeroes, selectedHero, takenHeroMap]);

  const spotlightId = previewHeroId ?? defaultSpotlightId;
  const spotlight = metaFor(spotlightId);
  const spotlightTakenSlot = takenHeroMap.get(spotlightId);
  const spotlightTaken = spotlightTakenSlot !== undefined;

  // Stage 1: Room code / invite link entry (or loading direct link)
  if (!lobby) {
    return (
      <div className="setup-screen">
        <div
          className="setup-scene-bg"
          style={{ backgroundImage: `url(${assetUrl("sites/keep.png")})` }}
          aria-hidden="true"
        />

        <header className="setup-spine">
          <div className="setup-spine__brand">
            <b>Mage Knight</b>
            <span>Join Game</span>
          </div>
          <div />
          <div className="setup-spine__context">
            <button
              type="button"
              className="setup-button setup-button--ghost setup-button--compact"
              onClick={onBackToMenu}
            >
              ← Main Menu
            </button>
          </div>
        </header>

        <main className="setup-beat setup-beat--enter setup-join-entry">
          <section className="setup-join-card">
            <p className="setup-eyebrow">Enter an existing war-council</p>
            <h1 className="setup-join-card__title">Join Online Game</h1>
            <p className="setup-join-card__desc">
              {isLookingUp
                ? "Looking up game room..."
                : "Paste a shared invite link or enter the 6-character room code from the game creator."}
            </p>

            {error && (
              <div className="setup-alert" role="alert">
                {error}
              </div>
            )}

            <form className="setup-join-card__form" onSubmit={handleCodeSubmit}>
              <label className="setup-join-card__label" htmlFor="join-room-code">
                Room Code or Invite Link
              </label>
              <input
                id="join-room-code"
                type="text"
                className="setup-join-card__input"
                placeholder="e.g. ABC123 or paste an invite link"
                value={codeInput}
                onChange={(event) => setCodeInput(event.target.value)}
                autoFocus
                disabled={isLookingUp}
              />
              <div className="setup-join-card__actions">
                <button
                  type="button"
                  className="setup-button setup-button--ghost"
                  onClick={onBackToMenu}
                >
                  Back
                </button>
                <button
                  type="submit"
                  className="setup-button setup-button--primary"
                  disabled={isLookingUp || !codeInput.trim()}
                >
                  {isLookingUp ? "Finding Room..." : "Find Game →"}
                </button>
              </div>
            </form>
          </section>
        </main>
      </div>
    );
  }

  const roomBlockedMessage =
    lobby.status === LOBBY_STATUS_STARTED
      ? "This game has already started and can no longer be joined."
      : firstOpenSeatIndex < 0
        ? "All player seats in this room are already filled."
        : null;

  if (roomBlockedMessage) {
    return (
      <div className="setup-screen">
        <div
          className="setup-scene-bg"
          style={{ backgroundImage: `url(${assetUrl("sites/keep.png")})` }}
          aria-hidden="true"
        />

        <header className="setup-spine">
          <div className="setup-spine__brand">
            <b>Mage Knight</b>
            <span>Join Game</span>
          </div>
          <div className="setup-lobby__room-pill">
            <span className="setup-lobby__room-label">Room</span>
            <strong className="setup-lobby__room-code">{lobby.gameId}</strong>
          </div>
          <div className="setup-spine__context">
            <button
              type="button"
              className="setup-button setup-button--ghost setup-button--compact"
              onClick={onBackToMenu}
            >
              ← Main Menu
            </button>
          </div>
        </header>

        <main className="setup-beat setup-beat--enter setup-join-entry">
          <section className="setup-join-card">
            <p className="setup-eyebrow">{getScenarioDisplayTitle(lobby.scenarioId)}</p>
            <h1 className="setup-join-card__title">Room Unavailable</h1>
            <p className="setup-join-card__desc">{roomBlockedMessage}</p>
            <div className="setup-join-card__actions">
              <button
                type="button"
                className="setup-button setup-button--ghost"
                onClick={handleResetToCodeEntry}
              >
                Try Another Code
              </button>
              <button
                type="button"
                className="setup-button setup-button--primary"
                onClick={onBackToMenu}
              >
                Main Menu
              </button>
            </div>
          </section>
        </main>
      </div>
    );
  }

  // Stage 2: Pick an available hero from the room's remaining options
  return (
    <div className="setup-screen">
      <header className="setup-spine">
        <div className="setup-spine__brand">
          <b>Mage Knight</b>
          <span>Join Game</span>
        </div>

        <div className="setup-lobby__room-pill" aria-label={`Room code ${lobby.gameId}`}>
          <span className="setup-lobby__room-label">Room</span>
          <strong className="setup-lobby__room-code">{lobby.gameId}</strong>
        </div>

        <div className="setup-spine__context">
          <span className="setup-spine__context-value">
            {getScenarioDisplayTitle(lobby.scenarioId)}
          </span>
          <button
            type="button"
            className="setup-button setup-button--ghost setup-button--compact"
            disabled={isJoining}
            onClick={onBackToMenu}
          >
            Main Menu
          </button>
        </div>
      </header>

      <div
        className="setup-beat setup-beat--enter setup-muster"
        onMouseLeave={() => setPreviewHeroId(null)}
      >
        {error && (
          <div className="setup-alert" role="alert">
            {error}
          </div>
        )}

        <div className="setup-seats" aria-label="Room seats">
          {lobby.slots.map((slot, index) => {
            const isTargetSeat = index === firstOpenSeatIndex;
            const seatHeroId = isTargetSeat ? selectedHero : slot.heroId;
            const heroName = seatHeroId ? getHeroDisplayName(seatHeroId) : null;
            return (
              <div
                key={`join-seat-${index}`}
                className={`setup-seat ${seatHeroId ? "is-filled" : ""} ${
                  isTargetSeat ? "is-active" : ""
                }`}
              >
                <span className="setup-seat__no">
                  Player {index + 1}
                  {isTargetSeat ? " · Your Seat" : ""}
                </span>
                <span className="setup-seat__art">
                  {seatHeroId ? (
                    <img
                      className="setup-seat__token"
                      src={getHeroTokenUrl(seatHeroId)}
                      alt={heroName ?? seatHeroId}
                    />
                  ) : (
                    <span className="setup-seat__empty" aria-hidden="true">
                      <JoinVacantGlyph />
                    </span>
                  )}
                </span>
                <span className={`setup-seat__name ${seatHeroId ? "" : "is-vacant"}`}>
                  {heroName ?? (slot.playerId ? "Choosing..." : isTargetSeat ? "Pick hero" : "Open seat")}
                </span>
                <span className="setup-seat__role">
                  {isTargetSeat
                    ? selectedHero
                      ? "Ready to join"
                      : "Select below"
                    : slot.playerId
                      ? slot.heroId
                        ? "Joined"
                        : "Joining..."
                      : "Open"}
                </span>
              </div>
            );
          })}
        </div>

        <div className="setup-roster">
          <div
            className="setup-roster__bg"
            key={`join-bg-${spotlightId}`}
            style={{ backgroundImage: `url(${getHeroTokenUrl(spotlightId)})` }}
            aria-hidden="true"
          />
          <div className="setup-roster__scrim" aria-hidden="true" />
          <div className="setup-roster__inner">
            <div className="setup-roster__figure">
              <img
                key={spotlightId}
                className="setup-roster__token"
                src={getHeroTokenUrl(spotlightId)}
                alt={spotlight.name}
              />
            </div>
            <div className="setup-roster__detail" key={`join-detail-${spotlightId}`}>
              <span className="setup-roster__mana">
                <i
                  style={{
                    color: MANA_COLOR[spotlight.mana],
                    background: MANA_COLOR[spotlight.mana],
                  }}
                />
                <span>{MANA_LABEL[spotlight.mana]}</span>
              </span>
              <h2 className="setup-roster__name">{spotlight.name}</h2>
              <p className="setup-roster__title">{spotlight.title}</p>
              <p className="setup-roster__lore">{spotlight.flavor}</p>
              <div className="setup-roster__cta">
                {spotlightTaken ? (
                  <span className="setup-roster__taken">
                    Taken — Player {spotlightTakenSlot + 1}
                  </span>
                ) : selectedHero === spotlightId ? (
                  <span className="setup-roster__taken setup-roster__taken--selected">
                    Selected for Player {firstOpenSeatIndex + 1}
                  </span>
                ) : (
                  <button
                    type="button"
                    className="setup-button setup-button--primary"
                    onClick={() => {
                      setError(null);
                      setSelectedHero(spotlightId);
                    }}
                  >
                    Choose {spotlight.name}
                  </button>
                )}
              </div>
            </div>
          </div>
        </div>

        <div className="setup-muster__bar">
          <span className="setup-muster__status">
            {selectedHero ? (
              <>
                <b>{getHeroDisplayName(selectedHero)} selected.</b> Join room {lobby.gameId} as
                Player {firstOpenSeatIndex + 1}.
              </>
            ) : (
              <>
                <b>Joining room {lobby.gameId}.</b> Pick an available hero from the roster below.
              </>
            )}
          </span>
          <div className="setup-muster__actions">
            <button
              type="button"
              className="setup-button setup-button--ghost"
              onClick={handleResetToCodeEntry}
              disabled={isJoining}
            >
              Change Room
            </button>
            <button
              type="button"
              className="setup-button setup-button--primary"
              disabled={!selectedHero || isJoining}
              onClick={handleJoinSubmit}
            >
              {isJoining
                ? "Joining Room..."
                : selectedHero
                  ? `Join as ${getHeroDisplayName(selectedHero)} →`
                  : "Pick a Hero to Join →"}
            </button>
          </div>
        </div>

        <div className="setup-strip" role="listbox" aria-label="Available heroes">
          {availableHeroes.map((heroId) => {
            const meta = metaFor(heroId);
            const takenSlot = takenHeroMap.get(heroId);
            const taken = takenSlot !== undefined;
            const isSelected = selectedHero === heroId;
            return (
              <button
                key={heroId}
                type="button"
                disabled={taken}
                className={`setup-strip__hero ${
                  isSelected || spotlightId === heroId ? "is-spot" : ""
                } ${taken ? "is-disabled" : ""}`}
                onClick={() => {
                  if (!taken) {
                    setPreviewHeroId(null);
                    setError(null);
                    setSelectedHero(heroId);
                  }
                }}
                onMouseEnter={() => setPreviewHeroId(heroId)}
                onFocus={() => setPreviewHeroId(heroId)}
                aria-selected={isSelected}
              >
                <span className="setup-strip__fig">
                  <img src={getHeroTokenUrl(heroId)} alt="" />
                  <span className="setup-strip__name">{meta.name}</span>
                </span>
                {taken && <span className="setup-strip__badge">P{takenSlot + 1}</span>}
                {isSelected && <span className="setup-strip__badge">You</span>}
              </button>
            );
          })}
        </div>
      </div>
    </div>
  );
}

function JoinVacantGlyph() {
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
