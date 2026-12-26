/**
 * UnitAbilityMenu - what a unit can do, standing above its card.
 *
 * All of its printed abilities are listed, so you can see what it could do at
 * another moment. The engine says which can be used now.
 */

import { useCallback, useEffect, useMemo, useRef, type CSSProperties } from "react";
import { createPortal } from "react-dom";
import {
  getUnit,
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
} from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import type { UnitActivation } from "../../rust/legalActionUtils";
import type { LegalAction } from "../../rust/types";
import { playSound } from "../../utils/audioManager";
import { ELEMENT_DISPLAY_NAMES } from "../../utils/elementDisplay";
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
  unitId: string;
  /** Legal ActivateUnit actions available for this unit */
  activations: readonly UnitActivation[];
  /** Above the unit card, or centered in the viewport when space above is too short. */
  placement?: "above" | "viewport";
  /** Maximum height available inside the viewport for the menu panel. */
  maxHeight?: number;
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
  unitId: string,
  activations: readonly UnitActivation[]
): UnitAbilityItem[] {
  const unitDef = getUnit(unitId);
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
  [ELEMENT_FIRE]: ELEMENT_DISPLAY_NAMES[ELEMENT_FIRE],
  [ELEMENT_ICE]: ELEMENT_DISPLAY_NAMES[ELEMENT_ICE],
  [ELEMENT_COLD_FIRE]: ELEMENT_DISPLAY_NAMES[ELEMENT_COLD_FIRE],
};

function describeAbility({ name, value, element }: UnitAbilityItem): string {
  return [element && ELEMENT_WORDS[element], name, value].filter((word) => word !== undefined).join(" ");
}

export function UnitAbilityMenu({
  unitInstanceId,
  unitId,
  activations,
  placement = "above",
  maxHeight,
  onClose,
}: UnitAbilityMenuProps) {
  const { sendAction } = useGame();
  const menuRef = useRef<HTMLDivElement>(null);

  const unitDef = getUnit(unitId);
  const abilityItems = useMemo(
    () => buildUnitAbilityItems(unitId, activations),
    [unitId, activations]
  );

  // Handle clicking outside to close
  useEffect(() => {
    const handleClickOutside = (e: MouseEvent) => {
      const target = e.target;
      if (target instanceof Node && menuRef.current?.contains(target)) return;
      if (
        target instanceof globalThis.Element &&
        target.closest("button[data-unit-instance-id]")?.getAttribute("data-unit-instance-id") === unitInstanceId
      ) {
        return;
      }
      onClose();
    };

    // Use capture phase so we get the event before it bubbles
    document.addEventListener("mousedown", handleClickOutside, true);
    return () => document.removeEventListener("mousedown", handleClickOutside, true);
  }, [onClose, unitInstanceId]);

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

  const menuClassName =
    placement === "viewport" ? "unit-ability-menu unit-ability-menu--viewport" : "unit-ability-menu";
  const menuStyle = maxHeight !== undefined
    ? ({ "--unit-menu-max-height": `${maxHeight}px` } as CSSProperties)
    : undefined;

  const menu = (
    <div
      ref={menuRef}
      className={menuClassName}
      style={menuStyle}
      data-unit-instance-id={unitInstanceId}
      data-placement={placement}
    >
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

  return placement === "viewport" && typeof document !== "undefined"
    ? createPortal(menu, document.body)
    : menu;
}
