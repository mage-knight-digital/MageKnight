import { ACTION_END_MOVEMENT, ACTION_UNDO, type LegalAction } from "../types";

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
    } else if (action === "ActivateTactic") {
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
  readonly manaColor: string;
  readonly action: LegalAction;
}

/** Extract all legal `RemoveMagicalSeal` actions for the current lowest seal. */
export function extractMagicalSealActions(actions: readonly LegalAction[]): MagicalSealAction[] {
  const result: MagicalSealAction[] = [];
  for (const action of actions) {
    if (typeof action === "string" || !("RemoveMagicalSeal" in action)) continue;
    result.push({
      row: action.RemoveMagicalSeal.row,
      manaColor: action.RemoveMagicalSeal.mana_color,
      action,
    });
  }
  return result;
}

