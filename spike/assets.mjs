import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

const [mode, input] = process.argv.slice(2);
if (!input || !["create", "fetch", "verify"].includes(mode)) {
  throw new Error("Use create <trace.json>, fetch <directory>, or verify <directory>");
}
const manifest = process.env.MANIFEST ?? "spike/manifest.json";
const sourceBaseUrl = "https://assets.mageknightdigital.app/mageknight/v1/assets";
const atlas = "atlas.json";
// Include every audioManager.defaultAssignments variant, even if never rolled.
const sounds = [
  "card_hover", "card_slide_2", "card_deal_1", "card_deal_2", "card_deal_3", "card_play",
].map(id => `audio/sounds/${id}.wav`);
const json = file => JSON.parse(readFileSync(file, "utf8"));
const hash = data => createHash("sha256").update(data).digest("hex");
const digest = files => hash(JSON.stringify({ version: 1, sourceBaseUrl, files }));
if (mode === "fetch") mkdirSync(input, { recursive: true });
const root = realpathSync(mode === "create" ? "packages/client/public/assets" : input);

function localPath(path) {
  if (typeof path !== "string" || path.startsWith("audio/music/") ||
      path.split("/").some(part => !/^[\w-][\w .-]*$/.test(part))) {
    throw new Error(`Invalid asset path: ${path}`);
  }
  const file = join(root, path);
  // A restored cache must not redirect reads or new downloads through symlinks.
  let ancestor = file;
  while (!existsSync(ancestor)) ancestor = dirname(ancestor);
  if (realpathSync(ancestor) !== ancestor) throw new Error(`Symlink in asset path: ${path}`);
  return file;
}

function required() {
  const sheetFiles = [...new Set(
    Object.values(json(localPath(atlas)).sheets).flatMap(sheet =>
      Array.isArray(sheet.parts) && sheet.parts.length > 0
        ? sheet.parts.map(part => part.file)
        : [sheet.file]
    )
  )];
  if (sheetFiles.length !== 11) throw new Error(`Expected eleven warmed sheets, got ${sheetFiles.length}`);
  return [atlas, ...sheetFiles, ...sounds];
}

async function check(entry) {
  const { path, sha256, bytes } = entry;
  const file = localPath(path);
  const download = mode === "fetch" && !existsSync(file);
  let data;
  if (download) {
    const response = await fetch(`${sourceBaseUrl}/${encodeURI(path)}`, {
      redirect: "error", signal: AbortSignal.timeout(90_000),
    });
    if (!response.ok) throw new Error(`${path}: HTTP ${response.status}`);
    data = Buffer.from(await response.arrayBuffer());
  } else {
    data = readFileSync(file);
  }
  const actual = hash(data);
  if (data.length !== bytes || actual !== sha256) {
    throw new Error(`${path}: SHA-256 checksum mismatch, expected ${sha256} (${bytes}), got ${actual} (${data.length})`);
  }
  if (download) {
    mkdirSync(dirname(file), { recursive: true });
    writeFileSync(file, data, { flag: "wx" });
  }
}

if (mode === "create") {
  const trace = json(input);
  if (!Array.isArray(trace)) throw new Error("Expected a JSON array of relative paths");
  const files = [...new Set([...required(), ...trace])].sort().map(path => {
    const data = readFileSync(localPath(path));
    return { path, sha256: hash(data), bytes: data.length };
  });
  const output = { version: 1, sourceBaseUrl, manifestSha256: digest(files), files };
  writeFileSync(manifest, JSON.stringify(output, null, 2) + "\n");
} else {
  const doc = json(manifest);
  if (doc.version !== 1 || doc.sourceBaseUrl !== sourceBaseUrl ||
      !Array.isArray(doc.files) || doc.manifestSha256 !== digest(doc.files)) {
    throw new Error("Manifest version, source or SHA-256 checksum mismatch");
  }
  const paths = new Set();
  let bytes = 0;
  for (const [i, entry] of doc.files.entries()) {
    localPath(entry.path);
    if (!/^[0-9a-f]{64}$/.test(entry.sha256) || !Number.isSafeInteger(entry.bytes) ||
        entry.bytes <= 0 || (i && doc.files[i - 1].path >= entry.path)) {
      throw new Error(`Invalid or unsorted manifest entry: ${entry.path}`);
    }
    paths.add(entry.path);
    bytes += entry.bytes;
  }
  for (const entry of doc.files) await check(entry);
  for (const path of required()) {
    if (!paths.has(path)) throw new Error(`Missing required manifest entry: ${path}`);
  }
  console.log(`Verified ${paths.size} files, ${bytes} bytes, manifest SHA-256 ${doc.manifestSha256}`);
}
