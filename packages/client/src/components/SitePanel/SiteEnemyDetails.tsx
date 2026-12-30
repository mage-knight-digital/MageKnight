import type { EnemyAbilityType, Element } from "@mage-knight/shared";
import {
  ABILITY_DESCRIPTIONS,
  ATTACK_ELEMENT_DESCRIPTIONS,
  ENEMIES,
  RESISTANCE_DESCRIPTIONS,
} from "@mage-knight/shared";
import { getEnemyTokenBackUrl } from "../../assets/assetPaths";
import type { ClientHexEnemy } from "../../rust";
import {
  getEffectiveEnemyAbilities,
  getEnemyAttackElements,
  getEnemyAttacks,
  groupEnemyAttacks,
} from "../../utils/enemyAttacks";
import { GameIcon, getEnemyAbilityIconType, type GameIconType } from "../Icons";

export const TOKEN_BACK_PATHS: Record<string, string> = {
  green: getEnemyTokenBackUrl("green"),
  gray: getEnemyTokenBackUrl("grey"),
  grey: getEnemyTokenBackUrl("grey"),
  brown: getEnemyTokenBackUrl("brown"),
  violet: getEnemyTokenBackUrl("violet"),
  red: getEnemyTokenBackUrl("red"),
  white: getEnemyTokenBackUrl("white"),
};

export function getEnemyIdFromToken(tokenId: string): string {
  const parts = tokenId.split("_");
  parts.pop();
  return parts.join("_");
}

export function getAttackIconType(element: Element): GameIconType {
  return element === "physical" ? "attack" : (element as GameIconType);
}

export function collectUniqueTraits(
  enemies: readonly ClientHexEnemy[],
  hasVariantAmbush = false
): {
  abilities: Set<string>;
  resistances: Set<string>;
  attackElements: Set<Element>;
} {
  const abilities = new Set<string>();
  const resistances = new Set<string>();
  const attackElements = new Set<Element>();

  for (const enemy of enemies) {
    if (!enemy.isRevealed || !enemy.tokenId) continue;
    const enemyId = getEnemyIdFromToken(enemy.tokenId);
    const definition = ENEMIES[enemyId as keyof typeof ENEMIES];
    if (!definition) continue;

    for (const ability of getEffectiveEnemyAbilities(definition.abilities, hasVariantAmbush)) {
      abilities.add(ability);
    }
    for (const resistance of definition.resistances) {
      resistances.add(resistance);
    }
    for (const element of getEnemyAttackElements(definition)) {
      if (element !== "physical") {
        attackElements.add(element);
      }
    }
  }

  return { abilities, resistances, attackElements };
}

export interface EnemyDetailsProps {
  enemies: readonly ClientHexEnemy[];
  hasVariantAmbush?: boolean;
}

export function EnemyDetails({ enemies, hasVariantAmbush = false }: EnemyDetailsProps) {
  const revealedEnemies = enemies.filter((e) => e.isRevealed && e.tokenId);
  const unrevealedCount = enemies.filter((e) => !e.isRevealed).length;

  if (revealedEnemies.length === 0 && unrevealedCount === 0) {
    return null;
  }

  const {
    abilities: uniqueAbilities,
    resistances: uniqueResistances,
    attackElements: uniqueAttackElements,
  } = collectUniqueTraits(enemies, hasVariantAmbush);

  return (
    <div className="site-panel__enemies">
      {revealedEnemies.map((enemy, idx) => {
        if (!enemy.tokenId) return null;
        const enemyId = getEnemyIdFromToken(enemy.tokenId);
        const definition = ENEMIES[enemyId as keyof typeof ENEMIES];

        if (!definition) {
          const tokenBackPath = TOKEN_BACK_PATHS[enemy.color];
          return (
            <div key={idx} className="site-panel__enemy">
              <div className="site-panel__enemy-header">
                {tokenBackPath && (
                  <img src={tokenBackPath} alt={enemy.color} className="site-panel__enemy-token" />
                )}
                <span className="site-panel__enemy-name">Unknown Enemy</span>
              </div>
            </div>
          );
        }

        const tokenBackPath = TOKEN_BACK_PATHS[definition.color];
        const hasResistances = definition.resistances.length > 0;
        const hasSummon = definition.abilities.includes("summon");
        const attackGroups = groupEnemyAttacks(getEnemyAttacks(definition));
        const effectiveAbilities = getEffectiveEnemyAbilities(
          definition.abilities,
          hasVariantAmbush
        );

        return (
          <div key={idx} className="site-panel__enemy">
            <div className="site-panel__enemy-header">
              {tokenBackPath && (
                <img src={tokenBackPath} alt={definition.color} className="site-panel__enemy-token" />
              )}
              <span className="site-panel__enemy-name">{definition.name}</span>
            </div>

            <div className="site-panel__enemy-stats">
              <span className="site-panel__enemy-stat">
                {hasSummon ? (
                  <>
                    <GameIcon type={getAttackIconType(definition.attackElement)} size={18} />
                    <span>?</span>
                  </>
                ) : (
                  <span className="site-panel__attack-groups">
                    {attackGroups.map((group, groupIndex) => (
                      <span
                        key={`${group.element}-${group.damage}-${groupIndex}`}
                        className="site-panel__attack-group"
                      >
                        <GameIcon type={getAttackIconType(group.element)} size={18} />
                        <span>
                          {group.damage}
                          {group.count > 1 ? `×${group.count}` : ""}
                        </span>
                        {groupIndex < attackGroups.length - 1 && (
                          <span className="site-panel__attack-separator">+</span>
                        )}
                      </span>
                    ))}
                  </span>
                )}
              </span>
              <span className="site-panel__enemy-stat">
                <GameIcon type="armor" size={18} />
                <span>{definition.armor}</span>
              </span>
              <span className="site-panel__enemy-stat">
                <GameIcon type="fame" size={18} />
                <span>{definition.fame}</span>
              </span>
            </div>

            {effectiveAbilities.length > 0 && (
              <div className="site-panel__enemy-traits">
                {effectiveAbilities.map((ability) => {
                  const desc = ABILITY_DESCRIPTIONS[ability as EnemyAbilityType];
                  const iconType = getEnemyAbilityIconType(ability, desc?.icon);
                  return (
                    <span key={ability} className="site-panel__enemy-trait">
                      {iconType && <GameIcon type={iconType} size={16} />}
                      {desc?.name || ability}
                    </span>
                  );
                })}
              </div>
            )}

            {hasResistances && (
              <div className="site-panel__enemy-resistances">
                <span className="site-panel__enemy-resist-label">Resists:</span>
                {definition.resistances.includes("physical") && (
                  <span className="site-panel__enemy-resist">
                    <GameIcon type="physical_resist" size={14} /> Physical
                  </span>
                )}
                {definition.resistances.includes("fire") && (
                  <span className="site-panel__enemy-resist site-panel__enemy-resist--fire">
                    <GameIcon type="fire_resist" size={14} /> Fire
                  </span>
                )}
                {definition.resistances.includes("ice") && (
                  <span className="site-panel__enemy-resist site-panel__enemy-resist--ice">
                    <GameIcon type="ice_resist" size={14} /> Ice
                  </span>
                )}
              </div>
            )}
          </div>
        );
      })}

      {unrevealedCount > 0 && (
        <div className="site-panel__enemy-unrevealed">
          {unrevealedCount} unrevealed {unrevealedCount === 1 ? "enemy" : "enemies"}
        </div>
      )}

      {(uniqueAbilities.size > 0 || uniqueResistances.size > 0 || uniqueAttackElements.size > 0) && (
        <div className="site-panel__traits-reference">
          <div className="site-panel__traits-reference-title">Ability & Resistance Reference</div>

          {Array.from(uniqueAbilities).map((ability) => {
            const desc = ABILITY_DESCRIPTIONS[ability as EnemyAbilityType];
            if (!desc) return null;
            const iconType = getEnemyAbilityIconType(ability, desc.icon);
            return (
              <div key={ability} className="site-panel__trait-entry">
                <span className="site-panel__trait-entry-header">
                  {iconType && <GameIcon type={iconType} size={18} />} {desc.name}
                </span>
                <span className="site-panel__trait-entry-desc">{desc.fullDesc}</span>
              </div>
            );
          })}

          {Array.from(uniqueResistances).map((resist) => {
            const desc = RESISTANCE_DESCRIPTIONS[resist as keyof typeof RESISTANCE_DESCRIPTIONS];
            if (!desc) return null;
            return (
              <div key={resist} className="site-panel__trait-entry">
                <span className="site-panel__trait-entry-header site-panel__trait-entry-header--resist">
                  <GameIcon type={`${resist}_resist` as GameIconType} size={18} /> {desc.name}
                </span>
                <span className="site-panel__trait-entry-desc">{desc.fullDesc}</span>
              </div>
            );
          })}

          {Array.from(uniqueAttackElements).map((element) => {
            const desc = ATTACK_ELEMENT_DESCRIPTIONS[element];
            if (!desc) return null;
            return (
              <div key={element} className="site-panel__trait-entry">
                <span className="site-panel__trait-entry-header site-panel__trait-entry-header--element">
                  <GameIcon type={desc.icon as GameIconType} size={18} /> {desc.name}
                </span>
                <span className="site-panel__trait-entry-desc">{desc.fullDesc}</span>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
