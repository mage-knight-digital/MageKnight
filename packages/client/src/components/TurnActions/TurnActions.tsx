import { memo, useEffect, useState, useMemo, type ReactNode, type Ref } from "react";
import {
  CARD_WOUND,
  COMBAT_PHASE_ASSIGN_DAMAGE,
  COMBAT_PHASE_ATTACK,
  COMBAT_PHASE_BLOCK,
  COMBAT_PHASE_RANGED_SIEGE,
  HERO_NAMES,
  type CombatPhase,
  type HeroId,
} from "@mage-knight/shared";
import { assetUrl } from "../../assets/assetPaths";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { useIsMyTurn } from "../../hooks/useIsMyTurn";
import {
  useGameIntro,
  UI_REVEAL_TIMING,
} from "../../contexts/GameIntroContext";
import {
  extractBlockActions,
  extractSiteActions,
  extractSubsetSelectOptions,
  extractTurnOptions,
  findAction,
  getBlockedSiteInteractionReason,
  getCurrentSite,
  type TurnOptions,
} from "../../rust/legalActionUtils";
import {
  ACTION_RESOLVE_ATTACK,
  ACTION_SUBSET_CONFIRM,
  PVP_PHASE_DEFENDER_ATTENDANCE,
  PVP_SUB_PHASE_ASSIGN_DAMAGE,
  PVP_SUB_PHASE_ATTACK,
  PVP_SUB_PHASE_BLOCK,
  type ClientCombatAccumulator,
  type ClientCombatState,
  type ClientPlayer,
  type ClientPvpCombatState,
  type LegalAction,
} from "../../rust/types";
import { DeckDiscardIndicator } from "../Hand/DeckDiscardIndicator";
import type { OfferPane } from "../OfferView";
import { computeEffectiveParleyInfluence, hasUnspentParleyPurchases } from "../SiteParley";
import { TableGlyph, TABLE_GLYPH_HEAL, TABLE_GLYPH_REST, TABLE_GLYPH_UNDO } from "../TableGlyph";
import { playSound } from "../../utils/audioManager";
import { CombatMoves } from "./CombatMoves";
import { FactionTokenControls } from "./FactionTokenControls";
import { FreeMoves } from "./FreeMoves";
import { MagicalSealControls } from "./MagicalSealControls";
import { TurnTally } from "./TurnTally";
import "./TurnActions.css";

const END_TURN_ICON_URL = assetUrl("icons/end_turn.png");

export interface TurnActionsProps {
  /** Callback to open the healing allocation overlay */
  onOpenHealing?: () => void;
  /** Lays an offer out over the map, for recruiting and buying at a site */
  onOpenOffer?: (pane: OfferPane) => void;
  /** The offers are on show, so the site's moves make way for the prices beside the plate */
  areOffersOpen?: boolean;
  /** True when the diegetic SiteParleyTray is expanded (omits duplicate site commerce buttons in FreeMoves). */
  isParleyTrayVisible?: boolean;
  /** The chronicle, which hangs on the plate's top edge */
  chronicle?: ReactNode;
  /** Receives the slot where CooperativeAssaultOverlay and VolkareCoopOverlay put their buttons */
  assaultLauncherRef?: Ref<HTMLDivElement>;
  /** Active opponent player displayed read-only when Spectator mode is set to Watching <Hero>. */
  spectatedPlayer?: ClientPlayer | null;
}

export interface TurnSealState {
  readonly action?: LegalAction;
  readonly label: string;
  readonly title: string;
  readonly disabled: boolean;
  /** Quiet antique bronze demotion when advancing phase would leave usable Block/Attack unspent. */
  readonly isDemoted?: boolean;
}

/**
 * Derive the primary turn-ending seal button state from legal actions.
 * Routes forced ForfeitTurn when present and otherwise EndTurn.
 */
export function resolveTurnSealState(
  turnOptions: TurnOptions,
  isMyTurn: boolean,
  hasTactic: boolean,
  hasUnspentParley = false,
  isFinalTurn = false,
): TurnSealState {
  const isForfeit = turnOptions.canForfeitTurn && turnOptions.forfeitTurnAction != null;
  const action = isForfeit ? turnOptions.forfeitTurnAction : turnOptions.endTurnAction;
  const disabled = !isMyTurn || !hasTactic || action == null;
  const isDemoted = !isForfeit && !disabled && hasUnspentParley;
  const label = isForfeit ? "Forfeit" : isFinalTurn ? "End Final Turn" : "End Turn";
  return {
    action,
    label,
    title: isForfeit
      ? "Forfeit your turn"
      : isDemoted
        ? "You can still spend Influence here. End your turn"
        : isFinalTurn
          ? "End your final turn of this round"
          : "End your turn",
    disabled,
    ...(isDemoted ? { isDemoted: true } : {}),
  };
}

type SealWords = Pick<TurnSealState, "label" | "title">;

/** Combat moves on through the same button, named after what comes next. */
const PHASE_SEALS: Record<CombatPhase, SealWords> = {
  [COMBAT_PHASE_RANGED_SIEGE]: { label: "On to block", title: "Finish ranged and siege attacks" },
  [COMBAT_PHASE_BLOCK]: { label: "On to damage", title: "Finish blocking" },
  [COMBAT_PHASE_ASSIGN_DAMAGE]: { label: "On to attack", title: "Finish taking damage" },
  [COMBAT_PHASE_ATTACK]: { label: "End combat", title: "Finish attacking and end the combat" },
};
const CONFIRM_TARGETS_SEAL: SealWords = { label: "Confirm targets", title: "Attack the enemies you picked" };
const RESOLVE_ATTACK_SEAL: SealWords = { label: "Strike", title: "You have enough attack to defeat your target" };

export interface CombatSealState extends TurnSealState {
  /** The phase can also be ended while an attack is under way; that moves to a plain button. */
  readonly phaseMove?: { readonly label: string; readonly action: LegalAction };
}

/**
 * True when the player holds unspent Block or Attack points AND can legally apply them
 * against at least one living enemy in the current combat phase.
 */
export function hasUnusedCombatPoints(
  combat: ClientCombatState | null | undefined,
  legalActions: LegalAction[],
  accumulator: ClientCombatAccumulator | undefined,
): boolean {
  if (!combat || !accumulator || combat.isCombatWon) return false;
  if (combat.phase === COMBAT_PHASE_BLOCK) {
    return accumulator.block > 0 && extractBlockActions(legalActions).length > 0;
  }
  if (combat.phase === COMBAT_PHASE_RANGED_SIEGE) {
    return (
      accumulator.attack.ranged + accumulator.attack.siege > 0 &&
      (findAction(legalActions, ACTION_RESOLVE_ATTACK) !== undefined ||
        extractSubsetSelectOptions(legalActions).length > 0)
    );
  }
  if (combat.phase === COMBAT_PHASE_ATTACK) {
    return (
      accumulator.attack.normal + accumulator.attack.ranged + accumulator.attack.siege > 0 &&
      (findAction(legalActions, ACTION_RESOLVE_ATTACK) !== undefined ||
        extractSubsetSelectOptions(legalActions).length > 0)
    );
  }
  return false;
}

/** An attack under way comes before moving on: pick, strike, then the next phase. */
export function resolveCombatSealState(
  phase: CombatPhase,
  legalActions: LegalAction[],
  isMyTurn: boolean,
  isWon = false,
  hasUnusedPoints = false,
): CombatSealState {
  const endPhase = extractTurnOptions(legalActions).endCombatPhaseAction;
  const strike = findAction(legalActions, ACTION_RESOLVE_ATTACK);
  const confirm = findAction(legalActions, ACTION_SUBSET_CONFIRM);
  const attack = strike ?? confirm;
  const phaseSeal = isWon ? PHASE_SEALS[COMBAT_PHASE_ATTACK] : PHASE_SEALS[phase];
  if (!attack) {
    const isDemoted = !isWon && hasUnusedPoints && isMyTurn && endPhase != null;
    return {
      label: phaseSeal.label,
      title: isDemoted ? `Unused points. ${phaseSeal.title}` : phaseSeal.title,
      action: endPhase,
      disabled: !isMyTurn || endPhase == null,
      ...(isDemoted ? { isDemoted: true } : {}),
    };
  }
  return {
    ...(strike ? RESOLVE_ATTACK_SEAL : CONFIRM_TARGETS_SEAL),
    action: attack,
    disabled: !isMyTurn,
    phaseMove: endPhase && isMyTurn ? { label: phaseSeal.label, action: endPhase } : undefined,
  };
}

/** Primary turn seal mapping during active PvP Ranged/Siege and Melee phases. */
export function resolvePvpCombatSealState(
  pvpCombat: ClientPvpCombatState,
  legalActions: LegalAction[],
  isMyTurn: boolean,
): CombatSealState | null {
  if (pvpCombat.phase === PVP_PHASE_DEFENDER_ATTENDANCE) return null;
  const endPhase = extractTurnOptions(legalActions).endCombatPhaseAction;
  const resolveAttack = findAction(legalActions, ACTION_RESOLVE_ATTACK);

  if (pvpCombat.subPhase === PVP_SUB_PHASE_ATTACK) {
    if (resolveAttack) {
      return {
        label: "Declare Attack",
        title: "Commit your accumulated attack against your opponent",
        action: resolveAttack,
        disabled: !isMyTurn,
        phaseMove: endPhase && isMyTurn ? { label: "Pass Attack", action: endPhase } : undefined,
      };
    }
    return {
      label: "Pass Attack",
      title: "Pass this attack window",
      action: endPhase,
      disabled: !isMyTurn || endPhase == null,
    };
  }
  if (pvpCombat.subPhase === PVP_SUB_PHASE_BLOCK) {
    return {
      label: "Finish Blocking",
      title: "Commit your block against the incoming attack",
      action: endPhase,
      disabled: !isMyTurn || endPhase == null,
    };
  }
  if (pvpCombat.subPhase === PVP_SUB_PHASE_ASSIGN_DAMAGE) {
    return {
      label: "Finish Damage",
      title: "Finish assigning damage and swap roles",
      action: endPhase,
      disabled: !isMyTurn || endPhase == null,
    };
  }
  return null;
}

export interface TurnSealButtonProps {
  readonly sealState: TurnSealState;
  readonly epoch: number;
  readonly className?: string;
  readonly onDispatch: (action: LegalAction, actionEpoch: number) => void;
}

export function TurnSealButton({
  sealState,
  epoch,
  className = "end-turn-seal",
  onDispatch,
}: TurnSealButtonProps) {
  return (
    <button
      className={className}
      onClick={() => {
        if (!sealState.disabled && sealState.action) {
          playSound("turnSeal");
          onDispatch(sealState.action, epoch);
        }
      }}
      disabled={sealState.disabled}
      type="button"
      data-testid="end-turn-btn"
      data-demoted={sealState.isDemoted ? "true" : undefined}
      title={sealState.title}
    >
      <img className="end-turn-seal__icon" src={END_TURN_ICON_URL} alt="" />
      <span className="end-turn-seal__text">{sealState.label}</span>
    </button>
  );
}

export const TurnActions = memo(function TurnActions({
  onOpenHealing,
  onOpenOffer,
  areOffersOpen = false,
  isParleyTrayVisible = false,
  chronicle,
  assaultLauncherRef,
  spectatedPlayer = null,
}: TurnActionsProps = {}) {
  const { state, sendAction, legalActions, epoch } = useGame();
  const myPlayer = useMyPlayer();
  const isSpectating = spectatedPlayer !== null;
  const player = spectatedPlayer ?? myPlayer;
  const { isIntroComplete } = useGameIntro();

  const isMyTurn = useIsMyTurn();
  // Must check player exists AND has a tactic (not null/undefined)
  const hasTactic = player != null && player.selectedTactic != null;
  // Combat Drills start without a selected tactic; keep TurnPlate & combat seal visible whenever fighting or spectating.
  const inCombat = state?.combat != null;
  const shouldShowPlate = isSpectating || hasTactic || inCombat;

  // Derive turn options from legalActions
  const turnOptions: TurnOptions = useMemo(
    () => extractTurnOptions(legalActions),
    [legalActions]
  );
  const siteActions = useMemo(
    () => extractSiteActions(legalActions),
    [legalActions]
  );
  const canOpenHealing =
    Boolean(onOpenHealing) &&
    isMyTurn &&
    (siteActions.canHealAtSite || siteActions.spendHealingUnitActions.length > 0);

  // Animate the End Turn seal once when the player selects their first tactic outside combat.
  // Never gate TurnTally, action buttons, or the seal behind isIntroComplete: the moment the
  // plate mounts, all contents render cohesively so there is zero hollow-box void.
  const alreadyVisibleOnMount = (isIntroComplete && hasTactic) || inCombat;
  const [hasAnimatedSeal, setHasAnimatedSeal] = useState(
    () => alreadyVisibleOnMount || (shouldShowPlate && !inCombat),
  );
  const [isSealRevealing, setIsSealRevealing] = useState(
    () => shouldShowPlate && !inCombat && !alreadyVisibleOnMount,
  );

  if (shouldShowPlate && !inCombat && !hasAnimatedSeal) {
    setHasAnimatedSeal(true);
    setIsSealRevealing(true);
  }

  useEffect(() => {
    if (!isSealRevealing) return;
    const visibleTimer = setTimeout(() => {
      setIsSealRevealing(false);
    }, UI_REVEAL_TIMING.endTurnSeal.duration);
    return () => clearTimeout(visibleTimer);
  }, [isSealRevealing]);

  const canUndo = turnOptions.canUndo;
  const canDeclareRest = turnOptions.canDeclareRest;
  const canEndMovement = turnOptions.canEndMovement;
  const canAnnounceEndOfRound = turnOptions.canAnnounceEndOfRound;
  const unusedPoints = state?.combat
    ? hasUnusedCombatPoints(state.combat, legalActions, player?.combatAccumulator)
    : false;
  const combatSeal = state?.combat
    ? resolveCombatSealState(
        state.combat.phase,
        legalActions,
        isMyTurn,
        state.combat.isCombatWon,
        unusedPoints,
      )
    : null;
  const pvpSeal =
    !combatSeal && state?.pvpCombat
      ? resolvePvpCombatSealState(state.pvpCombat, legalActions, isMyTurn)
      : null;
  const activeSeal = combatSeal ?? pvpSeal;
  const isFinalTurn = state?.endOfRoundAnnouncedBy != null;
  const unspentParleyPurchases =
    !activeSeal && hasUnspentParleyPurchases(player, siteActions);
  const spectatedHeroName =
    isSpectating && player
      ? (HERO_NAMES[player.hero as HeroId] ?? player.hero)
      : null;
  const sealState: TurnSealState = isSpectating
    ? {
        label: `${spectatedHeroName ?? "Hero"}'s Turn`,
        title: `Spectating ${spectatedHeroName ?? "active hero"}'s turn`,
        disabled: true,
      }
    : (activeSeal ??
      resolveTurnSealState(turnOptions, isMyTurn, hasTactic, unspentParleyPurchases, isFinalTurn));

  // Ctrl+Z / Cmd+Z keyboard shortcut for undo
  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key === "z") {
        e.preventDefault();
        if (canUndo && isMyTurn && turnOptions.undoAction) {
          playSound("uiUndo");
          sendAction(turnOptions.undoAction, epoch);
        }
      }
    };

    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [canUndo, isMyTurn, sendAction, turnOptions.undoAction, epoch]);

  if (!state || !player) return null;

  const handleUndo = () => {
    if (turnOptions.undoAction) {
      playSound("uiUndo");
      sendAction(turnOptions.undoAction, epoch);
    }
  };

  const handleDeclareRest = () => {
    if (turnOptions.declareRestAction) {
      playSound("uiClick");
      sendAction(turnOptions.declareRestAction, epoch);
    }
  };

  const handleEndMovement = () => {
    if (turnOptions.endMovementAction) {
      playSound("uiClick");
      sendAction(turnOptions.endMovementAction, epoch);
    }
  };

  const handleAnnounceEndOfRound = () => {
    if (turnOptions.announceEndOfRoundAction) {
      playSound("uiClick");
      sendAction(turnOptions.announceEndOfRoundAction, epoch);
    }
  };

  const handleOpenHealing = () => {
    if (onOpenHealing) {
      playSound("uiClick");
      onOpenHealing();
    }
  };

  // Build seal class names based on intro animation state, spectator mode, combat victory, and unused combat point demotion
  const sealClassNames = [
    "end-turn-seal",
    isSealRevealing && !isSpectating && "end-turn-seal--intro-reveal",
    state?.combat?.isCombatWon && !isSpectating && "end-turn-seal--combat-won",
    sealState.isDemoted && "end-turn-seal--demoted",
    isSpectating && "end-turn-seal--spectating",
  ]
    .filter(Boolean)
    .join(" ");

  // Nothing to do here while tactics are being chosen outside combat, and the plate would lie
  // over the last of them.
  if (!shouldShowPlate) return null;

  const blockedInteractionReason = !isSpectating && isMyTurn
    ? getBlockedSiteInteractionReason(player, getCurrentSite(state, player))
    : null;
  const effectiveParleyInfluence =
    !isSpectating && player.isInteracting && !state.combat && state.pvpCombat == null
      ? computeEffectiveParleyInfluence(state, player, legalActions).effectiveInfluence
      : undefined;
  const showParleyEndTurnHint =
    !isSpectating &&
    !activeSeal &&
    isMyTurn &&
    hasTactic &&
    !areOffersOpen &&
    player.isInteracting &&
    sealState.disabled &&
    !player.playedCardFromHandThisTurn;

  const isSlowRecovery =
    !isSpectating &&
    player.hand.length > 0 &&
    player.hand.every((cardId) => cardId === CARD_WOUND);

  return (
    <section
      className={isSpectating ? "turn-plate turn-plate--spectating" : "turn-plate"}
      data-spectating={isSpectating ? "true" : undefined}
      aria-label={isSpectating ? `${spectatedHeroName ?? "Hero"}'s turn` : "Your turn"}
    >
      {chronicle}
      <TurnTally
        player={player}
        combat={state.combat}
        pvpCombat={state.pvpCombat ?? null}
        effectiveParleyInfluence={effectiveParleyInfluence}
      />
      {!isSpectating && !activeSeal && !areOffersOpen && blockedInteractionReason && (
        <p className="turn-tally__note" role="status" data-testid="blocked-site-interaction-note">
          {blockedInteractionReason}
        </p>
      )}
      {!isSpectating && (activeSeal ? <CombatMoves phaseMove={activeSeal.phaseMove} /> : isMyTurn && !areOffersOpen && <FreeMoves onOpenOffer={onOpenOffer} isParleyTrayVisible={isParleyTrayVisible} />)}
      {!isSpectating && isMyTurn && (activeSeal || !areOffersOpen) && (
        <MagicalSealControls
          magicalSeals={state.magicalSeals}
          legalActions={legalActions}
          epoch={epoch}
          onDispatch={sendAction}
        />
      )}
      {!isSpectating && (
        <FactionTokenControls
          factionTokens={player.factionTokens}
          legalActions={legalActions}
          isMyTurn={isMyTurn}
          epoch={epoch}
          onDispatch={sendAction}
        />
      )}
      <div className="turn-plate__moves" ref={assaultLauncherRef} />

      {!isSpectating && canAnnounceEndOfRound && (
        <div className="turn-plate__move">
          <button
            className="turn-plate__announce"
            onClick={handleAnnounceEndOfRound}
            type="button"
            data-testid="announce-end-of-round-btn"
            title="Every other player gets one more turn"
          >
            Announce the end of the round
          </button>
          <p className="turn-plate__move-detail" data-testid="announce-end-of-round-detail">
            Your deck is empty. Other players get one final turn before the round ends.
          </p>
        </div>
      )}

      {showParleyEndTurnHint && (
        <p
          className="turn-tally__note turn-tally__note--parley"
          role="status"
          data-testid="parley-end-turn-hint"
        >
          Play a card to finish, or Undo to leave parley.
        </p>
      )}

      <div className="turn-plate__body">
        <DeckDiscardIndicator deckCount={player.deckCount} discardCount={player.discardCount} />

        <div className="turn-plate__actions">
          {!isSpectating && canOpenHealing && (
            <button
              className="turn-plate__btn"
              onClick={handleOpenHealing}
              type="button"
              title={
                siteActions.canHealAtSite
                  ? "Buy healing here"
                  : `Spend ${player.healingPoints} healing on your units`
              }
              data-testid="open-healing-btn"
            >
              <TableGlyph name={TABLE_GLYPH_HEAL} />
              Heal
            </button>
          )}
          {!isSpectating && canEndMovement && (
            <button
              className="turn-plate__btn"
              onClick={handleEndMovement}
              type="button"
              title="End movement and resolve pursuing enemies"
              data-testid="end-movement-btn"
            >
              End Movement
            </button>
          )}
          {!isSpectating && canDeclareRest && (
            <button
              className="turn-plate__btn"
              onClick={handleDeclareRest}
              type="button"
              data-testid="declare-rest-btn"
              title={
                isSlowRecovery
                  ? "Slow Recovery: discard one Wound instead of acting"
                  : "Standard Rest: discard one non-Wound card and any Wounds instead of acting"
              }
            >
              <TableGlyph name={TABLE_GLYPH_REST} />
              {isSlowRecovery ? "Slow Recovery" : "Rest"}
            </button>
          )}
          {!isSpectating && (
            <button
              className="turn-plate__btn"
              onClick={handleUndo}
              disabled={!isMyTurn || !canUndo}
              type="button"
              title="Undo your last action (Ctrl+Z)"
              data-testid="undo-btn"
            >
              <TableGlyph name={TABLE_GLYPH_UNDO} />
              Undo
            </button>
          )}
        </div>

        <TurnSealButton
          sealState={sealState}
          epoch={epoch}
          className={sealClassNames}
          onDispatch={sendAction}
        />
      </div>
    </section>
  );
});
