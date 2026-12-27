import type { HexCoord } from "@mage-knight/shared";
import {
  ACTION_ASSIGN_PVP_DAMAGE_TO_HERO,
  ACTION_ASSIGN_PVP_DAMAGE_TO_UNIT,
  ACTION_CHOOSE_PVP_ATTENDANCE,
  ACTION_FORCE_PVP_RETREAT,
  ACTION_INITIATE_PVP,
  ACTION_STEAL_PVP_ARTIFACT,
  type CardId,
  type LegalAction,
  type PlayerId,
  type PvpArtifactLocation,
  type PvpDefenderAttendance,
} from "../types";

export interface InitiatePvpOption {
  readonly targetPlayerId: PlayerId;
  readonly action: LegalAction;
}

export function extractInitiatePvpActions(
  actions: readonly LegalAction[],
): InitiatePvpOption[] {
  const result: InitiatePvpOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && ACTION_INITIATE_PVP in action) {
      result.push({
        targetPlayerId: action.InitiatePvp.target_player_id,
        action,
      });
    }
  }
  return result;
}

export interface PvpAttendanceOption {
  readonly attendance: PvpDefenderAttendance;
  readonly action: LegalAction;
}

export function extractPvpAttendanceActions(
  actions: readonly LegalAction[],
): PvpAttendanceOption[] {
  const result: PvpAttendanceOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && ACTION_CHOOSE_PVP_ATTENDANCE in action) {
      result.push({
        attendance: action.ChoosePvpAttendance.attendance,
        action,
      });
    }
  }
  return result;
}

export function extractPvpDamageToHeroAction(
  actions: readonly LegalAction[],
): LegalAction | undefined {
  return actions.find((action) => action === ACTION_ASSIGN_PVP_DAMAGE_TO_HERO);
}

export interface PvpDamageToUnitOption {
  readonly unitInstanceId: string;
  readonly action: LegalAction;
}

export function extractPvpDamageToUnitActions(
  actions: readonly LegalAction[],
): PvpDamageToUnitOption[] {
  const result: PvpDamageToUnitOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && ACTION_ASSIGN_PVP_DAMAGE_TO_UNIT in action) {
      result.push({
        unitInstanceId: action.AssignPvpDamageToUnit.unit_instance_id,
        action,
      });
    }
  }
  return result;
}

export interface StealPvpArtifactOption {
  readonly cardId: CardId;
  readonly location: PvpArtifactLocation;
  readonly unitInstanceId?: string;
  readonly action: LegalAction;
}

export function extractStealPvpArtifactActions(
  actions: readonly LegalAction[],
): StealPvpArtifactOption[] {
  const result: StealPvpArtifactOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && ACTION_STEAL_PVP_ARTIFACT in action) {
      const payload = action.StealPvpArtifact;
      result.push({
        cardId: payload.card_id,
        location: payload.location,
        unitInstanceId: payload.unit_instance_id,
        action,
      });
    }
  }
  return result;
}

export interface ForcePvpRetreatOption {
  readonly destination: HexCoord;
  readonly cost: number;
  readonly action: LegalAction;
}

export function extractForcePvpRetreatActions(
  actions: readonly LegalAction[],
): ForcePvpRetreatOption[] {
  const result: ForcePvpRetreatOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && ACTION_FORCE_PVP_RETREAT in action) {
      result.push({
        destination: action.ForcePvpRetreat.destination,
        cost: action.ForcePvpRetreat.cost,
        action,
      });
    }
  }
  return result;
}
