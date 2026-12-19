/** Names of cards, skills, units and enemies, spelled from their ids as they are printed. */

const HERO_PREFIX = /^(?:arythea|braevalar|goldyx|krang|norowas|tovak|wolfhawk)[_-]/;

const SMALL_WORDS: ReadonlySet<string> = new Set(["a", "and", "in", "of", "the", "to"]);

/** Ids carry no apostrophes. */
const APOSTROPHE_WORDS: ReadonlyMap<string, string> = new Map([
  ["dont", "Don't"],
  ["natures", "Nature's"],
  ["wolfs", "Wolf's"],
]);

/** "EndTurn" reads as "End Turn". */
export function splitPascalCase(name: string): string {
  return name.replace(/([a-z])([A-Z])/g, "$1 $2");
}

/** "arythea_power_of_pain" reads as "Power of Pain". */
export function formatEntityName(id: string): string {
  return id
    .replace(HERO_PREFIX, "")
    .split(/[_-]/)
    .map((word, index) => {
      if (index > 0 && SMALL_WORDS.has(word)) return word;
      return APOSTROPHE_WORDS.get(word) ?? word.charAt(0).toUpperCase() + word.slice(1);
    })
    .join(" ");
}
