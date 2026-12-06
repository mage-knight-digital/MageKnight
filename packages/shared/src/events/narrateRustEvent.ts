/**
 * Rust Event Narration
 *
 * Handles Rust engine events in their native format.
 * Rust events come from serde with `#[serde(tag = "type", rename_all = "camelCase")]`
 * so the **type tag** is camelCase (e.g. "cardPlayed") but **fields** remain snake_case
 * (e.g. `player_id`, `card_id`).
 *
 * @module events/narrateRustEvent
 */

import {
  COMBAT_PHASE_ASSIGN_DAMAGE,
  COMBAT_PHASE_ATTACK,
  COMBAT_PHASE_BLOCK,
  COMBAT_PHASE_RANGED_SIEGE,
} from "../combatPhases.js";
import { EVENT_CATEGORY, type EventCategory } from "./categories.js";

// ============================================================================
// NARRATION & RUST EVENT TYPES
// ============================================================================

export interface ActivityMessage {
  /** Human-readable narration text */
  readonly text: string;
  /** Event category for color-coding in the UI */
  readonly category: EventCategory;
  /** Player who caused the event (if applicable) */
  readonly playerId?: string;
  /** True for turnStarted — rendered as a separator in the feed */
  readonly isTurnBoundary?: boolean;
}

/** Player info needed for narration (hero name lookup) */
export interface NarrationPlayer {
  readonly id: string;
  readonly hero: string;
}

/** A Rust engine event in its native serde-serialized shape. */
export interface RustEvent {
  readonly type: string;
  readonly [key: string]: unknown;
}

// ============================================================================
// HELPERS
// ============================================================================

/** Read a field from a RustEvent, trying snake_case first then camelCase. */
function field(event: RustEvent, snakeCase: string, camelCase: string): unknown {
  return event[snakeCase] ?? event[camelCase];
}

/** Capitalize first letter: "arythea" → "Arythea" */
function capitalize(s: string): string {
  return s.charAt(0).toUpperCase() + s.slice(1);
}

/** Turn a snake_case id into Title Case: "orc_warriors" → "Orc Warriors" */
function formatId(id: string): string {
  return id
    .replace(/[_-]/g, " ")
    .replace(/\b\w/g, (c) => c.toUpperCase());
}

/** Look up hero display name from player list */
function heroName(
  players: readonly NarrationPlayer[],
  playerId: string,
): string {
  const player = players.find((p) => p.id === playerId);
  return player ? capitalize(player.hero) : playerId;
}

/** Format time of day for display */
function formatTimeOfDay(tod: string): string {
  switch (tod) {
    case "day":
      return "Day";
    case "night":
      return "Night";
    default:
      return formatId(tod);
  }
}

/** Format a subset selection kind for display */
function formatSubsetKind(kind: string | undefined): string {
  switch (kind) {
    case "rethink":
      return "Rethink (redraw cards)";
    case "midnight_meditation":
      return "Midnight Meditation";
    case "mana_search":
      return "Mana Search (reroll dice)";
    case "attack_targets":
      return "attack target selection";
    case "rest_wound_discard":
      return "wound discard (rest)";
    default:
      return kind ? formatId(kind) : "a selection";
  }
}

/** Format an action type string into a human-readable description */
function formatActionType(actionType: string): string {
  switch (actionType) {
    case "BeginInteraction":
      return "began site interaction";
    case "EnterSite":
      return "entered a site";
    case "InteractSite":
      return "interacted with site";
    case "PlunderSite":
      return "plundered the site";
    case "DeclinePlunder":
      return "declined to plunder";
    case "SparingPowerStash":
      return "stashed a card (Sparing Power)";
    case "SparingPowerTake":
      return "took stashed cards (Sparing Power)";
    case "PreparationSelect":
      return "selected a card (Preparation)";
    case "ManaSteal":
      return "stole a mana die (Mana Steal)";
    case "EndCombatPhase":
      return "ended combat phase";
    case "ResolveAttack":
      return "resolved attack";
    case "ActivateTactic":
      return "activated tactic";
    case "InitiateManaSearch":
      return "initiated mana search";
    case "AnnounceEndOfRound":
      return "announced end of round";
    case "ForfeitTurn":
      return "forfeited their turn";
    case "BuyArtifact":
      return "bought an artifact";
    case "BurnMonastery":
      return "burned the monastery!";
    case "AddEliteToOffer":
      return "added elite unit to offer";
    case "BuyCityAdvancedActionFromDeck":
      return "drew an advanced action";
    case "PayHeroesAssaultInfluence":
      return "paid influence for Heroes";
    case "MeditationDoneSelecting":
      return "finished meditation selection";
    case "ResolveTraining":
      return "resolved Training";
    case "ResolveBookOfWisdom":
      return "resolved Book of Wisdom";
    case "ResolveTomeOfAllSpells":
      return "resolved Tome of All Spells";
    case "ResolveCircletOfProficiency":
      return "resolved Circlet of Proficiency";
    case "ResolveMaximalEffect":
      return "resolved Maximal Effect";
    case "ResolveMeditation":
      return "resolved Meditation";
    case "ConvertMoveToAttack":
      return "converted move to attack";
    case "ConvertInfluenceToBlock":
      return "converted influence to block";
    case "SpendMoveOnCumbersome":
      return "spent move on cumbersome";
    case "ResolveGladeWound":
      return "resolved glade wound";
    case "ResolveBannerProtection":
      return "banner protection";
    case "AssignDamageToHero":
      return "assigned damage";
    case "AssignDamageToUnit":
      return "assigned damage";
    case "ResolveSourceOpeningReroll":
      return "Source Opening";
    case "ResolveCardEndTurnEffect":
      return "card end-turn effect";
    case "ForfeitUnitReward":
      return "forfeited unit reward";
    case "ResolveCrystalRollColor":
      return "chose crystal color";
    case "ResolveTerrainCostReduction":
      return "reduced terrain cost";
    case "ResolveHexCostReduction":
      return "reduced hex cost";
    case "ApplyBlockBoost":
      return "applied block boost";
    case "DeclareBlock":
      return "declared block";
    case "Move":
      return "moved";
    case "Explore":
      return "explored";
    case "SelectArtifact":
      return "selected artifact";
    case "AltarTribute":
      return "paid altar tribute";
    case "PayThugsDamageInfluence":
      return "paid Thugs damage influence";
    default:
      return formatId(actionType);
  }
}

const PASCAL_PHASE_RANGED_SIEGE = "RangedSiege" as const;
const PASCAL_PHASE_BLOCK = "Block" as const;
const PASCAL_PHASE_ASSIGN_DAMAGE = "AssignDamage" as const;
const PASCAL_PHASE_ATTACK = "Attack" as const;

/** Format combat phase for display */
export function formatCombatPhase(phase: string): string {
  switch (phase) {
    case COMBAT_PHASE_RANGED_SIEGE:
    case PASCAL_PHASE_RANGED_SIEGE:
      return "Ranged & Siege";
    case COMBAT_PHASE_BLOCK:
    case PASCAL_PHASE_BLOCK:
      return "Block";
    case COMBAT_PHASE_ASSIGN_DAMAGE:
    case PASCAL_PHASE_ASSIGN_DAMAGE:
      return "Assign Damage";
    case COMBAT_PHASE_ATTACK:
    case PASCAL_PHASE_ATTACK:
      return "Attack";
    default:
      return formatId(phase);
  }
}

/** Build an ActivityMessage, only including playerId when defined. */
function msg(
  text: string,
  category: ActivityMessage["category"],
  pid?: string,
  isTurnBoundary?: true,
): ActivityMessage {
  return {
    text,
    category,
    ...(pid != null ? { playerId: pid } : {}),
    ...(isTurnBoundary ? { isTurnBoundary } : {}),
  };
}

// ============================================================================
// DETECTION
// ============================================================================

const RUST_EVENT_TYPE_PATTERN = /^[a-z][a-zA-Z0-9]*$/;

/**
 * Check if a value is a Rust engine event (camelCase `type` tag).
 *
 * Rust events have camelCase types like "cardPlayed", "turnStarted".
 * Legacy TS events have UPPER_CASE types like "CARD_PLAYED", "TURN_STARTED".
 */
export function isRustEvent(event: unknown): event is RustEvent {
  if (typeof event !== "object" || event === null) {
    return false;
  }
  const typeTag = (event as { type?: unknown }).type;
  return typeof typeTag === "string" && RUST_EVENT_TYPE_PATTERN.test(typeTag);
}

// ============================================================================
// MAIN FUNCTION
// ============================================================================

/**
 * Convert a Rust engine event into a player-facing activity message.
 *
 * Returns null for events that should not appear in the activity feed.
 *
 * Note: Rust serde serializes field names as snake_case (e.g. player_id, card_id)
 * even though the type tag is camelCase.
 */
export function narrateRustEvent(
  event: RustEvent,
  players: readonly NarrationPlayer[],
): ActivityMessage | null {
  const pid = field(event, "player_id", "playerId") as string | undefined;

  switch (event.type) {
    // ---- Lifecycle ----

    case "gameStarted": {
      const hero = event["hero"] as string | undefined;
      const heroLabel = hero ? capitalize(hero) : "the mage-knight";
      return msg(`The tale opens with ${heroLabel}.`, EVENT_CATEGORY.LIFECYCLE);
    }

    case "turnStarted": {
      const name = pid ? heroName(players, pid) : "Hero";
      const round = event["round"] as number | undefined;
      const tod = field(event, "time_of_day", "timeOfDay") as string | undefined;
      const todLabel = tod ? formatTimeOfDay(tod) : "";
      const when =
        round != null
          ? todLabel
            ? `Round ${round}, ${todLabel}`
            : `Round ${round}`
          : todLabel || "";
      const text = when ? `${when}: ${name}'s turn` : `${name}'s turn`;
      return msg(text, EVENT_CATEGORY.LIFECYCLE, pid, true);
    }

    case "turnEnded": {
      const name = pid ? heroName(players, pid) : "Hero";
      return msg(`${name} ended their turn`, EVENT_CATEGORY.LIFECYCLE, pid);
    }

    case "roundEnded": {
      const round = event["round"] as number | undefined;
      return msg(
        round != null ? `Round ${round} ended` : "Round ended",
        EVENT_CATEGORY.LIFECYCLE,
      );
    }

    case "gameEnded": {
      const reason = event["reason"] as string | undefined;
      return msg(
        reason ? `Game ended — ${formatId(reason)}` : "Game ended",
        EVENT_CATEGORY.LIFECYCLE,
      );
    }

    // ---- Tactics ----

    case "tacticSelected": {
      const name = pid ? heroName(players, pid) : "Hero";
      const tacticId = field(event, "tactic_id", "tacticId") as string | undefined;
      const tacticLabel = tacticId ? formatId(tacticId) : "a tactic";
      return msg(`${name} selected tactic: ${tacticLabel}`, EVENT_CATEGORY.TACTICS, pid);
    }

    // ---- Cards ----

    case "cardPlayed": {
      const name = pid ? heroName(players, pid) : "Hero";
      const cardId = field(event, "card_id", "cardId") as string | undefined;
      const mode = event["mode"] as string | { sideways: string } | undefined;
      const effectDesc = field(event, "effect_description", "effectDescription") as string | undefined;
      const manaColor = field(event, "mana_color", "manaColor") as string | undefined;
      const cardLabel = cardId ? formatId(cardId) : "a card";
      let modeLabel = "";
      if (mode === "basic") {
        modeLabel = effectDesc ? ` — ${effectDesc}` : "";
      } else if (mode === "powered") {
        const colorLabel = manaColor ? ` by ${formatId(manaColor)}` : "";
        modeLabel = effectDesc ? ` (powered${colorLabel}) — ${effectDesc}` : ` (powered${colorLabel})`;
      } else if (typeof mode === "object" && mode !== null && "sideways" in mode) {
        const sidewaysAs = (mode as { sideways: string }).sideways;
        modeLabel = effectDesc ? ` → ${effectDesc}` : ` → ${formatId(sidewaysAs)} 1`;
      }
      return msg(`${name} played ${cardLabel}${modeLabel}`, EVENT_CATEGORY.CARDS, pid);
    }

    case "cardGained": {
      const name = pid ? heroName(players, pid) : "Hero";
      const cardId = field(event, "card_id", "cardId") as string | undefined;
      const cardLabel = cardId ? formatId(cardId) : "a card";
      return msg(`${name} gained ${cardLabel}`, EVENT_CATEGORY.CARDS, pid);
    }

    // ---- Movement ----

    case "playerMoved": {
      const name = pid ? heroName(players, pid) : "Hero";
      const to = event["to"] as { q: number; r: number } | undefined;
      const toLabel = to ? `(${to.q}, ${to.r})` : "a new hex";
      return msg(`${name} moved to ${toLabel}`, EVENT_CATEGORY.MOVEMENT, pid);
    }

    case "tileExplored": {
      const name = pid ? heroName(players, pid) : "Hero";
      const direction = event["direction"] as string | undefined;
      const tileId = field(event, "tile_id", "tileId") as string | undefined;
      const tileLabel = tileId ? formatId(tileId) : "new territory";
      const dirLabel = direction ? ` (${direction})` : "";
      return msg(`${name} explored ${tileLabel}${dirLabel}`, EVENT_CATEGORY.MOVEMENT, pid);
    }

    // ---- Combat ----

    case "combatStarted": {
      const name = pid ? heroName(players, pid) : "Hero";
      const hex = event["hex"] as { q: number; r: number } | undefined;
      const enemyIds = field(event, "enemy_ids", "enemyIds") as string[] | undefined;
      const hexLabel = hex ? ` at (${hex.q}, ${hex.r})` : "";
      const enemyList = enemyIds?.length ? ` vs ${enemyIds.map(formatId).join(", ")}` : "";
      return msg(`${name} enters combat${hexLabel}${enemyList}!`, EVENT_CATEGORY.COMBAT, pid);
    }

    case "combatEnded": {
      const totalFame = field(event, "total_fame_gained", "totalFameGained") as number | undefined;
      const defeated = field(event, "enemies_defeated", "enemiesDefeated") as number | undefined;
      let summary = "Combat ended";
      if (totalFame != null && totalFame > 0) summary += ` — +${totalFame} fame`;
      if (defeated != null) summary += ` (${defeated} defeated)`;
      return msg(summary, EVENT_CATEGORY.COMBAT, pid);
    }

    case "combatPhaseChanged": {
      const phase = event["phase"] as string | undefined;
      const phaseLabel = phase ? formatCombatPhase(phase) : "next phase";
      const summary = event["summary"] as string | undefined;
      return msg(
        summary ? `— ${phaseLabel} Phase — ${summary}` : `— ${phaseLabel} Phase —`,
        EVENT_CATEGORY.COMBAT,
      );
    }

    case "combatPhaseEnded": {
      const name = pid ? heroName(players, pid) : "Hero";
      const phase = event["phase"] as string | undefined;
      const summary = event["summary"] as string | undefined;
      if (summary) {
        if (summary.startsWith("Skipped ")) {
          return msg(`${name} s${summary.slice(1)}`, EVENT_CATEGORY.COMBAT, pid);
        }
        return msg(`${name}: ${summary}`, EVENT_CATEGORY.COMBAT, pid);
      }
      const phaseLabel = phase ? formatCombatPhase(phase) : "combat";
      return msg(`${name} ended ${phaseLabel} phase`, EVENT_CATEGORY.COMBAT, pid);
    }

    case "blockDeclared": {
      const name = pid ? heroName(players, pid) : "Hero";
      const enemyId = field(event, "enemy_id", "enemyId") as string | undefined;
      const enemyLabel = enemyId ? formatId(enemyId) : "enemy";
      const attackIndex = field(event, "attack_index", "attackIndex") as number | undefined;
      const blockUsed = field(event, "block_used", "blockUsed") as number | undefined;
      const requiredBlock = field(event, "required_block", "requiredBlock") as number | undefined;
      const success = event["success"] as boolean | undefined;
      const enemyFullyBlocked = field(event, "enemy_fully_blocked", "enemyFullyBlocked") as boolean | undefined;
      const blockStats =
        blockUsed != null && requiredBlock != null ? ` (${blockUsed}/${requiredBlock} block)` : "";
      if (success && enemyFullyBlocked) {
        const detail =
          blockUsed != null && requiredBlock != null
            ? ` (${blockUsed}/${requiredBlock} block — fully blocked)`
            : " (fully blocked)";
        return msg(`${name} blocked ${enemyLabel}${detail}`, EVENT_CATEGORY.COMBAT, pid);
      }
      if (success) {
        const atkNum = attackIndex != null ? ` attack ${attackIndex + 1}` : "";
        return msg(`${name} blocked ${enemyLabel}${atkNum}${blockStats}`, EVENT_CATEGORY.COMBAT, pid);
      }
      return msg(`${name} failed to block ${enemyLabel}${blockStats}`, EVENT_CATEGORY.COMBAT, pid);
    }

    case "attackResolved": {
      const name = pid ? heroName(players, pid) : "Hero";
      const attackType = field(event, "attack_type", "attackType") as string | undefined;
      const enemyIds = field(event, "enemy_ids", "enemyIds") as string[] | undefined;
      const effectiveAttack = field(event, "effective_attack", "effectiveAttack") as number | undefined;
      const totalArmor = field(event, "total_armor", "totalArmor") as number | undefined;
      const defeated = event["defeated"] as boolean | undefined;
      const fameGained = field(event, "fame_gained", "fameGained") as number | undefined;
      const attackLabel =
        attackType === "ranged"
          ? "ranged attack"
          : attackType === "siege"
            ? "siege attack"
            : "attack";
      const targets = enemyIds?.length ? enemyIds.map(formatId).join(", ") : "enemies";
      const stats =
        effectiveAttack != null && totalArmor != null
          ? `: ${effectiveAttack} ${attackLabel} vs ${totalArmor} armor`
          : "";
      if (defeated) {
        const fameSuffix = fameGained != null && fameGained > 0 ? ` (+${fameGained} fame)` : "";
        return msg(`${name} attacked ${targets}${stats} — DEFEATED${fameSuffix}`, EVENT_CATEGORY.COMBAT, pid);
      }
      return msg(`${name} attacked ${targets}${stats} — insufficient`, EVENT_CATEGORY.COMBAT, pid);
    }

    case "damageAssigned": {
      const name = pid ? heroName(players, pid) : "Hero";
      const enemyId = field(event, "enemy_id", "enemyId") as string | undefined;
      const enemyLabel = enemyId ? formatId(enemyId) : "enemy";
      const damage = event["damage"] as number | undefined;
      const targetUnitId = field(event, "target_unit_id", "targetUnitId") as string | undefined;
      const wounds = (event["wounds"] as number | undefined) ?? 0;
      const unitDestroyed = Boolean(field(event, "unit_destroyed", "unitDestroyed"));
      const poison = Boolean(event["poison"]);
      const paralyze = Boolean(event["paralyze"]);
      const traits: string[] = [];
      if (poison) traits.push("Poison");
      if (paralyze) traits.push("Paralyze");
      const traitNote = traits.length > 0 ? `, ${traits.join(", ")}` : "";
      const dmgLabel = damage != null ? `${damage} ` : "";
      if (targetUnitId) {
        const unitLabel = formatId(targetUnitId);
        const outcome = unitDestroyed
          ? "destroyed"
          : wounds > 0
            ? poison
              ? "poisoned"
              : "wounded"
            : "resisted";
        const unitTraits: string[] = [];
        if (poison && outcome !== "poisoned") unitTraits.push("Poison");
        if (paralyze) unitTraits.push("Paralyze");
        const unitTraitNote = unitTraits.length > 0 ? `, ${unitTraits.join(", ")}` : "";
        return msg(
          `${name} assigned ${dmgLabel}damage from ${enemyLabel} to ${unitLabel} (${outcome}${unitTraitNote})`,
          EVENT_CATEGORY.COMBAT,
          pid,
        );
      }
      return msg(
        `${name} took ${dmgLabel}damage from ${enemyLabel} (${wounds} wound${wounds === 1 ? "" : "s"}${traitNote})`,
        EVENT_CATEGORY.HEALTH,
        pid,
      );
    }

    case "enemyDefeated": {
      const enemyId = field(event, "enemy_id", "enemyId") as string | undefined;
      const enemyLabel = enemyId ? formatId(enemyId) : "Enemy";
      const fameGained = field(event, "fame_gained", "fameGained") as number | undefined;
      const fameSuffix = fameGained != null && fameGained > 0 ? ` (+${fameGained} fame)` : "";
      return msg(`${enemyLabel} defeated!${fameSuffix}`, EVENT_CATEGORY.COMBAT, pid);
    }

    // ---- Sites ----

    case "siteEntered": {
      const name = pid ? heroName(players, pid) : "Hero";
      const hex = event["hex"] as { q: number; r: number } | undefined;
      const siteType = field(event, "site_type", "siteType") as string | undefined;
      const siteLabel = siteType ? formatId(siteType) : "a site";
      const hexLabel = hex ? ` at (${hex.q}, ${hex.r})` : "";
      return msg(`${name} entered ${siteLabel}${hexLabel}`, EVENT_CATEGORY.SITES, pid);
    }

    case "siteInteractionStarted": {
      const name = pid ? heroName(players, pid) : "Hero";
      const siteType = field(event, "site_type", "siteType") as string | undefined;
      const siteLabel = siteType ? formatId(siteType) : "site";
      return msg(`${name} began interacting with ${siteLabel}`, EVENT_CATEGORY.SITES, pid);
    }

    case "siteInteractionCompleted": {
      const name = pid ? heroName(players, pid) : "Hero";
      const siteType = field(event, "site_type", "siteType") as string | undefined;
      const interaction = event["interaction"] as string | undefined;
      const cardId = field(event, "card_id", "cardId") as string | undefined;
      const healing = event["healing"] as number | undefined;
      const siteLabel = siteType ? formatId(siteType) : "site";
      const cardLabel = cardId ? formatId(cardId) : null;

      switch (interaction) {
        case "BuySpell":
          return msg(
            `${name} learned spell${cardLabel ? `: ${cardLabel}` : ""} at ${siteLabel}`,
            EVENT_CATEGORY.SITES,
            pid,
          );
        case "LearnAdvancedAction":
          return msg(
            `${name} learned advanced action${cardLabel ? `: ${cardLabel}` : ""} at ${siteLabel}`,
            EVENT_CATEGORY.SITES,
            pid,
          );
        case "Heal":
          return msg(
            `${name} healed ${healing ?? "?"} wound${healing !== 1 ? "s" : ""} at ${siteLabel}`,
            EVENT_CATEGORY.SITES,
            pid,
          );
        case "HealUnit":
          return msg(
            `${name} healed a unit (${healing ?? "?"} HP) at ${siteLabel}`,
            EVENT_CATEGORY.SITES,
            pid,
          );
        default:
          return msg(
            `${name} interacted with ${siteLabel}${cardLabel ? ` (${cardLabel})` : ""}`,
            EVENT_CATEGORY.SITES,
            pid,
          );
      }
    }

    case "siteConquered": {
      const name = pid ? heroName(players, pid) : "Hero";
      const siteType = field(event, "site_type", "siteType") as string | undefined;
      const siteLabel = siteType ? formatId(siteType) : "a site";
      return msg(`${name} conquered ${siteLabel}!`, EVENT_CATEGORY.SITES, pid);
    }

    case "rewardSelected": {
      const name = pid ? heroName(players, pid) : "Hero";
      const cardId = field(event, "card_id", "cardId") as string | undefined;
      const cardLabel = cardId ? formatId(cardId) : "a reward";
      return msg(`${name} selected reward: ${cardLabel}`, EVENT_CATEGORY.SITES, pid);
    }

    // ---- Choices ----

    case "choiceResolved": {
      const name = pid ? heroName(players, pid) : "Hero";
      const choiceCardId = field(event, "card_id", "cardId") as string | undefined;
      const choiceSkillId = field(event, "skill_id", "skillId") as string | undefined;
      let source = "";
      if (choiceCardId) {
        source = ` (${formatId(choiceCardId)})`;
      } else if (choiceSkillId) {
        source = ` (${formatId(choiceSkillId)})`;
      }
      const chosenDesc = field(event, "chosen_description", "chosenDescription") as string | undefined;
      if (chosenDesc) {
        return msg(`${name} chose ${chosenDesc}${source}`, EVENT_CATEGORY.LIFECYCLE, pid);
      }
      return msg(`${name} resolved a choice${source}`, EVENT_CATEGORY.LIFECYCLE, pid);
    }

    // ---- Progression ----

    case "fameGained": {
      const name = pid ? heroName(players, pid) : "Hero";
      const amount = event["amount"] as number | undefined;
      return msg(`${name} +${amount ?? "?"} fame`, EVENT_CATEGORY.PROGRESSION, pid);
    }

    case "levelUp": {
      const name = pid ? heroName(players, pid) : "Hero";
      const newLevel = field(event, "new_level", "newLevel") as number | undefined;
      return msg(
        newLevel != null ? `${name} reached level ${newLevel}!` : `${name} leveled up!`,
        EVENT_CATEGORY.PROGRESSION,
        pid,
      );
    }

    case "skillGained": {
      const name = pid ? heroName(players, pid) : "Hero";
      const skillId = field(event, "skill_id", "skillId") as string | undefined;
      const skillLabel = skillId ? formatId(skillId) : "a skill";
      return msg(`${name} learned ${skillLabel}`, EVENT_CATEGORY.PROGRESSION, pid);
    }

    case "reputationChanged": {
      const name = pid ? heroName(players, pid) : "Hero";
      const oldVal = field(event, "old_value", "oldValue") as number | undefined;
      const newVal = field(event, "new_value", "newValue") as number | undefined;
      if (oldVal != null && newVal != null) {
        const delta = newVal - oldVal;
        const arrow = delta > 0 ? "+" : "";
        return msg(
          `${name} reputation ${arrow}${delta} (now ${newVal})`,
          EVENT_CATEGORY.PROGRESSION,
          pid,
        );
      }
      return msg(`${name} reputation changed`, EVENT_CATEGORY.PROGRESSION, pid);
    }

    // ---- Health ----

    case "woundTaken": {
      const name = pid ? heroName(players, pid) : "Hero";
      return msg(`${name} took a wound`, EVENT_CATEGORY.HEALTH, pid);
    }

    // ---- Units ----

    case "unitRecruited": {
      const name = pid ? heroName(players, pid) : "Hero";
      const unitId = field(event, "unit_id", "unitId") as string | undefined;
      const unitLabel = unitId ? formatId(unitId) : "a unit";
      return msg(`${name} recruited ${unitLabel}`, EVENT_CATEGORY.UNITS, pid);
    }

    case "unitActivated": {
      const name = pid ? heroName(players, pid) : "Hero";
      const unitId = field(event, "unit_id", "unitId") as string | undefined;
      const unitLabel = unitId ? formatId(unitId) : "a unit";
      const effectDesc = field(event, "effect_description", "effectDescription") as string | undefined;
      const suffix = effectDesc ? ` — ${effectDesc}` : "";
      return msg(`${name} activated ${unitLabel}${suffix}`, EVENT_CATEGORY.UNITS, pid);
    }

    case "unitWounded": {
      const unitId = field(event, "unit_id", "unitId") as string | undefined;
      const unitLabel = unitId ? formatId(unitId) : "Unit";
      return msg(`${unitLabel} was wounded`, EVENT_CATEGORY.UNITS, pid);
    }

    case "unitDestroyed": {
      const unitId = field(event, "unit_id", "unitId") as string | undefined;
      const unitLabel = unitId ? formatId(unitId) : "Unit";
      return msg(`${unitLabel} was destroyed`, EVENT_CATEGORY.UNITS, pid);
    }

    // ---- Mana ----

    case "crystalGained": {
      const name = pid ? heroName(players, pid) : "Hero";
      const color = event["color"] as string | undefined;
      return msg(
        `${name} gained ${color ? `a ${color}` : "a"} crystal`,
        EVENT_CATEGORY.CARDS,
        pid,
      );
    }

    // ---- Rest ----

    case "rested": {
      const name = pid ? heroName(players, pid) : "Hero";
      return msg(`${name} declared rest`, EVENT_CATEGORY.LIFECYCLE, pid);
    }

    case "restCompleted": {
      const name = pid ? heroName(players, pid) : "Hero";
      return msg(`${name} discarded a card for rest`, EVENT_CATEGORY.LIFECYCLE, pid);
    }

    // ---- Skills ----

    case "skillUsed": {
      const name = pid ? heroName(players, pid) : "Hero";
      const skillId = field(event, "skill_id", "skillId") as string | undefined;
      const skillLabel = skillId ? formatId(skillId) : "a skill";
      const effectDesc = field(event, "effect_description", "effectDescription") as string | undefined;
      const suffix = effectDesc ? ` — ${effectDesc}` : "";
      return msg(`${name} used ${skillLabel}${suffix}`, EVENT_CATEGORY.PROGRESSION, pid);
    }

    case "interactiveSkillReturned": {
      const name = pid ? heroName(players, pid) : "Hero";
      const skillId = field(event, "skill_id", "skillId") as string | undefined;
      const skillLabel = skillId ? formatId(skillId) : "a skill";
      return msg(`${name} returned ${skillLabel}`, EVENT_CATEGORY.PROGRESSION, pid);
    }

    // ---- Subset Selection ----

    case "subsetSelectionStarted": {
      const name = pid ? heroName(players, pid) : "Hero";
      const kind = event["kind"] as string | undefined;
      const label = formatSubsetKind(kind);
      return msg(`${name} started ${label}`, EVENT_CATEGORY.TACTICS, pid);
    }

    case "subsetSelectionConfirmed": {
      const name = pid ? heroName(players, pid) : "Hero";
      const kind = event["kind"] as string | undefined;
      const count = event["count"] as number | undefined;
      const label = formatSubsetKind(kind);
      const countLabel = count != null ? ` (${count} selected)` : "";
      return msg(`${name} confirmed ${label}${countLabel}`, EVENT_CATEGORY.TACTICS, pid);
    }

    // ---- Generic fallback ----

    case "actionTaken": {
      const name = pid ? heroName(players, pid) : "Hero";
      const actionTypeStr = field(event, "action_type", "actionType") as string | undefined;
      const detail = event["detail"] as string | undefined;
      const label = actionTypeStr ? formatActionType(actionTypeStr) : "took an action";
      const suffix = detail ? ` — ${detail}` : "";
      return msg(`${name} ${label}${suffix}`, EVENT_CATEGORY.LIFECYCLE, pid);
    }

    // ---- Undo ----

    case "undone": {
      const name = pid ? heroName(players, pid) : "Hero";
      return msg(`${name} undid last action`, EVENT_CATEGORY.UNDO, pid);
    }

    // ---- Everything else — show raw type so nothing is silently dropped ----
    default: {
      const name = pid ? heroName(players, pid) : "Hero";
      return msg(`${name}: ${formatId(event.type)}`, EVENT_CATEGORY.LIFECYCLE, pid);
    }
  }
}
