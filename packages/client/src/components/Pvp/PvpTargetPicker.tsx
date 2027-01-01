/**
 * PvpTargetPicker - blocking interactive target picker for PvP combat choices:
 * SelectCombatEnemy, KnowYourPreyTarget, PvpBlockEffectTarget (Burning Shield /
 * Shield Bash), WingsOfNightTarget, BannerOfFearTarget, and PossessEnemyTarget.
 */

import { useMemo } from "react";
import { formatEntityName } from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { extractChoiceOptions, hasAction } from "../../rust/legalActionUtils";
import {
  ACTION_UNDO,
  PVP_TARGET_PICKER_BANNER_OF_FEAR,
  PVP_TARGET_PICKER_BURNING_SHIELD,
  PVP_TARGET_PICKER_KNOW_YOUR_PREY,
  PVP_TARGET_PICKER_POSSESS_ENEMY,
  PVP_TARGET_PICKER_SELECT_COMBAT_ENEMY,
  PVP_TARGET_PICKER_SHIELD_BASH,
  PVP_TARGET_PICKER_WINGS_OF_NIGHT,
  type ClientPvpTargetPickerData,
} from "../../rust/types";
import { TableGlyph, TABLE_GLYPH_UNDO } from "../TableGlyph";
import { TableQuestion } from "../TableQuestion";
import {
  formatElementalParts,
  formatResistanceList,
  getPvpOpponent,
  getUnitDisplayInfo,
} from "./pvpDisplayUtils";
import "./PvpCombat.css";

function getPickerCopy(picker: ClientPvpTargetPickerData): {
  readonly title: string;
  readonly subtitle: string;
} {
  switch (picker.kind) {
    case PVP_TARGET_PICKER_SELECT_COMBAT_ENEMY:
      return {
        title: "Select Combat Target",
        subtitle: "Choose an eligible opponent unit or attack to affect.",
      };
    case PVP_TARGET_PICKER_KNOW_YOUR_PREY:
      return {
        title: "Know Your Prey",
        subtitle: "Choose an opponent unit to strip resistances, or target the opponent attack.",
      };
    case PVP_TARGET_PICKER_BURNING_SHIELD:
      return {
        title: "Burning Shield",
        subtitle: "Choose a contributing opponent unit to wound.",
      };
    case PVP_TARGET_PICKER_SHIELD_BASH:
      return {
        title: "Shield Bash",
        subtitle:
          picker.armorReduction != null
            ? `Choose an opponent unit to reduce Armor by ${picker.armorReduction}.`
            : "Choose an opponent unit to reduce Armor.",
      };
    case PVP_TARGET_PICKER_WINGS_OF_NIGHT:
      return {
        title: "Wings of Night",
        subtitle:
          picker.targetsSoFar && picker.targetsSoFar > 0
            ? `Prevent another contributing unit's attack (${picker.targetsSoFar} prevented; next costs ${picker.targetsSoFar} Move) or finish.`
            : "Choose a contributing opponent unit to prevent its attack.",
      };
    case PVP_TARGET_PICKER_BANNER_OF_FEAR:
      return {
        title: "Banner of Fear",
        subtitle:
          picker.targetsSoFar && picker.targetsSoFar > 0
            ? `Prevent another contributing unit's attack (${picker.targetsSoFar} of 3 prevented, 0 Move cost) or finish.`
            : "Choose up to 3 contributing opponent units to prevent their attacks (0 Move cost).",
      };
    case PVP_TARGET_PICKER_POSSESS_ENEMY:
      return {
        title: "Possess Enemy",
        subtitle: "Choose a contributing opponent unit to prevent and claim its attack for Melee.",
      };
  }
}

export function PvpTargetPicker() {
  const { state, legalActions, sendAction, epoch } = useGame();
  const myPlayer = useMyPlayer();

  const choiceOptions = useMemo(() => extractChoiceOptions(legalActions), [legalActions]);
  const canUndo = hasAction(legalActions, ACTION_UNDO);

  const pvp = state?.pvpCombat;
  const picker = myPlayer?.pending?.pvpTargetPicker;

  if (!state || !pvp || !picker || choiceOptions.length === 0) {
    return null;
  }

  const opponent = getPvpOpponent(state, pvp, myPlayer?.id);
  const { title, subtitle } = getPickerCopy(picker);
  const excludedResistanceName = picker.excludedResistance
    ? formatEntityName(picker.excludedResistance)
    : undefined;
  const contributions = pvp.pendingAttack?.contributions ?? [];

  return (
    <TableQuestion testId="pvp-target-picker">
      <section className="pvp-picker" role="group" aria-label={title}>
        <h2 className="pvp-picker__title">{title}</h2>
        <p className="pvp-picker__subtitle">{subtitle}</p>

        {excludedResistanceName && (
          <span className="pvp-badge pvp-badge--alert" data-testid="pvp-picker-exclusion">
            Excludes {excludedResistanceName}-resistant units
          </span>
        )}

        <div className="pvp-picker__list">
          {picker.options.map((option) => {
            const choice = choiceOptions.find((c) => c.choiceIndex === option.choiceIndex);
            if (!choice) return null;

            if (option.isDone) {
              return (
                <button
                  key={`done-${option.choiceIndex}`}
                  type="button"
                  className="pvp-btn pvp-btn--accent"
                  data-testid="pvp-target-done-btn"
                  onClick={() => sendAction(choice.action, epoch)}
                >
                  Done
                </button>
              );
            }

            if (option.isOpponentAttack) {
              return (
                <button
                  key={`attack-${option.choiceIndex}`}
                  type="button"
                  className="pvp-btn pvp-btn--accent pvp-damage-panel__choice"
                  data-testid="pvp-target-opponent-attack"
                  onClick={() => sendAction(choice.action, epoch)}
                >
                  <strong>Opponent&apos;s Attack</strong>
                  <span className="pvp-damage-panel__detail">
                    Target the committed attack directly (e.g., remove Swiftness / element)
                  </span>
                </button>
              );
            }

            const unit = option.unitInstanceId
              ? opponent?.units.find((u) => u.instanceId === option.unitInstanceId)
              : undefined;
            const stats = unit ? pvp.unitStats?.[unit.instanceId] : undefined;
            const info = unit ? getUnitDisplayInfo(unit, stats) : undefined;
            const contrib = unit
              ? contributions.find((c) => c.unitInstanceId === unit.instanceId && !c.prevented)
              : undefined;
            const contribSummary = contrib
              ? formatElementalParts(contrib.elements)
                  .map((p) => `${p.value} ${p.label}`)
                  .join(", ")
              : "";

            return (
              <button
                key={`opt-${option.choiceIndex}`}
                type="button"
                className="pvp-btn pvp-damage-panel__choice"
                data-testid={`pvp-target-option-${option.choiceIndex}`}
                onClick={() => sendAction(choice.action, epoch)}
              >
                <strong>{info?.name ?? option.label}</strong>
                {info && unit && (
                  <span className="pvp-damage-panel__detail">
                    Armor{" "}
                    {info.isArmorModified
                      ? `${info.effectiveArmor} (printed ${info.printedArmor})`
                      : info.effectiveArmor}
                    {info.resistances.length > 0
                      ? ` · Resists ${formatResistanceList(info.resistances)}`
                      : ""}
                    {` · ${formatEntityName(unit.state)}`}
                    {contribSummary ? ` · Attacking: ${contribSummary}` : ""}
                  </span>
                )}
              </button>
            );
          })}
        </div>

        {picker.excludedUnitIds && picker.excludedUnitIds.length > 0 && (
          <div className="pvp-picker__excluded">
            <h3 className="pvp-damage-panel__group-title">Excluded Units</h3>
            {picker.excludedUnitIds.map((uid) => {
              const unit = opponent?.units.find((u) => u.instanceId === uid);
              const stats = pvp.unitStats?.[uid];
              const info = unit ? getUnitDisplayInfo(unit, stats) : undefined;
              return (
                <div
                  key={uid}
                  className="pvp-picker__excluded-item"
                  data-testid={`pvp-excluded-unit-${uid}`}
                  aria-disabled="true"
                >
                  <span>
                    {info?.name ?? uid}
                    {info ? ` (Armor ${info.effectiveArmor})` : ""}
                  </span>
                  <span>
                    {excludedResistanceName
                      ? `Excluded (${excludedResistanceName} Resistance)`
                      : "Excluded"}
                  </span>
                </div>
              );
            })}
          </div>
        )}

        {canUndo && (
          <button
            type="button"
            className="pvp-btn pvp-btn--sm"
            data-testid="pvp-target-undo-btn"
            onClick={() => sendAction(ACTION_UNDO, epoch)}
          >
            <TableGlyph name={TABLE_GLYPH_UNDO} />
            Undo
          </button>
        )}
      </section>
    </TableQuestion>
  );
}
