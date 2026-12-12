import { describe, expect, it } from "bun:test";
import {
  getUnit,
  UNIT_FIRE_MAGES,
  UNIT_PEASANTS,
  UNIT_UTEM_CROSSBOWMEN,
} from "../src/index.js";

describe("getUnit", () => {
  it("returns the matching UnitDefinition for known unit IDs", () => {
    expect(getUnit(UNIT_PEASANTS).name).toBe("Peasants");
    expect(getUnit(UNIT_UTEM_CROSSBOWMEN).abilities).toHaveLength(3);
  });

  it("defines Fire Mages with printed Armor 4", () => {
    expect(getUnit(UNIT_FIRE_MAGES).armor).toBe(4);
  });

  it("returns undefined for unknown wire strings and Object.prototype keys", () => {
    const unknownId: string = "nonexistent_rust_unit";
    const protoKey: string = "toString";
    expect(getUnit(unknownId)).toBeUndefined();
    expect(getUnit(protoKey)).toBeUndefined();
  });
});
