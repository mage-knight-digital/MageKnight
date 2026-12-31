import { useCallback } from "react";
import { useRollingNumber } from "../../hooks/useRollingNumber";
import type { ClientCombatState, ClientPlayer, ClientPvpCombatState } from "../../rust/types";
import { playSound } from "../../utils/audioManager";
import { getCombatTally, getPvpCombatTally, getResistanceNotes } from "../Combat/combatTally";
import { ManaPiece } from "../ManaPiece";
import {
  TableGlyph,
  TABLE_GLYPH_HEAL,
  TABLE_GLYPH_INFLUENCE,
  TABLE_GLYPH_MOVE,
  type TableGlyphName,
} from "../TableGlyph";

const TALLY_TICK_THROTTLE_MS = 70;
let lastTallyTickAt = -Infinity;

/** Reset shared tallyTick audio throttle (for deterministic unit tests). */
export function resetTallyTickThrottleForTests(): void {
  lastTallyTickAt = -Infinity;
}

interface TallyEntryProps {
  readonly glyph: TableGlyphName;
  readonly label: string;
  readonly points: number;
  /** "2 fire and 1 ice", under the label */
  readonly detail?: string;
}

function TallyEntry({ glyph, label, points, detail }: TallyEntryProps) {
  const handleTick = useCallback((direction: "up" | "down") => {
    if (direction !== "up") return;
    const now = performance.now();
    if (now - lastTallyTickAt >= TALLY_TICK_THROTTLE_MS) {
      lastTallyTickAt = now;
      playSound("tallyTick");
    }
  }, []);

  const { value: displayedPoints, direction, pulseKey } = useRollingNumber(points, {
    onTick: handleTick,
  });

  const pointsClassName = [
    "turn-tally__points",
    pulseKey > 0 && direction === "up" && "turn-tally__points--up",
    pulseKey > 0 && direction === "down" && "turn-tally__points--down",
  ]
    .filter(Boolean)
    .join(" ");

  return (
    <div className={points > 0 ? "turn-tally__entry" : "turn-tally__entry turn-tally__entry--none"}>
      <span key={pulseKey} className={pointsClassName}>
        {displayedPoints}
      </span>
      <span className="turn-tally__label">
        <TableGlyph name={glyph} />
        {label}
      </span>
      {detail && <span className="turn-tally__detail">{detail}</span>}
    </div>
  );
}

interface TurnTallyProps {
  readonly player: ClientPlayer;
  readonly combat: ClientCombatState | null;
  readonly pvpCombat?: ClientPvpCombatState | null;
  /** Effective Influence during Site Parley (includes pending Reputation/shield bonus). */
  readonly effectiveParleyInfluence?: number;
}

/** What the cards in front of you add up to, and the loose mana left to spend. */
export function TurnTally({
  player,
  combat,
  pvpCombat = null,
  effectiveParleyInfluence,
}: TurnTallyProps) {
  const { movePoints, influencePoints, healingPoints, manaTokens, stolenManaDie, combatAccumulator } = player;
  const availableStolenDie = stolenManaDie && !stolenManaDie.isUsed ? stolenManaDie : null;
  const inAnyCombat = combat != null || pvpCombat != null;
  const isParleying = player.isInteracting && !inAnyCombat;
  const displayedInfluence =
    isParleying && effectiveParleyInfluence !== undefined
      ? effectiveParleyInfluence
      : influencePoints;
  const combatEntries = combat
    ? getCombatTally(combat, combatAccumulator)
    : pvpCombat
      ? getPvpCombatTally(pvpCombat, combatAccumulator)
      : [];
  const resistanceNotes = combat ? getResistanceNotes(combat, combatAccumulator) : [];
  // In a fight, move and influence only show when there is some to trade in.
  // During Site Parley, movement has ended so hide stale Move points and show Effective Influence.
  const showsMove = isParleying ? false : !inAnyCombat || movePoints > 0;
  const showsInfluence = !inAnyCombat || displayedInfluence > 0;

  return (
    <>
      <div className="turn-tally" aria-live="polite">
        {combatEntries.map((entry) => <TallyEntry key={entry.label} {...entry} />)}
        {showsMove && <TallyEntry glyph={TABLE_GLYPH_MOVE} label="Move" points={movePoints} />}
        {showsInfluence && <TallyEntry glyph={TABLE_GLYPH_INFLUENCE} label="Influence" points={displayedInfluence} />}
        {healingPoints > 0 && <TallyEntry glyph={TABLE_GLYPH_HEAL} label="Healing" points={healingPoints} />}
        {(manaTokens.length > 0 || availableStolenDie) && (
          <ul className="turn-tally__mana" aria-label="Mana to spend this turn">
            {manaTokens.map((token, index) => (
              <li key={`${token.color}-${index}`} title={`${token.color} mana, gone at the end of your turn`}>
                <ManaPiece color={token.color} alt={`${token.color} mana`} />
              </li>
            ))}
            {availableStolenDie && (
              <li title={`${availableStolenDie.color} die kept by Mana Steal`}>
                <ManaPiece color={availableStolenDie.color} variant="die" alt={`${availableStolenDie.color} die from Mana Steal`} />
              </li>
            )}
          </ul>
        )}
      </div>
      {resistanceNotes.map((note) => <p key={note} className="turn-tally__note">{note}</p>)}
    </>
  );
}
