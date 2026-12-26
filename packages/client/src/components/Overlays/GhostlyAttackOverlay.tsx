import {
  ABILITY_DESCRIPTIONS,
  ABILITY_SUMMON,
  ABILITY_SUMMON_GREEN,
  ENEMIES,
  RESISTANCE_DESCRIPTIONS,
  formatEntityName,
  type EnemyDefinition,
} from "@mage-knight/shared";
import { getEnemyImageUrl } from "../../assets/assetPaths";
import { useGame } from "../../hooks/useGame";
import {
  ACTION_RESOLVE_GHOSTLY_ATTACK,
  GHOSTLY_ATTACK_FULL_TURN,
  GHOSTLY_ATTACK_LIMITED,
  type GhostlyAttackDecision,
} from "../../rust/types";
import { getElementInfo, getEnemyAttacks, groupEnemyAttacks } from "../../utils/enemyAttacks";
import { formatAction } from "../../utils/formatAction";
import { ChoicePlates } from "../ChoicePlates";
import { TableQuestion } from "../TableQuestion";
import "./GhostlyAttackOverlay.css";

const DETAILS: Record<GhostlyAttackDecision, string> = {
  [GHOSTLY_ATTACK_FULL_TURN]:
    "Take your upcoming turn now against the ghostly enemies (no Attack phase, no Fame or rewards).",
  [GHOSTLY_ATTACK_LIMITED]:
    "Fight without your usual Source die or once-per-turn skills. You won't refill your hand.",
};

function formatAttackSummary(def: EnemyDefinition): string {
  const attacks = getEnemyAttacks(def);
  const summonAttacks = attacks.filter(
    (entry) => entry.ability === ABILITY_SUMMON || entry.ability === ABILITY_SUMMON_GREEN
  );
  const damageAttacks = attacks.filter(
    (entry) => entry.ability !== ABILITY_SUMMON && entry.ability !== ABILITY_SUMMON_GREEN
  );
  const hasTopLevelSummon =
    summonAttacks.length === 0 &&
    (def.abilities.includes(ABILITY_SUMMON) || def.abilities.includes(ABILITY_SUMMON_GREEN));

  const parts: string[] = [];
  if (summonAttacks.length > 0) {
    parts.push(summonAttacks.length > 1 ? `Summon ×${summonAttacks.length}` : "Summon");
  } else if (hasTopLevelSummon) {
    parts.push("Summon");
  }

  for (const group of groupEnemyAttacks(damageAttacks)) {
    if (group.damage === 0 && (summonAttacks.length > 0 || hasTopLevelSummon)) continue;
    const countSuffix = group.count > 1 ? `×${group.count}` : "";
    const elementName = getElementInfo(group.element).name;
    parts.push(`${group.damage}${countSuffix} ${elementName}`);
  }

  return parts.length > 0 ? parts.join(" + ") : "0 Physical";
}

function formatArmorSummary(def: EnemyDefinition): string {
  return def.armorElusive !== undefined
    ? `Armor ${def.armor} / ${def.armorElusive}`
    : `Armor ${def.armor}`;
}

export function GhostlyAttackOverlay() {
  const { state, legalActions, sendAction, epoch } = useGame();
  const plates = legalActions.flatMap((action) => {
    if (typeof action === "string" || !(ACTION_RESOLVE_GHOSTLY_ATTACK in action)) return [];
    const { decision } = action.ResolveGhostlyAttack;
    return [{ id: decision, text: formatAction(action), detail: DETAILS[decision], action }];
  });
  if (plates.length === 0) return null;

  const pendingAttack = state?.ghostlyAttacks?.pendingAttack;
  const enemyLookup = ENEMIES as Partial<Record<string, EnemyDefinition>>;
  const attackingEnemies =
    pendingAttack?.enemyIds.map((enemyId, index) => {
      const def = enemyLookup[enemyId];
      const tokenId = pendingAttack.tokenIds[index] ?? `${enemyId}-${index}`;
      return {
        key: tokenId,
        enemyId,
        name: def?.name ?? formatEntityName(enemyId),
        def,
      };
    }) ?? [];

  return (
    <TableQuestion testId="ghostly-attack-overlay">
      <div className="ghostly-attack-overlay">
        {attackingEnemies.length > 0 && (
          <section
            className="ghostly-attack-overlay__enemies"
            aria-label="Attacking ghostly enemies"
            data-testid="ghostly-attack-enemies"
          >
            <h3 className="ghostly-attack-overlay__heading">
              {attackingEnemies.length === 1 ? "Attacking Ghostly Enemy" : "Attacking Ghostly Enemies"}
            </h3>
            <ul className="ghostly-attack-overlay__list">
              {attackingEnemies.map(({ key, enemyId, name, def }) => {
                const abilities =
                  def?.abilities.map((ability) => ABILITY_DESCRIPTIONS[ability]?.name ?? formatEntityName(ability)) ??
                  [];
                const resistances =
                  def?.resistances.map(
                    (resistance) => RESISTANCE_DESCRIPTIONS[resistance]?.name ?? formatEntityName(resistance)
                  ) ?? [];
                const colorClass = def ? ` is-${def.color}` : "";
                return (
                  <li key={key} className="ghostly-attack-overlay__card" data-testid={`ghostly-enemy-${enemyId}`}>
                    <img
                      src={getEnemyImageUrl(enemyId)}
                      alt={name}
                      className={`ghostly-attack-overlay__portrait${colorClass}`}
                    />
                    <div className="ghostly-attack-overlay__info">
                      <div className="ghostly-attack-overlay__title-row">
                        <span className="ghostly-attack-overlay__name">{name}</span>
                        {def && (
                          <span className={`ghostly-attack-overlay__color${colorClass}`}>
                            {formatEntityName(def.color)}
                          </span>
                        )}
                      </div>
                      {def && (
                        <div className="ghostly-attack-overlay__stats">
                          <span>Attack {formatAttackSummary(def)}</span>
                          <span>{formatArmorSummary(def)}</span>
                        </div>
                      )}
                      {abilities.length > 0 && (
                        <div className="ghostly-attack-overlay__traits">
                          Abilities: {abilities.join(", ")}
                        </div>
                      )}
                      {resistances.length > 0 && (
                        <div className="ghostly-attack-overlay__traits">
                          Resists: {resistances.join(", ")}
                        </div>
                      )}
                    </div>
                  </li>
                );
              })}
            </ul>
          </section>
        )}
        <ChoicePlates
          question="Ghostly enemies attack! How do you respond?"
          plates={plates}
          onSelect={(id) => {
            const answer = plates.find((plate) => plate.id === id);
            if (answer) sendAction(answer.action, epoch);
          }}
        />
      </div>
    </TableQuestion>
  );
}

