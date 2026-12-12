/**
 * Who sits where, and which hero to introduce, for every screen where heroes
 * are picked: the setup step, joining a room, and the lobby.
 */

import { useMemo, useState } from "react";
import type { HeroId } from "@mage-knight/shared";
import type { LobbySlot } from "../../rust";
import { getHeroDisplayName } from "./heroMeta";

export interface SeatRow {
  readonly name: string;
  readonly note: string;
  readonly isActive: boolean;
  /** Leave out for seats that only show who is there. */
  readonly onSelect?: () => void;
  readonly onPointAt?: () => void;
  /** Called when the keyboard reaches the seat. */
  readonly onFocus?: () => void;
  readonly onClear?: () => void;
}

export function seatName(index: number): string {
  return `Player ${index + 1}`;
}

/** Nameplate line for a hero someone in the room has picked. */
export function onlineSeatNote(index: number, mySeatIndex: number): string {
  return index === mySeatIndex ? "You" : seatName(index);
}

/** The seats of an online room, where each player picks on their own device. */
export function onlineSeatRows(
  slots: readonly Pick<LobbySlot, "playerId" | "heroId">[],
  mySeatIndex: number
): SeatRow[] {
  return slots.map(({ playerId, heroId }, index) => {
    const isMine = index === mySeatIndex;
    const waitingNote = playerId || isMine ? "Choosing a hero" : "Open seat";
    return {
      name: isMine ? `${seatName(index)} (you)` : seatName(index),
      note: heroId ? getHeroDisplayName(heroId) : waitingNote,
      isActive: isMine,
    };
  });
}

interface ShownHeroParams {
  readonly heroes: readonly HeroId[];
  readonly seats: readonly (HeroId | null)[];
  readonly mySeatIndex: number;
}

/**
 * The hero to introduce. Browsing and choosing are separate: the hero under the
 * pointer comes first, then the one the keyboard is on, then the player's own
 * pick, then the first hero still free.
 */
export function useShownHero({ heroes, seats, mySeatIndex }: ShownHeroParams) {
  const [pointedHeroId, setPointedHeroId] = useState<HeroId | null>(null);
  const [focusedHeroId, setFocusedHeroId] = useState<HeroId | null>(null);

  const defaultHeroId = useMemo<HeroId>(
    () =>
      seats[mySeatIndex] ?? heroes.find((heroId) => !seats.includes(heroId)) ?? heroes[0]!,
    [heroes, mySeatIndex, seats]
  );
  return {
    shownHeroId: pointedHeroId ?? focusedHeroId ?? defaultHeroId,
    setPointedHeroId,
    setFocusedHeroId,
  };
}
