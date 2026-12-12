import type { ClientPlayer } from "@mage-knight/shared";
import "./PlayerEntry.css";

interface PlayerEntryProps {
  player: ClientPlayer;
  isActive: boolean;
  isLocalPlayer: boolean;
}

const FLIPPED_TOKEN_TOOLTIP = "Round Order token flipped — next turn skipped";

export function PlayerEntry({ player, isActive, isLocalPlayer }: PlayerEntryProps) {
  const isTokenFlipped = player.roundOrderTokenFlipped;
  const className = [
    "player-entry",
    isActive && "player-entry--active",
    !isActive && "player-entry--waiting",
    isLocalPlayer && "player-entry--local",
    isTokenFlipped && "player-entry--token-flipped",
  ].filter(Boolean).join(" ");

  const statusText = isActive ? "Active Turn" : "Waiting";
  const title = isTokenFlipped
    ? `${player.hero} - ${statusText} (${FLIPPED_TOKEN_TOOLTIP})`
    : `${player.hero} - ${statusText}`;

  return (
    <div
      className={className}
      title={title}
      role="listitem"
      aria-current={isActive ? "true" : undefined}
    >
      {/* Hero name */}
      <span className="player-entry__hero">{player.hero}</span>

      {/* Level */}
      <span className="player-entry__stat player-entry__stat--level" title="Level">
        <span className="player-entry__icon">⬡</span>
        <span className="player-entry__value">{player.level}</span>
      </span>

      {/* Fame */}
      <span className="player-entry__stat player-entry__stat--fame" title="Fame">
        <span className="player-entry__icon">★</span>
        <span className="player-entry__value">{player.fame}</span>
      </span>

      {/* Armor */}
      <span className="player-entry__stat player-entry__stat--armor" title="Armor">
        <span className="player-entry__icon">🛡</span>
        <span className="player-entry__value">{player.armor}</span>
      </span>

      {/* Move Points */}
      <span className="player-entry__stat player-entry__stat--move" title="Move Points">
        <span className="player-entry__icon">→</span>
        <span className="player-entry__value">{player.movePoints}</span>
      </span>

      {/* Influence Points */}
      <span className="player-entry__stat player-entry__stat--influence" title="Influence">
        <span className="player-entry__icon">♦</span>
        <span className="player-entry__value">{player.influencePoints}</span>
      </span>

      {/* Flipped Round Order token indicator (cooperative assault next-turn skip) */}
      {isTokenFlipped && (
        <span
          className="player-entry__badge player-entry__badge--flipped"
          title={FLIPPED_TOKEN_TOOLTIP}
        >
          SKIP NEXT
        </span>
      )}

      {/* YOU badge for local player */}
      {isLocalPlayer && (
        <span className="player-entry__badge">YOU</span>
      )}
    </div>
  );
}
