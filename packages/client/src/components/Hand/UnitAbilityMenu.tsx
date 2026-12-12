/**
 * UnitAbilityMenu - what a unit can do, standing above its card.
 *
 * All of its printed abilities are listed, so you can see what it could do at
 * another moment. The engine says which can be used now.
 */

import { useCallback, useEffect, useMemo, useRef } from "react";
import {
  UNITS,
  UNIT_ABILITY_ATTACK,
  UNIT_ABILITY_BLOCK,
  UNIT_ABILITY_BRUTAL,
  UNIT_ABILITY_HEAL,
  UNIT_ABILITY_INFLUENCE,
  UNIT_ABILITY_MOVE,
  UNIT_ABILITY_PARALYZE,
  UNIT_ABILITY_POISON,
  UNIT_ABILITY_RANGED_ATTACK,
  UNIT_ABILITY_SIEGE_ATTACK,
  UNIT_ABILITY_SWIFT,
  ELEMENT_FIRE,
  ELEMENT_ICE,
  ELEMENT_COLD_FIRE,
  type Element,
  type ManaColor,
  type UnitAbility,
  type UnitAbilityType,
  type UnitId,
} from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import type { UnitActivation } from "../../rust/legalActionUtils";
import type { LegalAction } from "../../rust/types";
import { playSound } from "../../utils/audioManager";
import { ChoicePlates } from "../ChoicePlates";

export interface UnitAbilityItem {
  readonly index: number;
  readonly name: string;
  readonly value?: number;
  readonly element?: Element;
  readonly manaCost?: ManaColor;
  readonly canActivate: boolean;
  readonly action?: LegalAction;
}

export interface UnitAbilityMenuProps {
  /** The unit being acted on */
  unitInstanceId: string;
  /** Unit ID for definition lookup */
  unitId: UnitId;
  /** Legal ActivateUnit actions available for this unit */
  activations: readonly UnitActivation[];
  /** Callback when menu should close */
  onClose: () => void;
}

function formatAbilityTypeName(type: UnitAbilityType): string {
  switch (type) {
    case UNIT_ABILITY_ATTACK:
      return "Attack";
    case UNIT_ABILITY_BLOCK:
      return "Block";
    case UNIT_ABILITY_RANGED_ATTACK:
      return "Ranged Attack";
    case UNIT_ABILITY_SIEGE_ATTACK:
      return "Siege Attack";
    case UNIT_ABILITY_MOVE:
      return "Move";
    case UNIT_ABILITY_INFLUENCE:
      return "Influence";
    case UNIT_ABILITY_HEAL:
      return "Heal";
    case UNIT_ABILITY_SWIFT:
      return "Swift";
    case UNIT_ABILITY_BRUTAL:
      return "Brutal";
    case UNIT_ABILITY_POISON:
      return "Poison";
    case UNIT_ABILITY_PARALYZE:
      return "Paralyze";
    default:
      return "Ability";
  }
}

function formatAbilityLabel(abilityDef: UnitAbility): { name: string; value?: number } {
  if (abilityDef.displayName) {
    return { name: abilityDef.displayName };
  }
  return {
    name: formatAbilityTypeName(abilityDef.type),
    ...(abilityDef.value !== undefined ? { value: abilityDef.value } : {}),
  };
}

/**
 * Build display items for all abilities on a unit paired with legal ActivateUnit actions.
 */
export function buildUnitAbilityItems(
  unitId: UnitId,
  activations: readonly UnitActivation[]
): UnitAbilityItem[] {
  const unitDef = UNITS[unitId];
  const byIndex = new Map<number, LegalAction>();
  for (const activation of activations) {
    byIndex.set(activation.abilityIndex, activation.action);
  }

  const definedAbilities = unitDef?.abilities ?? [];
  const items: UnitAbilityItem[] = definedAbilities.map((abilityDef, index) => {
    const action = byIndex.get(index);
    const { name, value } = formatAbilityLabel(abilityDef);
    return {
      index,
      name,
      ...(value !== undefined ? { value } : {}),
      ...(abilityDef.element !== undefined ? { element: abilityDef.element } : {}),
      ...(abilityDef.manaCost !== undefined ? { manaCost: abilityDef.manaCost } : {}),
      canActivate: action !== undefined,
      ...(action !== undefined ? { action } : {}),
    };
  });

  // Defensive fallback if the engine exposes an ability slot beyond static TS definitions
  for (const activation of activations) {
    if (activation.abilityIndex >= definedAbilities.length) {
      items.push({
        index: activation.abilityIndex,
        name: `Ability ${activation.abilityIndex + 1}`,
        canActivate: true,
        action: activation.action,
      });
    }
  }

  return items;
}

const ELEMENT_WORDS: Partial<Record<Element, string>> = {
  [ELEMENT_FIRE]: "Fire",
  [ELEMENT_ICE]: "Ice",
  [ELEMENT_COLD_FIRE]: "Cold Fire",
};

function describeAbility({ name, value, element }: UnitAbilityItem): string {
  return [element && ELEMENT_WORDS[element], name, value].filter((word) => word !== undefined).join(" ");
}

export function UnitAbilityMenu({
  unitInstanceId,
  unitId,
  activations,
  onClose,
}: UnitAbilityMenuProps) {
  const { sendAction } = useGame();
  const menuRef = useRef<HTMLDivElement>(null);

  const unitDef = UNITS[unitId];
  const abilityItems = useMemo(
    () => buildUnitAbilityItems(unitId, activations),
    [unitId, activations]
  );

  // Handle clicking outside to close
  useEffect(() => {
    const handleClickOutside = (e: MouseEvent) => {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) {
        onClose();
      }
    };

    // Use capture phase so we get the event before it bubbles
    document.addEventListener("mousedown", handleClickOutside, true);
    return () => document.removeEventListener("mousedown", handleClickOutside, true);
  }, [onClose]);

  // Handle Escape key to close
  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        onClose();
      }
    };
    document.addEventListener("keydown", handleKeyDown);
    return () => document.removeEventListener("keydown", handleKeyDown);
  }, [onClose]);

  const handleSelect = useCallback(
    (id: string) => {
      const ability = abilityItems.find(({ index }) => String(index) === id);
      if (!ability?.action) return;

      playSound("cardPlay");
      sendAction(ability.action);
      onClose();
    },
    [abilityItems, sendAction, onClose]
  );

  if (!unitDef) return null;

  return (
    <div ref={menuRef} className="unit-ability-menu" data-unit-instance-id={unitInstanceId}>
      <ChoicePlates
        question={unitDef.name}
        plates={abilityItems.map((ability) => ({
          id: String(ability.index),
          text: describeAbility(ability),
          detail: ability.manaCost && `Costs ${ability.manaCost} mana`,
          isDisabled: !ability.canActivate,
        }))}
        onSelect={handleSelect}
      />
    </div>
  );
}
