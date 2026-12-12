/**
 * Join Game flow — supports opening a direct `/game/<id>` invite link or
 * manually entering a room code / URL, viewing taken heroes, and claiming an
 * open seat.
 */

import { useCallback, useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import type { HeroId } from "@mage-knight/shared";
import { getAvailableHeroes } from "@mage-knight/shared";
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
import { HeroChoices, HeroIntro, SeatList } from "./HeroPicker";
import { MenuScene } from "./MenuScene";
import { getHeroDisplayName, getScenarioDisplayTitle } from "./heroMeta";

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

  const availableHeroes = useMemo(() => getAvailableHeroes([]), []);

  // Stage 1: Room code / invite link entry (or loading direct link)
  if (!lobby) {
    return (
      <MenuScene title="Join Game">
        <form className="setup-join" onSubmit={handleCodeSubmit}>
          {error && (
            <div className="setup-alert" role="alert">
              {error}
            </div>
          )}
          <div className="setup-field">
            <label htmlFor="join-room-code">Room code or invite link</label>
            <input
              id="join-room-code"
              type="text"
              placeholder="ABC123"
              autoComplete="off"
              value={codeInput}
              onChange={(event) => setCodeInput(event.target.value)}
              autoFocus
              disabled={isLookingUp}
            />
          </div>
          <div className="setup-join__actions">
            <button
              type="submit"
              className="setup-button setup-button--primary"
              disabled={isLookingUp || !codeInput.trim()}
            >
              {isLookingUp ? "Finding room" : "Find room"}
            </button>
            <button
              type="button"
              className="setup-button setup-button--ghost"
              onClick={onBackToMenu}
            >
              Main Menu
            </button>
          </div>
        </form>
      </MenuScene>
    );
  }

  const mySeatIndex = lobby.slots.findIndex((slot) => slot.playerId === null);
  const isStarted = lobby.status === LOBBY_STATUS_STARTED;

  if (isStarted || mySeatIndex < 0) {
    return (
      <MenuScene title={isStarted ? "Game Started" : "Room Full"}>
        <div className="setup-join">
          <p>
            {isStarted
              ? `Room ${lobby.gameId} is already playing, so it can't be joined.`
              : `Every seat in room ${lobby.gameId} is taken.`}
          </p>
          <div className="setup-join__actions">
            <button
              type="button"
              className="setup-button setup-button--primary"
              onClick={handleResetToCodeEntry}
            >
              Try another code
            </button>
            <button
              type="button"
              className="setup-button setup-button--ghost"
              onClick={onBackToMenu}
            >
              Main Menu
            </button>
          </div>
        </div>
      </MenuScene>
    );
  }

  // Stage 2: Pick an available hero from the room's remaining options
  const seats = lobby.slots.map((slot, index) =>
    index === mySeatIndex ? selectedHero : slot.heroId
  );
  const shownHeroId =
    previewHeroId ??
    selectedHero ??
    availableHeroes.find((heroId) => !seats.includes(heroId)) ??
    availableHeroes[0]!;

  return (
    <div className="setup-screen">
      <header className="setup-spine">
        <div className="setup-spine__brand">
          <b>Mage Knight</b>
          <span>Join Game</span>
        </div>
        <p className="setup-spine__room">
          Room <b>{lobby.gameId}</b>
        </p>
        <div className="setup-spine__context">
          <span className="setup-spine__context-value">
            {getScenarioDisplayTitle(lobby.scenarioId)}
          </span>
          <button
            type="button"
            className="setup-button setup-button--ghost"
            disabled={isJoining}
            onClick={onBackToMenu}
          >
            Main Menu
          </button>
        </div>
      </header>

      <main className="setup-beat setup-beat--enter setup-party setup-party--shared">
        <SeatList
          seats={lobby.slots.map((slot, index) => {
            const isMine = index === mySeatIndex;
            const heroId = seats[index];
            return {
              name: isMine ? `Player ${index + 1} (you)` : `Player ${index + 1}`,
              note: heroId
                ? getHeroDisplayName(heroId)
                : slot.playerId || isMine
                  ? "Choosing a hero"
                  : "Open seat",
              isActive: isMine,
            };
          })}
        />

        <HeroIntro heroId={shownHeroId} />

        <HeroChoices
          heroes={availableHeroes}
          seats={seats}
          mySeatIndex={mySeatIndex}
          seatNote={(seat) => (seat === mySeatIndex ? "You" : `Player ${seat + 1}`)}
          shownHeroId={shownHeroId}
          disabled={isJoining}
          onPick={(heroId) => {
            setError(null);
            setSelectedHero(heroId);
          }}
          onPreview={setPreviewHeroId}
        />

        <div className="setup-party__next">
          {error && (
            <div className="setup-alert" role="alert">
              {error}
            </div>
          )}
          <p className="setup-party__status" role="status">
            {selectedHero
              ? `You'll join as Player ${mySeatIndex + 1}.`
              : "Pick a hero nobody has taken."}
          </p>
          <div className="setup-join__actions">
            <button
              type="button"
              className="setup-button setup-button--primary"
              disabled={!selectedHero || isJoining}
              onClick={handleJoinSubmit}
            >
              {isJoining ? "Joining" : "Join game"}
            </button>
            <button
              type="button"
              className="setup-button setup-button--ghost"
              disabled={isJoining}
              onClick={handleResetToCodeEntry}
            >
              Change room
            </button>
          </div>
        </div>
      </main>
    </div>
  );
}
