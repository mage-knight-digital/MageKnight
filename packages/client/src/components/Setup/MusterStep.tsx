/**
 * Beat II — Take Your Seats.
 *
 * The roster is one map tile made of heroes. Pointing at a hex introduces that
 * hero; clicking it seats them. With more than one local player, a list on the
 * left says who is choosing and lets anyone change their mind.
 */

import { useCallback, useEffect, useMemo, useState } from "react";
import type { HeroId, TeamId } from "@mage-knight/shared";
import { TEAM_LABELS } from "@mage-knight/shared";
import { HeroChoices, HeroIntro, SeatList } from "./HeroPicker";
import { getHeroDisplayName } from "./heroMeta";
import { seatName, useShownHero } from "./seats";

interface MusterStepProps {
  readonly availableHeroes: readonly HeroId[];
  readonly seats: readonly (HeroId | null)[];
  readonly activeSeatIndex: number;
  readonly allSelected: boolean;
  readonly onlineRoomSize?: number;
  readonly teams?: readonly TeamId[];
  readonly teamsBalanced?: boolean;
  readonly randomizeTeams?: boolean;
  readonly isLostLegionEnabled?: boolean;
  readonly isSubmitting?: boolean;
  readonly errorMessage?: string | null;
  readonly stepDir?: "forward" | "back" | null;
  readonly onSelectSeat: (index: number) => void;
  readonly onAssignHero: (hero: HeroId) => void;
  readonly onClearSeat: (index: number) => void;
  readonly onSelectTeam?: (seatIndex: number, team: TeamId) => void;
  readonly onRandomizeTeams?: () => void;
  readonly onToggleRandomizeTeams?: () => void;
  readonly onBack?: () => void;
  readonly onNext: () => void;
}

export function MusterStep({
  availableHeroes,
  seats,
  activeSeatIndex,
  allSelected,
  onlineRoomSize,
  teams,
  teamsBalanced = true,
  randomizeTeams = false,
  isLostLegionEnabled = true,
  isSubmitting = false,
  errorMessage = null,
  stepDir = null,
  onSelectSeat,
  onAssignHero,
  onClearSeat,
  onSelectTeam,
  onRandomizeTeams,
  onToggleRandomizeTeams,
  onBack,
  onNext,
}: MusterStepProps) {
  const { shownHeroId, previewHeroId, setPointedHeroId, setFocusedHeroId } = useShownHero({
    heroes: availableHeroes,
    seats,
    mySeatIndex: activeSeatIndex,
  });

  const isOnlineCreator = onlineRoomSize !== undefined;
  const isShared = seats.length > 1;
  const hasLocalTeams = Boolean(teams && teams.length === seats.length && !isOnlineCreator);
  const canProceed = allSelected && (!hasLocalTeams || teamsBalanced);
  const isCtaEnabled = canProceed && !isSubmitting;
  const [ctaPopTrack, setCtaPopTrack] = useState<{
    readonly wasEnabled: boolean;
    readonly isPopping: boolean;
  }>({ wasEnabled: isCtaEnabled, isPopping: false });
  if (isCtaEnabled !== ctaPopTrack.wasEnabled) {
    setCtaPopTrack({
      wasEnabled: isCtaEnabled,
      isPopping: !ctaPopTrack.wasEnabled && isCtaEnabled,
    });
  }
  const isCtaJustEnabled = ctaPopTrack.isPopping;

  useEffect(() => {
    if (!isCtaJustEnabled) return;
    const timer = window.setTimeout(() => {
      setCtaPopTrack((prev) => (prev.isPopping ? { ...prev, isPopping: false } : prev));
    }, 220);
    return () => window.clearTimeout(timer);
  }, [isCtaJustEnabled]);
  const pointAway = useCallback(() => setPointedHeroId(null), [setPointedHeroId]);
  const clearFocusedHero = useCallback(() => setFocusedHeroId(null), [setFocusedHeroId]);
  const seatNote = useCallback(
    (seat: number) => (isShared ? seatName(seat) : "Chosen"),
    [isShared],
  );
  const seatRows = useMemo(
    () =>
      isShared
        ? seats.map((heroId, index) => {
            const isActive = index === activeSeatIndex;
            const seatTeam = hasLocalTeams ? teams?.[index] : undefined;
            const heroNote = heroId
              ? getHeroDisplayName(heroId)
              : isActive
                ? "Choosing a hero"
                : "No hero yet";
            return {
              name: seatName(index),
              note: seatTeam ? `${heroNote} · ${TEAM_LABELS[seatTeam]}` : heroNote,
              isActive,
              ...(seatTeam ? { team: seatTeam } : {}),
              ...(seatTeam && onSelectTeam
                ? { onSelectTeam: (nextTeam: TeamId) => onSelectTeam(index, nextTeam) }
                : {}),
              onSelect: () => {
                pointAway();
                onSelectSeat(index);
              },
              onPointAt: () => setPointedHeroId(heroId),
              onFocus: () => setFocusedHeroId(heroId),
              onClear: heroId
                ? () => {
                    pointAway();
                    setFocusedHeroId(null);
                    onClearSeat(index);
                  }
                : undefined,
            };
          })
        : [],
    [
      isShared,
      seats,
      activeSeatIndex,
      hasLocalTeams,
      teams,
      onSelectTeam,
      pointAway,
      onSelectSeat,
      setPointedHeroId,
      setFocusedHeroId,
      onClearSeat,
    ],
  );
  const shownHeroSeat = seats.indexOf(shownHeroId);
  const isShownHeroSeated = shownHeroSeat === activeSeatIndex;
  const isShownHeroTaken = shownHeroSeat >= 0 && shownHeroSeat !== activeSeatIndex;

  return (
    <div
      className={`setup-beat setup-beat--enter setup-party ${isShared ? "setup-party--shared" : ""}`}
      data-step-dir={stepDir ?? undefined}
    >
      {isShared && (
        <SeatList
          onPointAway={pointAway}
          onBlur={clearFocusedHero}
          seats={seatRows}
        />
      )}

      <HeroIntro
        heroId={shownHeroId}
        isSeated={isShownHeroSeated}
        isTaken={isShownHeroTaken}
        showSelectionState
        onChooseHero={onAssignHero}
        disabled={isSubmitting}
        isLostLegionEnabled={isLostLegionEnabled}
      />

      <HeroChoices
        heroes={availableHeroes}
        seats={seats}
        mySeatIndex={activeSeatIndex}
        seatNote={seatNote}
        shownHeroId={previewHeroId}
        disabled={isSubmitting}
        onPick={onAssignHero}
        onPointAt={setPointedHeroId}
        onFocusHero={setFocusedHeroId}
      />

      <div className="setup-party__next">
        {hasLocalTeams && onRandomizeTeams && (
          <button
            type="button"
            className="setup-button setup-button--ghost"
            disabled={isSubmitting}
            onClick={onRandomizeTeams}
          >
            Randomize teams
          </button>
        )}
        {isOnlineCreator && onToggleRandomizeTeams && (
          <label className="setup-party__team-option">
            <input
              type="checkbox"
              checked={randomizeTeams}
              disabled={isSubmitting}
              onChange={onToggleRandomizeTeams}
            />
            <span>Randomize teams on lobby creation</span>
          </label>
        )}
        {errorMessage && (
          <div className="setup-alert" role="alert">
            {errorMessage}
          </div>
        )}
        <p className="setup-party__status" role="status">
          {statusText({
            allSelected,
            activeSeatIndex,
            isShared,
            onlineRoomSize,
            needsBalancedTeams: hasLocalTeams && !teamsBalanced,
          })}
        </p>
        <div className="setup-party__actions">
          <button
            type="button"
            className={`setup-button setup-button--primary${isCtaJustEnabled ? " is-just-enabled" : ""}`}
            disabled={!isCtaEnabled}
            onAnimationEnd={() =>
              setCtaPopTrack((prev) => (prev.isPopping ? { ...prev, isPopping: false } : prev))
            }
            onClick={onNext}
          >
            {isOnlineCreator ? (isSubmitting ? "Creating room" : "Create room") : "Review the muster"}
          </button>
          {onBack && (
            <button
              type="button"
              className="setup-button setup-button--ghost setup-party__back-btn"
              data-testid="muster-back-btn"
              disabled={isSubmitting}
              onClick={onBack}
            >
              <svg
                className="setup-back-arrow"
                viewBox="0 0 16 16"
                width="14"
                height="14"
                aria-hidden="true"
                focusable="false"
              >
                <path
                  d="M10.5 3.5 5.5 8l5 4.5"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="2"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                />
              </svg>
              <span>Change adventure</span>
            </button>
          )}
        </div>
      </div>
    </div>
  );
}

interface StatusTextParams {
  readonly allSelected: boolean;
  readonly activeSeatIndex: number;
  readonly isShared: boolean;
  readonly onlineRoomSize?: number;
  readonly needsBalancedTeams?: boolean;
}

function statusText({
  allSelected,
  activeSeatIndex,
  isShared,
  onlineRoomSize,
  needsBalancedTeams = false,
}: StatusTextParams): string {
  if (onlineRoomSize !== undefined) {
    return allSelected
      ? "Next you get a link to invite the others."
      : "Pick your hero. The others pick theirs when they join.";
  }
  if (!allSelected) {
    return isShared ? `${seatName(activeSeatIndex)}, pick a hero.` : "Pick a hero to continue.";
  }
  if (needsBalancedTeams) {
    return "Assign 2 players to Team A and 2 players to Team B.";
  }
  return "";
}
