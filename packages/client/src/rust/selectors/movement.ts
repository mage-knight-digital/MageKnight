import type { HexCoord, Terrain } from "@mage-knight/shared";
import {
  ACTION_ADD_RAMPAGING_HEX,
  ACTION_CHALLENGE_RAMPAGING,
  ACTION_CONFIRM_RAMPAGING_CHALLENGE,
  ACTION_RESOLVE_HEX_COST_REDUCTION,
  ACTION_RESOLVE_PURSUIT_MOVE,
  ACTION_RESOLVE_TERRAIN_COST_REDUCTION,
  ACTION_SELECT_SECRET_SITE_HEX,
  ACTION_UNDERGROUND_TRAVEL,
  type LegalAction,
} from "../types";
import { findAction } from "./common";

export interface MoveOption {
  hex: { q: number; r: number };
  cost: number;
  action: LegalAction;
}

export function extractMoveTargets(actions: LegalAction[]): MoveOption[] {
  const result: MoveOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && "Move" in action) {
      result.push({
        hex: action.Move.target,
        cost: action.Move.cost,
        action,
      });
    }
  }
  return result;
}

export interface ExploreOption {
  targetCenter: { q: number; r: number };
  action: LegalAction;
}

export function extractExploreTargets(actions: LegalAction[]): ExploreOption[] {
  const result: ExploreOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && "Explore" in action) {
      result.push({
        targetCenter: action.Explore.target_center,
        action,
      });
    }
  }
  return result;
}

export interface ChallengeOption {
  hex: { q: number; r: number };
  action: LegalAction;
}

export function extractChallengeTargets(actions: LegalAction[]): ChallengeOption[] {
  const result: ChallengeOption[] = [];
  for (const action of actions) {
    if (typeof action === "string") continue;
    if (ACTION_CHALLENGE_RAMPAGING in action) {
      result.push({
        hex: action.ChallengeRampaging.hex,
        action,
      });
    } else if (ACTION_ADD_RAMPAGING_HEX in action) {
      result.push({
        hex: action.AddRampagingHex.hex,
        action,
      });
    }
  }
  return result;
}

export function extractConfirmRampagingChallenge(
  actions: readonly LegalAction[],
): LegalAction | undefined {
  return findAction(actions, ACTION_CONFIRM_RAMPAGING_CHALLENGE);
}

export function extractAddRampagingHexTargets(
  actions: readonly LegalAction[],
): ChallengeOption[] {
  const result: ChallengeOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && ACTION_ADD_RAMPAGING_HEX in action) {
      result.push({
        hex: action.AddRampagingHex.hex,
        action,
      });
    }
  }
  return result;
}

export interface HexCostReductionOption {
  readonly coordinate: HexCoord;
  readonly action: LegalAction;
}

export interface PursuitMoveOption {
  readonly target: HexCoord;
  readonly action: LegalAction;
}

export function extractPursuitMoveTargets(
  actions: readonly LegalAction[],
): PursuitMoveOption[] {
  const result: PursuitMoveOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && ACTION_RESOLVE_PURSUIT_MOVE in action) {
      result.push({
        target: action.ResolvePursuitMove.target,
        action,
      });
    }
  }
  return result;
}

export function extractUndergroundTravelTargets(actions: readonly LegalAction[]): MoveOption[] {
  const result: MoveOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && ACTION_UNDERGROUND_TRAVEL in action) {
      result.push({
        hex: action.UndergroundTravel.target,
        cost: action.UndergroundTravel.cost,
        action,
      });
    }
  }
  return result;
}

export interface SecretSiteHexOption {
  readonly coord: HexCoord;
  readonly action: LegalAction;
}

export function extractSecretSiteHexTargets(
  actions: readonly LegalAction[],
): SecretSiteHexOption[] {
  const result: SecretSiteHexOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && ACTION_SELECT_SECRET_SITE_HEX in action) {
      result.push({
        coord: action.SelectSecretSiteHex.coord,
        action,
      });
    }
  }
  return result;
}

export function extractHexCostReductionTargets(
  actions: readonly LegalAction[],
): HexCostReductionOption[] {
  const result: HexCostReductionOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && ACTION_RESOLVE_HEX_COST_REDUCTION in action) {
      result.push({
        coordinate: action.ResolveHexCostReduction.coordinate,
        action,
      });
    }
  }
  return result;
}

export interface TerrainCostReductionOption {
  readonly terrain: Terrain;
  readonly action: LegalAction;
}

export function extractTerrainCostReductionOptions(
  actions: readonly LegalAction[],
): TerrainCostReductionOption[] {
  const result: TerrainCostReductionOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && ACTION_RESOLVE_TERRAIN_COST_REDUCTION in action) {
      result.push({
        terrain: action.ResolveTerrainCostReduction.terrain,
        action,
      });
    }
  }
  return result;
}
