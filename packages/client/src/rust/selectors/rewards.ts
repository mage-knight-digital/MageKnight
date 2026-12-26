import type { ActionUpgradesAction, HigherLevelDraftAction, LegalAction } from "../types";

export interface LevelUpSkillOption {
  skillIndex: number;
  fromCommonPool: boolean;
  action: LegalAction;
}

export function extractLevelUpSkillOptions(actions: LegalAction[]): LevelUpSkillOption[] {
  const result: LevelUpSkillOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && "ChooseLevelUpSkill" in action) {
      result.push({
        skillIndex: action.ChooseLevelUpSkill.skill_index,
        fromCommonPool: action.ChooseLevelUpSkill.from_common_pool,
        action,
      });
    }
  }
  return result;
}

export interface LevelUpAAOption {
  advancedActionId: string;
  action: LegalAction;
}

export function extractLevelUpAAOptions(actions: LegalAction[]): LevelUpAAOption[] {
  const result: LevelUpAAOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && "ChooseLevelUpAdvancedAction" in action) {
      result.push({
        advancedActionId: action.ChooseLevelUpAdvancedAction.advanced_action_id,
        action,
      });
    }
  }
  return result;
}

export interface ArtifactSelectionOption {
  cardId: string;
  action: LegalAction;
}

export function extractArtifactSelectionOptions(actions: LegalAction[]): ArtifactSelectionOption[] {
  const result: ArtifactSelectionOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && "SelectArtifact" in action) {
      result.push({
        cardId: action.SelectArtifact.card_id,
        action,
      });
    }
  }
  return result;
}

export interface CrystalRollColorOption {
  color: string;
  action: LegalAction;
}

export function extractCrystalRollColorOptions(actions: LegalAction[]): CrystalRollColorOption[] {
  const result: CrystalRollColorOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && "ResolveCrystalRollColor" in action) {
      result.push({
        color: action.ResolveCrystalRollColor.color,
        action,
      });
    }
  }
  return result;
}

export interface RewardCardOption {
  cardId: string;
  rewardIndex: number;
  unitId: string | null;
  action: LegalAction;
}

export interface DisbandUnitRewardOption {
  unitInstanceId: string;
  rewardUnitId: string;
  action: LegalAction;
}

export interface RewardSelectionActions {
  cardOptions: RewardCardOption[];
  disbandUnitOptions: DisbandUnitRewardOption[];
  forfeitUnitAction?: LegalAction;
}

export function extractRewardSelectionActions(actions: LegalAction[]): RewardSelectionActions {
  const result: RewardSelectionActions = {
    cardOptions: [],
    disbandUnitOptions: [],
  };

  for (const action of actions) {
    if (action === "ForfeitUnitReward") {
      result.forfeitUnitAction = action;
    } else if (typeof action !== "string" && "SelectReward" in action) {
      result.cardOptions.push({
        cardId: action.SelectReward.card_id,
        rewardIndex: action.SelectReward.reward_index,
        unitId: action.SelectReward.unit_id,
        action,
      });
    } else if (typeof action !== "string" && "DisbandUnitForReward" in action) {
      result.disbandUnitOptions.push({
        unitInstanceId: action.DisbandUnitForReward.unit_instance_id,
        rewardUnitId: action.DisbandUnitForReward.reward_unit_id,
        action,
      });
    }
  }

  return result;
}

export interface HigherLevelDraftOption {
  draftAction: HigherLevelDraftAction;
  action: LegalAction;
}

export function extractHigherLevelDraftActions(
  actions: LegalAction[]
): HigherLevelDraftOption[] {
  const result: HigherLevelDraftOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && "ResolveHigherLevelDraft" in action) {
      result.push({
        draftAction: action.ResolveHigherLevelDraft.action,
        action,
      });
    }
  }
  return result;
}

export interface ActionUpgradesOption {
  upgradeAction: ActionUpgradesAction;
  action: LegalAction;
}

export function extractActionUpgradesActions(
  actions: LegalAction[]
): ActionUpgradesOption[] {
  const result: ActionUpgradesOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && "ResolveActionUpgrades" in action) {
      result.push({
        upgradeAction: action.ResolveActionUpgrades.action,
        action,
      });
    }
  }
  return result;
}

export interface DraftSelectionOption {
  selectionIndex: number;
  action: LegalAction;
}

export function extractInitialAaDraftOptions(
  actions: LegalAction[]
): DraftSelectionOption[] {
  const result: DraftSelectionOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && "ResolveInitialAaDraft" in action) {
      result.push({
        selectionIndex: action.ResolveInitialAaDraft.selection_index,
        action,
      });
    }
  }
  return result;
}

export function extractDraftedAaInsertOptions(
  actions: LegalAction[]
): DraftSelectionOption[] {
  const result: DraftSelectionOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && "ResolveDraftedAaInsert" in action) {
      result.push({
        selectionIndex: action.ResolveDraftedAaInsert.selection_index,
        action,
      });
    }
  }
  return result;
}
