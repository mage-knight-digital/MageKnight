import { HERO_NAMES, TEAM_LABELS } from "@mage-knight/shared";
import type { ClientPlayer } from "../../rust/types";
import "./PlayerEntry.css";

interface PlayerEntryProps {
  player: ClientPlayer;
  isActive: boolean;
  isLocalPlayer: boolean;
}

const SKIP_NOTE = "Skips the next turn";
const ELIMINATED_NOTE = "Eliminated";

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
  const isEliminated = Boolean(player.eliminated);
  const isTokenFlipped = player.roundOrderTokenFlipped && !isEliminated;
  const className = [
    "player-entry",
    isActive && !isEliminated && "player-entry--active",
    isTokenFlipped && "player-entry--token-flipped",
    isEliminated && "player-entry--eliminated",
  ].filter(Boolean).join(" ");
  const gathered = isActive && !isEliminated ? describeTurn(player) : "";

  return (
    <div className={className} role="listitem" aria-current={isActive && !isEliminated ? "true" : undefined}>
      <span className="player-entry__hero">
        {HERO_NAMES[player.hero] ?? player.hero}
        {player.team && (
          <small className={`player-entry__team player-entry__team--${player.team}`}>
            {TEAM_LABELS[player.team]}
          </small>
        )}
        {isLocalPlayer && <small className="player-entry__you">you</small>}
      </span>
      <span
        className={`player-entry__standing${player.fame < 0 ? " player-entry__fame--negative" : ""}`}
        title={player.fame < 0 ? `Fame ${player.fame} (track space ${120 + player.fame})` : undefined}
      >
        {describeStanding(player)}
      </span>
      {player.relicPieces !== undefined && (
        <span className="player-entry__standing">
          {player.relicPieces} relic {player.relicPieces === 1 ? "piece" : "pieces"}
        </span>
      )}
      {gathered && <span className="player-entry__standing">{gathered}</span>}
      {isEliminated && <span className="player-entry__eliminated">{ELIMINATED_NOTE}</span>}
      {isTokenFlipped && <span className="player-entry__skip">{SKIP_NOTE}</span>}
    </div>
  );
}
