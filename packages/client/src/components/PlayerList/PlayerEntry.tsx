import { HERO_NAMES } from "@mage-knight/shared";
import type { ClientPlayer } from "../../rust/types";
import "./PlayerEntry.css";

interface PlayerEntryProps {
  player: ClientPlayer;
  isActive: boolean;
  isLocalPlayer: boolean;
}

const SKIP_NOTE = "Skips the next turn";

function describeStanding({ level, fame, armor }: ClientPlayer): string {
  return `Level ${level}, ${fame} Fame, ${armor} Armor`;
}

/** What the player at the table has gathered so far this turn. */
function describeTurn({ movePoints, influencePoints }: ClientPlayer): string {
  return [movePoints > 0 && `${movePoints} Move`, influencePoints > 0 && `${influencePoints} Influence`]
    .filter(Boolean)
    .join(", ");
}

export function PlayerEntry({ player, isActive, isLocalPlayer }: PlayerEntryProps) {
  const isTokenFlipped = player.roundOrderTokenFlipped;
  const className = [
    "player-entry",
    isActive && "player-entry--active",
    isTokenFlipped && "player-entry--token-flipped",
  ].filter(Boolean).join(" ");
  const gathered = isActive ? describeTurn(player) : "";

  return (
    <div className={className} role="listitem" aria-current={isActive ? "true" : undefined}>
      <span className="player-entry__hero">
        {HERO_NAMES[player.hero] ?? player.hero}
        {isLocalPlayer && <small className="player-entry__you">you</small>}
      </span>
      <span className="player-entry__standing">{describeStanding(player)}</span>
      {gathered && <span className="player-entry__standing">{gathered}</span>}
      {isTokenFlipped && <span className="player-entry__skip">{SKIP_NOTE}</span>}
    </div>
  );
}
