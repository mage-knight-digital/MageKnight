// Verify the isolated generators against actual Rust frames and selected serde examples.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { createRequire } = require("node:module");
const sharedRequire = createRequire(path.resolve("packages/shared/package.json"));
const Ajv = sharedRequire("ajv");
const ts = require("typescript");
const TACTIC_RETHINK = "rethink";
const ACTION_MESSAGE = "action";
const outputDir = process.env.MK_SPIKE_DIR;
assert(outputDir, "set MK_SPIKE_DIR");
const read = (name) => JSON.parse(fs.readFileSync(path.join(outputDir, name), "utf8"));
const cases = read("cases.json");
const ajv = new Ajv({ strict: false, validateFormats: false });
const schemas = Object.fromEntries(["action", "event", "error"].map((name) => [name, ajv.compile(read(`${name}.schema.json`))]));
for (const [schema, value] of [["action", cases.action], ["action", cases.confirm], ["action", { type: ACTION_MESSAGE, epoch: 2, action: cases.powered }], ["event", cases.event], ["event", cases.played], ["error", cases.staleError], ["error", cases.plainError]]) {
  assert(schemas[schema](value), `schema rejected valid ${schema}: ${JSON.stringify(schemas[schema].errors)}`);
}
for (const [schema, value] of [["action", { ...cases.action, action: { SelectTactic: { tacticId: TACTIC_RETHINK } } }], ["action", { ...cases.action, type: "wrong" }], ["event", { ...cases.event, type: "game_started" }], ["error", { ...cases.plainError, message: 17 }]]) {
  assert(!schemas[schema](value), `schema accepted invalid ${schema}`);
}
// Schemars serialization mode still accepts null for fields serde omits when empty.
assert(schemas.event({ ...cases.played, mana_color: null }));
assert(schemas.error({ ...cases.plainError, errorCode: null }));
const declarations = fs.readFileSync(path.join(outputDir, "types.ts"), "utf8");
function typeChecks(type, value) {
  const file = path.join(outputDir, "typecheck.ts");
  fs.writeFileSync(file, `${declarations}\nconst example: ${type} = ${JSON.stringify(value)};\n`);
  const program = ts.createProgram([file], { noEmit: true, strict: true, skipLibCheck: true, target: ts.ScriptTarget.ES2022, lib: ["lib.es2022.d.ts"], types: [] });
  return ts.getPreEmitDiagnostics(program).map((d) => ts.flattenDiagnosticMessageText(d.messageText, " "));
}
for (const [type, value] of [["ClientMessage", cases.action], ["ClientMessage", cases.confirm], ["Event", cases.event], ["Event", cases.played], ["ErrorMessage", cases.staleError], ["ErrorMessage", cases.plainError], ["Action", cases.powered]]) assert.deepEqual(typeChecks(type, value), []);
for (const [type, value] of [["ClientMessage", { ...cases.action, action: { SelectTactic: { tacticId: TACTIC_RETHINK } } }], ["ClientMessage", { ...cases.action, type: "wrong" }], ["Event", { ...cases.event, type: "game_started" }], ["ErrorMessage", { ...cases.plainError, message: 17 }], ["Event", { ...cases.played, mana_color: null }], ["ErrorMessage", { ...cases.plainError, errorCode: null }]]) {
  assert(typeChecks(type, value).length > 0, `unexpectedly accepted invalid ${type}`);
}
console.log("Configured ts-rs: 7 valid cases accepted; 4 malformed cases and 2 explicit null cases rejected.");
console.log("Schemars serialize mode/Ajv: 7 valid cases accepted; 4 malformed cases rejected; 2 explicit null cases accepted.");
