/**
 * EnemyTooltipContent - Shows enemy information in the hex tooltip
 *
 * Displays for each enemy:
 * - Name and color
 * - Attack value and element
 * - Armor value
 * - Fame reward
 * - Abilities (swift, poison, etc.) with short descriptions
 * - Resistances
 * - Rampaging indicator if applicable
 */

import type { EnemyAbilityType, Element } from "@mage-knight/shared";
import { ENEMIES, ABILITY_DESCRIPTIONS } from "@mage-knight/shared";
import type { ClientHexEnemy } from "../../rust";
import { GameIcon, type GameIconType } from "../Icons";
import { getEffectiveEnemyAbilities, getEnemyAttacks, groupEnemyAttacks } from "../../utils/enemyAttacks";
import { getEnemyTokenBackUrl } from "../../assets/assetPaths";
import { getTooltipLineStyle } from "./tooltipAnimation";

export interface EnemyTooltipContentProps {
  enemies: readonly ClientHexEnemy[];
  isAnimating: boolean;
  /** Whether to show "Guarded by:" header (when shown with site) */
  showHeader?: boolean;
  /** Starting index for animation delay (for chaining with other content) */
  startIndex?: number;
  /** Whether these are rampaging enemies */
  isRampaging?: boolean;
  /** Whether the Ambush Variant grants Ambush to these rampaging enemies */
  hasVariantAmbush?: boolean;
}

// Enemy token back images by color
const TOKEN_BACK_PATHS: Record<string, string> = {
  green: getEnemyTokenBackUrl("green"),
  gray: getEnemyTokenBackUrl("grey"),
  grey: getEnemyTokenBackUrl("grey"),
  brown: getEnemyTokenBackUrl("brown"),
  violet: getEnemyTokenBackUrl("violet"),
  red: getEnemyTokenBackUrl("red"),
  white: getEnemyTokenBackUrl("white"),
};

function getAttackIconType(element: Element): GameIconType {
  return element === "physical" ? "attack" : (element as GameIconType);
}

function getEnemyIdFromToken(tokenId: string): string {
  // Token ID format: "enemyId_instanceNumber" e.g., "swamp_dragon_0"
  const parts = tokenId.split("_");
  // Remove the last part (instance number)
  parts.pop();
  return parts.join("_");
}

export function EnemyTooltipContent({
  enemies,
  isAnimating,
  showHeader = false,
  startIndex = 0,
  isRampaging = false,
  hasVariantAmbush = false,
}: EnemyTooltipContentProps) {
  // Filter to only revealed enemies with token IDs
  const revealedEnemies = enemies.filter((e) => e.isRevealed && e.tokenId);
  const unrevealedCount = enemies.filter((e) => !e.isRevealed).length;
  const enemyBaseIndex = startIndex + (showHeader ? 1 : 0);

  return (
    <div className="enemy-tooltip">
      {showHeader && (
        <div className="enemy-tooltip__header" style={getTooltipLineStyle(startIndex, isAnimating)}>
          GUARDED BY
        </div>
      )}

      {revealedEnemies.map((enemy, idx) => {
        if (!enemy.tokenId) return null;

        const enemyId = getEnemyIdFromToken(enemy.tokenId);
        const definition = ENEMIES[enemyId as keyof typeof ENEMIES];

        if (!definition) {
          // Unknown enemy - show just the color
          const tokenBackPath = TOKEN_BACK_PATHS[enemy.color];
          return (
            <div
              key={idx}
              className={`enemy-tooltip__enemy ${isRampaging ? "enemy-tooltip__enemy--rampaging" : ""}`}
              style={getTooltipLineStyle(enemyBaseIndex + idx, isAnimating)}
            >
              <div className="enemy-tooltip__enemy-header">
                {tokenBackPath && (
                  <img
                    src={tokenBackPath}
                    alt={`${enemy.color} enemy`}
                    className="enemy-tooltip__token-back"
                  />
                )}
                <span className="enemy-tooltip__enemy-name">Unknown Enemy</span>
                {isRampaging && (
                  <span className="enemy-tooltip__rampaging-badge">Rampaging</span>
                )}
              </div>
            </div>
          );
        }

        const hasResistances = definition.resistances.length > 0;
        const tokenBackPath = TOKEN_BACK_PATHS[definition.color];
        const hasSummon = definition.abilities.includes("summon");
        const attacks = getEnemyAttacks(definition);
        const attackGroups = groupEnemyAttacks(attacks);
        const effectiveAbilities = getEffectiveEnemyAbilities(
          definition.abilities,
          hasVariantAmbush
        );

        return (
          <div
            key={idx}
            className={`enemy-tooltip__enemy ${isRampaging ? "enemy-tooltip__enemy--rampaging" : ""}`}
            style={getTooltipLineStyle(enemyBaseIndex + idx, isAnimating)}
          >
            <div className="enemy-tooltip__enemy-header">
              {tokenBackPath && (
                <img
                  src={tokenBackPath}
                  alt={`${definition.color} enemy`}
                  className="enemy-tooltip__token-back"
                />
              )}
              <span className="enemy-tooltip__enemy-name">{definition.name}</span>
              {isRampaging && (
                <span className="enemy-tooltip__rampaging-badge">Rampaging</span>
              )}
            </div>

            <div className="enemy-tooltip__enemy-stats">
              <span className="enemy-tooltip__stat">
                {hasSummon ? (
                  <>
                    <span className="enemy-tooltip__stat-icon">
                      <GameIcon
                        type={getAttackIconType(definition.attackElement)}
                        size={20}
                        title="Attack"
                      />
                    </span>
                    <span className="enemy-tooltip__stat-value">?</span>
                  </>
                ) : (
                  <span className="enemy-tooltip__attack-groups">
                    {attackGroups.map((group, groupIndex) => (
                      <span key={`${group.element}-${group.damage}-${groupIndex}`} className="enemy-tooltip__attack-group">
                        <span className="enemy-tooltip__stat-icon">
                          <GameIcon
                            type={getAttackIconType(group.element)}
                            size={20}
                            title="Attack"
                          />
                        </span>
                        <span className="enemy-tooltip__stat-value">
                          {group.damage}
                          {group.count > 1 ? `×${group.count}` : ""}
                        </span>
                        {groupIndex < attackGroups.length - 1 && (
                          <span className="enemy-tooltip__attack-separator">+</span>
                        )}
                      </span>
                    ))}
                  </span>
                )}
              </span>
              <span className="enemy-tooltip__stat">
                <span className="enemy-tooltip__stat-icon">
                  <GameIcon type="armor" size={20} title="Armor" />
                </span>
                <span className="enemy-tooltip__stat-value">{definition.armor}</span>
              </span>
              <span className="enemy-tooltip__stat">
                <span className="enemy-tooltip__stat-icon">
                  <GameIcon type="fame" size={20} title="Fame" />
                </span>
                <span className="enemy-tooltip__stat-value">{definition.fame}</span>
              </span>
            </div>

            {effectiveAbilities.length > 0 && (
              <div className="enemy-tooltip__abilities">
                {effectiveAbilities.map((ability) => {
                  const desc = ABILITY_DESCRIPTIONS[ability as EnemyAbilityType];
                  if (!desc) return null;
                  // Try to use GameIcon if the icon type exists, otherwise show fallback
                  const iconType = desc.icon as GameIconType | undefined;
                  return (
                    <span key={ability} className="enemy-tooltip__ability" title={desc.fullDesc}>
                      <span className="enemy-tooltip__ability-icon">
                        {iconType ? (
                          <GameIcon type={iconType} size={20} />
                        ) : (
                          <span>{desc.icon || "•"}</span>
                        )}
                      </span>
                      <span className="enemy-tooltip__ability-name">{desc.name}</span>
                      <span className="enemy-tooltip__ability-desc">{desc.shortDesc}</span>
                    </span>
                  );
                })}
              </div>
            )}

            {hasResistances && (
              <div className="enemy-tooltip__resistances">
                <span className="enemy-tooltip__resistance-label">Resists:</span>
                {definition.resistances.includes("physical") && (
                  <span className="enemy-tooltip__resistance">Physical</span>
                )}
                {definition.resistances.includes("fire") && (
                  <span className="enemy-tooltip__resistance enemy-tooltip__resistance--fire">
                    Fire
                  </span>
                )}
                {definition.resistances.includes("ice") && (
                  <span className="enemy-tooltip__resistance enemy-tooltip__resistance--ice">
                    Ice
                  </span>
                )}
              </div>
            )}
          </div>
        );
      })}

      {unrevealedCount > 0 && (
        <div
          className="enemy-tooltip__unrevealed"
          style={getTooltipLineStyle(enemyBaseIndex + revealedEnemies.length, isAnimating)}
        >
          {unrevealedCount} unrevealed {unrevealedCount === 1 ? "enemy" : "enemies"}
        </div>
      )}
    </div>
  );
}
