/**
 * UnitAbilityMenu - Popup menu for selecting unit abilities
 *
 * Displays available abilities for a unit, showing which can be activated
 * in the current game phase based on Rust LegalAction::ActivateUnit entries.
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
import "./UnitAbilityMenu.css";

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
  /** Position for menu placement (unit's bounding rect) */
  sourceRect: DOMRect;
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
  const unitDef = UNITS[unitId as UnitId];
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

/**
 * Format element for display
 */
function formatElement(element: Element | undefined): string | null {
  if (!element) return null;
  switch (element) {
    case ELEMENT_FIRE:
      return "🔥";
    case ELEMENT_ICE:
      return "❄️";
    case ELEMENT_COLD_FIRE:
      return "🔥❄️";
    default:
      return null;
  }
}

export function UnitAbilityMenu({
  unitInstanceId,
  unitId,
  activations,
  sourceRect,
  onClose,
}: UnitAbilityMenuProps) {
  const { sendAction } = useGame();
  const menuRef = useRef<HTMLDivElement>(null);

  const unitDef = UNITS[unitId as UnitId];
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

  const handleAbilityClick = useCallback(
    (ability: UnitAbilityItem) => {
      if (!ability.canActivate || !ability.action) return;

      playSound("cardPlay");
      sendAction(ability.action);
      onClose();
    },
    [sendAction, onClose]
  );

  // Calculate menu position - center above the unit
  const menuStyle: React.CSSProperties = {
    position: "fixed",
    left: sourceRect.left + sourceRect.width / 2,
    top: sourceRect.top - 10, // Position above the unit
    transform: "translate(-50%, -100%)",
    zIndex: 10000,
  };

  if (!unitDef) {
    return null;
  }

  return (
    <div
      ref={menuRef}
      className="unit-ability-menu"
      style={menuStyle}
      data-unit-instance-id={unitInstanceId}
    >
      <div className="unit-ability-menu__header">
        <span className="unit-ability-menu__title">{unitDef.name}</span>
        <button
          className="unit-ability-menu__close"
          onClick={onClose}
          aria-label="Close"
        >
          ×
        </button>
      </div>
      <div className="unit-ability-menu__abilities">
        {abilityItems.map((ability) => {
          const elementIcon = formatElement(ability.element);
          const valueText = ability.value !== undefined ? ` ${ability.value}` : "";
          const manaSuffix = ability.manaCost ? ` (${ability.manaCost})` : "";

          return (
            <button
              key={ability.index}
              className={`unit-ability-menu__ability ${
                ability.canActivate
                  ? "unit-ability-menu__ability--activatable"
                  : "unit-ability-menu__ability--disabled"
              }`}
              onClick={() => handleAbilityClick(ability)}
              disabled={!ability.canActivate}
            >
              <span className="unit-ability-menu__ability-name">
                {ability.name}
                {valueText}
                {manaSuffix}
                {elementIcon && (
                  <span className="unit-ability-menu__ability-element">
                    {elementIcon}
                  </span>
                )}
              </span>
            </button>
          );
        })}
      </div>
    </div>
  );
}
