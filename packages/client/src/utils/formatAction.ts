import type { LegalAction } from "../rust/types";
import { actionData, actionType, isPlainRecord, isWireLegalAction } from "../rust/types";

const DEBUG_VARIANT_PREFIX_PATTERN = /^([A-Za-z0-9_]+)/;

export interface FormattedDebugAction {
  readonly isWire: boolean;
  readonly variant: string;
  readonly label: string;
  readonly rawData?: Record<string, unknown>;
}

function isNonNegativeInt(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
}

function isValidHexCoord(value: unknown): value is { q: number; r: number } {
  return (
    isPlainRecord(value) &&
    typeof value["q"] === "number" &&
    Number.isFinite(value["q"]) &&
    typeof value["r"] === "number" &&
    Number.isFinite(value["r"])
  );
}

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

function formatKnownWireAction(action: LegalAction): string | null {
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
    const data = action.PlayCardBasic;
    return isNonNegativeInt(data?.hand_index) && typeof data?.card_id === "string"
      ? `Play ${humanizeId(data.card_id)} (basic)`
      : null;
  }
  if ("PlayCardPowered" in action) {
    const data = action.PlayCardPowered;
    if (
      !isNonNegativeInt(data?.hand_index) ||
      typeof data?.card_id !== "string" ||
      (typeof data?.mana_color !== "string" && data?.mana_color !== null)
    ) {
      return null;
    }
    const suffix = data.mana_color !== null ? `${data.mana_color} powered` : "free powered";
    return `Play ${humanizeId(data.card_id)} (${suffix})`;
  }
  if ("PlayCardSideways" in action) {
    const data = action.PlayCardSideways;
    if (
      !isNonNegativeInt(data?.hand_index) ||
      typeof data?.card_id !== "string" ||
      typeof data?.sideways_as !== "string"
    ) {
      return null;
    }
    return `${humanizeId(data.card_id)} sideways → ${humanizeId(data.sideways_as)}`;
  }
  if ("SelectTactic" in action) {
    return typeof action.SelectTactic?.tactic_id === "string"
      ? `Tactic: ${humanizeId(action.SelectTactic.tactic_id)}`
      : null;
  }
  if ("Move" in action) {
    const data = action.Move;
    return isValidHexCoord(data?.target) && typeof data?.cost === "number" && Number.isFinite(data.cost)
      ? `Move to (${data.target.q},${data.target.r})`
      : null;
  }
  if ("Explore" in action) {
    return isValidHexCoord(action.Explore?.target_center) ? "Explore" : null;
  }
  if ("ResolveChoice" in action) {
    return isNonNegativeInt(action.ResolveChoice?.choice_index)
      ? `Choose option ${action.ResolveChoice.choice_index}`
      : null;
  }
  if ("ChallengeRampaging" in action) {
    return isValidHexCoord(action.ChallengeRampaging?.hex) ? "Challenge rampaging" : null;
  }
  if ("UseSkill" in action) {
    return typeof action.UseSkill?.skill_id === "string"
      ? `Skill: ${humanizeId(action.UseSkill.skill_id)}`
      : null;
  }
  if ("RecruitUnit" in action) {
    const data = action.RecruitUnit;
    return typeof data?.unit_id === "string" &&
      isNonNegativeInt(data?.offer_index) &&
      isNonNegativeInt(data?.influence_cost)
      ? `Recruit ${humanizeId(data.unit_id)}`
      : null;
  }
  if ("ActivateUnit" in action) {
    const data = action.ActivateUnit;
    return typeof data?.unit_instance_id === "string" && isNonNegativeInt(data?.ability_index)
      ? "Activate unit"
      : null;
  }
  if ("BuySpell" in action) {
    const data = action.BuySpell;
    return typeof data?.card_id === "string" &&
      isNonNegativeInt(data?.offer_index) &&
      typeof data?.mana_color === "string"
      ? `Buy spell: ${humanizeId(data.card_id)}`
      : null;
  }
  if ("LearnAdvancedAction" in action) {
    const data = action.LearnAdvancedAction;
    return typeof data?.card_id === "string" && isNonNegativeInt(data?.offer_index)
      ? `Learn AA: ${humanizeId(data.card_id)}`
      : null;
  }
  if ("ChooseLevelUpSkill" in action) {
    const data = action.ChooseLevelUpSkill;
    return isNonNegativeInt(data?.skill_index) && typeof data?.from_common_pool === "boolean"
      ? `Level skill #${data.skill_index}${data.from_common_pool ? " (common)" : ""}`
      : null;
  }
  if ("ChooseLevelUpAdvancedAction" in action) {
    return typeof action.ChooseLevelUpAdvancedAction?.advanced_action_id === "string"
      ? `Level AA: ${humanizeId(action.ChooseLevelUpAdvancedAction.advanced_action_id)}`
      : null;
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

/** Format a LegalAction into a concise human-readable label. */
export function formatAction(action: LegalAction): string {
  return formatKnownWireAction(action) ?? humanizeVariant(actionType(action));
}

/** Format a display-only replay action string without guessing or wire promotion. */
export function describeDisplayOnlyReplayAction(rawText: string): FormattedDebugAction {
  const match = DEBUG_VARIANT_PREFIX_PATTERN.exec(rawText.trim());
  return {
    isWire: false,
    variant: match?.[1] ?? "DisplayOnly",
    label: rawText,
  };
}

/** Format a wire-shaped `LegalAction` or display-only replay action safely without mangling. */
export function describeDebugLegalAction(entry: unknown): FormattedDebugAction {
  if (isWireLegalAction(entry)) {
    const wire = entry as LegalAction;
    const variant = actionType(wire);
    const rawData = actionData(wire);
    try {
      const label = formatKnownWireAction(wire);
      if (label !== null) {
        return {
          isWire: true,
          variant,
          label,
          ...(rawData !== undefined ? { rawData } : {}),
        };
      }
    } catch {
      // Malformed payload falls through to JSON display fallback below.
    }
    return {
      isWire: false,
      variant,
      label: JSON.stringify(entry) ?? variant,
    };
  }

  const rawText = typeof entry === "string" ? entry : JSON.stringify(entry) ?? String(entry);
  return describeDisplayOnlyReplayAction(rawText);
}
