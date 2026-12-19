/**
 * Extraction utilities for LegalAction arrays.
 *
 * Each utility takes a flat LegalAction[] and returns grouped/filtered
 * data carrying the original action reference, so the UI can present
 * choices and then send the selected action back unchanged.
 */

import {
  CARD_WOUND,
  RECRUIT_SITE_MONASTERY,
  RECRUIT_SITE_VILLAGE,
  formatEntityName,
  getUnit,
  type HexCoord,
  type Terrain,
  type UnitState,
} from "@mage-knight/shared";
import {
  ACTION_CANCEL_COOPERATIVE_PROPOSAL,
  ACTION_PROPOSE_COOPERATIVE_ASSAULT,
  ACTION_ADD_RAMPAGING_HEX,
  ACTION_CHALLENGE_RAMPAGING,
  ACTION_CONFIRM_RAMPAGING_CHALLENGE,
  ACTION_RESOLVE_HEX_COST_REDUCTION,
  ACTION_RESOLVE_TERRAIN_COST_REDUCTION,
  ACTION_RESPOND_TO_COOPERATIVE_PROPOSAL,
  ACTION_SUBSET_CONFIRM,
  ACTION_UNDO,
  type ClientGameState,
  type ClientPlayer,
  type LegalAction,
  type UnitId,
  actionType,
  actionData,
} from "./types";

// =============================================================================
// Card actions — grouped by hand slot
// =============================================================================

export interface CardActionGroup {
  handIndex: number;
  cardId: string;
  basic?: LegalAction;
  powered: { manaColor: string | null; action: LegalAction }[];
  sideways: { sidewaysAs: string; action: LegalAction }[];
}

/**
 * Group card plays by their concrete index in the hand snapshot.
 */
export function groupCardActions(actions: LegalAction[]): Map<number, CardActionGroup> {
  const map = new Map<number, CardActionGroup>();

  for (const action of actions) {
    const type = actionType(action);
    const data = actionData(action);
    if (!data) continue;

    if (type === "PlayCardBasic") {
      const cardId = data["card_id"] as string;
      const group = getOrCreate(map, cardId, data["hand_index"] as number);
      group.basic = action;
    } else if (type === "PlayCardPowered") {
      const cardId = data["card_id"] as string;
      const group = getOrCreate(map, cardId, data["hand_index"] as number);
      group.powered.push({ manaColor: data["mana_color"] as string | null, action });
    } else if (type === "PlayCardSideways") {
      const cardId = data["card_id"] as string;
      const group = getOrCreate(map, cardId, data["hand_index"] as number);
      group.sideways.push({ sidewaysAs: data["sideways_as"] as string, action });
    }
  }

  return map;
}

function getOrCreate(map: Map<number, CardActionGroup>, cardId: string, handIndex: number): CardActionGroup {
  let group = map.get(handIndex);
  if (!group) {
    group = { handIndex, cardId, powered: [], sideways: [] };
    map.set(handIndex, group);
  }
  return group;
}

// =============================================================================
// Move targets
// =============================================================================

export interface MoveOption {
  hex: { q: number; r: number };
  cost: number;
  action: LegalAction;
}

export function extractMoveTargets(actions: LegalAction[]): MoveOption[] {
  const result: MoveOption[] = [];
  for (const action of actions) {
    if (actionType(action) !== "Move") continue;
    const data = actionData(action)!;
    result.push({
      hex: data["target"] as { q: number; r: number },
      cost: data["cost"] as number,
      action,
    });
  }
  return result;
}

// =============================================================================
// Explore directions
// =============================================================================

export interface ExploreOption {
  targetCenter: { q: number; r: number };
  action: LegalAction;
}

export function extractExploreTargets(actions: LegalAction[]): ExploreOption[] {
  const result: ExploreOption[] = [];
  for (const action of actions) {
    if (actionType(action) !== "Explore") continue;
    const data = actionData(action)!;
    result.push({
      targetCenter: data["target_center"] as { q: number; r: number },
      action,
    });
  }
  return result;
}

// =============================================================================
// Tactic options
// =============================================================================

export type TacticOptionKind = "select" | "remove";

export interface TacticOption {
  tacticId: string;
  action: LegalAction;
  kind: TacticOptionKind;
}

export function extractTacticOptions(actions: LegalAction[]): TacticOption[] {
  const result: TacticOption[] = [];
  for (const action of actions) {
    const type = actionType(action);
    if (type !== "SelectTactic" && type !== "RemoveTactic") continue;
    const data = actionData(action)!;
    result.push({
      tacticId: data["tactic_id"] as string,
      action,
      kind: type === "RemoveTactic" ? "remove" : "select",
    });
  }
  return result;
}

// =============================================================================
// Turn options (boolean flags)
// =============================================================================

export interface TurnOptions {
  canEndTurn: boolean;
  canForfeitTurn: boolean;
  canAnnounceEndOfRound: boolean;
  canDeclareRest: boolean;
  canUndo: boolean;
  canActivateTactic: boolean;
  canEndCombatPhase: boolean;
  endTurnAction?: LegalAction;
  forfeitTurnAction?: LegalAction;
  announceEndOfRoundAction?: LegalAction;
  declareRestAction?: LegalAction;
  undoAction?: LegalAction;
  activateTacticAction?: LegalAction;
  endCombatPhaseAction?: LegalAction;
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
  };

  for (const action of actions) {
    const type = actionType(action);
    if (type === "EndTurn") {
      result.canEndTurn = true;
      result.endTurnAction = action;
    } else if (type === "ForfeitTurn") {
      result.canForfeitTurn = true;
      result.forfeitTurnAction = action;
    } else if (type === "AnnounceEndOfRound") {
      result.canAnnounceEndOfRound = true;
      result.announceEndOfRoundAction = action;
    } else if (type === "DeclareRest") {
      result.canDeclareRest = true;
      result.declareRestAction = action;
    } else if (type === ACTION_UNDO) {
      result.canUndo = true;
      result.undoAction = action;
    } else if (type === "ActivateTactic") {
      result.canActivateTactic = true;
      result.activateTacticAction = action;
    } else if (type === "EndCombatPhase") {
      result.canEndCombatPhase = true;
      result.endCombatPhaseAction = action;
    }
  }

  return result;
}

// =============================================================================
// Choice options
// =============================================================================

export interface ChoiceOption {
  choiceIndex: number;
  action: LegalAction;
}

export function extractChoiceOptions(actions: LegalAction[]): ChoiceOption[] {
  const result: ChoiceOption[] = [];
  for (const action of actions) {
    if (actionType(action) !== "ResolveChoice") continue;
    const data = actionData(action)!;
    result.push({
      choiceIndex: data["choice_index"] as number,
      action,
    });
  }
  return result;
}

// =============================================================================
// Mandatory pending resolutions: Banner of Protection, Training, Book of Wisdom,
// and Mana Search subset selection
// =============================================================================

export interface BannerProtectionOptions {
  removeAllAction?: LegalAction;
  keepAction?: LegalAction;
  undoAction?: LegalAction;
}

export function extractBannerProtectionOptions(actions: LegalAction[]): BannerProtectionOptions {
  const result: BannerProtectionOptions = {};
  for (const action of actions) {
    const type = actionType(action);
    if (type === "ResolveBannerProtection") {
      const data = actionData(action);
      if (data?.["remove_all"] === true) {
        result.removeAllAction = action;
      } else if (data?.["remove_all"] === false) {
        result.keepAction = action;
      }
    } else if (type === ACTION_UNDO) {
      result.undoAction = action;
    }
  }
  return result;
}

export interface IndexedSelectionOption {
  selectionIndex: number;
  action: LegalAction;
}

function extractIndexedSelectionOptions(
  actions: LegalAction[],
  expectedActionType:
    | "ResolveTraining"
    | "ResolveBookOfWisdom"
    | "ResolveTomeOfAllSpells"
    | "ResolveCircletOfProficiency",
): IndexedSelectionOption[] {
  const result: IndexedSelectionOption[] = [];
  for (const action of actions) {
    if (actionType(action) !== expectedActionType) continue;
    const data = actionData(action);
    const selectionIndex = data?.["selection_index"];
    if (typeof selectionIndex === "number") {
      result.push({ selectionIndex, action });
    }
  }
  return result;
}

export function extractTrainingOptions(actions: LegalAction[]): IndexedSelectionOption[] {
  return extractIndexedSelectionOptions(actions, "ResolveTraining");
}

export function extractBookOfWisdomOptions(actions: LegalAction[]): IndexedSelectionOption[] {
  return extractIndexedSelectionOptions(actions, "ResolveBookOfWisdom");
}

export function extractTomeOfAllSpellsOptions(actions: LegalAction[]): IndexedSelectionOption[] {
  return extractIndexedSelectionOptions(actions, "ResolveTomeOfAllSpells");
}

export function extractCircletOfProficiencyOptions(actions: LegalAction[]): IndexedSelectionOption[] {
  return extractIndexedSelectionOptions(actions, "ResolveCircletOfProficiency");
}

export interface ManaSearchOptions {
  initiateAction?: LegalAction;
  selectOptions: SubsetSelectOption[];
  confirmAction?: LegalAction;
  undoAction?: LegalAction;
}

export function extractManaSearchOptions(actions: LegalAction[]): ManaSearchOptions {
  const result: ManaSearchOptions = {
    selectOptions: [],
  };
  for (const action of actions) {
    const type = actionType(action);
    if (type === "InitiateManaSearch") {
      result.initiateAction = action;
    } else if (type === "SubsetSelect") {
      const data = actionData(action);
      const index = data?.["index"];
      if (typeof index === "number") {
        result.selectOptions.push({ index, action });
      }
    } else if (type === ACTION_SUBSET_CONFIRM) {
      result.confirmAction = action;
    } else if (type === ACTION_UNDO) {
      result.undoAction = action;
    }
  }
  return result;
}

// =============================================================================
// Unit activations
// =============================================================================

export interface UnitActivation {
  abilityIndex: number;
  action: LegalAction;
}

export function extractUnitActions(actions: LegalAction[]): Map<string, UnitActivation[]> {
  const map = new Map<string, UnitActivation[]>();
  for (const action of actions) {
    if (actionType(action) !== "ActivateUnit") continue;
    const data = actionData(action)!;
    const unitId = data["unit_instance_id"] as string;
    let list = map.get(unitId);
    if (!list) {
      list = [];
      map.set(unitId, list);
    }
    list.push({
      abilityIndex: data["ability_index"] as number,
      action,
    });
  }
  return map;
}

// =============================================================================
// Challenge rampaging targets
// =============================================================================

export interface ChallengeOption {
  hex: { q: number; r: number };
  action: LegalAction;
}

export function extractChallengeTargets(actions: LegalAction[]): ChallengeOption[] {
  const result: ChallengeOption[] = [];
  for (const action of actions) {
    const type = actionType(action);
    if (type !== ACTION_CHALLENGE_RAMPAGING && type !== ACTION_ADD_RAMPAGING_HEX) continue;
    const data = actionData(action);
    if (!data) continue;
    result.push({
      hex: data["hex"] as { q: number; r: number },
      action,
    });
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

// =============================================================================
// Terrain / hex cost reduction targets (Druidic Paths)
// =============================================================================

export interface HexCostReductionOption {
  readonly coordinate: HexCoord;
  readonly action: LegalAction;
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

// =============================================================================
// Combat: Block actions
// =============================================================================

export interface BlockActionOption {
  enemyInstanceId: string;
  attackIndex: number;
  action: LegalAction;
}

export function extractBlockActions(actions: LegalAction[]): BlockActionOption[] {
  const result: BlockActionOption[] = [];
  for (const action of actions) {
    if (actionType(action) !== "DeclareBlock") continue;
    const data = actionData(action)!;
    result.push({
      enemyInstanceId: data["enemy_instance_id"] as string,
      attackIndex: data["attack_index"] as number,
      action,
    });
  }
  return result;
}

// =============================================================================
// Combat: Cumbersome actions
// =============================================================================

export interface CumbersomeActionOption {
  enemyInstanceId: string;
  action: LegalAction;
}

export function extractCumbersomeActions(actions: LegalAction[]): CumbersomeActionOption[] {
  const result: CumbersomeActionOption[] = [];
  for (const action of actions) {
    if (actionType(action) !== "SpendMoveOnCumbersome") continue;
    const data = actionData(action)!;
    result.push({
      enemyInstanceId: data["enemy_instance_id"] as string,
      action,
    });
  }
  return result;
}

// =============================================================================
// Combat: Banner Fear actions
// =============================================================================

export interface BannerFearActionOption {
  unitInstanceId: string;
  enemyInstanceId: string;
  attackIndex: number;
  action: LegalAction;
}

export function extractBannerFearActions(actions: LegalAction[]): BannerFearActionOption[] {
  const result: BannerFearActionOption[] = [];
  for (const action of actions) {
    if (actionType(action) !== "UseBannerFear") continue;
    const data = actionData(action)!;
    result.push({
      unitInstanceId: data["unit_instance_id"] as string,
      enemyInstanceId: data["enemy_instance_id"] as string,
      attackIndex: data["attack_index"] as number,
      action,
    });
  }
  return result;
}

// =============================================================================
// Combat: Subset selection (attack target toggling)
// =============================================================================

export interface SubsetSelectOption {
  index: number;
  action: LegalAction;
}

export function extractSubsetSelectOptions(actions: LegalAction[]): SubsetSelectOption[] {
  const result: SubsetSelectOption[] = [];
  for (const action of actions) {
    if (actionType(action) !== "SubsetSelect") continue;
    const data = actionData(action)!;
    result.push({
      index: data["index"] as number,
      action,
    });
  }
  return result;
}

// =============================================================================
// Combat: Damage assignment options
// =============================================================================

export interface DamageToHeroOption {
  enemyIndex: number;
  attackIndex: number;
  action: LegalAction;
}

export function extractDamageToHeroOptions(actions: LegalAction[]): DamageToHeroOption[] {
  const result: DamageToHeroOption[] = [];
  for (const action of actions) {
    if (actionType(action) !== "AssignDamageToHero") continue;
    const data = actionData(action)!;
    result.push({
      enemyIndex: data["enemy_index"] as number,
      attackIndex: data["attack_index"] as number,
      action,
    });
  }
  return result;
}

export interface DamageToUnitOption {
  enemyIndex: number;
  attackIndex: number;
  unitInstanceId: string;
  action: LegalAction;
}

export function extractDamageToUnitOptions(actions: LegalAction[]): DamageToUnitOption[] {
  const result: DamageToUnitOption[] = [];
  for (const action of actions) {
    if (actionType(action) !== "AssignDamageToUnit") continue;
    const data = actionData(action)!;
    result.push({
      enemyIndex: data["enemy_index"] as number,
      attackIndex: data["attack_index"] as number,
      unitInstanceId: data["unit_instance_id"] as string,
      action,
    });
  }
  return result;
}

export interface EnemyDamageAssignment {
  enemyIndex: number;
  attackIndex: number;
  heroAction?: LegalAction;
  unitActions: { unitInstanceId: string; action: LegalAction }[];
}

/**
 * The damage assignment the engine offers for `enemyIndex`. With `expectedAttackIndex`, returns
 * null unless that exact attack is still the one awaiting assignment.
 */
export function getEnemyDamageAssignment(
  enemyIndex: number,
  heroOptions: DamageToHeroOption[],
  unitOptions: DamageToUnitOption[],
  expectedAttackIndex?: number,
): EnemyDamageAssignment | null {
  const heroOpt = heroOptions.find((d) => d.enemyIndex === enemyIndex);
  const matchingUnits = unitOptions.filter((d) => d.enemyIndex === enemyIndex);
  const attackIndex = heroOpt?.attackIndex ?? matchingUnits[0]?.attackIndex;
  if (attackIndex === undefined) {
    return null;
  }
  if (expectedAttackIndex !== undefined && attackIndex !== expectedAttackIndex) {
    return null;
  }

  return {
    enemyIndex,
    attackIndex,
    heroAction: heroOpt?.action,
    unitActions: matchingUnits
      .filter((u) => u.attackIndex === attackIndex)
      .map((u) => ({ unitInstanceId: u.unitInstanceId, action: u.action })),
  };
}

// =============================================================================
// Combat: Convert actions
// =============================================================================

export interface ConvertMoveToAttackOption {
  movePoints: number;
  attackType: string;
  action: LegalAction;
}

export function extractConvertMoveToAttack(actions: LegalAction[]): ConvertMoveToAttackOption[] {
  const result: ConvertMoveToAttackOption[] = [];
  for (const action of actions) {
    if (actionType(action) !== "ConvertMoveToAttack") continue;
    const data = actionData(action)!;
    result.push({
      movePoints: data["move_points"] as number,
      attackType: data["attack_type"] as string,
      action,
    });
  }
  return result;
}

export interface ConvertInfluenceToBlockOption {
  influencePoints: number;
  element: string | null;
  action: LegalAction;
}

export function extractConvertInfluenceToBlock(actions: LegalAction[]): ConvertInfluenceToBlockOption[] {
  const result: ConvertInfluenceToBlockOption[] = [];
  for (const action of actions) {
    if (actionType(action) !== "ConvertInfluenceToBlock") continue;
    const data = actionData(action)!;
    result.push({
      influencePoints: data["influence_points"] as number,
      element: data["element"] as string | null,
      action,
    });
  }
  return result;
}

export interface BlockBoostOption {
  element: string;
  action: LegalAction;
}

export function extractBlockBoosts(actions: LegalAction[]): BlockBoostOption[] {
  const result: BlockBoostOption[] = [];
  for (const action of actions) {
    if (actionType(action) !== "ApplyBlockBoost") continue;
    result.push({ element: actionData(action)!["element"] as string, action });
  }
  return result;
}

// =============================================================================
// Combat: Thugs damage payment
// =============================================================================

export interface ThugsDamagePaymentOption {
  unitInstanceId: string;
  action: LegalAction;
}

export function extractThugsDamagePayment(actions: LegalAction[]): ThugsDamagePaymentOption[] {
  const result: ThugsDamagePaymentOption[] = [];
  for (const action of actions) {
    if (actionType(action) !== "PayThugsDamageInfluence") continue;
    const data = actionData(action)!;
    result.push({
      unitInstanceId: data["unit_instance_id"] as string,
      action,
    });
  }
  return result;
}

// =============================================================================
// Site interaction actions
// =============================================================================

export interface SiteActionInfo {
  canBeginInteraction: boolean;
  beginInteractionAction?: LegalAction;
  canEnter: boolean;
  enterAction?: LegalAction;
  healOptions: { healing: number; action: LegalAction }[];
  healUnitSiteActions: { unitInstanceId: string; action: LegalAction }[];
  spendHealingUnitActions: { unitInstanceId: string; action: LegalAction }[];
  /** True if any healing action (hero wounds or wounded units) is available at the site. */
  canHealAtSite: boolean;
  buySpellActions: { cardId: string; offerIndex: number; manaColor: string; action: LegalAction }[];
  learnAAActions: { cardId: string; offerIndex: number; action: LegalAction }[];
  buyCityAAActions: { cardId: string; offerIndex: number; action: LegalAction }[];
  canBurnMonastery: boolean;
  burnAction?: LegalAction;
  canPlunder: boolean;
  plunderAction?: LegalAction;
  canBuyArtifact: boolean;
  buyArtifactAction?: LegalAction;
  canAddElite: boolean;
  addEliteAction?: LegalAction;
  canBuyCityAAFromDeck: boolean;
  buyCityAAFromDeckAction?: LegalAction;
  recruitActions: { unitId: string; offerIndex: number; influenceCost: number; action: LegalAction }[];
  /** True if any site-related action is available */
  hasSiteActions: boolean;
}

export function extractSiteActions(actions: LegalAction[]): SiteActionInfo {
  const info: SiteActionInfo = {
    canBeginInteraction: false,
    canEnter: false,
    healOptions: [],
    healUnitSiteActions: [],
    spendHealingUnitActions: [],
    canHealAtSite: false,
    buySpellActions: [],
    learnAAActions: [],
    buyCityAAActions: [],
    canBurnMonastery: false,
    canPlunder: false,
    canBuyArtifact: false,
    canAddElite: false,
    canBuyCityAAFromDeck: false,
    recruitActions: [],
    hasSiteActions: false,
  };

  for (const action of actions) {
    const type = actionType(action);
    const data = actionData(action);

    switch (type) {
      case "BeginInteraction":
        info.canBeginInteraction = true;
        info.beginInteractionAction = action;
        break;
      case "EnterSite":
        info.canEnter = true;
        info.enterAction = action;
        break;
      case "InteractSite":
        info.healOptions.push({ healing: data!["healing"] as number, action });
        break;
      case "HealUnitAtSite":
        info.healUnitSiteActions.push({
          unitInstanceId: data!["unit_instance_id"] as string,
          action,
        });
        break;
      case "SpendHealingOnUnit":
        info.spendHealingUnitActions.push({
          unitInstanceId: data!["unit_instance_id"] as string,
          action,
        });
        break;
      case "BuySpell":
        info.buySpellActions.push({
          cardId: data!["card_id"] as string,
          offerIndex: data!["offer_index"] as number,
          manaColor: data!["mana_color"] as string,
          action,
        });
        break;
      case "LearnAdvancedAction":
        info.learnAAActions.push({
          cardId: data!["card_id"] as string,
          offerIndex: data!["offer_index"] as number,
          action,
        });
        break;
      case "BuyCityAdvancedAction":
        info.buyCityAAActions.push({
          cardId: data!["card_id"] as string,
          offerIndex: data!["offer_index"] as number,
          action,
        });
        break;
      case "BurnMonastery":
        info.canBurnMonastery = true;
        info.burnAction = action;
        break;
      case "PlunderSite":
        info.canPlunder = true;
        info.plunderAction = action;
        break;
      case "BuyArtifact":
        info.canBuyArtifact = true;
        info.buyArtifactAction = action;
        break;
      case "AddEliteToOffer":
        info.canAddElite = true;
        info.addEliteAction = action;
        break;
      case "BuyCityAdvancedActionFromDeck":
        info.canBuyCityAAFromDeck = true;
        info.buyCityAAFromDeckAction = action;
        break;
      case "RecruitUnit":
        info.recruitActions.push({
          unitId: data!["unit_id"] as string,
          offerIndex: data!["offer_index"] as number,
          influenceCost: data!["influence_cost"] as number,
          action,
        });
        break;
    }
  }

  info.canHealAtSite = info.healOptions.length > 0 || info.healUnitSiteActions.length > 0;
  info.hasSiteActions = info.canBeginInteraction || info.canEnter
    || info.canHealAtSite || info.buySpellActions.length > 0
    || info.learnAAActions.length > 0 || info.buyCityAAActions.length > 0
    || info.canBurnMonastery || info.canPlunder || info.canBuyArtifact
    || info.canAddElite || info.canBuyCityAAFromDeck || info.recruitActions.length > 0;

  return info;
}

// =============================================================================
// Level-up reward options
// =============================================================================

export interface LevelUpSkillOption {
  skillIndex: number;
  fromCommonPool: boolean;
  action: LegalAction;
}

export function extractLevelUpSkillOptions(actions: LegalAction[]): LevelUpSkillOption[] {
  const result: LevelUpSkillOption[] = [];
  for (const action of actions) {
    if (actionType(action) !== "ChooseLevelUpSkill") continue;
    const data = actionData(action)!;
    result.push({
      skillIndex: data["skill_index"] as number,
      fromCommonPool: data["from_common_pool"] as boolean,
      action,
    });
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
    if (actionType(action) !== "ChooseLevelUpAdvancedAction") continue;
    const data = actionData(action)!;
    result.push({
      advancedActionId: data["advanced_action_id"] as string,
      action,
    });
  }
  return result;
}

// =============================================================================
// Site conquest reward options
// =============================================================================

export interface ArtifactSelectionOption {
  cardId: string;
  action: LegalAction;
}

export function extractArtifactSelectionOptions(actions: LegalAction[]): ArtifactSelectionOption[] {
  const result: ArtifactSelectionOption[] = [];
  for (const action of actions) {
    if (actionType(action) !== "SelectArtifact") continue;
    const data = actionData(action)!;
    result.push({
      cardId: data["card_id"] as string,
      action,
    });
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
    if (actionType(action) !== "ResolveCrystalRollColor") continue;
    const data = actionData(action)!;
    result.push({
      color: data["color"] as string,
      action,
    });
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
    const type = actionType(action);
    const data = actionData(action);
    if (type === "SelectReward" && data) {
      result.cardOptions.push({
        cardId: data["card_id"] as string,
        rewardIndex: data["reward_index"] as number,
        unitId: (data["unit_id"] as string | null | undefined) ?? null,
        action,
      });
    } else if (type === "DisbandUnitForReward" && data) {
      result.disbandUnitOptions.push({
        unitInstanceId: data["unit_instance_id"] as string,
        rewardUnitId: data["reward_unit_id"] as string,
        action,
      });
    } else if (type === "ForfeitUnitReward") {
      result.forfeitUnitAction = action;
    }
  }

  return result;
}

// =============================================================================
// Site & pool healing allocation helpers
// =============================================================================

export const SITE_HEAL_COST_VILLAGE = 3;
export const SITE_HEAL_COST_MONASTERY = 2;

const ACTION_INTERACT_SITE = "InteractSite";
const ACTION_HEAL_UNIT_AT_SITE = "HealUnitAtSite";
const ACTION_SPEND_HEALING_ON_UNIT = "SpendHealingOnUnit";

/** Reputation track influence modifier matching mk-engine's table. */
export function reputationInfluenceBonus(reputation: number): number {
  const clamped = Math.max(-7, Math.min(7, reputation));
  switch (clamped) {
    case -7:
    case -6:
      return -5;
    case -5:
      return -3;
    case -4:
      return -2;
    case -3:
    case -2:
      return -1;
    case -1:
    case 0:
    case 1:
      return 0;
    case 2:
    case 3:
      return 1;
    case 4:
    case 5:
      return 2;
    case 6:
      return 3;
    case 7:
      return 5;
    default:
      return 0;
  }
}

/** Official Mage Knight healing cost per healing point by site type (Village=3, Monastery=2). */
export function getSiteHealingCost(siteType: string | null | undefined): number | null {
  if (siteType === RECRUIT_SITE_VILLAGE) return SITE_HEAL_COST_VILLAGE;
  if (siteType === RECRUIT_SITE_MONASTERY) return SITE_HEAL_COST_MONASTERY;
  return null;
}

export interface WoundedUnitHealingInfo {
  readonly instanceId: string;
  readonly unitId: UnitId;
  readonly name: string;
  readonly level: number;
  readonly woundCount: number;
  readonly isPoisoned: boolean;
  readonly state: UnitState;
}

export interface HealingBudgetSummary {
  readonly mode: "site" | "pool";
  readonly siteName: string | null;
  readonly healCost: number | null;
  readonly effectiveInfluence: number;
  readonly reputationBonusPending: number;
  readonly buyableHealingPoints: number;
  readonly poolHealingPoints: number;
  readonly totalAvailablePoints: number;
  readonly heroWoundsInHand: number;
  readonly canHealHero: boolean;
  readonly woundedUnits: readonly WoundedUnitHealingInfo[];
}

export interface HealingAllocationDraft {
  readonly heroWounds: number;
  readonly unitHeals: Readonly<Record<string, number>>;
}

export interface HealingAllocationEvaluation {
  readonly heroPoints: number;
  readonly unitPoints: number;
  readonly allocatedPoints: number;
  readonly remainingPoints: number;
  readonly poolPointsUsed: number;
  readonly boughtPoints: number;
  readonly influenceCost: number;
  readonly isValid: boolean;
  readonly canConfirm: boolean;
}

export function formatUnitDisplayName(unitId: string): string {
  return getUnit(unitId)?.name ?? formatEntityName(unitId);
}

/** Compute healing budget and targets for the Healing Allocation UI. */
export function computeHealingBudget(
  player: ClientPlayer,
  siteType: string | null | undefined,
  legalActions: readonly LegalAction[],
): HealingBudgetSummary {
  const siteInfo = extractSiteActions([...legalActions]);
  const healCost = getSiteHealingCost(siteType);
  const isSiteMode =
    healCost !== null &&
    !player.isResting &&
    player.reputation !== -7 &&
    (player.isInteracting || siteInfo.canHealAtSite);

  const repPending =
    isSiteMode && !player.reputationBonusAppliedThisTurn
      ? reputationInfluenceBonus(player.reputation)
      : 0;
  const effectiveInfluence = isSiteMode
    ? Math.max(0, player.influencePoints + repPending)
    : 0;
  const buyableHealingPoints =
    isSiteMode && healCost !== null ? Math.floor(effectiveInfluence / healCost) : 0;
  const poolHealingPoints = Math.max(0, player.healingPoints);
  const totalAvailablePoints = buyableHealingPoints + poolHealingPoints;

  const heroWoundsInHand = player.hand.filter((card) => card === CARD_WOUND).length;

  const woundedUnits: WoundedUnitHealingInfo[] = [];
  for (const unit of player.units) {
    if (!unit.wounded || unit.woundCount <= 0) continue;
    woundedUnits.push({
      instanceId: unit.instanceId,
      unitId: unit.unitId,
      name: formatUnitDisplayName(unit.unitId),
      level: unit.level,
      woundCount: unit.woundCount,
      isPoisoned: unit.woundCount >= 2,
      state: unit.state,
    });
  }

  const siteName =
    siteType === RECRUIT_SITE_VILLAGE
      ? "Village"
      : siteType === RECRUIT_SITE_MONASTERY
        ? "Monastery"
        : null;

  return {
    mode: isSiteMode ? "site" : "pool",
    siteName: isSiteMode ? siteName : null,
    healCost: isSiteMode ? healCost : null,
    effectiveInfluence,
    reputationBonusPending: repPending,
    buyableHealingPoints,
    poolHealingPoints,
    totalAvailablePoints,
    heroWoundsInHand,
    canHealHero: isSiteMode && heroWoundsInHand > 0 && buyableHealingPoints > 0,
    woundedUnits,
  };
}

/** Validate a draft allocation against available healing points and influence. */
export function evaluateHealingAllocation(
  budget: HealingBudgetSummary,
  draft: HealingAllocationDraft,
): HealingAllocationEvaluation {
  let valid = true;

  const heroWounds = draft.heroWounds;
  if (
    !Number.isInteger(heroWounds) ||
    heroWounds < 0 ||
    heroWounds > budget.heroWoundsInHand ||
    (heroWounds > 0 && !budget.canHealHero)
  ) {
    valid = false;
  }

  const unitsById = new Map(budget.woundedUnits.map((u) => [u.instanceId, u]));
  let unitPoints = 0;
  for (const [instanceId, count] of Object.entries(draft.unitHeals)) {
    if (count === 0) continue;
    const unit = unitsById.get(instanceId);
    if (!unit || !Number.isInteger(count) || count < 0 || count > unit.woundCount) {
      valid = false;
      continue;
    }
    unitPoints += count * unit.level;
  }

  const heroPoints = Math.max(0, heroWounds);
  const allocatedPoints = heroPoints + unitPoints;

  // Pool healing points cover unit wounds first (SpendHealingOnUnit / HealUnitAtSite),
  // while InteractSite purchases hero wound heals with Influence.
  const poolPointsUsed = Math.min(budget.poolHealingPoints, unitPoints);
  const boughtForUnits = unitPoints - poolPointsUsed;
  const boughtPoints = boughtForUnits + heroPoints;
  const influenceCost = budget.healCost !== null ? boughtPoints * budget.healCost : 0;

  if (budget.mode === "pool" && boughtPoints > 0) {
    valid = false;
  }
  if (boughtPoints > budget.buyableHealingPoints) {
    valid = false;
  }
  if (allocatedPoints > budget.totalAvailablePoints) {
    valid = false;
  }

  const remainingPoints = Math.max(0, budget.totalAvailablePoints - allocatedPoints);

  return {
    heroPoints,
    unitPoints,
    allocatedPoints,
    remainingPoints,
    poolPointsUsed,
    boughtPoints,
    influenceCost,
    isValid: valid,
    canConfirm: valid && allocatedPoints > 0,
  };
}

export interface NextHealingStep {
  readonly action: LegalAction;
  readonly remainingDraft: HealingAllocationDraft;
}

/**
 * Pick the next executable LegalAction to fulfill a confirmed HealingAllocationDraft.
 *
 * Executes unit heals first so pool healing points combine with site influence cleanly
 * before hero wounds are purchased via InteractSite.
 */
export function pickNextHealingAction(
  draft: HealingAllocationDraft,
  legalActions: readonly LegalAction[],
): NextHealingStep | null {
  // 1. Unit heals first (prefer SpendHealingOnUnit if pool covers level, else HealUnitAtSite)
  for (const [instanceId, count] of Object.entries(draft.unitHeals)) {
    if (count <= 0) continue;

    const poolAction = legalActions.find(
      (a) =>
        actionType(a) === ACTION_SPEND_HEALING_ON_UNIT &&
        actionData(a)?.["unit_instance_id"] === instanceId,
    );
    const siteAction = legalActions.find(
      (a) =>
        actionType(a) === ACTION_HEAL_UNIT_AT_SITE &&
        actionData(a)?.["unit_instance_id"] === instanceId,
    );
    const chosen = poolAction ?? siteAction;
    if (!chosen) continue;

    const nextUnitHeals: Record<string, number> = { ...draft.unitHeals };
    if (count - 1 <= 0) {
      delete nextUnitHeals[instanceId];
    } else {
      nextUnitHeals[instanceId] = count - 1;
    }

    return {
      action: chosen,
      remainingDraft: {
        heroWounds: draft.heroWounds,
        unitHeals: nextUnitHeals,
      },
    };
  }

  // 2. Hero wounds via InteractSite
  if (draft.heroWounds > 0) {
    const exact = legalActions.find(
      (a) =>
        actionType(a) === ACTION_INTERACT_SITE &&
        actionData(a)?.["healing"] === draft.heroWounds,
    );
    if (exact) {
      return {
        action: exact,
        remainingDraft: {
          heroWounds: 0,
          unitHeals: { ...draft.unitHeals },
        },
      };
    }

    // Fallback: largest InteractSite <= draft.heroWounds
    let best: { healing: number; action: LegalAction } | null = null;
    for (const a of legalActions) {
      if (actionType(a) !== ACTION_INTERACT_SITE) continue;
      const healing = actionData(a)?.["healing"] as number | undefined;
      if (healing != null && healing <= draft.heroWounds && (!best || healing > best.healing)) {
        best = { healing, action: a };
      }
    }
    if (best) {
      return {
        action: best.action,
        remainingDraft: {
          heroWounds: draft.heroWounds - best.healing,
          unitHeals: { ...draft.unitHeals },
        },
      };
    }
  }

  return null;
}

// =============================================================================
// Generic action presence check
// =============================================================================

/** Check if any action of the given type exists in the list. */
export function hasAction(actions: readonly LegalAction[], type: string): boolean {
  return actions.some(a => actionType(a) === type);
}

/** Find the first action of the given type. */
export function findAction(actions: readonly LegalAction[], type: string): LegalAction | undefined {
  return actions.find(a => actionType(a) === type);
}

// =============================================================================
// Cooperative assault actions
// =============================================================================

export interface CooperativeProposalOption {
  readonly hexCoord: { readonly q: number; readonly r: number };
  readonly distribution: readonly (readonly [number, number])[];
  readonly action: LegalAction;
}

export interface CooperativeAssaultActions {
  readonly proposeOptions: readonly CooperativeProposalOption[];
  readonly acceptAction?: LegalAction;
  readonly declineAction?: LegalAction;
  readonly cancelAction?: LegalAction;
}

/**
 * Extract exact server-provided cooperative assault proposal, response, and
 * cancellation actions without synthesizing or mutating payloads.
 */
export function extractCooperativeAssaultActions(
  actions: readonly LegalAction[],
): CooperativeAssaultActions {
  const proposeOptions: CooperativeProposalOption[] = [];
  let acceptAction: LegalAction | undefined;
  let declineAction: LegalAction | undefined;
  let cancelAction: LegalAction | undefined;

  for (const action of actions) {
    if (action === ACTION_CANCEL_COOPERATIVE_PROPOSAL) {
      cancelAction = action;
      continue;
    }
    if (typeof action === "string") continue;

    if (ACTION_PROPOSE_COOPERATIVE_ASSAULT in action) {
      const { hex_coord, distribution } = action.ProposeCooperativeAssault;
      proposeOptions.push({ hexCoord: hex_coord, distribution, action });
    } else if (ACTION_RESPOND_TO_COOPERATIVE_PROPOSAL in action) {
      if (action.RespondToCooperativeProposal.accept) {
        acceptAction = action;
      } else {
        declineAction = action;
      }
    }
  }

  return {
    proposeOptions,
    acceptAction,
    declineAction,
    cancelAction,
  };
}

/**
 * Return true when `playerId` matches `state.viewerPlayerId` (if set)
 * and no combat is active, allowing cooperative assault controls to render.
 */
export function isCooperativeAssaultViewerReady(
  state: ClientGameState | null,
  playerId: string | null | undefined,
): state is ClientGameState {
  if (!state || !playerId || state.combat != null) return false;
  if (state.viewerPlayerId && state.viewerPlayerId !== playerId) return false;
  return true;
}

/**
 * Return true when `playerId` is an unaccepted invitee of `proposal` and
 * `coopActions` includes a server response action.
 */
export function isCooperativeProposalResponder(
  proposal: ClientGameState["pendingCooperativeAssault"],
  playerId: string,
  coopActions: CooperativeAssaultActions,
): boolean {
  if (!proposal) return false;
  if (proposal.initiatorId === playerId) return false;
  if (!proposal.invitedPlayerIds.includes(playerId)) return false;
  if (proposal.acceptedPlayerIds.includes(playerId)) return false;
  return coopActions.acceptAction != null || coopActions.declineAction != null;
}

/**
 * Return true only when `playerId` is the active viewer of a pending
 * cooperative assault proposal, is an unaccepted invitee, and holds a server
 * response action.
 */
export function isCooperativeAssaultResponder(
  state: ClientGameState | null,
  playerId: string | null | undefined,
  actions: readonly LegalAction[],
): boolean {
  if (!playerId || !isCooperativeAssaultViewerReady(state, playerId)) {
    return false;
  }

  return isCooperativeProposalResponder(
    state.pendingCooperativeAssault,
    playerId,
    extractCooperativeAssaultActions(actions),
  );
}

export interface MazePathOption {
  readonly path: "short" | "medium" | "long";
  readonly action: LegalAction;
}

export interface MazeEntryActions {
  readonly pathOptions: readonly MazePathOption[];
  readonly abandonAction?: LegalAction;
}

export function extractMazeEntryActions(actions: readonly LegalAction[]): MazeEntryActions {
  const pathOptions: MazePathOption[] = [];
  let abandonAction: LegalAction | undefined;
  for (const action of actions) {
    const type = actionType(action);
    if (type === "EnterMazePath") {
      const data = actionData(action);
      const path = data?.["path"];
      if (path === "short" || path === "medium" || path === "long") {
        pathOptions.push({ path, action });
      }
    } else if (type === "AbandonMazeEntry") {
      abandonAction = action;
    }
  }
  return { pathOptions, abandonAction };
}
