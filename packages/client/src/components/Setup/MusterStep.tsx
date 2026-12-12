/**
 * Beat II — Take Your Seats.
 *
 * The roster is one map tile made of heroes. Pointing at a hex introduces that
 * hero; clicking it seats them. With more than one local player, a list on the
 * left says who is choosing and lets anyone change their mind.
 */

import { useMemo, useState } from "react";
import type { HeroId } from "@mage-knight/shared";
import { HeroChoices, HeroIntro, SeatList } from "./HeroPicker";
import { metaFor } from "./heroMeta";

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
  // Browsing and choosing are separate: pointing at a hero only introduces them.
  const [previewHeroId, setPreviewHeroId] = useState<HeroId | null>(null);

  // Otherwise introduce the active player's pick, or the first hero still free.
  const defaultHeroId = useMemo<HeroId>(
    () =>
      seats[activeSeatIndex] ??
      availableHeroes.find((hero) => !seats.includes(hero)) ??
      availableHeroes[0]!,
    [activeSeatIndex, seats, availableHeroes]
  );
  const shownHeroId = previewHeroId ?? defaultHeroId;

  const isOnlineCreator = onlineRoomSize !== undefined;
  const isShared = seats.length > 1;
  const clearPreview = () => setPreviewHeroId(null);

  return (
    <div
      className={`setup-beat setup-beat--enter setup-party ${isShared ? "setup-party--shared" : ""}`}
    >
      {isShared && (
        <SeatList
          onPointAway={clearPreview}
          seats={seats.map((heroId, index) => {
            const isActive = index === activeSeatIndex;
            return {
              name: `Player ${index + 1}`,
              note: heroId ? metaFor(heroId).name : isActive ? "Choosing a hero" : "No hero yet",
              isActive,
              onSelect: () => {
                clearPreview();
                onSelectSeat(index);
              },
              onPointAt: () => setPreviewHeroId(heroId),
              onClear: heroId
                ? () => {
                    clearPreview();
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
        seatNote={(seat) => (isShared ? `Player ${seat + 1}` : null)}
        shownHeroId={shownHeroId}
        onPick={onAssignHero}
        onPreview={setPreviewHeroId}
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
  return isShared ? `Player ${activeSeatIndex + 1}, pick a hero.` : "Pick a hero to continue.";
}
