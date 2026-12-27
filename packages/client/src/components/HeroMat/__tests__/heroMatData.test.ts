import { describe, expect, it } from "bun:test";
import type { LegalAction } from "../../../rust/types";
import { extractBorrowedUsableSkills, extractSkillActions } from "../heroMatData";

const SKILL_INVOCATION = "arythea_invocation";
const SKILL_DARK_PATHS = "arythea_dark_paths";

describe("extractBorrowedUsableSkills", () => {
  it("surfaces unowned usable skills such as a Circlet-borrowed Invocation charge", () => {
    const actions: LegalAction[] = [
      { UseSkill: { skill_id: SKILL_INVOCATION } },
      { UseSkill: { skill_id: SKILL_DARK_PATHS } },
    ];
    const { usable } = extractSkillActions(actions);

    const borrowed = extractBorrowedUsableSkills(usable, [SKILL_DARK_PATHS]);
    expect(borrowed).toEqual([[SKILL_INVOCATION, { UseSkill: { skill_id: SKILL_INVOCATION } }]]);
  });

  it("omits skills already owned by the player", () => {
    const actions: LegalAction[] = [{ UseSkill: { skill_id: SKILL_INVOCATION } }];
    const { usable } = extractSkillActions(actions);

    expect(extractBorrowedUsableSkills(usable, [SKILL_INVOCATION])).toEqual([]);
  });
});
