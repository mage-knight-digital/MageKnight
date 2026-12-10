import type { LegalAction } from "../rust/types";
import { actionType, actionData } from "../rust/types";

const WIRE_ACTION_VARIANT_PATTERN = /^[A-Z][A-Za-z0-9]*$/;
const DEBUG_VARIANT_PREFIX_PATTERN = /^([A-Za-z0-9_]+)/;

export interface FormattedDebugAction {
  readonly isWire: boolean;
  readonly variant: string;
  readonly label: string;
  readonly rawData?: Record<string, unknown>;
}

/**
 * Distinguish wire-shaped `LegalAction` payloads from `#1345` `mk-cli` Debug-formatted strings
 * such as `"PlayCardBasic { hand_index: 0, card_id: CardId(\"march\") }"`.
 * Validates outer serde envelope shape only, without asserting full payload schema safety.
 */
export function isWireLegalAction(entry: unknown): boolean {
  if (typeof entry === "string") {
    return WIRE_ACTION_VARIANT_PATTERN.test(entry);
  }
  if (typeof entry === "object" && entry !== null && !Array.isArray(entry)) {
    const keys = Object.keys(entry);
    if (keys.length !== 1) return false;
    const key = keys[0]!;
    if (!WIRE_ACTION_VARIANT_PATTERN.test(key)) return false;
    const payload = (entry as Record<string, unknown>)[key];
    return typeof payload === "object" && payload !== null && !Array.isArray(payload);
  }
  return false;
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
    return typeof action.PlayCardBasic?.card_id === "string"
      ? `Play ${humanizeId(action.PlayCardBasic.card_id)} (basic)`
      : null;
  }
  if ("PlayCardPowered" in action) {
    const data = action.PlayCardPowered;
    return typeof data?.card_id === "string" && typeof data?.mana_color === "string"
      ? `Play ${humanizeId(data.card_id)} (${data.mana_color} powered)`
      : null;
  }
  if ("PlayCardSideways" in action) {
    const data = action.PlayCardSideways;
    if (typeof data?.card_id !== "string") return null;
    const sideways = data.sideways_as;
    const suffix = typeof sideways === "string" ? ` → ${humanizeId(sideways)}` : "";
    return `${humanizeId(data.card_id)} sideways${suffix}`;
  }
  if ("SelectTactic" in action) {
    return typeof action.SelectTactic?.tactic_id === "string"
      ? `Tactic: ${humanizeId(action.SelectTactic.tactic_id)}`
      : null;
  }
  if ("Move" in action) {
    const target = action.Move?.target;
    return typeof target?.q === "number" && typeof target?.r === "number"
      ? `Move to (${target.q},${target.r})`
      : null;
  }
  if ("Explore" in action) {
    return "Explore";
  }
  if ("ResolveChoice" in action) {
    return typeof action.ResolveChoice?.choice_index === "number"
      ? `Choose option ${action.ResolveChoice.choice_index}`
      : null;
  }
  if ("ChallengeRampaging" in action) {
    return "Challenge rampaging";
  }
  if ("UseSkill" in action) {
    return typeof action.UseSkill?.skill_id === "string"
      ? `Skill: ${humanizeId(action.UseSkill.skill_id)}`
      : null;
  }
  if ("RecruitUnit" in action) {
    return typeof action.RecruitUnit?.unit_id === "string"
      ? `Recruit ${humanizeId(action.RecruitUnit.unit_id)}`
      : null;
  }
  if ("ActivateUnit" in action) {
    return "Activate unit";
  }
  if ("BuySpell" in action) {
    return typeof action.BuySpell?.card_id === "string"
      ? `Buy spell: ${humanizeId(action.BuySpell.card_id)}`
      : null;
  }
  if ("LearnAdvancedAction" in action) {
    return typeof action.LearnAdvancedAction?.card_id === "string"
      ? `Learn AA: ${humanizeId(action.LearnAdvancedAction.card_id)}`
      : null;
  }
  if ("ChooseLevelUpSkill" in action) {
    const data = action.ChooseLevelUpSkill;
    return typeof data?.skill_index === "number"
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
