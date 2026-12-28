import type { ManaColor } from "@mage-knight/shared";
import {
  ACTION_ACTIVATE_TACTIC,
  ACTION_DISCARD_FACTION_TOKEN_FOR_BONUS,
  ACTION_END_MOVEMENT,
  ACTION_REMOVE_MAGICAL_SEAL,
  ACTION_UNDO,
  ACTION_USE_FACTION_TOKEN,
  FACTION_TOKEN_BONUS_FAME,
  FACTION_TOKEN_BONUS_INFLUENCE,
  type FactionTokenId,
  type LegalAction,
} from "../types";

export type TacticOptionKind = "select" | "remove";

export interface TacticOption {
  tacticId: string;
  action: LegalAction;
  kind: TacticOptionKind;
}

export function extractTacticOptions(actions: LegalAction[]): TacticOption[] {
  const result: TacticOption[] = [];
  for (const action of actions) {
    if (typeof action === "string") continue;
    if ("SelectTactic" in action) {
      result.push({
        tacticId: action.SelectTactic.tactic_id,
        action,
        kind: "select",
      });
    } else if ("RemoveTactic" in action) {
      result.push({
        tacticId: action.RemoveTactic.tactic_id,
        action,
        kind: "remove",
      });
    }
  }
  return result;
}

export interface TurnOptions {
  canEndTurn: boolean;
  canForfeitTurn: boolean;
  canAnnounceEndOfRound: boolean;
  canDeclareRest: boolean;
  canUndo: boolean;
  canActivateTactic: boolean;
  canEndCombatPhase: boolean;
  canEndMovement: boolean;
  endTurnAction?: LegalAction;
  forfeitTurnAction?: LegalAction;
  announceEndOfRoundAction?: LegalAction;
  declareRestAction?: LegalAction;
  undoAction?: LegalAction;
  activateTacticAction?: LegalAction;
  endCombatPhaseAction?: LegalAction;
  endMovementAction?: LegalAction;
}

export function extractTurnOptions(actions: LegalAction[]): TurnOptions {
  const result: TurnOptions = {
    canEndTurn: false,
    canForfeitTurn: false,
    canAnnounceEndOfRound: false,
    canDeclareRest: false,
    canUndo: false,
    canActivateTactic: false,
    canEndCombatPhase: false,
    canEndMovement: false,
  };

  for (const action of actions) {
    if (typeof action !== "string") continue;
    if (action === "EndTurn") {
      result.canEndTurn = true;
      result.endTurnAction = action;
    } else if (action === "ForfeitTurn") {
      result.canForfeitTurn = true;
      result.forfeitTurnAction = action;
    } else if (action === "AnnounceEndOfRound") {
      result.canAnnounceEndOfRound = true;
      result.announceEndOfRoundAction = action;
    } else if (action === "DeclareRest") {
      result.canDeclareRest = true;
      result.declareRestAction = action;
    } else if (action === ACTION_UNDO) {
      result.canUndo = true;
      result.undoAction = action;
    } else if (action === ACTION_ACTIVATE_TACTIC) {
      result.canActivateTactic = true;
      result.activateTacticAction = action;
    } else if (action === "EndCombatPhase") {
      result.canEndCombatPhase = true;
      result.endCombatPhaseAction = action;
    } else if (action === ACTION_END_MOVEMENT) {
      result.canEndMovement = true;
      result.endMovementAction = action;
    }
  }

  return result;
}

export interface MagicalSealAction {
  readonly row: number;
  readonly manaColor: ManaColor;
  readonly action: LegalAction;
}

export function extractMagicalSealActions(actions: LegalAction[]): MagicalSealAction[] {
  const result: MagicalSealAction[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && ACTION_REMOVE_MAGICAL_SEAL in action) {
      const payload = action.RemoveMagicalSeal;
      result.push({
        row: payload.row,
        manaColor: payload.mana_color,
        action,
      });
    }
  }
  return result;
}

export interface FactionTokenActions {
  readonly usable: ReadonlyMap<FactionTokenId, LegalAction>;
  readonly discardForFame: ReadonlyMap<FactionTokenId, LegalAction>;
  readonly discardForInfluence: ReadonlyMap<FactionTokenId, LegalAction>;
}

export function extractFactionTokenActions(actions: readonly LegalAction[]): FactionTokenActions {
  const usable = new Map<FactionTokenId, LegalAction>();
  const discardForFame = new Map<FactionTokenId, LegalAction>();
  const discardForInfluence = new Map<FactionTokenId, LegalAction>();
  for (const action of actions) {
    if (typeof action === "string") continue;
    if (ACTION_USE_FACTION_TOKEN in action) {
      usable.set(action.UseFactionToken.token_id, action);
    } else if (ACTION_DISCARD_FACTION_TOKEN_FOR_BONUS in action) {
      const { token_id, bonus } = action.DiscardFactionTokenForBonus;
      if (bonus === FACTION_TOKEN_BONUS_FAME) {
        discardForFame.set(token_id, action);
      } else if (bonus === FACTION_TOKEN_BONUS_INFLUENCE) {
        discardForInfluence.set(token_id, action);
      }
    }
  }
  return { usable, discardForFame, discardForInfluence };
}
