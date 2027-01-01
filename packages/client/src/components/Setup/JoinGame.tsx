/**
 * Join Game flow — supports opening a direct `/game/<id>` invite link or
 * manually entering a room code / URL, viewing taken heroes, and claiming an
 * open seat.
 */

import { useCallback, useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import type { HeroId } from "@mage-knight/shared";
import {
  EXPANSION_LOST_LEGION,
  RAMPAGE_VARIANT_DISPLAY_NAMES,
  RAMPAGE_VARIANT_NONE,
  VARIANT_LABEL_ACTION_UPGRADES,
  VARIANT_LABEL_AMBUSH_FULL,
  VARIANT_LABEL_DRAFT_AT_START,
  VARIANT_LABEL_AUCTION_HEROES,
  VARIANT_LABEL_GHOSTLY_ATTACKS,
  VARIANT_LABEL_ENVY_AND_PITY,
  VARIANT_LABEL_MAGICAL_SEALS,
  formatEnvyAndPityLabel,
  formatMagicalSealsLabel,
  VARIANT_INTERACTIVE_COMBAT_LABEL,
  VARIANT_PURSUIT_LABEL,
  formatDayNightSequenceSummary,
  formatFriendlyVariantLabels,
  getAvailableHeroes,
  getNonStandardDayNightSequence,
  getScenarioExpansions,
} from "@mage-knight/shared";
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
import { getScenarioDisplayTitle } from "./heroMeta";
import { onlineSeatNote, onlineSeatRows, seatName, useShownHero } from "./seats";

const LOBBY_POLL_INTERVAL_MS = 3000;
const LOBBY_POLL_TIMEOUT_MS = 10_000;

interface JoinGameProps {
  readonly serverUrl: string;
  readonly initialGameId?: string;
  readonly initialError?: string | null;
  /** Optional preloaded lobby (useful for deterministic tests). */
  readonly initialLobby?: LobbyState | null;
  readonly onJoined: (session: OnlineSessionParams) => void;
  readonly onBackToMenu: () => void;
  /** Render inside a persistent MenuScene owned by App so Menu ↔ Join keeps the citadel vista anchored. */
  readonly embedded?: boolean;
  readonly onMenuTitleChange?: (title: string) => void;
  readonly onSceneFullScreenChange?: (isFullScreen: boolean) => void;
}

export function JoinGame({
  serverUrl,
  initialGameId,
  initialError = null,
  initialLobby = null,
  onJoined,
  onBackToMenu,
  embedded = false,
  onMenuTitleChange,
  onSceneFullScreenChange,
}: JoinGameProps) {
  const initialParsedCode = initialGameId ? parseGameCodeInput(initialGameId) : null;
  const [codeInput, setCodeInput] = useState(initialGameId ?? "");
  const [lobby, setLobby] = useState<LobbyState | null>(initialLobby);
  const [selectedHero, setSelectedHero] = useState<HeroId | null>(null);
  const [isLookingUp, setIsLookingUp] = useState(Boolean(initialParsedCode && !initialLobby));
  const [isJoining, setIsJoining] = useState(false);
  const [error, setError] = useState<string | null>(
    initialError ?? (initialGameId && !initialParsedCode ? "Invalid room code in link." : null)
  );
  const selectedHeroRef = useRef<HeroId | null>(selectedHero);
  const mountedRef = useRef(true);

  const effectiveLobbyExpansions = useMemo(
    () => getScenarioExpansions(lobby?.scenarioId, lobby?.enabledExpansions),
    [lobby?.scenarioId, lobby?.enabledExpansions]
  );
  const availableHeroes = useMemo(
    () => getAvailableHeroes(effectiveLobbyExpansions),
    [effectiveLobbyExpansions]
  );
  const isLostLegionEnabled = effectiveLobbyExpansions.includes(EXPANSION_LOST_LEGION);
  const mySeatIndex = lobby?.slots.findIndex((slot) => slot.playerId === null) ?? -1;
  /** The room as it will look once this player has joined with the hero they picked. */
  const slots = useMemo(
    () =>
      lobby?.slots.map((slot, index) =>
        index === mySeatIndex ? { ...slot, heroId: selectedHero } : slot
      ) ?? [],
    [lobby, mySeatIndex, selectedHero]
  );
  const seats = useMemo(() => slots.map((slot) => slot.heroId), [slots]);
  const { shownHeroId, setPointedHeroId, setFocusedHeroId } = useShownHero({
    heroes: availableHeroes,
    seats,
    mySeatIndex,
  });

  useEffect(() => {
    selectedHeroRef.current = selectedHero;
  }, [selectedHero]);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  /** Takes in a newer view of the room, and gives up a hero someone else now has. */
  const updateLobby = useCallback((updated: LobbyState) => {
    setLobby(updated);
    const currentHero = selectedHeroRef.current;
    if (currentHero && updated.slots.some((slot) => slot.heroId === currentHero)) {
      setSelectedHero(null);
      setError(formatOnlineError(ERR_HERO_ALREADY_TAKEN));
    }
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
    // One request at a time, so that answers cannot arrive out of order.
    let isWaiting = false;
    const interval = setInterval(async () => {
      if (isWaiting) return;
      isWaiting = true;
      try {
        const updated = await fetchOnlineRoomLobby(
          serverUrl,
          activeLobbyId,
          fetch,
          AbortSignal.timeout(LOBBY_POLL_TIMEOUT_MS)
        );
        if (!cancelled) updateLobby(updated);
      } catch {
        // Ignore transient poll errors while waiting to join.
      } finally {
        isWaiting = false;
      }
    }, LOBBY_POLL_INTERVAL_MS);

    return () => {
      cancelled = true;
      clearInterval(interval);
    };
  }, [activeLobbyId, activeLobbyStatus, isJoining, serverUrl, updateLobby]);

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
    setPointedHeroId(null);
    setFocusedHeroId(null);
    setError(null);
  }, [setFocusedHeroId, setPointedHeroId]);

  const handleJoinSubmit = useCallback(async () => {
    if (!lobby || (!lobby.auctionHeroes && !selectedHero) || isJoining) return;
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
        initialHeroSelection: lobby.auctionHeroes ? undefined : (selectedHero ?? undefined),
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
        updateLobby(refreshed);
      } catch {
        // Keep current error message if refresh also fails.
      }
    } finally {
      if (mountedRef.current) {
        setIsJoining(false);
      }
    }
  }, [isJoining, lobby, onJoined, selectedHero, serverUrl, updateLobby]);

  const isStartedLobby = lobby?.status === LOBBY_STATUS_STARTED;
  const isLobbyHeroStage = Boolean(lobby && !isStartedLobby && mySeatIndex >= 0);
  const sceneTitle = !lobby ? "Join Game" : isStartedLobby ? "Game Started" : "Room Full";

  useEffect(() => {
    if (!embedded) return;
    onSceneFullScreenChange?.(isLobbyHeroStage);
    if (!isLobbyHeroStage) {
      onMenuTitleChange?.(sceneTitle);
    }
  }, [embedded, isLobbyHeroStage, onMenuTitleChange, onSceneFullScreenChange, sceneTitle]);

  useEffect(() => {
    if (!embedded) return;
    return () => {
      onSceneFullScreenChange?.(false);
    };
  }, [embedded, onSceneFullScreenChange]);

  // Stage 1: Room code / invite link entry (or loading direct link)
  if (!lobby) {
    const entryForm = (
      <form className="setup-join setup-join--swap" key="join-entry" onSubmit={handleCodeSubmit}>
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
    );
    return embedded ? entryForm : <MenuScene title="Join Game">{entryForm}</MenuScene>;
  }

  const isStarted = isStartedLobby;

  if (isStarted || mySeatIndex < 0) {
    const statusView = (
      <div className="setup-join setup-join--swap" key={`join-status:${lobby.gameId}`}>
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
    );
    return embedded ? (
      statusView
    ) : (
      <MenuScene title={isStarted ? "Game Started" : "Room Full"}>{statusView}</MenuScene>
    );
  }

  // Stage 2: Pick an available hero from the room's remaining options
  const nonStandardDayNight = getNonStandardDayNightSequence(lobby.dayNightSequence);
  const dayNightSummary = nonStandardDayNight
    ? formatDayNightSequenceSummary(nonStandardDayNight)
    : null;
  const friendlyLabels = formatFriendlyVariantLabels(lobby.friendlyVariants);

  return (
    <div className="setup-screen setup-join-lobby">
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
          {lobby.cityLevel !== undefined && (
            <span className="setup-spine__context-value">
              City Level {lobby.cityLevel}
            </span>
          )}
          {lobby.startingLevel !== undefined && (
            <span className="setup-spine__context-value">
              Higher-Level Start (L{lobby.startingLevel}
              {lobby.higherLevelInfluencePerLevel !== undefined
                ? `, ${lobby.higherLevelInfluencePerLevel} Inf/lvl`
                : ""}
              )
            </span>
          )}
          {lobby.variants?.magicalSeals && (
            <span className="setup-spine__context-value">
              {VARIANT_LABEL_MAGICAL_SEALS} ({formatMagicalSealsLabel(lobby.variants.magicalSeals)})
            </span>
          )}
          {lobby.variants?.ghostlyAttacks && (
            <span className="setup-spine__context-value">
              {VARIANT_LABEL_GHOSTLY_ATTACKS}
            </span>
          )}
          {lobby.auctionHeroes && (
            <span className="setup-spine__context-value">
              {VARIANT_LABEL_AUCTION_HEROES}
            </span>
          )}
          {lobby.variants?.envyAndPity && (
            <span className="setup-spine__context-value">
              {VARIANT_LABEL_ENVY_AND_PITY} ({formatEnvyAndPityLabel(lobby.variants.envyAndPity)})
            </span>
          )}
          {lobby.megapolis && (
            <span className="setup-spine__context-value">
              {lobby.megapolis.count === 2 ? "Two Megapolises" : "Megapolis"} (L
              {lobby.megapolis.level}
              {lobby.megapolis.count === 2 && lobby.megapolis.secondLevel !== undefined
                ? ` / L${lobby.megapolis.secondLevel}`
                : ""}
              )
            </span>
          )}
          {lobby.ambushVariant && (
            <span className="setup-spine__context-value">
              {VARIANT_LABEL_AMBUSH_FULL}
            </span>
          )}
          {lobby.pursuitVariant && (
            <span className="setup-spine__context-value">
              {VARIANT_PURSUIT_LABEL}
            </span>
          )}
          {lobby.actionUpgrades && (
            <span className="setup-spine__context-value">
              {VARIANT_LABEL_ACTION_UPGRADES}
            </span>
          )}
          {lobby.interactiveCombatEnabled && (
            <span className="setup-spine__context-value">
              {VARIANT_INTERACTIVE_COMBAT_LABEL}
            </span>
          )}
          {friendlyLabels.map((label) => (
            <span key={label} className="setup-spine__context-value">
              {label}
            </span>
          ))}
          {lobby.rampageVariant && lobby.rampageVariant !== RAMPAGE_VARIANT_NONE && (
            <span className="setup-spine__context-value">
              {RAMPAGE_VARIANT_DISPLAY_NAMES[lobby.rampageVariant]}
            </span>
          )}
          {lobby.draftAtStart && (
            <span className="setup-spine__context-value">
              {VARIANT_LABEL_DRAFT_AT_START}
            </span>
          )}
          {dayNightSummary && (
            <span className="setup-spine__context-value" title={`Cycle: ${dayNightSummary}`}>
              Cycle: {dayNightSummary}
            </span>
          )}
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
        <SeatList seats={onlineSeatRows(slots, mySeatIndex)} />

        {lobby.auctionHeroes ? (
          <section className="setup-feature">
            <h1 className="setup-feature__title">{VARIANT_LABEL_AUCTION_HEROES}</h1>
            <p className="setup-feature__premise">
              Claim an open seat now. Heroes will be picked and auctioned for Fame once every seat is filled.
            </p>
          </section>
        ) : (
          <>
            <HeroIntro
              heroId={shownHeroId}
              isSeated={selectedHero === shownHeroId}
              isTaken={seats.some((hero, index) => hero === shownHeroId && index !== mySeatIndex)}
              showSelectionState
              onChooseHero={(heroId) => {
                setError(null);
                setSelectedHero(heroId);
              }}
              disabled={isJoining}
              isLostLegionEnabled={isLostLegionEnabled}
            />

            <HeroChoices
              heroes={availableHeroes}
              seats={seats}
              mySeatIndex={mySeatIndex}
              seatNote={(seat) => onlineSeatNote(seat, mySeatIndex)}
              shownHeroId={shownHeroId}
              disabled={isJoining}
              onPick={(heroId) => {
                setError(null);
                setSelectedHero(heroId);
              }}
              onPointAt={setPointedHeroId}
              onFocusHero={setFocusedHeroId}
            />
          </>
        )}

        <div className="setup-party__next">
          {(lobby.variants?.magicalSeals || lobby.variants?.ghostlyAttacks || lobby.variants?.envyAndPity) && (
            <dl className="setup-feature__facts">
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
            </dl>
          )}
          {error && (
            <div className="setup-alert" role="alert">
              {error}
            </div>
          )}
          <p className="setup-party__status" role="status">
            {lobby.auctionHeroes
              ? `You'll join as ${seatName(mySeatIndex)}. Heroes are auctioned once all seats fill.`
              : selectedHero
                ? `You'll join as ${seatName(mySeatIndex)}.`
                : "Pick a hero nobody has taken."}
          </p>
          <div className="setup-join__actions">
            <button
              type="button"
              className="setup-button setup-button--primary"
              disabled={(!lobby.auctionHeroes && !selectedHero) || isJoining}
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
