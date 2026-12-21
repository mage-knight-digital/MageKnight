import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

export interface AssetManifestEntry {
  readonly path: string;
  readonly sha256: string;
  readonly bytes: number;
}

export interface AssetManifest {
  readonly version: number;
  readonly sourceBaseUrl: string;
  readonly manifestSha256: string;
  readonly files: readonly AssetManifestEntry[];
}

export interface VerifiedAssetSummary {
  readonly manifestSha256: string;
  readonly fileCount: number;
  readonly totalBytes: number;
  readonly allowedPaths: ReadonlySet<string>;
}

const DEFAULT_MANIFEST_VERSION = 1;
const ATLAS_FILE = "atlas.json";
const EXPECTED_WARMED_SHEET_COUNT = 11;
const DEFAULT_AUDIO_FILES = [
  "card_hover",
  "card_slide_2",
  "card_deal_1",
  "card_deal_2",
  "card_deal_3",
  "card_play",
].map((id) => `audio/sounds/${id}.wav`);
const FETCH_TIMEOUT_MS = 90_000;

interface AtlasSheetJson {
  file?: string;
  parts?: Array<{ file?: string }>;
}

interface AtlasJson {
  sheets?: Record<string, AtlasSheetJson>;
}

function sha256Hex(data: Buffer | string): string {
  return createHash("sha256").update(data).digest("hex");
}

function computeManifestDigest(
  version: number,
  sourceBaseUrl: string,
  files: readonly AssetManifestEntry[],
): string {
  return sha256Hex(JSON.stringify({ version, sourceBaseUrl, files }));
}

function resolveSafeAssetPath(rootReal: string, assetPath: string): string {
  if (
    typeof assetPath !== "string" ||
    assetPath.startsWith("audio/music/") ||
    assetPath.split("/").some((part) => !/^[\w-][\w .-]*$/.test(part))
  ) {
    throw new Error(`Invalid asset path: ${String(assetPath)}`);
  }
  const candidate = join(rootReal, assetPath);
  let ancestor = candidate;
  while (!existsSync(ancestor)) {
    const parent = dirname(ancestor);
    if (parent === ancestor) break;
    ancestor = parent;
  }
  if (realpathSync(ancestor) !== ancestor) {
    throw new Error(`Symlink detected in asset path: ${assetPath}`);
  }
  return candidate;
}

function requiredAssetPaths(rootReal: string): string[] {
  const atlasRaw = readFileSync(resolveSafeAssetPath(rootReal, ATLAS_FILE), "utf8");
  const atlas = JSON.parse(atlasRaw) as AtlasJson;
  const sheetFiles = [
    ...new Set(
      Object.values(atlas.sheets ?? {}).flatMap((sheet) =>
        Array.isArray(sheet.parts) && sheet.parts.length > 0
          ? sheet.parts.map((part) => part.file).filter((f): f is string => typeof f === "string")
          : typeof sheet.file === "string"
            ? [sheet.file]
            : [],
      ),
    ),
  ];
  if (sheetFiles.length !== EXPECTED_WARMED_SHEET_COUNT) {
    throw new Error(
      `Expected ${EXPECTED_WARMED_SHEET_COUNT} warmed sheets in ${ATLAS_FILE}, got ${sheetFiles.length}`,
    );
  }
  return [ATLAS_FILE, ...sheetFiles, ...DEFAULT_AUDIO_FILES];
}

export function loadAssetManifest(manifestPath: string): AssetManifest {
  const doc = JSON.parse(readFileSync(manifestPath, "utf8")) as AssetManifest;
  if (
    doc.version !== DEFAULT_MANIFEST_VERSION ||
    typeof doc.sourceBaseUrl !== "string" ||
    !doc.sourceBaseUrl.startsWith("https://") ||
    !Array.isArray(doc.files) ||
    doc.manifestSha256 !== computeManifestDigest(doc.version, doc.sourceBaseUrl, doc.files)
  ) {
    throw new Error(`Asset manifest schema or checksum mismatch: ${manifestPath}`);
  }
  for (let i = 0; i < doc.files.length; i += 1) {
    const entry = doc.files[i];
    if (
      !entry ||
      typeof entry.path !== "string" ||
      !/^[0-9a-f]{64}$/.test(entry.sha256) ||
      !Number.isSafeInteger(entry.bytes) ||
      entry.bytes <= 0 ||
      (i > 0 && (doc.files[i - 1]?.path ?? "") >= entry.path)
    ) {
      throw new Error(`Invalid or unsorted manifest entry: ${entry?.path ?? String(i)}`);
    }
  }
  return doc;
}

function verifyEntryBytes(
  entry: AssetManifestEntry,
  data: Buffer,
): void {
  const actualHash = sha256Hex(data);
  if (data.length !== entry.bytes || actualHash !== entry.sha256) {
    throw new Error(
      `${entry.path}: SHA-256 or byte mismatch (expected ${entry.sha256} / ${entry.bytes}B, got ${actualHash} / ${data.length}B)`,
    );
  }
}

export function verifyAssetCache(manifestPath: string, assetsDir: string): VerifiedAssetSummary {
  const doc = loadAssetManifest(manifestPath);
  const rootReal = realpathSync(assetsDir);
  const allowedPaths = new Set<string>();
  let totalBytes = 0;

  for (const entry of doc.files) {
    const filePath = resolveSafeAssetPath(rootReal, entry.path);
    const data = readFileSync(filePath);
    verifyEntryBytes(entry, data);
    allowedPaths.add(entry.path);
    totalBytes += entry.bytes;
  }

  for (const reqPath of requiredAssetPaths(rootReal)) {
    if (!allowedPaths.has(reqPath)) {
      throw new Error(`Missing required manifest entry: ${reqPath}`);
    }
  }

  return {
    manifestSha256: doc.manifestSha256,
    fileCount: allowedPaths.size,
    totalBytes,
    allowedPaths,
  };
}

export async function fetchAssetCache(
  manifestPath: string,
  assetsDir: string,
): Promise<VerifiedAssetSummary> {
  const doc = loadAssetManifest(manifestPath);
  mkdirSync(assetsDir, { recursive: true });
  const rootReal = realpathSync(assetsDir);

  for (const entry of doc.files) {
    const filePath = resolveSafeAssetPath(rootReal, entry.path);
    if (existsSync(filePath)) {
      verifyEntryBytes(entry, readFileSync(filePath));
      continue;
    }
    const url = `${doc.sourceBaseUrl}/${encodeURI(entry.path)}`;
    const response = await fetch(url, {
      redirect: "error",
      signal: AbortSignal.timeout(FETCH_TIMEOUT_MS),
    });
    if (!response.ok) {
      throw new Error(`Failed to fetch ${entry.path}: HTTP ${response.status}`);
    }
    const data = Buffer.from(await response.arrayBuffer());
    verifyEntryBytes(entry, data);
    mkdirSync(dirname(filePath), { recursive: true });
    writeFileSync(filePath, data, { flag: "wx" });
  }

  return verifyAssetCache(manifestPath, rootReal);
}

async function runCli(): Promise<void> {
  const [mode, assetsDirArg] = process.argv.slice(2);
  if (!mode || !assetsDirArg || (mode !== "fetch" && mode !== "verify")) {
    throw new Error("Usage: bun e2e/src/assets.ts <fetch|verify> <assetsDir>");
  }
  const manifestPath = resolve(process.env["MK_E2E_MANIFEST"] ?? "e2e/assets-manifest.json");
  const summary =
    mode === "fetch"
      ? await fetchAssetCache(manifestPath, assetsDirArg)
      : verifyAssetCache(manifestPath, assetsDirArg);
  console.log(
    `Verified ${summary.fileCount} files, ${summary.totalBytes} bytes, manifest SHA-256 ${summary.manifestSha256}`,
  );
}

const isEntrypoint =
  typeof process.argv[1] === "string" && import.meta.url === pathToFileURL(resolve(process.argv[1])).href;

if (isEntrypoint) {
  runCli().catch((err) => {
    console.error(err);
    process.exit(1);
  });
}
