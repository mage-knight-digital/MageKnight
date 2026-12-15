/**
 * CombatOverlay - a fight, in front of the landscape.
 *
 * The enemies stand in a row under the phase track, each with the moves you can
 * make against it. What your cards add up to, and the way on to the next phase,
 * stay on the turn plate where they are the rest of the game.
 */

import { useCallback, useMemo, useState } from "react";
import {
  COMBAT_PHASE_ASSIGN_DAMAGE,
  COMBAT_PHASE_ATTACK,
  COMBAT_PHASE_BLOCK,
  COMBAT_PHASE_RANGED_SIEGE,
  type CombatPhase,
} from "@mage-knight/shared";
import type { ClientCombatEnemy, ClientCombatState } from "../../rust/types";
import { useCombatActions } from "../../hooks/useCombatActions";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { useViewport } from "../../hooks/useViewport";
import type { EnemyDamageAssignment } from "../../rust/legalActionUtils";
import { CombatPhaseTrack } from "./CombatPhaseTrack";
import { getEnemyRow } from "./combatLayout";
import { DamageAssignmentPanel } from "./DamageAssignmentPanel";
import { EnemyDetailPanel } from "./EnemyDetailPanel";
import { getAttackDamage, getAttackTargets, getEnemyDamage, getEnemyMoves, getUnmatchedDamage, type EnemyMove } from "./enemyMoves";
import { PixiEnemyCard, type EnemyCardData } from "./PixiEnemyCard";
import { PixiEnemyTokens } from "./PixiEnemyTokens";
import { PixiScreenEffects } from "./PixiScreenEffects";
import { useCombatEffects } from "./useCombatEffects";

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

function describeEnemy(enemy: ClientCombatEnemy, isTargeted: boolean): string {
  if (enemy.isDefeated) return `${enemy.name}, defeated`;
  if (isTargeted) return `${enemy.name}, your target`;
  return enemy.isBlocked ? `${enemy.name}, blocked` : enemy.name;
}

function isCombatWon(phase: CombatPhase, enemies: readonly ClientCombatEnemy[]): boolean {
  if (!enemies.some((enemy) => !enemy.isVolkare)) return false;
  return enemies.every((enemy) => {
    if (!enemy.isVolkare) return enemy.isDefeated;
    switch (phase) {
      case COMBAT_PHASE_RANGED_SIEGE:
      case COMBAT_PHASE_ATTACK:
        return true;
      case COMBAT_PHASE_BLOCK:
        return enemy.isBlocked || enemy.isAttackCancelled;
      case COMBAT_PHASE_ASSIGN_DAMAGE:
        return (
          enemy.isBlocked ||
          enemy.isAttackCancelled ||
          (Boolean(enemy.attacksDamageRemaining?.length) &&
            enemy.attacksDamageRemaining!.every((attack) => attack.remainingDamage === 0))
        );
    }
  });
}

export function CombatOverlay({ combat }: CombatOverlayProps) {
  const { enemies, phase } = combat;
  const { sendAction, legalActions } = useGame();
  const player = useMyPlayer();
  const combatActions = useCombatActions();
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
      <CombatPhaseTrack phase={phase} isWon={isCombatWon(phase, combat.enemies)} />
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

      {detailEnemy && <EnemyDetailPanel enemy={detailEnemy} onClose={() => setDetailEnemyId(null)} />}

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
