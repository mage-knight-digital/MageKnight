/**
 * UnitAbilityMenu - what a unit can do, standing above its card.
 *
 * All of its printed abilities are listed, so you can see what it could do at
 * another moment. The engine says which can be used now.
 */

import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, type CSSProperties } from "react";
import { createPortal } from "react-dom";
import {
  getUnit,
  RESIST_FIRE,
  RESIST_ICE,
  RESIST_PHYSICAL,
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
  type ResistanceType,
  type UnitAbility,
  type UnitAbilityType,
} from "@mage-knight/shared";
import { useOptionalRegisterOverlay } from "../../contexts/OverlayContext";
import { useGame } from "../../hooks/useGame";
import type { UnitActivation } from "../../rust/legalActionUtils";
import type { LegalAction } from "../../rust/types";
import { playSound } from "../../utils/audioManager";
import { ELEMENT_DISPLAY_NAMES } from "../../utils/elementDisplay";
import { isUnhandledEscapeKey } from "../../utils/hotkeys";
import { observeElementsResize } from "../../utils/observeResize";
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

const UNIT_MENU_VIEWPORT_MARGIN = 12;
const UNIT_MENU_PLATE_GAP = 8;
const UNIT_MENU_ANCHOR_GAP = 12;

export interface UnitAbilityMenuPosition {
  readonly mode: "anchored" | "viewport";
  readonly left: number;
  readonly top: number;
}

/**
 * Position a portaled UnitAbilityMenu above its unit button while clamping horizontally
 * inside `[max(12, heroMatRight + 8), min(W - 12, turnPlateLeft - 8) - menuWidth]`.
 * Falls back to viewport-centered positioning when the middle corridor is narrower than the menu.
 */
export function computeUnitAbilityMenuPosition(params: {
  readonly viewport: { readonly width: number; readonly height: number };
  readonly anchorRect: { readonly left: number; readonly top: number; readonly width: number };
  readonly menuSize: { readonly width: number; readonly height: number };
  readonly heroMatRight?: number | null;
  readonly turnPlateLeft?: number | null;
}): UnitAbilityMenuPosition {
  const { viewport, anchorRect, menuSize, heroMatRight, turnPlateLeft } = params;
  const menuW = Math.min(menuSize.width, Math.max(1, viewport.width - UNIT_MENU_VIEWPORT_MARGIN * 2));
  const menuH = Math.min(menuSize.height, Math.max(1, viewport.height - UNIT_MENU_VIEWPORT_MARGIN * 2));

  const leftBound = Math.max(
    UNIT_MENU_VIEWPORT_MARGIN,
    heroMatRight != null && heroMatRight > 0 ? Math.ceil(heroMatRight) + UNIT_MENU_PLATE_GAP : UNIT_MENU_VIEWPORT_MARGIN,
  );
  const rightBound = Math.min(
    viewport.width - UNIT_MENU_VIEWPORT_MARGIN,
    turnPlateLeft != null && turnPlateLeft < viewport.width
      ? Math.floor(turnPlateLeft) - UNIT_MENU_PLATE_GAP
      : viewport.width - UNIT_MENU_VIEWPORT_MARGIN,
  );

  if (rightBound - leftBound >= menuW) {
    const desiredLeft = anchorRect.left + anchorRect.width / 2 - menuW / 2;
    const left = Math.round(Math.max(leftBound, Math.min(desiredLeft, rightBound - menuW)));
    const desiredTop = anchorRect.top - UNIT_MENU_ANCHOR_GAP - menuH;
    const top = Math.round(
      Math.max(
        UNIT_MENU_VIEWPORT_MARGIN,
        Math.min(desiredTop, viewport.height - UNIT_MENU_VIEWPORT_MARGIN - menuH),
      ),
    );
    return { mode: "anchored", left, top };
  }

  return {
    mode: "viewport",
    left: Math.round(Math.max(UNIT_MENU_VIEWPORT_MARGIN, (viewport.width - menuW) / 2)),
    top: Math.round(Math.max(UNIT_MENU_VIEWPORT_MARGIN, (viewport.height - menuH) / 2)),
  };
}

const RESISTANCE_MENU_NAMES: Readonly<Record<ResistanceType, string>> = {
  [RESIST_PHYSICAL]: "Physical",
  [RESIST_FIRE]: "Fire",
  [RESIST_ICE]: "Ice",
};

function describeUnitStats(level: number, armor: number, resistances?: readonly ResistanceType[]): string {
  const base = `Level ${level}, Armor ${armor}`;
  if (!resistances || resistances.length === 0) return base;
  const resistList = resistances.map((r) => RESISTANCE_MENU_NAMES[r]).join(", ");
  return `${base}, resists ${resistList}`;
}

function clearInlineMenuPosition(el: HTMLElement): void {
  el.style.left = "";
  el.style.top = "";
  el.style.bottom = "";
  el.style.transform = "";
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
  useOptionalRegisterOverlay(true);

  const unitDef = getUnit(unitId);
  const abilityItems = useMemo(
    () => buildUnitAbilityItems(unitId, activations),
    [unitId, activations]
  );

  // Position the portaled menu above the clicked unit button while clamping strictly clear
  // of HeroMat (left) and TurnPlate (right) at z-index 260. Always clear inline offsets when
  // switching back to viewport placement or unmounting so resize never clips off-screen.
  useLayoutEffect(() => {
    const el = menuRef.current;
    if (!el) return;
    if (placement === "viewport" || typeof document === "undefined") {
      clearInlineMenuPosition(el);
      el.dataset["placement"] = "viewport";
      return;
    }

    const updatePosition = () => {
      const anchor = Array.from(
        document.querySelectorAll<HTMLElement>("button[data-unit-instance-id]"),
      ).find((btn) => btn.getAttribute("data-unit-instance-id") === unitInstanceId);
      const anchorRect = anchor?.getBoundingClientRect();
      const menuW = el.offsetWidth || Math.ceil(el.getBoundingClientRect().width);
      const menuH = el.offsetHeight || Math.ceil(el.getBoundingClientRect().height);
      if (!anchorRect || anchorRect.width <= 0 || menuW <= 0 || menuH <= 0) return;

      const heroRect = document.querySelector(".hero-mat")?.getBoundingClientRect();
      const turnRect = document.querySelector(".turn-plate")?.getBoundingClientRect();
      const pos = computeUnitAbilityMenuPosition({
        viewport: { width: window.innerWidth, height: window.innerHeight },
        anchorRect,
        menuSize: { width: menuW, height: menuH },
        heroMatRight: heroRect && heroRect.width > 0 ? heroRect.right : null,
        turnPlateLeft: turnRect && turnRect.width > 0 ? turnRect.left : null,
      });

      el.style.left = `${pos.left}px`;
      el.style.top = `${pos.top}px`;
      el.style.bottom = "auto";
      el.style.transform = "none";
      el.dataset["placement"] = pos.mode === "viewport" ? "viewport" : "above";
    };

    updatePosition();
    let resizeRafId: number | null = null;
    const handleWindowResize = () => {
      if (resizeRafId !== null) return;
      resizeRafId = window.requestAnimationFrame(() => {
        resizeRafId = null;
        updatePosition();
      });
    };
    window.addEventListener("resize", handleWindowResize, { passive: true });
    const stopObserving = observeElementsResize([el], updatePosition);
    return () => {
      if (resizeRafId !== null) window.cancelAnimationFrame(resizeRafId);
      window.removeEventListener("resize", handleWindowResize);
      stopObserving();
      clearInlineMenuPosition(el);
    };
  }, [placement, unitInstanceId, abilityItems.length]);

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

  // Handle Escape key to close (capture phase prevents lower overlays from also reacting)
  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      if (isUnhandledEscapeKey(e)) {
        e.preventDefault();
        e.stopPropagation();
        onClose();
      }
    };
    window.addEventListener("keydown", handleKeyDown, true);
    return () => window.removeEventListener("keydown", handleKeyDown, true);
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
    placement === "viewport"
      ? "unit-ability-menu unit-ability-menu--viewport"
      : "unit-ability-menu unit-ability-menu--portal";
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
        note={describeUnitStats(unitDef.level, unitDef.armor, unitDef.resistances)}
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

  return typeof document !== "undefined" ? createPortal(menu, document.body) : menu;
}
