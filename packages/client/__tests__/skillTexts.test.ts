import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { getSkillText } from "../src/data/skillTexts";

const ENGINE_SKILLS = join(import.meta.dir, "../../engine-rs/crates/mk-data/src/skills.rs");
const HERO_BLOCK = /define_hero_skills!\([A-Z_]+\s*=>\s*\[([\s\S]*?)\]\);/g;
const SKILL_ID = /^\s*SKILL_[A-Z_]+ => "([a-z_]+)",/gm;

describe("what a skill does", () => {
  it("is told for every skill a hero can have", () => {
    const source = readFileSync(ENGINE_SKILLS, "utf8");
    const heroBlocks = [...source.matchAll(HERO_BLOCK)];
    expect(heroBlocks.length).toBeGreaterThan(0);
    const skillIds = heroBlocks.flatMap((block) =>
      [...block[1]!.matchAll(SKILL_ID)].map((match) => match[1]!)
    );
    expect(skillIds.length).toBeGreaterThanOrEqual(heroBlocks.length);
    expect(skillIds.filter((id) => !getSkillText(id))).toEqual([]);
  });

  it("starts with how often it can be used", () => {
    expect(getSkillText("arythea_dark_paths")).toBe("Once a turn: Move 1, or Move 2 at night.");
  });

  it("is missing for a skill it has never heard of", () => {
    expect(getSkillText("somebody_elses_trick")).toBeUndefined();
  });
});
