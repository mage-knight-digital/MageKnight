import { formatEntityName, splitPascalCase } from "@mage-knight/shared";
import {
  ACTION_ADD_RAMPAGING_HEX,
  ACTION_ASSIGN_PVP_DAMAGE_TO_HERO,
  ACTION_ASSIGN_PVP_DAMAGE_TO_UNIT,
  ACTION_CANCEL_COOPERATIVE_PROPOSAL,
  ACTION_CANCEL_VOLKARE_COOP,
  ACTION_CHOOSE_PVP_ATTENDANCE,
  ACTION_CONFIRM_RAMPAGING_CHALLENGE,
  ACTION_DECLINE_VOLKARE_COOP_DEFENSE,
  ACTION_DISCARD_FACTION_TOKEN_FOR_BONUS,
  ACTION_FORCE_PVP_RETREAT,
  ACTION_INITIATE_PVP,
  ACTION_PASS_HERO_AUCTION,
  ACTION_PROPOSE_COOPERATIVE_ASSAULT,
  ACTION_PROPOSE_VOLKARE_COOP,
  ACTION_REMOVE_MAGICAL_SEAL,
  ACTION_RESOLVE_GHOSTLY_ATTACK,
  ACTION_RESOLVE_VOLKARE_ATTACK,
  ACTION_RESPOND_TO_COOPERATIVE_PROPOSAL,
  ACTION_RESPOND_TO_VOLKARE_COOP,
  ACTION_STEAL_PVP_ARTIFACT,
  ACTION_USE_FACTION_TOKEN,
  FACTION_TOKEN_BONUS_FAME,
  GHOSTLY_ATTACK_FULL_TURN,
  GHOSTLY_ATTACK_LIMITED,
  PVP_ARTIFACT_LOCATION_PLAY_AREA,
  PVP_ARTIFACT_LOCATION_WOUNDED_UNIT,
  PVP_ATTENDANCE_FULL,
  VOLKARE_ATTACK_FLEE,
  VOLKARE_ATTACK_FULL_TURN,
  VOLKARE_ATTACK_LIMITED,
  type LegalAction,
  actionData,
  actionType,
} from "../rust/types";

/** Format a LegalAction into a concise human-readable label. */
export function formatAction(action: LegalAction): string {
  if (action === ACTION_CONFIRM_RAMPAGING_CHALLENGE) {
    return "Enter Combat";
  }
  if (typeof action === "string") {
    switch (action) {
      case "EndTurn":
        return "End Turn";
      case "BeginInteraction":
        return "Begin Interaction";
      case "DeclareRest":
        return "Declare Rest";
      case "ForfeitTurn":
        return "Forfeit Turn";
      case "AddRegularUnitToOffer":
        return "Add Regular Unit (1 Influence)";
      case "RotateMasterOfChaosFree":
        return "Master of Chaos (free advance)";
      case ACTION_CANCEL_COOPERATIVE_PROPOSAL:
        return "Cancel cooperative assault";
      case ACTION_CANCEL_VOLKARE_COOP:
        return "Cancel Volkare cooperative proposal";
      case ACTION_DECLINE_VOLKARE_COOP_DEFENSE:
        return "Decline Volkare cooperative defense";
      case ACTION_PASS_HERO_AUCTION:
        return "Pass / Agree";
      case ACTION_ASSIGN_PVP_DAMAGE_TO_HERO:
        return "Assign PvP damage to Hero";
      default:
        return splitPascalCase(action);
    }
  }

  if (ACTION_RESOLVE_VOLKARE_ATTACK in action) {
    switch (action.ResolveVolkareAttack.decision) {
      case VOLKARE_ATTACK_LIMITED:
        return "Face Volkare (Limited)";
      case VOLKARE_ATTACK_FULL_TURN:
        return "Face Volkare (Full Turn)";
      case VOLKARE_ATTACK_FLEE:
        return "Flee";
    }
  }
  if (ACTION_RESOLVE_GHOSTLY_ATTACK in action) {
    switch (action.ResolveGhostlyAttack.decision) {
      case GHOSTLY_ATTACK_FULL_TURN:
        return "Attend Fully (Full Turn)";
      case GHOSTLY_ATTACK_LIMITED:
        return "Limited Combat";
    }
  }
  if (ACTION_PROPOSE_COOPERATIVE_ASSAULT in action) {
    const coord = action.ProposeCooperativeAssault.hex_coord;
    return `Propose cooperative assault (${coord.q},${coord.r})`;
  }
  if (ACTION_RESPOND_TO_COOPERATIVE_PROPOSAL in action) {
    return action.RespondToCooperativeProposal.accept
      ? "Accept cooperative assault"
      : "Decline cooperative assault";
  }
  if (ACTION_PROPOSE_VOLKARE_COOP in action) {
    const split = action.ProposeVolkareCoop.distribution
      .map((entry) => `P${entry.playerIdx + 1}: ${entry.eliteCount}E/${entry.commonCount}C`)
      .join(" · ");
    return `Propose Volkare coop (${split})`;
  }
  if (ACTION_RESPOND_TO_VOLKARE_COOP in action) {
    return action.RespondToVolkareCoop.accept
      ? "Accept Volkare cooperative combat"
      : "Decline Volkare cooperative combat";
  }

  if (ACTION_REMOVE_MAGICAL_SEAL in action) {
    const { row, mana_color } = action.RemoveMagicalSeal;
    return `Break row ${row} seal (${formatEntityName(mana_color)} mana)`;
  }
  if (ACTION_USE_FACTION_TOKEN in action) {
    return `Use ${formatEntityName(action.UseFactionToken.token_id)}`;
  }
  if (ACTION_DISCARD_FACTION_TOKEN_FOR_BONUS in action) {
    const { token_id, bonus } = action.DiscardFactionTokenForBonus;
    const bonusLabel = bonus === FACTION_TOKEN_BONUS_FAME ? "+1 Fame" : "+3 Influence";
    return `Discard ${formatEntityName(token_id)} (${bonusLabel})`;
  }
  if ("PlayCardBasic" in action) {
    return `Play ${formatEntityName(action.PlayCardBasic.card_id)} (basic)`;
  }
  if ("PlayCardPowered" in action) {
    return `Play ${formatEntityName(action.PlayCardPowered.card_id)} (${action.PlayCardPowered.mana_color} powered)`;
  }
  if ("PlayCardSideways" in action) {
    const sideways = action.PlayCardSideways.sideways_as;
    const suffix = sideways ? ` → ${formatEntityName(sideways)}` : "";
    return `${formatEntityName(action.PlayCardSideways.card_id)} sideways${suffix}`;
  }
  if ("SelectTactic" in action) {
    return `Tactic: ${formatEntityName(action.SelectTactic.tactic_id)}`;
  }
  if ("RemoveTactic" in action) {
    return `Remove tactic: ${formatEntityName(action.RemoveTactic.tactic_id)}`;
  }
  if ("ResolvePityWound" in action) {
    return action.ResolvePityWound.remove_wound
      ? "Envy & Pity: Remove 1 Wound"
      : "Envy & Pity: Keep all Wounds";
  }
  if ("ResolveActionUpgrades" in action) {
    const sub = action.ResolveActionUpgrades.action;
    switch (sub.type) {
      case "pick_advanced_action":
        return `Action Upgrades: Pick AA #${sub.aa_index + 1}`;
      case "throw_away_card":
        return `Action Upgrades: Throw away card #${sub.card_index + 1}`;
      case "skip":
        return "Action Upgrades: Skip";
    }
  }
  if ("Move" in action) {
    const t = action.Move.target;
    return `Move to (${t.q},${t.r})`;
  }
  if ("Explore" in action) {
    return "Explore";
  }
  if ("PursueStragglers" in action) {
    const target = action.PursueStragglers.target;
    const label = target === "green" ? "Green" : target === "red" ? "Red" : "Both";
    return `Hunt Stragglers: ${label}`;
  }
  if ("ResolveChoice" in action) {
    return `Choose option ${action.ResolveChoice.choice_index}`;
  }
  if ("ChallengeRampaging" in action) {
    return "Challenge rampaging";
  }
  if (ACTION_ADD_RAMPAGING_HEX in action) {
    const h = action.AddRampagingHex.hex;
    return `Add rampaging (${h.q},${h.r})`;
  }
  if ("UseSkill" in action) {
    return `Skill: ${formatEntityName(action.UseSkill.skill_id)}`;
  }
  if ("FlipSkillBack" in action) {
    return `Flip back: ${formatEntityName(action.FlipSkillBack.skill_id)}`;
  }
  if ("RecruitUnit" in action) {
    const bondsSuffix = action.RecruitUnit.use_bonds_of_loyalty ? " (Bonds)" : "";
    const repPenalty = action.RecruitUnit.discount_reputation_penalty ?? 0;
    const repSuffix = repPenalty !== 0 ? ` (${repPenalty} Rep)` : "";
    const manaSuffix = action.RecruitUnit.mana_color
      ? ` (+ ${formatEntityName(action.RecruitUnit.mana_color)} mana)`
      : "";
    return `Recruit ${formatEntityName(action.RecruitUnit.unit_id)}${manaSuffix}${bondsSuffix}${repSuffix}`;
  }
  if ("ActivateUnit" in action) {
    return "Activate unit";
  }
  if ("BuySpell" in action) {
    return `Buy spell: ${formatEntityName(action.BuySpell.card_id)}`;
  }
  if ("LearnAdvancedAction" in action) {
    return `Learn AA: ${formatEntityName(action.LearnAdvancedAction.card_id)}`;
  }
  if ("BuyLearningAdvancedAction" in action) {
    const dest = action.BuyLearningAdvancedAction.destination === "hand" ? "Hand" : "Discard";
    return `Learn AA (${dest}): ${formatEntityName(action.BuyLearningAdvancedAction.card_id)}`;
  }
  if ("ChooseLevelUpSkill" in action) {
    const { skill_index, from_common_pool } = action.ChooseLevelUpSkill;
    return `Level skill #${skill_index}${from_common_pool ? " (common)" : ""}`;
  }
  if ("ChooseLevelUpAdvancedAction" in action) {
    return `Level AA: ${formatEntityName(action.ChooseLevelUpAdvancedAction.advanced_action_id)}`;
  }
  if ("ResolveHigherLevelDraft" in action) {
    const sub = action.ResolveHigherLevelDraft.action;
    switch (sub.type) {
      case "claim_free_advanced_action":
        return `Claim free AA #${sub.index + 1}`;
      case "buy_advanced_action":
        return `Buy AA #${sub.index + 1}`;
      case "buy_unit":
        return sub.mana_color
          ? `Recruit unit #${sub.index + 1} (${formatEntityName(sub.mana_color)} crystal)`
          : `Recruit unit #${sub.index + 1}`;
      case "buy_spell":
        return sub.use_crystal
          ? `Buy spell #${sub.index + 1} (crystal discount)`
          : `Buy spell #${sub.index + 1}`;
      case "buy_artifact":
        return `Buy artifact #${sub.index + 1}`;
      case "buy_crystal":
        return `Buy ${formatEntityName(sub.color)} crystal`;
      case "finish":
        return "Finish draft";
    }
  }
  if ("ResolveInitialAaDraft" in action) {
    return `Draft AA #${action.ResolveInitialAaDraft.selection_index + 1}`;
  }
  if ("ResolveDraftedAaInsert" in action) {
    return `Shuffle drafted AA #${action.ResolveDraftedAaInsert.selection_index + 1} into deck`;
  }
  if ("PickAuctionHero" in action) {
    return `Pick ${formatEntityName(action.PickAuctionHero.hero)}`;
  }
  if ("BidHeroAuction" in action) {
    return `Bid ${action.BidHeroAuction.fame} Fame`;
  }
  if (ACTION_INITIATE_PVP in action) {
    return `Attack ${formatEntityName(action.InitiatePvp.target_player_id)}`;
  }
  if (ACTION_CHOOSE_PVP_ATTENDANCE in action) {
    return action.ChoosePvpAttendance.attendance === PVP_ATTENDANCE_FULL
      ? "Full Attendance"
      : "Partial Attendance";
  }
  if (ACTION_ASSIGN_PVP_DAMAGE_TO_UNIT in action) {
    return `Assign PvP damage to ${formatEntityName(action.AssignPvpDamageToUnit.unit_instance_id)}`;
  }
  if (ACTION_STEAL_PVP_ARTIFACT in action) {
    const { card_id, location } = action.StealPvpArtifact;
    const zoneLabel =
      location === PVP_ARTIFACT_LOCATION_PLAY_AREA
        ? "play area"
        : location === PVP_ARTIFACT_LOCATION_WOUNDED_UNIT
          ? "wounded unit"
          : "discard pile";
    return `Steal ${formatEntityName(card_id)} (${zoneLabel})`;
  }
  if (ACTION_FORCE_PVP_RETREAT in action) {
    const { destination, cost } = action.ForcePvpRetreat;
    return `Force retreat to (${destination.q},${destination.r}) (cost ${cost})`;
  }

  // Fallback: humanize variant name + first string field value
  const type = actionType(action);
  const data = actionData(action);
  const label = splitPascalCase(type);
  if (data) {
    const firstVal = Object.values(data).find((v) => typeof v === "string");
    if (firstVal) return `${label}: ${formatEntityName(firstVal)}`;
  }
  return label;
}
