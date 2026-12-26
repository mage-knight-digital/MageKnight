/**
 * CombatOverlay - a fight, in front of the landscape.
 *
 * The enemies stand in a row under the phase track, each with the moves you can
 * make against it. What your cards add up to, and the way on to the next phase,
 * stay on the turn plate where they are the rest of the game.
 */

import { useCallback, useMemo, useState } from "react";
import type { ClientCombatEnemy, ClientCombatState, ClientFactionLeaderState } from "../../rust/types";
import { useCombatActions } from "../../hooks/useCombatActions";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { useViewport } from "../../hooks/useViewport";
import {
  extractInteractiveCombatColorActions,
  type EnemyDamageAssignment,
} from "../../rust/legalActionUtils";
import { CombatPhaseTrack } from "./CombatPhaseTrack";
import { getEnemyRow } from "./combatLayout";
import { DamageAssignmentPanel } from "./DamageAssignmentPanel";
import { EnemyDetailPanel } from "./EnemyDetailPanel";
import { getAttackDamage, getAttackTargets, getEnemyDamage, getEnemyMoves, getUnmatchedDamage, type EnemyMove } from "./enemyMoves";
import { PixiEnemyCard, type EnemyCardData } from "./PixiEnemyCard";
import { PixiEnemyTokens } from "./PixiEnemyTokens";
import { PixiScreenEffects } from "./PixiScreenEffects";
import { useCombatEffects } from "./useCombatEffects";
import "./InteractiveCombatBanner.css";

const INTERACTIVE_DIE_EFFECTS: Readonly<Record<string, string>> = {
  white: "+1 Ranged/Siege Armor, +1 Fame",
  red: "+1 Attack, +1 Fame",
  blue: "+1 Attack Armor, +1 Fame",
  green: "No effect, +0 Fame",
  gold: "No effect, +0 Fame",
  black: "No effect, +0 Fame",
};

function formatInteractiveDieColor(color: string): string {
  return color.charAt(0).toUpperCase() + color.slice(1);
}

interface CombatOverlayProps {
  combat: ClientCombatState;
}

interface FocusedMove {
  readonly instanceId: string;
  readonly moveId: string;
}

/** Ask who takes the damage only when someone besides the hero can. */
export function shouldOpenDamageAssignmentPanel(
  assignment: EnemyDamageAssignment,
  thugsPaymentCount: number,
): boolean {
  return assignment.unitActions.length > 0 || thugsPaymentCount > 0;
}

/** Shield-marked levels of the leader this enemy represents, highest first. */
export function getMarkedLeaderLevels(
  leaders: readonly ClientFactionLeaderState[] | undefined,
  enemy: ClientCombatEnemy,
): readonly number[] {
  if (!enemy.isFactionLeader) return [];
  const leader = leaders?.find((candidate) => candidate.faction === enemy.faction);
  return Object.keys(leader?.markedLevels ?? {}).map(Number).sort((a, b) => b - a);
}

function describeEnemy(enemy: ClientCombatEnemy, isTargeted: boolean): string {
  if (enemy.isDefeated) return `${enemy.name}, defeated`;
  if (isTargeted) return `${enemy.name}, your target`;
  return enemy.isBlocked ? `${enemy.name}, blocked` : enemy.name;
}

export function CombatOverlay({ combat }: CombatOverlayProps) {
  const { enemies, phase } = combat;
  const { state, sendAction, legalActions } = useGame();
  const myPlayer = useMyPlayer();
  const activeFighterId = combat.activeCooperativeParticipantId;
  const activeFighter = activeFighterId
    ? state?.players.find((p) => p.id === activeFighterId)
    : undefined;
  const player = activeFighter ?? myPlayer;
  const activeFighterLabel = activeFighter
    ? `Cooperative assault: ${activeFighter.hero}`
    : undefined;
  const combatActions = useCombatActions();
  const interactiveColorOptions = useMemo(
    () => extractInteractiveCombatColorActions(legalActions),
    [legalActions],
  );
  const interactiveCombat = combat.interactiveCombat;
  const viewport = useViewport();
  const { effect, count } = useCombatEffects(combat);

  const [detailEnemyId, setDetailEnemyId] = useState<string | null>(null);
  const [focusedDetailEnemyId, setFocusedDetailEnemyId] = useState<string | null>(null);
  const [focusedMove, setFocusedMove] = useState<FocusedMove | null>(null);
  const detailEnemy = enemies.find((enemy) => enemy.instanceId === detailEnemyId);

  // Kept with its phase and attack, and cleared as soon as that attack is no longer the one
  // awaiting assignment (fully taken, moved on to the next attack, or the phase changed), so
  // undoing back into it later never reopens an old prompt. While the session has no legal
  // actions at all (disconnected or not ready) only a phase change clears it, so the same
  // question comes back once the engine's actions return.
  const [damageQuestion, setDamageQuestion] = useState<{
    phase: typeof phase;
    instanceId: string;
    attackIndex: number;
  } | null>(null);
  const damagingEnemy = damageQuestion?.phase === phase
    ? enemies.find((enemy) => enemy.instanceId === damageQuestion.instanceId)
    : undefined;
  const damage = damagingEnemy
    ? getEnemyDamage(damagingEnemy, combat, combatActions, damageQuestion?.attackIndex)
    : null;
  if (damageQuestion && (damageQuestion.phase !== phase || (!damage && legalActions.length > 0))) {
    setDamageQuestion(null);
  }
  const unmatchedDamage = useMemo(
    () => getUnmatchedDamage(combat, combatActions),
    [combat, combatActions],
  );

  // Targets still being picked are numbered; declared ones are named.
  const selectedTargets = combatActions.isSelectingTargets ? player?.pending?.selected : undefined;

  const attack = player?.combatAccumulator.attack;
  const hasAttack = !attack || attack.ranged + attack.siege + attack.normal > 0;

  const cards = useMemo((): readonly EnemyCardData[] => {
    const { centers, plateWidth, tokenRadius } = getEnemyRow(viewport, enemies.length);
    const targets = getAttackTargets(combat);
    return enemies.flatMap((enemy, index) => {
      const position = centers[index];
      if (!position) return [];
      return [{
        enemy,
        position,
        tokenRadius,
        width: plateWidth,
        isTargeted:
          combatActions.declaredAttackTargets.includes(enemy.instanceId) ||
          (selectedTargets?.some((target) => targets[target] === enemy) ?? false),
        moves: getEnemyMoves(enemy, combat, combatActions, hasAttack),
        isNameFocused: focusedDetailEnemyId === enemy.instanceId,
        focusedMoveId: focusedMove?.instanceId === enemy.instanceId ? focusedMove.moveId : undefined,
      }];
    });
  }, [combat, combatActions, enemies, focusedDetailEnemyId, focusedMove, hasAttack, selectedTargets, viewport]);

  const tokens = useMemo(() => cards.map(({ enemy, isTargeted }) => ({ enemy, isTargeted })), [cards]);

  const handleMove = useCallback((enemy: ClientCombatEnemy, move: EnemyMove) => {
    if (move.action) {
      sendAction(move.action);
      return;
    }
    const assignment = getEnemyDamage(enemy, combat, combatActions);
    if (!assignment) return;
    if (shouldOpenDamageAssignmentPanel(assignment, combatActions.thugsDamagePayment.length)) {
      setDamageQuestion({ phase, instanceId: enemy.instanceId, attackIndex: assignment.attackIndex });
    } else if (assignment.heroAction) {
      sendAction(assignment.heroAction);
    }
  }, [combat, combatActions, phase, sendAction]);

  return (
    <div data-testid="combat-overlay">
      <PixiScreenEffects activeEffect={effect} effectKey={count} />
      <CombatPhaseTrack
        phase={phase}
        isWon={combat.isCombatWon}
        activeFighterLabel={activeFighterLabel}
        isAtFortifiedSite={combat.isAtFortifiedSite}
        isWallFortified={combat.isWallFortified}
        isGhostlyAttack={combat.isGhostlyAttack}
      />
      {interactiveCombat && interactiveColorOptions.length > 0 && (
        <div
          className="interactive-combat-banner"
          role="region"
          aria-label="Interactive Combat Die Selection"
          data-testid="interactive-combat-picker"
        >
          <div className="interactive-combat-banner__title">
            Choose a secret spare mana die for this combat
          </div>
          <div className="interactive-combat-banner__options">
            {interactiveColorOptions.map(({ color, action }) => (
              <button
                key={color}
                type="button"
                className="interactive-combat-banner__choice"
                data-testid={`interactive-combat-color-${color}`}
                onClick={() => sendAction(action)}
              >
                <span className="interactive-combat-banner__color">
                  {formatInteractiveDieColor(color)}
                </span>
                <span className="interactive-combat-banner__effect">
                  {INTERACTIVE_DIE_EFFECTS[color] ?? "No effect, +0 Fame"}
                </span>
              </button>
            ))}
          </div>
        </div>
      )}
      {interactiveCombat && interactiveColorOptions.length === 0 && (
        <div
          className="interactive-combat-badge"
          role="status"
          data-testid="interactive-combat-status"
        >
          <span className="interactive-combat-badge__status">
            {interactiveCombat.revealStatus === "awaiting_selection"
              ? "Interactive Combat: Awaiting die"
              : interactiveCombat.revealStatus === "ruled_out_white"
                ? "Not White"
                : interactiveCombat.revealStatus === "ruled_out_red"
                  ? "Not Red"
                  : interactiveCombat.selectedColor
                    ? `${formatInteractiveDieColor(interactiveCombat.selectedColor)} (${INTERACTIVE_DIE_EFFECTS[interactiveCombat.selectedColor] ?? "No effect, +0 Fame"})`
                    : "Revealed"}
          </span>
          {interactiveCombat.revealStatus !== "revealed" &&
            state?.viewerPlayerId === interactiveCombat.overseerId &&
            interactiveCombat.selectedColor && (
              <span className="interactive-combat-badge__secret">
                Hidden choice: {formatInteractiveDieColor(interactiveCombat.selectedColor)}
              </span>
            )}
        </div>
      )}
      <PixiEnemyTokens enemies={tokens} onEnemyClick={setDetailEnemyId} />
      <PixiEnemyCard enemies={cards} onEnemyClick={setDetailEnemyId} onMove={handleMove} />

      {/* The enemies are drawn on the canvas. This is the same row for keyboards and screen readers. */}
      <ul className="visually-hidden" aria-label="Enemies">
        {cards.map(({ enemy, isTargeted, moves }) => (
          <li key={enemy.instanceId}>
            <button
              type="button"
              onClick={() => setDetailEnemyId(enemy.instanceId)}
              onFocus={() => setFocusedDetailEnemyId(enemy.instanceId)}
              onBlur={() => setFocusedDetailEnemyId((current) => (current === enemy.instanceId ? null : current))}
            >
              {describeEnemy(enemy, isTargeted)}
            </button>
            {moves.map((move) => (
              <button
                key={move.id}
                type="button"
                onClick={() => handleMove(enemy, move)}
                onFocus={() => setFocusedMove({ instanceId: enemy.instanceId, moveId: move.id })}
                onBlur={() => setFocusedMove(null)}
              >
                {`${move.label}: ${enemy.name}`}
              </button>
            ))}
          </li>
        ))}
      </ul>

      {detailEnemy && (
        <EnemyDetailPanel
          enemy={detailEnemy}
          markedLevels={getMarkedLeaderLevels(state?.factionLeaders, detailEnemy)}
          onClose={() => setDetailEnemyId(null)}
        />
      )}

      {damage && damagingEnemy && (
        <DamageAssignmentPanel
          enemyName={damagingEnemy.name}
          attackDamage={getAttackDamage(damagingEnemy, damage.attackIndex)}
          heroAction={damage.heroAction}
          unitActions={damage.unitActions}
          thugsPaymentActions={combatActions.thugsDamagePayment}
          onPayThugsInfluence={(action) => sendAction(action)}
          onSendAction={(action) => {
            // A refused dispatch (another answer still in flight) leaves the question open.
            if (sendAction(action) === false) return;
            // The hero takes all that is left; a unit may leave some for the next answer.
            if (action === damage.heroAction) setDamageQuestion(null);
          }}
          onCancel={() => setDamageQuestion(null)}
        />
      )}

      {!damage && unmatchedDamage && (
        <DamageAssignmentPanel
          heroAction={unmatchedDamage.heroAction}
          unitActions={unmatchedDamage.unitActions}
          thugsPaymentActions={combatActions.thugsDamagePayment}
          onPayThugsInfluence={(action) => sendAction(action)}
          onSendAction={(action) => sendAction(action)}
        />
      )}
    </div>
  );
}
