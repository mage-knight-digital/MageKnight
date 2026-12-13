import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { getSkillText } from "../src/data/skillTexts";

const ENGINE_SKILLS = join(import.meta.dir, "../../engine-rs/crates/mk-data/src/skills.rs");
const HERO_BLOCK = /define_hero_skills!\([A-Z_]+\s*=>\s*\[([\s\S]*?)\]\);/g;
const SKILL_ID = /^\s*(SKILL_[A-Z_]+) => "([a-z_]+)",/gm;
const SKILL_USE = /id: (SKILL_[A-Z_]+),\s*usage_type: SkillUsageType::(\w+),/g;

const WORDS_FOR_USE: Readonly<Record<string, string>> = {
  OncePerTurn: "Once a turn",
  OncePerRound: "Once a round",
  // Laid in the middle of the table, then flipped until the round ends.
  Interactive: "Once a round",
  Passive: "Always",
};

/** Set off by spending mana, so the engine never offers it and gives it no use limit. */
const SET_OFF_BY_MANA = "krang_mana_enhancement";

/** Every skill a hero can have, as the engine lists them: constant name and id. */
function readEngineSkills(source: string) {
  const heroBlocks = [...source.matchAll(HERO_BLOCK)];
  expect(heroBlocks.length).toBeGreaterThan(0);
  const skills = heroBlocks.flatMap((block) =>
    [...block[1]!.matchAll(SKILL_ID)].map((match) => ({ constant: match[1]!, id: match[2]! }))
  );
  expect(skills.length).toBeGreaterThanOrEqual(heroBlocks.length);
  return skills;
}

describe("what a skill does", () => {
  it("is told for every skill a hero can have", () => {
    const skills = readEngineSkills(readFileSync(ENGINE_SKILLS, "utf8"));
    expect(skills.filter(({ id }) => !getSkillText(id))).toEqual([]);
  });

  it("gives the same use limit as the engine", () => {
    const source = readFileSync(ENGINE_SKILLS, "utf8");
    const uses = new Map([...source.matchAll(SKILL_USE)].map((match) => [match[1]!, match[2]!]));
    const told = readEngineSkills(source)
      .filter(({ id }) => id !== SET_OFF_BY_MANA)
      .map(({ constant, id }) => ({
        id,
        engine: WORDS_FOR_USE[uses.get(constant) ?? ""],
        client: getSkillText(id)?.split(":")[0],
      }));
    expect(told.filter(({ engine, client }) => engine === undefined || engine !== client)).toEqual([]);
  });

  it("gives Curse the numbers the engine uses", () => {
    const source = readFileSync(ENGINE_SKILLS, "utf8");
    const attack = source.match(/CURSE_ATTACK_REDUCTION: u32 = (\d+);/)?.[1];
    const armor = source.match(/CURSE_ARMOR_REDUCTION: u32 = (\d+);/)?.[1];
    expect(getSkillText("krang_curse")).toBe(
      `Once a turn: an enemy loses ${attack} from an attack, or ${armor} Armor.`
    );
  });

  it("starts with how often it can be used", () => {
    expect(getSkillText("arythea_dark_paths")).toBe("Once a turn: Move 1, or Move 2 at night.");
  });

  it("is missing for a skill it has never heard of", () => {
    expect(getSkillText("somebody_elses_trick")).toBeUndefined();
  });

  it("matches engine conditions and caveats for Regenerate, Leadership, Bonds of Loyalty, and Shapeshift", () => {
    expect(getSkillText("krang_regenerate")).toContain("red or usable gold");
    expect(getSkillText("braevalar_regenerate")).toContain("green or usable gold");
    expect(getSkillText("norowas_leadership")).toContain("not yet applied by engine");
    expect(getSkillText("norowas_bonds_of_loyalty")).toContain("not yet enforced by engine");
    expect(getSkillText("norowas_bonds_of_loyalty")).not.toContain("can fight where Units can't");
    expect(getSkillText("braevalar_shapeshift")).toContain("not yet implemented by the engine");
  });
});
