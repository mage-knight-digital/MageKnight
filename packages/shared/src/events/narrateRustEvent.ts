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
import { formatEntityName, splitPascalCase } from "./entityName.js";
import { TIME_OF_DAY_DAY, TIME_OF_DAY_NIGHT, type TimeOfDay } from "../stateConstants.js";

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

/** Read a field from a Rust event record, trying snake_case first then camelCase. */
function field(event: Record<string, unknown>, snakeCase: string, camelCase: string): unknown {
  return event[snakeCase] ?? event[camelCase];
}

export interface ParsedDarknessCheckEvent {
  readonly diceLabel: string;
  readonly darknessFallen: boolean;
}

/** Extract validated dice label (e.g. `" (Red, Black)"`) and boolean outcome from a `darknessCheck` event. */
export function parseDarknessCheckEvent(
  event: Record<string, unknown>,
): ParsedDarknessCheckEvent {
  const rawDie1 = field(event, "die_1", "die1");
  const rawDie2 = field(event, "die_2", "die2");
  const die1 = typeof rawDie1 === "string" && rawDie1.length > 0 ? rawDie1 : undefined;
  const die2 = typeof rawDie2 === "string" && rawDie2.length > 0 ? rawDie2 : undefined;
  return {
    diceLabel: die1 && die2 ? ` (${formatEntityName(die1)}, ${formatEntityName(die2)})` : "",
    darknessFallen: field(event, "darkness_fallen", "darknessFallen") === true,
  };
}

/** Capitalize first letter: "arythea" → "Arythea" */
function capitalize(s: string): string {
  return s.charAt(0).toUpperCase() + s.slice(1);
}

/** Human-readable replacements for raw Rust `RuleOverride` / modifier enum strings. */
const RULE_OVERRIDE_LABELS: Readonly<Record<string, string>> = {
  ExtraSourceDie: "+1 Source Die",
  BlackAsAnyColor: "Black as Any",
  GoldAsAnyColor: "Gold as Any",
  GoldAsBlack: "Gold as Black",
  BlackAsGold: "Black as Gold",
  IgnoreFortification: "Ignore Fortification",
  IgnoreReputation: "Ignore Reputation",
  IgnoreRampagingProvoke: "No Provoke",
  WoundsPlayableSideways: "Play Wounds Sideways",
  TerrainDayNightSwap: "Swap Day/Night Terrain",
  SourceBlocked: "Source Blocked",
  MoveCardsInCombat: "Move in Combat",
  InfluenceCardsInCombat: "Influence in Combat",
  ExtendedExplore: "Explore at Range 2",
  UnitsCannotAbsorbDamage: "Units Can't Absorb",
  SpaceBendingAdjacency: "Space Bending",
  TimeBendingActive: "Extra Turn",
  NoExploration: "No Exploration",
  AllowGoldAtNight: "Gold at Night",
  AllowBlackAtDay: "Black by Day",
  GarrisonRevealDistance2: "Reveal Garrisons (2)",
  CannotRecruit: "Cannot Recruit",
  IgnoreWallCost: "Ignore Walls",
};

const PASCAL_OVERRIDE_TOKEN_RE = /\b[A-Z][a-z]+(?:[A-Z][a-z0-9]+)+\b/g;

/**
 * Translate raw engine `RuleOverride` enum tokens (e.g. `ExtraSourceDie`, `BlackAsAnyColor`)
 * inside effect descriptions into concise plain English while keeping standard effect text intact.
 */
export function humanizeEffectDescription(text: string): string {
  return text.replace(PASCAL_OVERRIDE_TOKEN_RE, (token) => {
    if (token === "ColdFire") return "Cold Fire";
    const mapped = RULE_OVERRIDE_LABELS[token];
    if (mapped) return mapped;
    return splitPascalCase(token);
  });
}

/** The engine's text for an effect: "Discard card → Move 3 OR Attack 3" as "Discard card: Move 3 or Attack 3". */
function effectField(event: RustEvent, snakeCase: string, camelCase: string): string | undefined {
  const description = field(event, snakeCase, camelCase) as string | undefined;
  if (!description) return undefined;
  return humanizeEffectDescription(description.replaceAll(" → ", ": ").replaceAll(" OR ", " or "));
}

/** Look up hero display name from player list */
function heroName(
  players: readonly NarrationPlayer[],
  playerId: string,
): string {
  const player = players.find((p) => p.id === playerId);
  return player ? capitalize(player.hero) : playerId;
}

/** Validate and format a hex coordinate payload from untrusted replay events. */
function formatSafeHexCoord(value: unknown): string | null {
  if (typeof value !== "object" || value === null) {
    return null;
  }
  const { q, r } = value as { q?: unknown; r?: unknown };
  if (!Number.isSafeInteger(q) || !Number.isSafeInteger(r)) {
    return null;
  }
  return `(${q}, ${r})`;
}

/** Format time of day for display */
export function formatTimeOfDay(tod: string): string {
  switch (tod) {
    case TIME_OF_DAY_DAY:
      return "Day";
    case TIME_OF_DAY_NIGHT:
      return "Night";
    default:
      return formatEntityName(tod);
  }
}

/** Display glyph for a time of day (`"☀"` for Day, `"☾"` for Night). */
export function formatTimeOfDayGlyph(tod: TimeOfDay): "☀" | "☾" {
  return tod === TIME_OF_DAY_NIGHT ? "☾" : "☀";
}

/** What a finished selection of cards, dice or enemies was for */
function describeSelection(kind: string | undefined, count: number | undefined): string {
  switch (kind) {
    case "rethink":
      return "used Rethink";
    case "midnight_meditation":
      return "used Midnight Meditation";
    case "mana_search":
      return "used Mana Search";
    case "attack_targets":
      return "chose who to attack";
    case "rest_wound_discard":
      return count === 0 ? "kept their Wounds while resting" : "discarded Wounds while resting";
    case "discard_cards_for_attack":
      if (count === 0) return "kept their cards";
      return count === 1 ? "discarded 1 card for attack" : `discarded ${count} cards for attack`;
    default:
      return "made a selection";
  }
}

/** Steps of a selection. What it came to is told by subsetSelectionConfirmed. */
const SELECTION_STEPS: ReadonlySet<string> = new Set(["SubsetSelect", "SubsetConfirm"]);

/** What the hero did, for actions without an event of their own. Null when it isn't known here. */
function describeAction(actionType: string): string | null {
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
    case "EndMovement":
      return "ended movement";
    case "ResolvePursuitMove":
      return "moved pursuing enemy";
    case "ResolveAttack":
      return "resolved attack";
    case "ActivateTactic":
      return "activated tactic";
    case "InitiateManaSearch":
      return "initiated mana search";
    case "RotateMasterOfChaosFree":
      return "advanced Master of Chaos for free";
    case "AnnounceEndOfRound":
      return "announced end of round";
    case "ForfeitTurn":
      return "forfeited their turn";
    case "BuyArtifact":
      return "bought an artifact";
    case "BurnMonastery":
      return "attempted to burn the monastery!";
    case "ActivateMagicalGlade":
      return "marked the magical glade!";
    case "PerformIncantation":
      return "performed an incantation!";
    case "AddEliteToOffer":
      return "added elite unit to offer";
    case "AddRegularUnitToOffer":
      return "added regular unit to offer";
    case "PursueStragglers":
      return "hunted Volkare's stragglers!";
    case "BuyCityAdvancedActionFromDeck":
      return "drew an advanced action";
    case "BuyLearningAdvancedAction":
      return "learned an advanced action";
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
    case "ResolvePityWound":
      return "resolved pity wound";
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
    case "SealGraveyard":
      return "sealed a graveyard";
    case "SkipFreeExplore":
      return "skipped a free explore";
    case "PayThugsDamageInfluence":
      return "paid Thugs damage influence";
    case "AssignBanner":
      return "gave a Unit a banner";
    case "UseBannerCourage":
      return "used the Banner of Courage";
    case "UseBannerFear":
      return "used the Banner of Fear";
    case "BeginPeacefulMomentHealing":
      return "turned Influence into Healing";
    case "SpendHealingOnHero":
      return "healed a Wound";
    case "SpendHealingOnUnit":
    case "HealUnitAtSite":
      return "healed a Unit";
    case "ResolveUnitMaintenance":
      return "paid for a Unit's upkeep";
    case "DisbandUnitForReward":
      return "let a Unit go to make room";
    case "ResolveDecompose":
      return "decomposed a card";
    case "ResolveDiscardForBonus":
      return "discarded cards for a bonus";
    case "LongNightActivate":
      return "used Long Night";
    case "LongNightSkip":
      return "kept Long Night for later";
    case "ReturnInteractiveSkill":
      return "used a skill from the middle of the table";
    case "FlipSkillBack":
      return "flipped a skill back face-up";
    case "UseFactionToken":
      return "used a faction token";
    case "DiscardFactionTokenForBonus":
      return "discarded a faction token";
    default:
      return null;
  }
}

const MANA_PAYMENT = /^Spend (.+)$/i;
const MANA_SOURCE_WORD = /\b(?:die|token|crystal)\b/i;

/** Return the mana source phrase ("Gold Die") when a choice spends mana, else null. */
export function parseManaPaymentText(choice: string): string | null {
  const paid = MANA_PAYMENT.exec(choice)?.[1];
  return paid && MANA_SOURCE_WORD.test(paid) ? paid : null;
}

/** "Spend Gold Die" as "a gold die". Null when the choice wasn't about paying. */
function describePayment(choice: string): string | null {
  const paid = parseManaPaymentText(choice);
  return paid ? `a ${paid.toLowerCase()}` : null;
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
      return "Ranged and siege";
    case COMBAT_PHASE_BLOCK:
    case PASCAL_PHASE_BLOCK:
      return "Block";
    case COMBAT_PHASE_ASSIGN_DAMAGE:
    case PASCAL_PHASE_ASSIGN_DAMAGE:
      return "Damage";
    case COMBAT_PHASE_ATTACK:
    case PASCAL_PHASE_ATTACK:
      return "Attack";
    default:
      return formatEntityName(phase);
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

    case "darknessCheck": {
      const round = event["round"] as number | undefined;
      const { diceLabel, darknessFallen } = parseDarknessCheckEvent(event);
      const roundLabel = round != null ? `Round ${round}` : "Round end";
      const outcome = darknessFallen
        ? "Darkness has fallen! Eternal Night begins."
        : "No black mana rolled — another Day dawns.";
      return msg(
        `${roundLabel} Darkness Check${diceLabel}: ${outcome}`,
        EVENT_CATEGORY.LIFECYCLE,
      );
    }

    case "playerEliminated": {
      const name = pid ? heroName(players, pid) : "A hero";
      const reason = event["reason"] as string | undefined;
      return msg(
        reason
          ? `${name} was eliminated (${formatEntityName(reason)})`
          : `${name} was eliminated`,
        EVENT_CATEGORY.LIFECYCLE,
        pid,
      );
    }

    case "magicalSealRemoved": {
      const name = pid ? heroName(players, pid) : "A hero";
      const row = event["row"] as number | undefined;
      const manaColor = field(event, "mana_color", "manaColor") as string | undefined;
      const colorLabel = manaColor ? `${formatEntityName(manaColor)} mana` : "1 mana";
      const rowLabel = row !== undefined ? `row ${row}` : "the Fame track";
      return msg(
        `${name} broke the Magical Seal on ${rowLabel} (${colorLabel})`,
        EVENT_CATEGORY.LIFECYCLE,
        pid,
      );
    }

    case "heroAuctionStarted": {
      return msg("Hero auction began", EVENT_CATEGORY.LIFECYCLE);
    }

    case "heroAuctionPicked": {
      const hero = event["hero"] as string | undefined;
      return msg(
        `${pid ?? "A player"} nominated ${hero ? formatEntityName(hero) : "a hero"}`,
        EVENT_CATEGORY.LIFECYCLE,
        pid,
      );
    }

    case "heroAuctionBid": {
      const hero = event["hero"] as string | undefined;
      const fame = event["fame"] as number | undefined;
      return msg(
        `${pid ?? "A player"} bid ${fame ?? "?"} Fame for ${hero ? formatEntityName(hero) : "a hero"}`,
        EVENT_CATEGORY.LIFECYCLE,
        pid,
      );
    }

    case "heroAuctionPassed": {
      const hero = event["hero"] as string | undefined;
      return msg(
        `${pid ?? "A player"} passed on ${hero ? formatEntityName(hero) : "a hero"}`,
        EVENT_CATEGORY.LIFECYCLE,
        pid,
      );
    }

    case "heroAuctionWon": {
      const hero = event["hero"] as string | undefined;
      const famePaid = field(event, "fame_paid", "famePaid") as number | undefined;
      return msg(
        `${pid ?? "A player"} won ${hero ? formatEntityName(hero) : "a hero"} for ${famePaid ?? 0} Fame`,
        EVENT_CATEGORY.LIFECYCLE,
        pid,
      );
    }

    case "interactiveCombatDieSelected": {
      const overseerId = field(event, "overseer_id", "overseerId") as string | undefined;
      const fightingPlayerId = field(event, "fighting_player_id", "fightingPlayerId") as
        | string
        | undefined;
      const overseer = overseerId ? heroName(players, overseerId) : "The overseer";
      const fighter = fightingPlayerId ? heroName(players, fightingPlayerId) : "a hero";
      return msg(
        `${overseer} secretly chose the Interactive Combat mana die for ${fighter}`,
        EVENT_CATEGORY.COMBAT,
        overseerId,
      );
    }

    case "interactiveCombatDieRevealed": {
      const fightingPlayerId = field(event, "fighting_player_id", "fightingPlayerId") as
        | string
        | undefined;
      const phase = event["phase"] as string | undefined;
      const revealedColor = field(event, "revealed_color", "revealedColor") as string | undefined;
      const fighter = fightingPlayerId ? heroName(players, fightingPlayerId) : "The hero";
      if (revealedColor) {
        return msg(
          `Interactive Combat die revealed for ${fighter}: ${formatEntityName(revealedColor)}`,
          EVENT_CATEGORY.COMBAT,
          fightingPlayerId,
        );
      }
      const eliminationText =
        phase === COMBAT_PHASE_RANGED_SIEGE
          ? "It is not White"
          : phase === COMBAT_PHASE_BLOCK
            ? "It is not Red"
            : "Still hidden";
      return msg(
        `Interactive Combat (${fighter}): ${eliminationText}`,
        EVENT_CATEGORY.COMBAT,
        fightingPlayerId,
      );
    }

    case "gameEnded": {
      const reason = event["reason"] as string | undefined;
      const winningPlayerId = field(event, "winning_player_id", "winningPlayerId") as
        | string
        | undefined;
      const winnerSuffix = winningPlayerId
        ? ` — ${heroName(players, winningPlayerId)} wins`
        : "";
      return msg(
        reason
          ? `The game ended: ${formatEntityName(reason)}${winnerSuffix}`
          : `The game ended${winnerSuffix}`,
        EVENT_CATEGORY.LIFECYCLE,
      );
    }

    // ---- Tactics ----

    case "tacticSelected": {
      const name = pid ? heroName(players, pid) : "Hero";
      const tacticId = field(event, "tactic_id", "tacticId") as string | undefined;
      const tacticLabel = tacticId ? formatEntityName(tacticId) : "a tactic";
      return msg(`${name} took the tactic ${tacticLabel}`, EVENT_CATEGORY.TACTICS, pid);
    }

    // ---- Cards ----

    case "cardPlayed": {
      const name = pid ? heroName(players, pid) : "Hero";
      const cardId = field(event, "card_id", "cardId") as string | undefined;
      const mode = event["mode"] as string | { sideways: string } | undefined;
      const effectDesc = effectField(event, "effect_description", "effectDescription");
      const manaColor = field(event, "mana_color", "manaColor") as string | undefined;
      const cardLabel = cardId ? formatEntityName(cardId) : "a card";
      let modeLabel = "";
      if (mode === "basic") {
        modeLabel = effectDesc ? ` for ${effectDesc}` : "";
      } else if (mode === "powered") {
        const colorLabel = manaColor ? ` with ${manaColor} mana` : " with mana";
        modeLabel = effectDesc ? `${colorLabel} for ${effectDesc}` : colorLabel;
      } else if (typeof mode === "object" && mode !== null && "sideways" in mode) {
        const sidewaysAs = (mode as { sideways: string }).sideways;
        modeLabel = ` sideways for ${effectDesc ?? `${formatEntityName(sidewaysAs)} 1`}`;
      }
      return msg(`${name} played ${cardLabel}${modeLabel}`, EVENT_CATEGORY.CARDS, pid);
    }

    case "cardGained": {
      const name = pid ? heroName(players, pid) : "Hero";
      const cardId = field(event, "card_id", "cardId") as string | undefined;
      const cardLabel = cardId ? formatEntityName(cardId) : "a card";
      return msg(`${name} gained ${cardLabel}`, EVENT_CATEGORY.CARDS, pid);
    }

    case "handRevealed": {
      const name = pid ? heroName(players, pid) : "Hero";
      const rawCards = event["cards"];
      const cards = Array.isArray(rawCards)
        ? rawCards.filter((card): card is string => typeof card === "string")
        : [];
      const handSummary =
        cards.length > 0 ? cards.map(formatEntityName).join(", ") : "empty hand";
      return msg(`${name} revealed hand: ${handSummary}`, EVENT_CATEGORY.CARDS, pid);
    }

    // ---- Movement ----

    case "playerMoved": {
      const name = pid ? heroName(players, pid) : "Hero";
      return msg(`${name} moved`, EVENT_CATEGORY.MOVEMENT, pid);
    }

    case "tileExplored": {
      const name = pid ? heroName(players, pid) : "Hero";
      return msg(`${name} explored new land`, EVENT_CATEGORY.MOVEMENT, pid);
    }

    // ---- Combat ----

    case "combatStarted": {
      const name = pid ? heroName(players, pid) : "Hero";
      const enemyIds = field(event, "enemy_ids", "enemyIds") as string[] | undefined;
      const enemyList = enemyIds?.length ? ` ${enemyIds.map(formatEntityName).join(", ")}` : "";
      return msg(`${name} fights${enemyList}!`, EVENT_CATEGORY.COMBAT, pid);
    }

    case "pvpCombatStarted": {
      const aggId = field(event, "aggressor_id", "aggressorId") as string | undefined;
      const defId = field(event, "defender_id", "defenderId") as string | undefined;
      const aggName = aggId ? heroName(players, aggId) : "Aggressor";
      const defName = defId ? heroName(players, defId) : "Defender";
      return msg(`${aggName} attacks ${defName}!`, EVENT_CATEGORY.COMBAT, aggId);
    }

    case "pvpAttendanceChosen": {
      const name = pid ? heroName(players, pid) : "Defender";
      const attendance = event["attendance"] as string | undefined;
      const label = attendance === "full" ? "full attendance" : "partial attendance";
      return msg(`${name} defends with ${label}`, EVENT_CATEGORY.COMBAT, pid);
    }

    case "pvpAttackDeclared": {
      const aggId = field(event, "attacker_id", "attackerId") as string | undefined;
      const defId = field(event, "blocker_id", "blockerId") as string | undefined;
      const aggName = aggId ? heroName(players, aggId) : "Attacker";
      const defName = defId ? heroName(players, defId) : "Blocker";
      const total = field(event, "total_attack", "totalAttack") as number | undefined;
      const valueText = total != null ? ` for ${total}` : "";
      return msg(`${aggName} declares attack against ${defName}${valueText}`, EVENT_CATEGORY.COMBAT, aggId);
    }

    case "pvpAttackPassed": {
      const name = pid ? heroName(players, pid) : "Hero";
      return msg(`${name} passes in PvP combat`, EVENT_CATEGORY.COMBAT, pid);
    }

    case "pvpBlockResolved": {
      const blockerId = field(event, "blocker_id", "blockerId") as string | undefined;
      const name = blockerId ? heroName(players, blockerId) : "Blocker";
      const remaining = field(event, "remaining_damage", "remainingDamage") as number | undefined;
      const summary =
        remaining === 0
          ? `${name} fully blocks the attack`
          : remaining != null
            ? `${name} blocks, leaving ${remaining} damage`
            : `${name} finishes blocking`;
      return msg(summary, EVENT_CATEGORY.COMBAT, blockerId);
    }

    case "pvpPhaseChanged": {
      const phase = event["phase"] as string | undefined;
      const subPhase = field(event, "sub_phase", "subPhase") as string | undefined;
      const activeId = field(event, "active_player_id", "activePlayerId") as string | undefined;
      const activeName = activeId ? heroName(players, activeId) : undefined;
      const phaseLabel = phase === "melee" ? "Melee" : phase === "ranged_siege" ? "Ranged & Siege" : "PvP";
      const subLabel =
        subPhase === "block"
          ? "Block"
          : subPhase === "assign_damage"
            ? "Assign Damage"
            : "Attack";
      const suffix = activeName ? ` — ${activeName}` : "";
      return msg(`PvP ${phaseLabel}: ${subLabel}${suffix}`, EVENT_CATEGORY.COMBAT, activeId);
    }

    case "pvpDamageAssigned": {
      const attackerId = field(event, "attacker_id", "attackerId") as string | undefined;
      const blockerId = field(event, "blocker_id", "blockerId") as string | undefined;
      const attackerName = attackerId ? heroName(players, attackerId) : "Attacker";
      const blockerName = blockerId ? heroName(players, blockerId) : "Defender";
      const rawDamage = event["damage"];
      const damage = typeof rawDamage === "number" && Number.isFinite(rawDamage) ? rawDamage : 0;
      const targetUnitId = field(event, "target_unit_id", "targetUnitId") as string | undefined;
      const fortitudeNegated = field(event, "fortitude_negated", "fortitudeNegated") === true;
      const knockedOut = field(event, "knocked_out", "knockedOut") === true;
      if (targetUnitId) {
        const unitLabel = formatEntityName(targetUnitId);
        const outcome = fortitudeNegated ? " (negated by Banner of Fortitude)" : " (wounded)";
        return msg(
          `${attackerName} assigns ${damage} damage to ${blockerName}'s ${unitLabel}${outcome}`,
          EVENT_CATEGORY.COMBAT,
          attackerId,
        );
      }
      const koSuffix = knockedOut ? ` — ${blockerName} is knocked out!` : "";
      return msg(
        `${attackerName} assigns ${damage} damage to ${blockerName}${koSuffix}`,
        EVENT_CATEGORY.COMBAT,
        attackerId,
      );
    }

    case "pvpArtifactStolen": {
      const attackerId = field(event, "attacker_id", "attackerId") as string | undefined;
      const blockerId = field(event, "blocker_id", "blockerId") as string | undefined;
      const attackerName = attackerId ? heroName(players, attackerId) : "Attacker";
      const blockerName = blockerId ? heroName(players, blockerId) : "Defender";
      const cardId = field(event, "card_id", "cardId") as string | undefined;
      const cardLabel = cardId ? formatEntityName(cardId) : "an artifact";
      return msg(
        `${attackerName} steals ${cardLabel} from ${blockerName}`,
        EVENT_CATEGORY.COMBAT,
        attackerId,
      );
    }

    case "pvpForcedRetreat": {
      const attackerId = field(event, "attacker_id", "attackerId") as string | undefined;
      const blockerId = field(event, "blocker_id", "blockerId") as string | undefined;
      const attackerName = attackerId ? heroName(players, attackerId) : "Attacker";
      const blockerName = blockerId ? heroName(players, blockerId) : "Defender";
      const coord = formatSafeHexCoord(event["destination"]);
      const where = coord ? ` to ${coord}` : "";
      return msg(
        `${attackerName} forces ${blockerName} to retreat${where}`,
        EVENT_CATEGORY.COMBAT,
        attackerId,
      );
    }

    case "pvpAttackCancelled": {
      const attackerId = field(event, "attacker_id", "attackerId") as string | undefined;
      const blockerId = field(event, "blocker_id", "blockerId") as string | undefined;
      const attackerName = attackerId ? heroName(players, attackerId) : "Attacker";
      const blockerName = blockerId ? heroName(players, blockerId) : "Defender";
      const phase =
        event["phase"] === "ranged_siege"
          ? "Ranged/Siege"
          : event["phase"] === "melee"
            ? "Melee"
            : "PvP";
      return msg(
        `${blockerName} cancels ${attackerName}'s ${phase} attack`,
        EVENT_CATEGORY.COMBAT,
        blockerId,
      );
    }

    case "pvpCombatEnded": {
      const outcome = event["outcome"] as string | undefined;
      const victorId = field(event, "victor_id", "victorId") as string | undefined;
      const loserId = field(event, "loser_id", "loserId") as string | undefined;
      const rawFame = field(event, "fame_gained", "fameGained");
      const fameGained = typeof rawFame === "number" && Number.isFinite(rawFame) ? rawFame : 0;
      const withdrewCoord = formatSafeHexCoord(
        field(event, "aggressor_withdrew_to", "aggressorWithdrewTo"),
      );
      if (outcome === "victory_by_retreat") {
        const victorName = victorId ? heroName(players, victorId) : "Victor";
        const loserName = loserId ? heroName(players, loserId) : "Opponent";
        const fameSuffix = fameGained > 0 ? ` (+${fameGained} Fame)` : "";
        const keepSuffix =
          field(event, "keep_transferred", "keepTransferred") === true
            ? " and captured the Keep"
            : "";
        return msg(
          `PvP ended: ${victorName} drove back ${loserName}${keepSuffix}${fameSuffix}`,
          EVENT_CATEGORY.COMBAT,
          victorId,
        );
      }
      const withdrawSuffix = withdrewCoord ? ` — aggressor withdrew to ${withdrewCoord}` : "";
      return msg(`PvP ended in a draw${withdrawSuffix}`, EVENT_CATEGORY.COMBAT);
    }

    case "combatEnded": {
      const totalFame = field(event, "total_fame_gained", "totalFameGained") as number | undefined;
      const defeated = field(event, "enemies_defeated", "enemiesDefeated") as number | undefined;
      let summary = "The fight is over";
      if (defeated != null) summary += `, ${defeated} defeated`;
      if (totalFame != null && totalFame > 0) summary += `, ${totalFame} Fame gained`;
      return msg(summary, EVENT_CATEGORY.COMBAT, pid);
    }

    case "combatPhaseChanged": {
      const phase = event["phase"] as string | undefined;
      const phaseLabel = phase ? formatCombatPhase(phase) : "next phase";
      const summary = event["summary"] as string | undefined;
      return msg(
        summary ? `${phaseLabel} phase: ${summary}` : `${phaseLabel} phase`,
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
      return msg(`${name} ended the ${phaseLabel.toLowerCase()} phase`, EVENT_CATEGORY.COMBAT, pid);
    }

    case "blockDeclared": {
      const name = pid ? heroName(players, pid) : "Hero";
      const enemyId = field(event, "enemy_id", "enemyId") as string | undefined;
      const enemyLabel = enemyId ? formatEntityName(enemyId) : "enemy";
      const attackIndex = field(event, "attack_index", "attackIndex") as number | undefined;
      const blockUsed = field(event, "block_used", "blockUsed") as number | undefined;
      const requiredBlock = field(event, "required_block", "requiredBlock") as number | undefined;
      const success = event["success"] as boolean | undefined;
      const enemyFullyBlocked = field(event, "enemy_fully_blocked", "enemyFullyBlocked") as boolean | undefined;
      const blockStats =
        blockUsed != null && requiredBlock != null ? ` (Block ${blockUsed} of ${requiredBlock})` : "";
      if (success && enemyFullyBlocked) {
        return msg(`${name} fully blocked ${enemyLabel}${blockStats}`, EVENT_CATEGORY.COMBAT, pid);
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
          ? "Ranged Attack"
          : attackType === "siege"
            ? "Siege Attack"
            : "Attack";
      const targets = enemyIds?.length ? enemyIds.map(formatEntityName).join(", ") : "enemies";
      const stats =
        effectiveAttack != null && totalArmor != null
          ? ` (${attackLabel} ${effectiveAttack} against Armor ${totalArmor})`
          : "";
      if (defeated) {
        const fameSuffix = fameGained != null && fameGained > 0 ? ` for ${fameGained} Fame` : "";
        return msg(`${name} defeated ${targets}${fameSuffix}${stats}`, EVENT_CATEGORY.COMBAT, pid);
      }
      return msg(`${name} could not defeat ${targets}${stats}`, EVENT_CATEGORY.COMBAT, pid);
    }

    case "damageAssigned": {
      const name = pid ? heroName(players, pid) : "Hero";
      const enemyId = field(event, "enemy_id", "enemyId") as string | undefined;
      const enemyLabel = enemyId ? formatEntityName(enemyId) : "enemy";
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
        const unitLabel = formatEntityName(targetUnitId);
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
        `${name} took ${dmgLabel}damage from ${enemyLabel} (${wounds} ${wounds === 1 ? "Wound" : "Wounds"}${traitNote})`,
        EVENT_CATEGORY.HEALTH,
        pid,
      );
    }

    case "enemyDefeated": {
      const enemyId = field(event, "enemy_id", "enemyId") as string | undefined;
      const enemyLabel = enemyId ? formatEntityName(enemyId) : "Enemy";
      const fameGained = field(event, "fame_gained", "fameGained") as number | undefined;
      const fameSuffix = fameGained != null && fameGained > 0 ? ` for ${fameGained} Fame` : "";
      return msg(`${enemyLabel} defeated${fameSuffix}`, EVENT_CATEGORY.COMBAT, pid);
    }

    // ---- Sites ----

    case "siteEntered": {
      const name = pid ? heroName(players, pid) : "Hero";
      const siteType = field(event, "site_type", "siteType") as string | undefined;
      const siteLabel = siteType ? formatEntityName(siteType) : "a site";
      return msg(`${name} entered ${siteLabel}`, EVENT_CATEGORY.SITES, pid);
    }

    case "siteInteractionStarted": {
      const name = pid ? heroName(players, pid) : "Hero";
      const siteType = field(event, "site_type", "siteType") as string | undefined;
      const siteLabel = siteType ? formatEntityName(siteType) : "site";
      return msg(`${name} talks to the locals at the ${siteLabel}`, EVENT_CATEGORY.SITES, pid);
    }

    case "siteInteractionCompleted": {
      const name = pid ? heroName(players, pid) : "Hero";
      const siteType = field(event, "site_type", "siteType") as string | undefined;
      const interaction = event["interaction"] as string | undefined;
      const cardId = field(event, "card_id", "cardId") as string | undefined;
      const healing = event["healing"] as number | undefined;
      const siteLabel = siteType ? formatEntityName(siteType) : "site";
      const cardLabel = cardId ? formatEntityName(cardId) : null;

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
      const siteLabel = siteType ? formatEntityName(siteType) : "a site";
      return msg(`${name} conquered ${siteLabel}!`, EVENT_CATEGORY.SITES, pid);
    }

    case "rewardSelected": {
      const name = pid ? heroName(players, pid) : "Hero";
      const cardId = field(event, "card_id", "cardId") as string | undefined;
      const cardLabel = cardId ? formatEntityName(cardId) : "a reward";
      return msg(`${name} took the reward ${cardLabel}`, EVENT_CATEGORY.SITES, pid);
    }

    // ---- Choices ----

    case "choiceResolved": {
      const name = pid ? heroName(players, pid) : "Hero";
      const choiceCardId = field(event, "card_id", "cardId") as string | undefined;
      const choiceSkillId = field(event, "skill_id", "skillId") as string | undefined;
      let source = "";
      if (choiceCardId) {
        source = ` (${formatEntityName(choiceCardId)})`;
      } else if (choiceSkillId) {
        source = ` (${formatEntityName(choiceSkillId)})`;
      }
      const chosenDesc = effectField(event, "chosen_description", "chosenDescription");
      const payment = chosenDesc && choiceCardId ? describePayment(chosenDesc) : null;
      if (payment && choiceCardId) {
        return msg(`${name} paid for ${formatEntityName(choiceCardId)} with ${payment}`, EVENT_CATEGORY.LIFECYCLE, pid);
      }
      if (chosenDesc) {
        return msg(`${name} chose ${chosenDesc}${source}`, EVENT_CATEGORY.LIFECYCLE, pid);
      }
      return msg(`${name} resolved a choice${source}`, EVENT_CATEGORY.LIFECYCLE, pid);
    }

    // ---- Progression ----

    case "fameGained": {
      const name = pid ? heroName(players, pid) : "Hero";
      const amount = event["amount"] as number | undefined;
      return msg(`${name} gained ${amount ?? "some"} Fame`, EVENT_CATEGORY.PROGRESSION, pid);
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
      const skillLabel = skillId ? formatEntityName(skillId) : "a skill";
      return msg(`${name} learned ${skillLabel}`, EVENT_CATEGORY.PROGRESSION, pid);
    }

    case "reputationChanged": {
      const name = pid ? heroName(players, pid) : "Hero";
      const oldVal = field(event, "old_value", "oldValue") as number | undefined;
      const newVal = field(event, "new_value", "newValue") as number | undefined;
      if (oldVal != null && newVal != null) {
        return msg(
          `${name} now has Reputation ${newVal}`,
          EVENT_CATEGORY.PROGRESSION,
          pid,
        );
      }
      return msg(`${name}'s Reputation changed`, EVENT_CATEGORY.PROGRESSION, pid);
    }

    // ---- Health ----

    case "woundTaken": {
      const name = pid ? heroName(players, pid) : "Hero";
      return msg(`${name} took a Wound`, EVENT_CATEGORY.HEALTH, pid);
    }

    // ---- Units ----

    case "unitRecruited": {
      const name = pid ? heroName(players, pid) : "Hero";
      const unitId = field(event, "unit_id", "unitId") as string | undefined;
      const unitLabel = unitId ? formatEntityName(unitId) : "a unit";
      return msg(`${name} recruited ${unitLabel}`, EVENT_CATEGORY.UNITS, pid);
    }

    case "unitActivated": {
      const name = pid ? heroName(players, pid) : "Hero";
      const unitId = field(event, "unit_id", "unitId") as string | undefined;
      const unitLabel = unitId ? formatEntityName(unitId) : "a unit";
      const effectDesc = effectField(event, "effect_description", "effectDescription");
      const suffix = effectDesc ? `: ${effectDesc}` : "";
      return msg(`${name} used ${unitLabel}${suffix}`, EVENT_CATEGORY.UNITS, pid);
    }

    case "unitWounded": {
      const unitId = field(event, "unit_id", "unitId") as string | undefined;
      const unitLabel = unitId ? formatEntityName(unitId) : "Unit";
      return msg(`${unitLabel} was wounded`, EVENT_CATEGORY.UNITS, pid);
    }

    case "unitDestroyed": {
      const unitId = field(event, "unit_id", "unitId") as string | undefined;
      const unitLabel = unitId ? formatEntityName(unitId) : "Unit";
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
      return msg(`${name} rests`, EVENT_CATEGORY.LIFECYCLE, pid);
    }

    case "restCompleted": {
      const name = pid ? heroName(players, pid) : "Hero";
      return msg(`${name} finished resting`, EVENT_CATEGORY.LIFECYCLE, pid);
    }

    // ---- Skills ----

    case "skillUsed": {
      const name = pid ? heroName(players, pid) : "Hero";
      const skillId = field(event, "skill_id", "skillId") as string | undefined;
      const skillLabel = skillId ? formatEntityName(skillId) : "a skill";
      return msg(`${name} used ${skillLabel}`, EVENT_CATEGORY.PROGRESSION, pid);
    }

    case "interactiveSkillReturned": {
      const name = pid ? heroName(players, pid) : "Hero";
      const skillId = field(event, "skill_id", "skillId") as string | undefined;
      const skillLabel = skillId ? formatEntityName(skillId) : "a skill";
      return msg(`${name} returned ${skillLabel}`, EVENT_CATEGORY.PROGRESSION, pid);
    }

    // ---- Faction Tokens ----

    case "factionTokenDrawn": {
      const name = pid ? heroName(players, pid) : "Hero";
      const tokenId = field(event, "token_id", "tokenId") as string | undefined;
      const faction = event["faction"] as string | undefined;
      const tokenLabel = tokenId ? formatEntityName(tokenId) : "a faction token";
      const factionSuffix = faction ? ` (${formatEntityName(faction)})` : "";
      return msg(`${name} drew ${tokenLabel}${factionSuffix}`, EVENT_CATEGORY.PROGRESSION, pid);
    }

    // ---- Subset Selection ----

    // Only the outcome is news. It comes as subsetSelectionConfirmed.
    case "subsetSelectionStarted":
      return null;

    case "subsetSelectionConfirmed": {
      const name = pid ? heroName(players, pid) : "Hero";
      const count = event["count"] as number | undefined;
      return msg(
        `${name} ${describeSelection(event["kind"] as string | undefined, count)}`,
        EVENT_CATEGORY.TACTICS,
        pid,
      );
    }

    // ---- Generic fallback ----

    case "actionTaken": {
      const name = pid ? heroName(players, pid) : "Hero";
      const actionTypeStr = field(event, "action_type", "actionType") as string | undefined;
      const detail = event["detail"] as string | undefined;
      if (actionTypeStr && SELECTION_STEPS.has(actionTypeStr)) return null;
      const label = actionTypeStr ? describeAction(actionTypeStr) : "took an action";
      const suffix = detail ? `: ${detail}` : "";
      return msg(
        label ? `${name} ${label}${suffix}` : `${name}: ${splitPascalCase(actionTypeStr ?? "").toLowerCase()}${suffix}`,
        EVENT_CATEGORY.LIFECYCLE,
        pid,
      );
    }

    // ---- Undo ----

    case "undone": {
      const name = pid ? heroName(players, pid) : "Hero";
      return msg(`${name} took back the last move`, EVENT_CATEGORY.UNDO, pid);
    }

    // ---- Everything else — show raw type so nothing is silently dropped ----
    default: {
      const name = pid ? heroName(players, pid) : "Hero";
      return msg(`${name}: ${formatEntityName(event.type)}`, EVENT_CATEGORY.LIFECYCLE, pid);
    }
  }
}
