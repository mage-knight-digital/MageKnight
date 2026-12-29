import {
  ACTION_INITIATE_MANA_SEARCH,
  ACTION_SUBSET_CONFIRM,
  ACTION_UNDO,
  type LegalAction,
} from "../types";

export interface ChoiceOption {
  choiceIndex: number;
  action: LegalAction;
}

export function extractChoiceOptions(actions: LegalAction[]): ChoiceOption[] {
  const result: ChoiceOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && "ResolveChoice" in action) {
      result.push({
        choiceIndex: action.ResolveChoice.choice_index,
        action,
      });
    }
  }
  return result;
}

export interface BannerProtectionOptions {
  removeAllAction?: LegalAction;
  keepAction?: LegalAction;
  undoAction?: LegalAction;
}

export function extractBannerProtectionOptions(actions: LegalAction[]): BannerProtectionOptions {
  const result: BannerProtectionOptions = {};
  for (const action of actions) {
    if (action === ACTION_UNDO) {
      result.undoAction = action;
    } else if (typeof action !== "string" && "ResolveBannerProtection" in action) {
      if (action.ResolveBannerProtection.remove_all) {
        result.removeAllAction = action;
      } else {
        result.keepAction = action;
      }
    }
  }
  return result;
}

export interface IndexedSelectionOption {
  selectionIndex: number;
  action: LegalAction;
}

export function extractTrainingOptions(actions: LegalAction[]): IndexedSelectionOption[] {
  const result: IndexedSelectionOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && "ResolveTraining" in action) {
      result.push({ selectionIndex: action.ResolveTraining.selection_index, action });
    }
  }
  return result;
}

export function extractBookOfWisdomOptions(actions: LegalAction[]): IndexedSelectionOption[] {
  const result: IndexedSelectionOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && "ResolveBookOfWisdom" in action) {
      result.push({ selectionIndex: action.ResolveBookOfWisdom.selection_index, action });
    }
  }
  return result;
}

export function extractTomeOfAllSpellsOptions(actions: LegalAction[]): IndexedSelectionOption[] {
  const result: IndexedSelectionOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && "ResolveTomeOfAllSpells" in action) {
      result.push({ selectionIndex: action.ResolveTomeOfAllSpells.selection_index, action });
    }
  }
  return result;
}

export function extractCircletOfProficiencyOptions(actions: LegalAction[]): IndexedSelectionOption[] {
  const result: IndexedSelectionOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && "ResolveCircletOfProficiency" in action) {
      result.push({ selectionIndex: action.ResolveCircletOfProficiency.selection_index, action });
    }
  }
  return result;
}

export interface SubsetSelectOption {
  index: number;
  action: LegalAction;
}

export function extractSubsetSelectOptions(actions: LegalAction[]): SubsetSelectOption[] {
  const result: SubsetSelectOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && "SubsetSelect" in action) {
      result.push({
        index: action.SubsetSelect.index,
        action,
      });
    }
  }
  return result;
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
    if (action === ACTION_INITIATE_MANA_SEARCH) {
      result.initiateAction = action;
    } else if (action === ACTION_SUBSET_CONFIRM) {
      result.confirmAction = action;
    } else if (action === ACTION_UNDO) {
      result.undoAction = action;
    } else if (typeof action !== "string" && "SubsetSelect" in action) {
      result.selectOptions.push({ index: action.SubsetSelect.index, action });
    }
  }
  return result;
}

export interface ControlOverOffersOption {
  readonly removeMiddleAa: boolean;
  readonly removeMiddleSpell: boolean;
  readonly action: LegalAction;
}

export function extractControlOverOffersOptions(
  actions: readonly LegalAction[]
): ControlOverOffersOption[] {
  const result: ControlOverOffersOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && "ResolveControlOverOffers" in action) {
      result.push({
        removeMiddleAa: action.ResolveControlOverOffers.remove_middle_aa,
        removeMiddleSpell: action.ResolveControlOverOffers.remove_middle_spell,
        action,
      });
    }
  }
  return result;
}
