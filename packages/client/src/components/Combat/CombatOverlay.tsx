/**
 * CombatOverlay - a fight, in front of the landscape.
 *
 * The enemies stand in a row under the phase track, each with the moves you can
 * make against it. What your cards add up to, and the way on to the next phase,
 * stay on the turn plate where they are the rest of the game.
 */

import { memo, useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { COMBAT_PHASE_ASSIGN_DAMAGE, TIME_OF_DAY_NIGHT } from "@mage-knight/shared";
import type { ClientCombatEnemy, ClientCombatState, ClientFactionLeaderState } from "../../rust/types";
import { useCombatActions } from "../../hooks/useCombatActions";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { useTopHudGap } from "../../hooks/useTopHudGap";
import { useViewport } from "../../hooks/useViewport";
import { CARD_FAN_BASE_SCALE } from "../../utils/cardFanLayout";
import { observeElementsResize } from "../../utils/observeResize";
import { publishCombatEnemyControlsBottom } from "../../utils/combatLayoutSync";
import { getPlayedCardTrayTopY } from "../Hand/playedCards";
import { getCardStageRect } from "../CardInteraction/cardStageGeometry";
import { CardInteractionContext } from "../CardInteraction/CardInteractionContext";
import {
  CARD_INTERACTION_CLOSE_MENU,
  CARD_INTERACTION_STATE_ACTION_SELECT,
  CARD_INTERACTION_STATE_IDLE,
} from "../CardInteraction/types";
import {
  extractInteractiveCombatColorActions,
  type EnemyDamageAssignment,
} from "../../rust/legalActionUtils";
import { CombatPhaseTrack } from "./CombatPhaseTrack";
import {
  ENEMY_CONTROLS_BOTTOM_GAP,
  estimatePhaseTrackBottom,
  getEnemyRow,
} from "./combatLayout";
import { DamageAssignmentPanel } from "./DamageAssignmentPanel";
import { EnemyDetailPanel } from "./EnemyDetailPanel";
import { computeTotalIncomingDamage, getEnemyStatusMathReadout } from "./combatMathPreview";
import { getAttackDamage, getAttackTargets, getEnemyDamage, getEnemyMoves, getUnmatchedDamage, type EnemyMove } from "./enemyMoves";
import {
  estimateEnemyPlateHeight,
  getEnemyTraitTags,
  PixiEnemyCard,
  type EnemyCardData,
  type HoveredEnemyMove,
} from "./PixiEnemyCard";
import { PixiEnemyTokens, type HoveredTokenPreview } from "./PixiEnemyTokens";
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
  readonly isOfferViewVisible?: boolean;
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

export const CombatOverlay = memo(function CombatOverlay({
  combat,
  isOfferViewVisible = false,
}: CombatOverlayProps) {
  const { enemies, phase } = combat;
  const { state, sendAction, legalActions } = useGame();
  const cardInteraction = useContext(CardInteractionContext);
  const cardInteractionState = cardInteraction?.state ?? { type: CARD_INTERACTION_STATE_IDLE };
  const cardInteractionDispatch = cardInteraction?.dispatch;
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
  const { effect, count, justDefeatedIds, justBlockedIds, fameDelta } = useCombatEffects(combat);

  const [detailEnemyId, setDetailEnemyId] = useState<string | null>(null);
  const [focusedDetailEnemyId, setFocusedDetailEnemyId] = useState<string | null>(null);
  const [focusedMove, setFocusedMove] = useState<FocusedMove | null>(null);
  const [measuredPhaseBottom, setMeasuredPhaseBottom] = useState<number | null>(null);
  const [measuredLowerChromeTop, setMeasuredLowerChromeTop] = useState<number | null>(null);
  const [measuredRoundBoard, setMeasuredRoundBoard] = useState<{
    readonly right: number;
    readonly bottom: number;
  } | null>(null);
  const phaseTrackRef = useRef<HTMLElement | null>(null);
  const hoveredTokenBridgeRef = useRef<((target: HoveredTokenPreview | null) => void) | null>(null);
  const hoveredPointerMoveRef = useRef<HoveredEnemyMove | null>(null);
  const detailEnemy = enemies.find((enemy) => enemy.instanceId === detailEnemyId);

  // Measure CombatPhaseTrack, RoundBoard, and lower corner-plate tabs dynamically so enemy tokens
  // always clear top HUD and enemy buttons stay >= 12px clear of late-game 6-skill HeroMat tabs.
  useEffect(() => {
    const el = phaseTrackRef.current;
    if (!el) return;
    const update = () => {
      const bottom = Math.ceil(el.getBoundingClientRect().bottom);
      if (bottom > 0) setMeasuredPhaseBottom((prev) => (prev === bottom ? prev : bottom));
      if (typeof document !== "undefined") {
        let minTop = Infinity;
        for (const selector of [".hero-mat__tabs", ".hero-mat", ".activity-feed__toggle", ".turn-plate"]) {
          const chrome = document.querySelector(selector);
          if (!chrome) continue;
          const rect = chrome.getBoundingClientRect();
          if (rect.height > 0 && rect.top > 0 && rect.top < viewport.height) {
            minTop = Math.min(minTop, Math.floor(rect.top));
          }
        }
        const nextLower = Number.isFinite(minTop) ? minTop : null;
        setMeasuredLowerChromeTop((prev) => (prev === nextLower ? prev : nextLower));

        let rbRight = 0;
        let rbBottom = 0;
        for (const selector of [".round-board__plate", ".round-board__utils"]) {
          const rbEl = document.querySelector(selector);
          if (!rbEl) continue;
          const rect = rbEl.getBoundingClientRect();
          if (rect.width > 0 && rect.height > 0 && rect.top < 140) {
            rbRight = Math.max(rbRight, Math.ceil(rect.right));
            rbBottom = Math.max(rbBottom, Math.ceil(rect.bottom));
          }
        }
        const nextRb = rbRight > 0 && rbBottom > 0 ? { right: rbRight, bottom: rbBottom } : null;
        setMeasuredRoundBoard((prev) =>
          prev?.right === nextRb?.right && prev?.bottom === nextRb?.bottom ? prev : nextRb,
        );
      }
    };
    update();
    const rafId = typeof window !== "undefined" ? window.requestAnimationFrame(update) : null;
    const observed: (Element | null)[] = [el];
    if (typeof document !== "undefined") {
      for (const selector of [
        ".hero-mat",
        ".hero-mat__tabs",
        ".turn-plate",
        ".activity-feed__toggle",
        ".round-board__plate",
        ".round-board__utils",
      ]) {
        observed.push(document.querySelector(selector));
      }
    }
    const stopObserving = observeElementsResize(observed, update);
    return () => {
      if (rafId !== null && typeof window !== "undefined") window.cancelAnimationFrame(rafId);
      stopObserving();
    };
  }, [phase, combat.isCombatWon, combat.isAtFortifiedSite, combat.isWallFortified, activeFighterLabel, player?.skills.length, viewport.width, viewport.height]);

  // Mutual exclusion: dismiss an open EnemyDetailPanel if the player opens CardStage.
  const prevCardStateTypeRef = useRef(cardInteractionState.type);
  useEffect(() => {
    const prev = prevCardStateTypeRef.current;
    prevCardStateTypeRef.current = cardInteractionState.type;
    if (
      prev !== CARD_INTERACTION_STATE_ACTION_SELECT &&
      cardInteractionState.type === CARD_INTERACTION_STATE_ACTION_SELECT &&
      detailEnemyId !== null
    ) {
      setDetailEnemyId(null);
    }
  }, [cardInteractionState.type, detailEnemyId]);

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

  // Mutual exclusion: close CardStage (only before an action is sent) and DamageAssignmentPanel when opening EnemyDetailPanel.
  const handleOpenEnemyDetail = useCallback((instanceId: string) => {
    if (cardInteractionState.type === CARD_INTERACTION_STATE_ACTION_SELECT) {
      cardInteractionDispatch?.({ type: CARD_INTERACTION_CLOSE_MENU });
    }
    setDamageQuestion(null);
    setDetailEnemyId(instanceId);
  }, [cardInteractionState.type, cardInteractionDispatch]);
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
  // Mutual exclusion: never stack EnemyDetailPanel underneath an active DamageAssignmentPanel.
  const isDamagePanelOpen = Boolean((damage && damagingEnemy) || (!damage && unmatchedDamage));
  const visibleDetailEnemy = isDamagePanelOpen ? undefined : detailEnemy;

  // Targets still being picked are numbered; declared ones are named.
  const selectedTargets = combatActions.isSelectingTargets ? player?.pending?.selected : undefined;

  const combatAccumulator = player?.combatAccumulator;
  const attack = combatAccumulator?.attack;
  const hasAttack = !attack || attack.ranged + attack.siege + attack.normal > 0;
  const isCardStageOpen = cardInteractionState.type !== CARD_INTERACTION_STATE_IDLE;
  const hasPlayedCards = (player?.playArea?.length ?? 0) > 0;

  const { row, cards, enemyControlsBottomY } = useMemo(() => {
    const targets = getAttackTargets(combat);
    const eligibleSet = new Set(combat.eligibleAttackTargets ?? []);
    const phaseTrackBottom = measuredPhaseBottom ?? estimatePhaseTrackBottom(viewport);
    const readyHandTop = viewport.height - Math.round(viewport.height * CARD_FAN_BASE_SCALE);
    const baseLowerTop = isCardStageOpen
      ? getCardStageRect(viewport, { inCombat: true }).top
      : hasPlayedCards
        ? Math.min(readyHandTop, getPlayedCardTrayTopY(viewport, "ready"))
        : readyHandTop;
    const baseLimit = baseLowerTop - ENEMY_CONTROLS_BOTTOM_GAP;
    const chromeLimit =
      !isCardStageOpen && measuredLowerChromeTop !== null
        ? measuredLowerChromeTop - 12
        : Infinity;
    const bottomLimit = Math.max(phaseTrackBottom + 120, Math.min(baseLimit, chromeLimit));
    const estimatedPlateWidth =
      enemies.length > 1
        ? Math.min(216, Math.floor((viewport.width * 0.94 - 8 * (enemies.length - 1)) / enemies.length))
        : 216;

    const prepared = enemies.map((enemy) => {
      const moves = getEnemyMoves(enemy, combat, combatActions, hasAttack, combatAccumulator, selectedTargets);
      const hasInteractiveMathMove = moves.some((move) => move.preview !== undefined);
      const activeDamage =
        phase === COMBAT_PHASE_ASSIGN_DAMAGE ? getEnemyDamage(enemy, combat, combatActions) : null;
      const statusReadout = getEnemyStatusMathReadout(
        enemy,
        combat,
        combatAccumulator,
        hasInteractiveMathMove,
        selectedTargets,
        targets,
        activeDamage?.attackIndex,
      );
      const isEligibleTarget = combat.eligibleAttackTargets
        ? eligibleSet.has(enemy.instanceId)
        : undefined;
      const traitTags = getEnemyTraitTags({
        enemy,
        phase,
        isAtFortifiedSite: combat.isAtFortifiedSite,
        isWallFortified: combat.isWallFortified,
        isEligibleTarget,
        statusReadout,
      });
      return {
        enemy,
        isTargeted:
          combatActions.declaredAttackTargets.includes(enemy.instanceId) ||
          (selectedTargets?.some((target) => targets[target] === enemy) ?? false),
        isEligibleTarget,
        moves,
        statusReadout,
        precomputedTraitTags: traitTags,
      };
    });
    const fullReserve = Math.max(
      96,
      ...prepared.map((item) =>
        estimateEnemyPlateHeight({
          ...item,
          phase,
          isAtFortifiedSite: combat.isAtFortifiedSite,
          isWallFortified: combat.isWallFortified,
          plateWidth: estimatedPlateWidth,
          isCompact: false,
        }),
      ),
    );
    const initialRow = getEnemyRow(viewport, enemies.length, {
      phaseTrackBottom,
      roundBoardBottom: measuredRoundBoard?.bottom,
      roundBoardRight: measuredRoundBoard?.right,
      bottomLimit,
      plateReserveHeight: fullReserve,
    });
    // Lock compact mode once triggered by fullReserve so shrinking plateReserveHeight
    // on the second pass never flips plates back to tall height (1024x768 kiss bug).
    const useCompact = initialRow.isCompact;
    const finalReserve = useCompact
      ? Math.max(
          84,
          ...prepared.map((item) =>
            estimateEnemyPlateHeight({
              ...item,
              phase,
              isAtFortifiedSite: combat.isAtFortifiedSite,
              isWallFortified: combat.isWallFortified,
              plateWidth: initialRow.plateWidth,
              isCompact: true,
            }),
          ),
        )
      : fullReserve;
    const finalRow = useCompact
      ? getEnemyRow(viewport, enemies.length, {
          phaseTrackBottom,
          roundBoardBottom: measuredRoundBoard?.bottom,
          roundBoardRight: measuredRoundBoard?.right,
          bottomLimit,
          plateReserveHeight: finalReserve,
        })
      : initialRow;

    let maxControlsBottom = phaseTrackBottom;
    const cardList: EnemyCardData[] = prepared.flatMap((item, index) => {
      const position = finalRow.centers[index];
      if (!position) return [];
      const plateHeight = estimateEnemyPlateHeight({
        ...item,
        phase,
        isAtFortifiedSite: combat.isAtFortifiedSite,
        isWallFortified: combat.isWallFortified,
        plateWidth: finalRow.plateWidth,
        isCompact: useCompact,
      });
      maxControlsBottom = Math.max(
        maxControlsBottom,
        Math.ceil(position.y + finalRow.tokenRadius + plateHeight),
      );
      return [{
        enemy: item.enemy,
        position,
        tokenRadius: finalRow.tokenRadius,
        width: finalRow.plateWidth,
        isTargeted: item.isTargeted,
        isCompact: useCompact,
        phase,
        isAtFortifiedSite: combat.isAtFortifiedSite,
        isWallFortified: combat.isWallFortified,
        isEligibleTarget: item.isEligibleTarget,
        moves: item.moves,
        statusReadout: item.statusReadout,
        isNameFocused: focusedDetailEnemyId === item.enemy.instanceId,
        focusedMoveId: focusedMove?.instanceId === item.enemy.instanceId ? focusedMove.moveId : undefined,
      }];
    });
    return { row: finalRow, cards: cardList, enemyControlsBottomY: maxControlsBottom };
  }, [combat, combatAccumulator, combatActions, enemies, focusedDetailEnemyId, focusedMove, hasAttack, hasPlayedCards, isCardStageOpen, measuredLowerChromeTop, measuredPhaseBottom, measuredRoundBoard, phase, selectedTargets, viewport]);

  const tokens = useMemo(() => cards.map(({ enemy, isTargeted }) => ({ enemy, isTargeted })), [cards]);

  // Publish enemy controls bottom immediately via shared O(1) pub/sub so PixiFloatingHand,
  // ActivityFeed, and UnifiedCardMenu update live on resize without document.body MutationObservers.
  useLayoutEffect(() => {
    publishCombatEnemyControlsBottom(enemyControlsBottomY);
  }, [enemyControlsBottomY]);

  useEffect(() => {
    return () => {
      publishCombatEnemyControlsBottom(null);
    };
  }, []);

  const focusedTokenPreview = useMemo<HoveredTokenPreview | null>(() => {
    if (isCardStageOpen || !focusedMove) return null;
    const card = cards.find((c) => c.enemy.instanceId === focusedMove.instanceId);
    const move = card?.moves.find((m) => m.id === focusedMove.moveId);
    if (!move) return null;
    return { instanceId: focusedMove.instanceId, tone: move.preview?.tone };
  }, [isCardStageOpen, focusedMove, cards]);

  const isCardStageOpenRef = useRef(isCardStageOpen);
  const focusedTokenPreviewRef = useRef(focusedTokenPreview);
  useEffect(() => {
    isCardStageOpenRef.current = isCardStageOpen;
    focusedTokenPreviewRef.current = focusedTokenPreview;
    if (isCardStageOpen) {
      hoveredPointerMoveRef.current = null;
      hoveredTokenBridgeRef.current?.(null);
    } else if (hoveredPointerMoveRef.current) {
      const m = hoveredPointerMoveRef.current;
      hoveredTokenBridgeRef.current?.({ instanceId: m.instanceId, tone: m.tone });
    }
  }, [isCardStageOpen, focusedTokenPreview]);

  // Imperatively push pointer hover highlights straight to PixiEnemyTokens without re-rendering CombatOverlay.
  const handleMoveHover = useCallback((hovered: HoveredEnemyMove | null) => {
    hoveredPointerMoveRef.current = hovered;
    if (isCardStageOpenRef.current) {
      hoveredTokenBridgeRef.current?.(null);
      return;
    }
    if (hovered) {
      hoveredTokenBridgeRef.current?.({ instanceId: hovered.instanceId, tone: hovered.tone });
    } else {
      hoveredTokenBridgeRef.current?.(focusedTokenPreviewRef.current);
    }
  }, []);

  const handleMove = useCallback((enemy: ClientCombatEnemy, move: EnemyMove) => {
    if (move.action) {
      sendAction(move.action);
      return;
    }
    const assignment = getEnemyDamage(enemy, combat, combatActions);
    if (!assignment) return;
    if (shouldOpenDamageAssignmentPanel(assignment, combatActions.thugsDamagePayment.length)) {
      setDetailEnemyId(null);
      setDamageQuestion({ phase, instanceId: enemy.instanceId, attackIndex: assignment.attackIndex });
    } else if (assignment.heroAction) {
      sendAction(assignment.heroAction);
    }
  }, [combat, combatActions, phase, sendAction]);

  const incomingDamage = useMemo(() => {
    if (phase !== COMBAT_PHASE_ASSIGN_DAMAGE || combat.isCombatWon) return null;
    const summary = computeTotalIncomingDamage(combat);
    return summary.totalDamage > 0 ? summary : null;
  }, [phase, combat]);

  const topHud = useTopHudGap(Boolean(interactiveCombat));
  const interactiveTopY = (measuredPhaseBottom ?? estimatePhaseTrackBottom(viewport)) + 8;
  const interactiveBannerStyle = {
    top: `${interactiveTopY}px`,
    left: `${topHud.gap.center}px`,
    maxWidth: `${topHud.gap.width}px`,
  };

  return (
    <div data-testid="combat-overlay" data-enemy-controls-bottom={enemyControlsBottomY}>
      <PixiScreenEffects activeEffect={effect} effectKey={count} />
      <CombatPhaseTrack
        phase={phase}
        isWon={combat.isCombatWon}
        activeFighterLabel={activeFighterLabel}
        isAtFortifiedSite={combat.isAtFortifiedSite}
        isWallFortified={combat.isWallFortified}
        isGhostlyAttack={combat.isGhostlyAttack}
        incomingDamage={incomingDamage}
        isOfferViewVisible={isOfferViewVisible}
        trackRef={phaseTrackRef}
      />
      {interactiveCombat && interactiveColorOptions.length > 0 && (
        <div
          className="interactive-combat-banner"
          style={interactiveBannerStyle}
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
          style={interactiveBannerStyle}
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
      <PixiEnemyTokens
        enemies={tokens}
        row={row}
        onEnemyClick={handleOpenEnemyDetail}
        justDefeatedIds={justDefeatedIds}
        justBlockedIds={justBlockedIds}
        fameDelta={fameDelta}
        effectKey={count}
        hoveredTarget={focusedTokenPreview}
        hoveredBridgeRef={hoveredTokenBridgeRef}
      />
      <PixiEnemyCard
        enemies={cards}
        isNight={state?.timeOfDay === TIME_OF_DAY_NIGHT}
        onEnemyClick={handleOpenEnemyDetail}
        onMove={handleMove}
        onMoveHover={handleMoveHover}
      />

      {/* The enemies are drawn on the canvas. This is the same row for keyboards and screen readers. */}
      <ul className="visually-hidden" aria-label="Enemies">
        {cards.map(({ enemy, isTargeted, moves, statusReadout }) => (
          <li key={enemy.instanceId}>
            <button
              type="button"
              onClick={() => handleOpenEnemyDetail(enemy.instanceId)}
              onFocus={() => setFocusedDetailEnemyId(enemy.instanceId)}
              onBlur={() => setFocusedDetailEnemyId((current) => (current === enemy.instanceId ? null : current))}
            >
              {describeEnemy(enemy, isTargeted)}
            </button>
            {statusReadout && <span>{statusReadout.label}</span>}
            {moves.map((move) => (
              <button
                key={move.id}
                type="button"
                onClick={() => handleMove(enemy, move)}
                onFocus={() => setFocusedMove({ instanceId: enemy.instanceId, moveId: move.id })}
                onBlur={() => setFocusedMove(null)}
              >
                {move.preview
                  ? `${move.label}: ${enemy.name} (${move.preview.label})`
                  : `${move.label}: ${enemy.name}`}
              </button>
            ))}
          </li>
        ))}
      </ul>

      {visibleDetailEnemy && (
        <EnemyDetailPanel
          enemy={visibleDetailEnemy}
          markedLevels={getMarkedLeaderLevels(state?.factionLeaders, visibleDetailEnemy)}
          onClose={() => setDetailEnemyId(null)}
        />
      )}

      {damage && damagingEnemy && (
        <DamageAssignmentPanel
          enemyName={damagingEnemy.name}
          attackDamage={getAttackDamage(damagingEnemy, damage.attackIndex)}
          priorWoundsThisCombat={combat.woundsThisCombat}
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
          priorWoundsThisCombat={combat.woundsThisCombat}
          heroAction={unmatchedDamage.heroAction}
          unitActions={unmatchedDamage.unitActions}
          thugsPaymentActions={combatActions.thugsDamagePayment}
          onPayThugsInfluence={(action) => sendAction(action)}
          onSendAction={(action) => sendAction(action)}
        />
      )}
    </div>
  );
});
