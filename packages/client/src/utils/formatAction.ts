import type { LegalAction } from "../rust/types";
import { actionType, actionData } from "../rust/types";

/** Convert underscore_case ID to Title Case display name. */
function humanizeId(id: unknown): string {
  if (typeof id !== "string") return String(id ?? "?");
  return id
    .split("_")
    .map((w) => w.charAt(0).toUpperCase() + w.slice(1))
    .join(" ");
}

/** Insert spaces before capitals in PascalCase: "EndTurn" → "End Turn". */
function humanizeVariant(name: string): string {
  return name.replace(/([a-z])([A-Z])/g, "$1 $2");
}

/** Format a LegalAction into a concise human-readable label. */
export function formatAction(action: LegalAction): string {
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
      default:
        return humanizeVariant(action);
    }
  }

  if ("PlayCardBasic" in action) {
    return `Play ${humanizeId(action.PlayCardBasic.card_id)} (basic)`;
  }
  if ("PlayCardPowered" in action) {
    return `Play ${humanizeId(action.PlayCardPowered.card_id)} (${action.PlayCardPowered.mana_color} powered)`;
  }
  if ("PlayCardSideways" in action) {
    const sideways = action.PlayCardSideways.sideways_as;
    const suffix = sideways ? ` → ${humanizeId(sideways)}` : "";
    return `${humanizeId(action.PlayCardSideways.card_id)} sideways${suffix}`;
  }
  if ("SelectTactic" in action) {
    return `Tactic: ${humanizeId(action.SelectTactic.tactic_id)}`;
  }
  if ("Move" in action) {
    const t = action.Move.target;
    return `Move to (${t.q},${t.r})`;
  }
  if ("Explore" in action) {
    return "Explore";
  }
  if ("ResolveChoice" in action) {
    return `Choose option ${action.ResolveChoice.choice_index}`;
  }
  if ("ChallengeRampaging" in action) {
    return "Challenge rampaging";
  }
  if ("UseSkill" in action) {
    return `Skill: ${humanizeId(action.UseSkill.skill_id)}`;
  }
  if ("RecruitUnit" in action) {
    return `Recruit ${humanizeId(action.RecruitUnit.unit_id)}`;
  }
  if ("ActivateUnit" in action) {
    return "Activate unit";
  }
  if ("BuySpell" in action) {
    return `Buy spell: ${humanizeId(action.BuySpell.card_id)}`;
  }
  if ("LearnAdvancedAction" in action) {
    return `Learn AA: ${humanizeId(action.LearnAdvancedAction.card_id)}`;
  }
  if ("ChooseLevelUpSkill" in action) {
    const { skill_index, from_common_pool } = action.ChooseLevelUpSkill;
    return `Level skill #${skill_index}${from_common_pool ? " (common)" : ""}`;
  }
  if ("ChooseLevelUpAdvancedAction" in action) {
    return `Level AA: ${humanizeId(action.ChooseLevelUpAdvancedAction.advanced_action_id)}`;
  }

  // Fallback: humanize variant name + first string field value
  const type = actionType(action);
  const data = actionData(action);
  const label = humanizeVariant(type);
  if (data) {
    const firstVal = Object.values(data).find((v) => typeof v === "string");
    if (firstVal) return `${label}: ${humanizeId(firstVal)}`;
  }
  return label;
}
