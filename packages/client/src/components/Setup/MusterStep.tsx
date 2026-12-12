/**
 * Beat II — Take Your Seats.
 *
 * The roster is one map tile made of heroes. Pointing at a hex introduces that
 * hero; clicking it seats them. With more than one local player, a list on the
 * left says who is choosing and lets anyone change their mind.
 */

import type { HeroId } from "@mage-knight/shared";
import { HeroChoices, HeroIntro, SeatList } from "./HeroPicker";
import { getHeroDisplayName } from "./heroMeta";
import { seatName, useShownHero } from "./seats";

interface MusterStepProps {
  readonly availableHeroes: readonly HeroId[];
  readonly seats: readonly (HeroId | null)[];
  readonly activeSeatIndex: number;
  readonly allSelected: boolean;
  readonly onlineRoomSize?: number;
  readonly isSubmitting?: boolean;
  readonly errorMessage?: string | null;
  readonly onSelectSeat: (index: number) => void;
  readonly onAssignHero: (hero: HeroId) => void;
  readonly onClearSeat: (index: number) => void;
  readonly onNext: () => void;
}

export function MusterStep({
  availableHeroes,
  seats,
  activeSeatIndex,
  allSelected,
  onlineRoomSize,
  isSubmitting = false,
  errorMessage = null,
  onSelectSeat,
  onAssignHero,
  onClearSeat,
  onNext,
}: MusterStepProps) {
  const { shownHeroId, setPointedHeroId, setFocusedHeroId } = useShownHero({
    heroes: availableHeroes,
    seats,
    mySeatIndex: activeSeatIndex,
  });

  const isOnlineCreator = onlineRoomSize !== undefined;
  const isShared = seats.length > 1;
  const pointAway = () => setPointedHeroId(null);

  return (
    <div
      className={`setup-beat setup-beat--enter setup-party ${isShared ? "setup-party--shared" : ""}`}
    >
      {isShared && (
        <SeatList
          onPointAway={pointAway}
          onBlur={() => setFocusedHeroId(null)}
          seats={seats.map((heroId, index) => {
            const isActive = index === activeSeatIndex;
            return {
              name: seatName(index),
              note: heroId
                ? getHeroDisplayName(heroId)
                : isActive
                  ? "Choosing a hero"
                  : "No hero yet",
              isActive,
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
          })}
        />
      )}

      <HeroIntro heroId={shownHeroId} />

      <HeroChoices
        heroes={availableHeroes}
        seats={seats}
        mySeatIndex={activeSeatIndex}
        seatNote={(seat) => (isShared ? seatName(seat) : null)}
        shownHeroId={shownHeroId}
        disabled={isSubmitting}
        onPick={onAssignHero}
        onPointAt={setPointedHeroId}
        onFocusHero={setFocusedHeroId}
      />

      <div className="setup-party__next">
        {errorMessage && (
          <div className="setup-alert" role="alert">
            {errorMessage}
          </div>
        )}
        <p className="setup-party__status" role="status">
          {statusText({ allSelected, activeSeatIndex, isShared, onlineRoomSize })}
        </p>
        <button
          type="button"
          className="setup-button setup-button--primary"
          disabled={!allSelected || isSubmitting}
          onClick={onNext}
        >
          {isOnlineCreator ? (isSubmitting ? "Creating room" : "Create room") : "Review the muster"}
        </button>
      </div>
    </div>
  );
}

interface StatusTextParams {
  readonly allSelected: boolean;
  readonly activeSeatIndex: number;
  readonly isShared: boolean;
  readonly onlineRoomSize?: number;
}

function statusText({
  allSelected,
  activeSeatIndex,
  isShared,
  onlineRoomSize,
}: StatusTextParams): string {
  if (onlineRoomSize !== undefined) {
    return allSelected
      ? "Next you get a link to invite the others."
      : "Pick your hero. The others pick theirs when they join.";
  }
  if (allSelected) return "";
  return isShared ? `${seatName(activeSeatIndex)}, pick a hero.` : "Pick a hero to continue.";
}
