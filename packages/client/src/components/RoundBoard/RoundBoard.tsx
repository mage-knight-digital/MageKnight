import { lazy, memo, Suspense, useEffect, useId, useMemo, useState, type Ref } from "react";
import {
  DAY_NIGHT_MODE_DARKNESS_IS_COMING,
  ENEMIES,
  HERO_NAMES,
  MANA_GOLD,
  TIME_OF_DAY_DAY,
  TIME_OF_DAY_NIGHT,
  formatDayNightSequenceSummary,
  formatEntityName,
  formatTimeOfDay,
  formatTimeOfDayGlyph,
  type EnemyDefinition,
} from "@mage-knight/shared";
import { getBoardImageUrl } from "../../assets/assetPaths";
import { UI_ART } from "../../assets/ui";
import { UI_REVEAL_TIMING } from "../../contexts/GameIntroContext";
import { useRegisterOverlay } from "../../contexts/OverlayContext";
import { useGame } from "../../hooks/useGame";
import { useHeldKeyboard } from "../../hooks/useHeldKeyboard";
import { REVEAL_HIDDEN, REVEAL_REVEALING, useIntroReveal } from "../../hooks/useIntroReveal";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { SESSION_MODE_REPLAY, SITE_TYPE_KEEP } from "../../rust/types";
import { didArriveViaUndo } from "../Combat/combatTransitions";
import { playSound } from "../../utils/audioManager";
import {
  DEV_WORLD_VFX_DAY_TO_NIGHT,
  DEV_WORLD_VFX_NIGHT_TO_DAY,
  DEV_WORLD_VFX_ROUND_HERALD,
  subscribeDevWorldVfxPreview,
} from "../../utils/devWorldVfxPreview";
import { RoundHerald, type RoundHeraldPayload } from "./RoundHerald";
import { getTacticMetadata } from "../Hand/tacticCatalog";
import { PlayerListPanel } from "../PlayerList";
import "./RoundBoard.css";

const loadHotkeyHelp = () =>
  import("./HotkeyHelp").then((m) => ({ default: m.HotkeyHelp }));
const LazyHotkeyHelp = lazy(loadHotkeyHelp);

const DUMMY_PLAYER_ANNOUNCER_ID = "__dummy__" as const;
const SITE_TYPE_CITY = "city" as const;
const DAY_NIGHT_SHIFT_DURATION_MS = 500;

interface ConcedeConfirmDialogProps {
  readonly onCancel: () => void;
  readonly onConfirm: () => void;
}

function ConcedeConfirmDialog({ onCancel, onConfirm }: ConcedeConfirmDialogProps) {
  const titleId = useId();
  const descId = useId();
  useRegisterOverlay(true);
  const heldKeyboard = useHeldKeyboard();

  useEffect(() => {
    const handleModalKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        onCancel();
        return;
      }
      if (e.key !== "Tab") {
        e.stopPropagation();
      }
    };
    const handleWindowKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        onCancel();
      }
    };
    const modal = heldKeyboard.ref.current;
    modal?.addEventListener("keydown", handleModalKeyDown);
    window.addEventListener("keydown", handleWindowKeyDown);
    return () => {
      modal?.removeEventListener("keydown", handleModalKeyDown);
      window.removeEventListener("keydown", handleWindowKeyDown);
    };
  }, [onCancel, heldKeyboard.ref]);

  return (
    <div className="concede-dialog__overlay wt-scrim-in" onClick={onCancel}>
      <div
        {...heldKeyboard}
        className="concede-dialog__modal wt-modal-in"
        data-testid="concede-confirm-dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        aria-describedby={descId}
        tabIndex={-1}
        onClick={(e) => e.stopPropagation()}
      >
        <h2 id={titleId} className="concede-dialog__title">
          Concede Match?
        </h2>
        <p id={descId} className="concede-dialog__body">
          This ends the game immediately and awards victory to your opponent.
        </p>
        <div className="concede-dialog__actions">
          <button
            type="button"
            className="concede-dialog__btn concede-dialog__btn--cancel"
            data-testid="concede-cancel-btn"
            onClick={onCancel}
          >
            Cancel
          </button>
          <button
            type="button"
            className="concede-dialog__btn concede-dialog__btn--confirm"
            data-testid="concede-confirm-btn"
            onClick={onConfirm}
          >
            Concede
          </button>
        </div>
      </div>
    </div>
  );
}

interface RoundPip {
  readonly roundNumber: number;
  readonly glyph: string;
  readonly label: string;
  readonly title: string;
  readonly modifierClass: "is-day" | "is-night" | "is-uncertain";
}

export interface RoundBoardProps {
  readonly debugToggleRef?: Ref<HTMLDivElement>;
}

/** The day and night board, in the corner of the table: what time it is and how long is left. */
export const RoundBoard = memo(function RoundBoard({ debugToggleRef }: RoundBoardProps = {}) {
  const { state, myPlayerId, concedeGame, events, lastEvents, sessionMode } = useGame();
  const myPlayer = useMyPlayer();
  const revealState = useIntroReveal(UI_REVEAL_TIMING.topBar);
  const [isHelpOpen, setIsHelpOpen] = useState(false);
  const [isConcedeOpen, setIsConcedeOpen] = useState(false);

  // Detect actual Day <-> Night transitions AND forward round increments (never on initial mount or Undo rollback).
  const currentTimeOfDay = state?.timeOfDay ?? null;
  const currentRound = state?.round ?? null;
  const [prevTimeOfDay, setPrevTimeOfDay] = useState<typeof currentTimeOfDay>(currentTimeOfDay);
  const [prevRound, setPrevRound] = useState<typeof currentRound>(currentRound);
  const [previewTimeOfDay, setPreviewTimeOfDay] = useState<typeof currentTimeOfDay>(null);
  const [dayNightShiftKey, setDayNightShiftKey] = useState(0);
  const [roundAdvanceKey, setRoundAdvanceKey] = useState(0);
  const [isShiftingTimeOfDay, setIsShiftingTimeOfDay] = useState(false);
  const [heraldState, setHeraldState] = useState<{
    readonly key: number;
    readonly payload: RoundHeraldPayload;
  } | null>(null);

  const isBackwardRound = prevRound !== null && currentRound !== null && currentRound < prevRound;
  const suppressTransition =
    didArriveViaUndo(lastEvents ?? events) ||
    sessionMode === SESSION_MODE_REPLAY ||
    isBackwardRound;
  const skyChanged =
    !suppressTransition &&
    prevTimeOfDay !== null &&
    currentTimeOfDay !== null &&
    currentTimeOfDay !== prevTimeOfDay;
  const roundIncremented =
    !suppressTransition &&
    prevRound !== null &&
    currentRound !== null &&
    currentRound > prevRound;

  if (currentTimeOfDay !== prevTimeOfDay || currentRound !== prevRound) {
    setPrevTimeOfDay(currentTimeOfDay);
    setPrevRound(currentRound);
    if (skyChanged) {
      setPreviewTimeOfDay(null);
      setDayNightShiftKey((k) => k + 1);
      setIsShiftingTimeOfDay(true);
      setHeraldState((prev) => ({
        key: (prev?.key ?? 0) + 1,
        payload: {
          round: currentRound ?? 1,
          timeOfDay: currentTimeOfDay!,
          skyChanged: true,
        },
      }));
    } else if (roundIncremented && currentTimeOfDay !== null) {
      setRoundAdvanceKey((k) => k + 1);
      setHeraldState((prev) => ({
        key: (prev?.key ?? 0) + 1,
        payload: {
          round: currentRound!,
          timeOfDay: currentTimeOfDay,
          skyChanged: false,
        },
      }));
    }
  }

  const effectiveTimeOfDay = previewTimeOfDay ?? currentTimeOfDay;

  useEffect(() => {
    return subscribeDevWorldVfxPreview((kind) => {
      if (kind === DEV_WORLD_VFX_ROUND_HERALD) {
        const nextTime = currentTimeOfDay ?? TIME_OF_DAY_DAY;
        setRoundAdvanceKey((k) => k + 1);
        setHeraldState((prev) => ({
          key: (prev?.key ?? 0) + 1,
          payload: {
            round: (currentRound ?? 1) + 1,
            timeOfDay: nextTime,
            skyChanged: false,
          },
        }));
        return;
      }
      if (kind !== DEV_WORLD_VFX_DAY_TO_NIGHT && kind !== DEV_WORLD_VFX_NIGHT_TO_DAY) return;
      const nextTime = kind === DEV_WORLD_VFX_DAY_TO_NIGHT ? TIME_OF_DAY_NIGHT : TIME_OF_DAY_DAY;
      setPreviewTimeOfDay(nextTime);
      setDayNightShiftKey((k) => k + 1);
      setIsShiftingTimeOfDay(true);
      setHeraldState((prev) => ({
        key: (prev?.key ?? 0) + 1,
        payload: {
          round: currentRound ?? 1,
          timeOfDay: nextTime,
          skyChanged: true,
        },
      }));
    });
  }, [currentRound, currentTimeOfDay]);

  useEffect(() => {
    if (roundAdvanceKey === 0) return;
    playSound("roundAdvance");
  }, [roundAdvanceKey]);

  useEffect(() => {
    if (dayNightShiftKey === 0) return;
    playSound("dayNightShift", { isNight: effectiveTimeOfDay === TIME_OF_DAY_NIGHT });
    const timer = setTimeout(() => setIsShiftingTimeOfDay(false), DAY_NIGHT_SHIFT_DURATION_MS);
    return () => clearTimeout(timer);
  }, [dayNightShiftKey, effectiveTimeOfDay]);

  const canOfferConcede =
    state !== null &&
    state.concedeAllowed === true &&
    !state.gameEnded &&
    Boolean(concedeGame);

  if (!canOfferConcede && isConcedeOpen) {
    setIsConcedeOpen(false);
  }

  const mapHexes = state?.map.hexes;
  const myPlayerIdValue = myPlayer?.id;
  const { revealedCities, conqueredCities, ownedKeeps } = useMemo(() => {
    if (!mapHexes) {
      return { revealedCities: 0, conqueredCities: 0, ownedKeeps: 0 };
    }
    let cities = 0;
    let conquered = 0;
    let keeps = 0;
    const countedMegapolisAnchors = new Set<string>();
    for (const hex of Object.values(mapHexes)) {
      const site = hex.site;
      if (!site || site.isDestroyed) continue;
      if (site.siteType === SITE_TYPE_CITY) {
        // Avoid double-counting 2-hex Megapolis cities.
        if (site.partnerCoord) {
          const keyA = `${hex.coord.q},${hex.coord.r}`;
          const keyB = `${site.partnerCoord.q},${site.partnerCoord.r}`;
          const canonical = keyA < keyB ? keyA : keyB;
          if (countedMegapolisAnchors.has(canonical)) continue;
          countedMegapolisAnchors.add(canonical);
        }
        cities += 1;
        if (site.isConquered) conquered += 1;
      } else if (
        site.siteType === SITE_TYPE_KEEP &&
        site.isConquered &&
        myPlayerIdValue &&
        site.owner === myPlayerIdValue
      ) {
        keeps += 1;
      }
    }
    return { revealedCities: cities, conqueredCities: conquered, ownedKeeps: keeps };
  }, [mapHexes, myPlayerIdValue]);

  if (!state || revealState === REVEAL_HIDDEN) return null;

  const handleConfirmConcede = () => {
    setIsConcedeOpen(false);
    if (state.concedeAllowed === true && !state.gameEnded && concedeGame) {
      concedeGame();
    }
  };

  const isDarknessIsComing = state.dayNightSequence?.mode === DAY_NIGHT_MODE_DARKNESS_IS_COMING;
  const isEternalNight = isDarknessIsComing && Boolean(state.darknessFallen);
  const roundSequence = state.roundSchedule ?? [];
  const sequenceSummary = formatDayNightSequenceSummary(state.dayNightSequence);

  const pips: readonly RoundPip[] = isEternalNight
    ? []
    : isDarknessIsComing && state.totalRounds > 0
      ? Array.from({ length: state.totalRounds }, (_, index) => {
          const roundNumber = index + 1;
          const isKnownDay = roundNumber <= state.round;
          const label = isKnownDay
            ? `Round ${roundNumber}: ${formatTimeOfDay(TIME_OF_DAY_DAY)}`
            : `Round ${roundNumber}: Undetermined`;
          return {
            roundNumber,
            glyph: isKnownDay ? formatTimeOfDayGlyph(TIME_OF_DAY_DAY) : "?",
            label,
            title: isKnownDay
              ? label
              : "Undetermined — rolls 2 mana dice at end of each Day round",
            modifierClass: isKnownDay ? "is-day" : "is-uncertain",
          };
        })
      : roundSequence.map((roundTime, index) => {
          const roundNumber = index + 1;
          const label = `Round ${roundNumber}: ${formatTimeOfDay(roundTime)}`;
          return {
            roundNumber,
            glyph: formatTimeOfDayGlyph(roundTime),
            label,
            title: label,
            modifierClass: roundTime === TIME_OF_DAY_NIGHT ? "is-night" : "is-day",
          };
        });

  const magicalSeals = state.magicalSeals ?? [];
  const lowestSeal = magicalSeals[0];
  const isNight = effectiveTimeOfDay === TIME_OF_DAY_NIGHT;
  const ghostlyAttacks = state.ghostlyAttacks;
  const enemyLookup = ENEMIES as Partial<Record<string, EnemyDefinition>>;
  const formatGhostlyHero = (playerId: string): string => {
    const player = state.players.find((entry) => entry.id === playerId);
    return player ? HERO_NAMES[player.hero] ?? player.hero : playerId;
  };
  const formatGhostlyEnemies = (enemyIds: readonly string[]): string =>
    enemyIds.map((enemyId) => enemyLookup[enemyId]?.name ?? formatEntityName(enemyId)).join(", ");

  const dummyPlayer = state.dummyPlayer;
  const dummyHeroName = dummyPlayer ? HERO_NAMES[dummyPlayer.hero] ?? formatEntityName(dummyPlayer.hero) : null;
  const dummyTacticMeta = dummyPlayer?.tacticId ? getTacticMetadata(dummyPlayer.tacticId) : null;
  const dummyLowDeck = dummyPlayer !== null && dummyPlayer.deckCount > 0 && dummyPlayer.deckCount <= 3;

  const finalTurnCause = (() => {
    const announcedBy = state.endOfRoundAnnouncedBy;
    if (!announcedBy) return null;
    if (announcedBy === DUMMY_PLAYER_ANNOUNCER_ID) {
      return dummyHeroName ? `Dummy ${dummyHeroName} ended the round` : "Dummy player ended the round";
    }
    if (announcedBy === myPlayerId || announcedBy === myPlayer?.id) {
      return "You announced end of round";
    }
    const announcer = state.players.find((entry) => entry.id === announcedBy);
    const announcerName = announcer ? HERO_NAMES[announcer.hero] ?? formatEntityName(announcer.hero) : announcedBy;
    return `${announcerName} announced end of round`;
  })();

  const showMapStanding = revealedCities > 0 || ownedKeeps > 0;

  return (
    <>
      <header className={revealState === REVEAL_REVEALING ? "round-board round-board--arriving" : "round-board"}>
        <div className="round-board__plate">
          <div
            className={isShiftingTimeOfDay ? "round-board__sky round-board__sky--shifting" : "round-board__sky"}
            style={{ backgroundImage: `url("${getBoardImageUrl(effectiveTimeOfDay ?? state.timeOfDay)}")` }}
          >
            <div className="round-board__heading">
              <img
                className={isShiftingTimeOfDay ? "round-board__crest round-board__crest--pulse" : "round-board__crest"}
                src={isNight ? UI_ART.crestMoonNight : UI_ART.crestSunDay}
                alt=""
                aria-hidden="true"
              />
              <div className="round-board__meta">
                <span className="round-board__time">{formatTimeOfDay(effectiveTimeOfDay ?? state.timeOfDay)}</span>
                <span className="round-board__round">
                  Round {state.round}
                  {state.totalRounds ? ` of ${state.totalRounds}` : ""}
                </span>
              </div>
            </div>
          </div>
          {isEternalNight ? (
            <div
              className="round-board__darkness-badge"
              title="Darkness has fallen — Night until the end of the game"
            >
              <img
                className="round-board__darkness-crest"
                src={UI_ART.crestMoonNight}
                alt=""
                aria-hidden="true"
              />
              Eternal Night
            </div>
          ) : pips.length > 0 ? (
            <ol
              className="round-board__sequence"
              aria-label={`Day and Night sequence: ${sequenceSummary}`}
              title={`Day / Night: ${sequenceSummary}`}
            >
              {pips.map(({ roundNumber, glyph, label, title, modifierClass }) => {
                const isCurrent = roundNumber === state.round;
                const isPast = roundNumber < state.round;
                const pipClassName = [
                  "round-board__pip",
                  modifierClass,
                  isCurrent ? "is-current" : "",
                  isPast ? "is-past" : "",
                ]
                  .filter(Boolean)
                  .join(" ");
                return (
                  <li
                    key={roundNumber}
                    className={pipClassName}
                    aria-current={isCurrent ? "step" : undefined}
                    aria-label={label}
                    title={title}
                  >
                    {glyph}
                  </li>
                );
              })}
            </ol>
          ) : null}
          {finalTurnCause && !state.gameEnded && (
            <div
              className="round-board__final-turn"
              role="status"
              data-testid="round-board-final-turn"
            >
              <span className="round-board__final-turn-title">Final turn of the round</span>
              <span className="round-board__final-turn-cause">{finalTurnCause}</span>
            </div>
          )}
          {dummyPlayer && dummyHeroName && (
            <div
              className="round-board__dummy"
              data-testid="round-board-dummy-clock"
              data-low-deck={dummyLowDeck ? "true" : undefined}
              title={
                dummyLowDeck
                  ? "Dummy deck nearly empty. Next dummy turn may end the round."
                  : dummyPlayer.deckCount === 0
                    ? "Dummy deck is empty. Round ends after your final turn."
                    : `Dummy ${dummyHeroName} acts as the solo round timer`
              }
            >
              <div className="round-board__dummy-header">
                <span className="round-board__dummy-name">{`Dummy ${dummyHeroName}`}</span>
                <span className="round-board__dummy-deck">
                  {dummyPlayer.deckCount === 0
                    ? "Deck empty"
                    : `Deck ${dummyPlayer.deckCount} / Used ${dummyPlayer.discardCount}`}
                </span>
              </div>
              {dummyPlayer.tacticId && (
                <div className="round-board__dummy-tactic" data-testid="round-board-dummy-tactic">
                  {dummyTacticMeta
                    ? `#${dummyTacticMeta.order} ${dummyTacticMeta.name}`
                    : formatEntityName(dummyPlayer.tacticId)}
                </div>
              )}
            </div>
          )}
          {showMapStanding && (
            <div
              className="round-board__standing"
              data-testid="round-board-map-standing"
            >
              {revealedCities > 0 && (
                <span
                  className="round-board__standing-pill"
                  title={`${conqueredCities} of ${revealedCities} revealed ${revealedCities === 1 ? "city" : "cities"} conquered`}
                >
                  {`Cities ${conqueredCities} / ${revealedCities}`}
                </span>
              )}
              {ownedKeeps > 0 && (
                <span
                  className="round-board__standing-pill"
                  title={`You own ${ownedKeeps} ${ownedKeeps === 1 ? "Keep" : "Keeps"}. Ending your turn on or adjacent to an owned Keep raises your hand limit by +1 per owned Keep.`}
                >
                  {`Keeps ${ownedKeeps}`}
                </span>
              )}
            </div>
          )}
          {lowestSeal && (
            <div
              className="round-board__seals"
              data-testid="magical-seals-strip"
              title={`Fame capped at ${Math.max(0, lowestSeal.threshold - 1)} until row ${lowestSeal.row} (${formatEntityName(lowestSeal.color)}) seal is broken`}
            >
              <span className="round-board__seals-cap">
                Cap {Math.max(0, lowestSeal.threshold - 1)}
              </span>
              <ol className="round-board__seals-list" aria-label="Remaining Magical Seals">
                {magicalSeals.map((seal, index) => (
                  <li
                    key={seal.row}
                    className={`round-board__seal is-${seal.color}${index === 0 ? " is-lowest" : ""}`}
                    aria-label={`Row ${seal.row} ${formatEntityName(seal.color)} seal${index === 0 ? " (active cap)" : ""}`}
                    title={`Row ${seal.row} (Fame ${seal.threshold}): ${
                      seal.color === MANA_GOLD
                        ? "any legally usable mana color"
                        : `${formatEntityName(seal.color)} mana`
                    }`}
                  >
                    R{seal.row}
                  </li>
                ))}
              </ol>
            </div>
          )}
          {ghostlyAttacks && (
            <div
              className="round-board__ghostly"
              data-testid="ghostly-attacks-strip"
              aria-label="Ghostly Attacks status"
            >
              <div className="round-board__ghostly-header">
                <span className="round-board__ghostly-label">Ghostly</span>
                <div className="round-board__ghostly-tokens">
                  <span
                    className={`round-board__ghostly-token is-brown${ghostlyAttacks.hasBrownToken ? "" : " is-empty"}`}
                    title={
                      ghostlyAttacks.hasBrownToken
                        ? "Face-down Brown Ghostly Attack token ready on Fame track"
                        : "Brown Ghostly Attack pile depleted"
                    }
                  >
                    Brown
                  </span>
                  <span
                    className={`round-board__ghostly-token is-red${ghostlyAttacks.hasRedToken ? "" : " is-empty"}`}
                    title={
                      ghostlyAttacks.hasRedToken
                        ? "Face-down Red Ghostly Attack token ready on Fame track"
                        : "Red Ghostly Attack pile depleted"
                    }
                  >
                    Red
                  </span>
                </div>
              </div>
              {(ghostlyAttacks.pendingAttack || ghostlyAttacks.queuedAttacks.length > 0) && (
                <ul className="round-board__ghostly-list" aria-label="Revealed Ghostly Attacks">
                  {ghostlyAttacks.pendingAttack && (
                    <li
                      className="round-board__ghostly-item is-pending"
                      data-testid="ghostly-pending-attack"
                      title={`Attacking ${formatGhostlyHero(ghostlyAttacks.pendingAttack.playerId)} now: ${formatGhostlyEnemies(ghostlyAttacks.pendingAttack.enemyIds)}`}
                    >
                      {formatGhostlyHero(ghostlyAttacks.pendingAttack.playerId)} (now):{" "}
                      {formatGhostlyEnemies(ghostlyAttacks.pendingAttack.enemyIds)}
                    </li>
                  )}
                  {ghostlyAttacks.queuedAttacks.map((queued) => (
                    <li
                      key={`${queued.playerId}-${queued.tokenIds.join(",")}`}
                      className="round-board__ghostly-item"
                      data-testid={`ghostly-queued-${queued.playerId}`}
                      title={`Queued before ${formatGhostlyHero(queued.playerId)}'s next turn: ${formatGhostlyEnemies(queued.enemyIds)}`}
                    >
                      {formatGhostlyHero(queued.playerId)}: {formatGhostlyEnemies(queued.enemyIds)}
                    </li>
                  ))}
                </ul>
              )}
            </div>
          )}
        </div>
        <div className="round-board__utils">
          <button
            className="round-board__help"
            type="button"
            onClick={() => setIsHelpOpen(true)}
            onMouseEnter={() => {
              void loadHotkeyHelp();
            }}
          >
            Keys
          </button>
          {canOfferConcede && (
            <button
              className="round-board__help round-board__concede"
              type="button"
              data-testid="topbar-concede-btn"
              onClick={() => setIsConcedeOpen(true)}
            >
              Concede
            </button>
          )}
          <div className="round-board__debug-slot" ref={debugToggleRef} />
        </div>
        <PlayerListPanel />
      </header>
      {/* Outside the board, so it lies over the other plates. */}
      {isHelpOpen && (
        <Suspense fallback={null}>
          <LazyHotkeyHelp isOpen={isHelpOpen} onClose={() => setIsHelpOpen(false)} />
        </Suspense>
      )}
      {isConcedeOpen && canOfferConcede && (
        <ConcedeConfirmDialog
          onCancel={() => setIsConcedeOpen(false)}
          onConfirm={handleConfirmConcede}
        />
      )}
      {heraldState && (
        <RoundHerald
          key={`round-herald-${heraldState.key}`}
          payload={heraldState.payload}
          onDone={() => setHeraldState(null)}
        />
      )}
    </>
  );
});
