/**
 * EnemyDetailPanel - Full rulebook details for an enemy
 *
 * Shows when player clicks an enemy token during combat.
 * Displays actual rulebook text for abilities and resistances.
 * Uses actual game icons instead of emojis.
 */

import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { EnemyAbilityType, EnemyDefinition, Element } from "@mage-knight/shared";
import {
  ABILITY_DESCRIPTIONS,
  ELEMENT_PHYSICAL,
  ENEMIES,
  RESIST_FIRE,
  RESIST_ICE,
  RESIST_PHYSICAL,
  RESISTANCE_DESCRIPTIONS,
} from "@mage-knight/shared";
import type { ResistanceType } from "@mage-knight/shared";
import type { ClientCombatEnemy } from "../../rust";
import { useOptionalRegisterOverlay } from "../../contexts/OverlayContext";
import { GameIcon, getEnemyAbilityIconType, type GameIconType } from "../Icons";
import { getElementInfo, getEnemyAttackElements, getEnemyAttacks, groupEnemyAttacks } from "../../utils/enemyAttacks";
import { isUnhandledEscapeKey } from "../../utils/hotkeys";
import { observeElementsResize } from "../../utils/observeResize";
import { assetUrl, getEnemyImageUrl } from "../../assets/assetPaths";
import "./EnemyDetailPanel.css";

// Icon paths for abilities (fallback for abilities without GameIcon support)
const icon = (file: string): string => assetUrl(`icons/${file}`);

const ABILITY_ICONS: Record<string, string> = {
  swift: icon("swift.png"),
  brutal: icon("brutal.png"),
  poison: icon("poison.png"),
  paralyze: icon("paralyze.png"),
  summon: icon("summon.png"),
  cumbersome: icon("cumbersome.png"),
};

// Icon paths for resistances
const RESISTANCE_ICONS: Record<ResistanceType, GameIconType> = {
  [RESIST_PHYSICAL]: "physical_resist",
  [RESIST_FIRE]: "fire_resist",
  [RESIST_ICE]: "ice_resist",
};

function getAttackIconType(element: Element): GameIconType {
  return element === ELEMENT_PHYSICAL ? "attack" : (element as GameIconType);
}

interface EnemyDetailPanelProps {
  enemy: ClientCombatEnemy;
  /** Faction Leader levels already marked with a Shield token, highest first. */
  markedLevels?: readonly number[];
  onClose: () => void;
}

export function EnemyDetailPanel({ enemy, markedLevels = [], onClose }: EnemyDetailPanelProps) {
  const definition = (ENEMIES as Partial<Record<string, EnemyDefinition>>)[enemy.enemyId];
  const attackSource = definition ?? enemy;
  const attacks = getEnemyAttacks(attackSource);
  const attackGroups = groupEnemyAttacks(attacks);
  const summons = enemy.summons ?? [];
  const attackElements = getEnemyAttackElements(attackSource);
  const nonPhysicalElements = attackElements.filter((element) => element !== ELEMENT_PHYSICAL);
  const activeResistances: readonly ResistanceType[] = enemy.effectiveResistances ?? enemy.resistances;
  const activeResistanceSet = new Set<ResistanceType>(activeResistances);
  const strippedResistances: ResistanceType[] = enemy.resistances.filter(
    (resistance) => !activeResistanceSet.has(resistance),
  );
  const hasResistances = activeResistances.length > 0 || strippedResistances.length > 0;
  const hasElementalAttacks = nonPhysicalElements.length > 0;
  const hasMultipleAttacks = attacks.length > 1;
  const primaryElement = attacks[0]?.element ?? enemy.attackElement;
  const primaryElementInfo = getElementInfo(primaryElement);
  const effectiveArmor = enemy.effectiveArmor;
  const isArmorModified = effectiveArmor !== enemy.armor;
  const scrollRef = useRef<HTMLDivElement>(null);
  const [canScrollDown, setCanScrollDown] = useState(false);
  useOptionalRegisterOverlay(true);

  // Track overflow dynamically so long enemy rule sheets display a bottom scroll-fade & cue.
  useEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    const syncScroll = () => {
      const hasMore = el.scrollHeight - el.clientHeight - el.scrollTop > 10;
      setCanScrollDown((prev) => (prev === hasMore ? prev : hasMore));
    };
    syncScroll();
    el.addEventListener("scroll", syncScroll, { passive: true });
    const stopObserving = observeElementsResize([el], syncScroll);
    window.addEventListener("resize", syncScroll, { passive: true });
    return () => {
      el.removeEventListener("scroll", syncScroll);
      stopObserving();
      window.removeEventListener("resize", syncScroll);
    };
  }, [enemy.enemyId, enemy.abilities.length, activeResistances.length, strippedResistances.length]);

  // Handle ESC key to close (capture phase prevents underlying combat/table listeners from also reacting)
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

  return createPortal(
    <div className="enemy-detail-backdrop wt-scrim-in" onClick={onClose}>
      <div className="enemy-detail-shell wt-modal-in" onClick={(e) => e.stopPropagation()}>
        <div
          className="enemy-detail-panel"
          ref={scrollRef}
          data-can-scroll-down={canScrollDown ? "true" : undefined}
        >
        {/* Header with enemy image */}
        <div className="enemy-detail-header">
          <div className="enemy-detail-header-content">
            {!enemy.isFactionLeader && (
              <img
                src={getEnemyImageUrl(enemy.enemyId)}
                alt={enemy.name}
                className="enemy-detail-portrait"
              />
            )}
            <div className="enemy-detail-header-text">
              <h2 className="enemy-detail-name">{enemy.name}</h2>
              {enemy.leaderLevel !== undefined && <span>Level {enemy.leaderLevel}</span>}
              {markedLevels.length > 0 && <span>Shields on levels {markedLevels.join(", ")}</span>}
            </div>
          </div>
          <button className="enemy-detail-close" onClick={onClose} type="button" aria-label="Close" title="Close (Esc)">
            ✕
          </button>
        </div>

        {/* Stats */}
        <div className="enemy-detail-stats">
          {summons.length === 0 && !hasMultipleAttacks && attackGroups.length === 1 ? (
            <div className="enemy-detail-stat enemy-detail-stat--attacks">
              <GameIcon
                type={getAttackIconType(attackGroups[0]!.element)}
                className="enemy-detail-stat-icon"
              />
              <div className="enemy-detail-stat-content enemy-detail-stat-content--attacks">
                <div className="enemy-detail-attack-groups">
                  <span className="enemy-detail-attack-group">
                    <span
                      className="enemy-detail-stat-value"
                      style={{ color: getElementInfo(attackGroups[0]!.element).color }}
                    >
                      {attackGroups[0]!.damage}
                    </span>
                  </span>
                </div>
                <span className="enemy-detail-stat-label">
                  {primaryElement !== ELEMENT_PHYSICAL ? primaryElementInfo.name : "Attack"}
                </span>
              </div>
            </div>
          ) : (
            <div
              className={`enemy-detail-stat enemy-detail-stat--attacks${hasMultipleAttacks ? " enemy-detail-stat--multi-attack" : ""}`}
            >
              <div className="enemy-detail-stat-content enemy-detail-stat-content--attacks">
                <div className="enemy-detail-attack-groups">
                  {summons.length > 0 && (
                    <span className="enemy-detail-stat-value">
                      {summons.every((color) => color === summons[0])
                        ? `${summons.length} ${summons[0]}`
                        : summons.join(" + ")}
                    </span>
                  )}
                  {attackGroups.map((group, groupIndex) => {
                    const elementInfo = getElementInfo(group.element);
                    return (
                      <span
                        key={`${group.element}-${group.damage}-${groupIndex}`}
                        className="enemy-detail-attack-group"
                      >
                        <GameIcon
                          type={getAttackIconType(group.element)}
                          className="enemy-detail-stat-icon"
                        />
                        <span className="enemy-detail-stat-value" style={{ color: elementInfo.color }}>
                          {group.damage}
                          {group.count > 1 ? `×${group.count}` : ""}
                        </span>
                        {groupIndex < attackGroups.length - 1 && (
                          <span className="enemy-detail-attack-separator">+</span>
                        )}
                      </span>
                    );
                  })}
                </div>
                <span className="enemy-detail-stat-label">
                  {summons.length > 0
                    ? "Summons"
                    : hasMultipleAttacks
                      ? "Attacks"
                      : primaryElement !== ELEMENT_PHYSICAL
                        ? primaryElementInfo.name
                        : "Attack"}
                </span>
              </div>
            </div>
          )}
          {!enemy.isVolkare && (
            <>
              <div className="enemy-detail-stat">
                <GameIcon type="armor" className="enemy-detail-stat-icon" />
                <div className="enemy-detail-stat-content">
                  {isArmorModified ? (
                    <span className="enemy-detail-stat-armor-modified">
                      <s className="enemy-detail-stat-base">{enemy.armor}</s>
                      <span
                        className={`enemy-detail-stat-value ${
                          effectiveArmor < enemy.armor
                            ? "enemy-detail-stat-value--reduced"
                            : "enemy-detail-stat-value--increased"
                        }`}
                      >
                        {effectiveArmor}
                      </span>
                    </span>
                  ) : (
                    <span className="enemy-detail-stat-value">{enemy.armor}</span>
                  )}
                  <span className="enemy-detail-stat-label">Armor</span>
                </div>
              </div>
              <div className="enemy-detail-stat">
                <GameIcon type="fame" className="enemy-detail-stat-icon" />
                <div className="enemy-detail-stat-content">
                  <span className="enemy-detail-stat-value">{enemy.fame}</span>
                  <span className="enemy-detail-stat-label">
                    {enemy.isFactionLeader ? "Fame per level" : "Fame"}
                  </span>
                </div>
              </div>
            </>
          )}
        </div>

        {/* Attack Element Info */}
        {nonPhysicalElements.length > 0 && (
          <div className="enemy-detail-section">
            <h3 className="enemy-detail-section-title">
              {nonPhysicalElements.length > 1 ? "Attack Elements" : "Attack"}
            </h3>
            {nonPhysicalElements.map((element) => {
              const elementInfo = getElementInfo(element);
              return (
                <div key={element} className="enemy-detail-element-entry">
                  <div className="enemy-detail-section-header">
                    <span
                      className={`enemy-detail-element-badge enemy-detail-element-badge--${element}`}
                    >
                      <GameIcon
                        type={getAttackIconType(element)}
                        size="sm"
                        className="enemy-detail-element-icon"
                      />
                      {elementInfo.name}
                    </span>
                  </div>
                  <p className="enemy-detail-rule">{elementInfo.blockTip}</p>
                </div>
              );
            })}
          </div>
        )}

        {/* Abilities */}
        {enemy.abilities.length > 0 && (
          <div className="enemy-detail-section">
            <h3 className="enemy-detail-section-title">Abilities</h3>
            <div className="enemy-detail-abilities">
              {enemy.abilities.map((ability) => {
                const desc = ABILITY_DESCRIPTIONS[ability as EnemyAbilityType];
                if (!desc) return null;
                // Resolve bespoke emblem / GameIcon first, fallback to image path, then to text
                const iconType = getEnemyAbilityIconType(ability, desc.icon);
                const iconPath = ABILITY_ICONS[ability] || null;
                return (
                  <div key={ability} className="enemy-detail-ability">
                    <div className="enemy-detail-ability-header">
                      {iconType ? (
                        <GameIcon type={iconType} className="enemy-detail-ability-icon" />
                      ) : iconPath ? (
                        <img src={iconPath} alt={desc.name} className="enemy-detail-ability-icon" />
                      ) : (
                        <span className="enemy-detail-ability-icon-fallback">{desc.icon}</span>
                      )}
                      <span className="enemy-detail-ability-name">{desc.name}</span>
                    </div>
                    <p className="enemy-detail-rule">{desc.fullDesc}</p>
                  </div>
                );
              })}
            </div>
          </div>
        )}

        {/* Resistances */}
        {hasResistances && (
          <div className="enemy-detail-section">
            <h3 className="enemy-detail-section-title">Resistances</h3>
            <div className="enemy-detail-resistances">
              {activeResistances.map((resistance) => {
                const desc = RESISTANCE_DESCRIPTIONS[resistance];
                const iconType = RESISTANCE_ICONS[resistance] || null;
                return (
                  <div key={resistance} className="enemy-detail-resistance">
                    <div className="enemy-detail-resistance-header">
                      {iconType ? (
                        <GameIcon type={iconType} className="enemy-detail-resistance-icon" />
                      ) : (
                        <span className="enemy-detail-resistance-icon-fallback">{desc.icon}</span>
                      )}
                      <span className="enemy-detail-resistance-name">{desc.name}</span>
                    </div>
                    <p className="enemy-detail-rule">{desc.fullDesc}</p>
                    <p className="enemy-detail-tip">{desc.counter}</p>
                  </div>
                );
              })}
              {strippedResistances.map((resistance) => {
                const desc = RESISTANCE_DESCRIPTIONS[resistance];
                const iconType = RESISTANCE_ICONS[resistance] || null;
                return (
                  <div
                    key={resistance}
                    className="enemy-detail-resistance enemy-detail-resistance--removed"
                  >
                    <div className="enemy-detail-resistance-header">
                      {iconType ? (
                        <GameIcon type={iconType} className="enemy-detail-resistance-icon" />
                      ) : (
                        <span className="enemy-detail-resistance-icon-fallback">{desc.icon}</span>
                      )}
                      <s className="enemy-detail-resistance-name enemy-detail-resistance-name--removed">
                        {desc.name}
                      </s>
                      <span className="enemy-detail-resistance-status">Removed</span>
                    </div>
                    <p className="enemy-detail-rule">
                      Removed for this combat. Attacks of this type deal full damage.
                    </p>
                  </div>
                );
              })}
            </div>
          </div>
        )}

        {/* No special traits */}
        {enemy.abilities.length === 0 && !hasResistances && !hasElementalAttacks && (
          <div className="enemy-detail-section">
            <p className="enemy-detail-note">
              This enemy has no special abilities or resistances. Standard attacks and blocks are fully effective.
            </p>
          </div>
        )}
        </div>
        {canScrollDown && (
          <div className="enemy-detail-scroll-cue" aria-hidden="true">
            <span>More details below</span>
          </div>
        )}
      </div>
    </div>,
    document.body
  );
}
