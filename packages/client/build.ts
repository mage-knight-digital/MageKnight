#!/usr/bin/env bun
/**
 * Production client build using Bun's native bundler.
 */

import { rm, mkdir, cp, readdir, readFile, writeFile } from "node:fs/promises";
import { basename, join, resolve, sep } from "node:path";

const ROOT = import.meta.dir;
const OUT_DIR_NAME = process.env["MK_CLIENT_OUT_DIR"]?.trim() || "dist";
const DIST = resolve(ROOT, OUT_DIR_NAME);
if (DIST === ROOT || !DIST.startsWith(`${ROOT}${sep}`)) {
  throw new Error(`MK_CLIENT_OUT_DIR must resolve to a subdirectory of ${ROOT}: ${OUT_DIR_NAME}`);
}
const PUBLIC = join(ROOT, "public");
const mkBundleAssets = process.env["MK_BUNDLE_ASSETS"];
const BUNDLE_ASSETS = mkBundleAssets === "1" || mkBundleAssets === "true";
const mkE2eBridge = process.env["MK_E2E_BRIDGE"];
const E2E_BRIDGE = mkE2eBridge === "1" || mkE2eBridge === "true";
const ASSETS_BASE_URL = process.env["MK_ASSETS_BASE_URL"];
const RUST_SERVER_URL = process.env["MK_RUST_SERVER_URL"];

async function clean() {
  await rm(DIST, { recursive: true, force: true });
  await mkdir(DIST, { recursive: true });
}

const LOCAL_FONT_FILES: Readonly<Record<string, string>> = {
  "im-fell-english-sc-latin-400-normal.woff2":
    "@fontsource/im-fell-english-sc/files/im-fell-english-sc-latin-400-normal.woff2",
  "jetbrains-mono-latin-400-normal.woff2":
    "@fontsource/jetbrains-mono/files/jetbrains-mono-latin-400-normal.woff2",
  "jetbrains-mono-latin-700-normal.woff2":
    "@fontsource/jetbrains-mono/files/jetbrains-mono-latin-700-normal.woff2",
  "spectral-latin-400-normal.woff2":
    "@fontsource/spectral/files/spectral-latin-400-normal.woff2",
  "spectral-latin-400-italic.woff2":
    "@fontsource/spectral/files/spectral-latin-400-italic.woff2",
  "spectral-latin-600-normal.woff2":
    "@fontsource/spectral/files/spectral-latin-600-normal.woff2",
  "spectral-latin-700-normal.woff2":
    "@fontsource/spectral/files/spectral-latin-700-normal.woff2",
  "spectral-latin-800-normal.woff2":
    "@fontsource/spectral/files/spectral-latin-800-normal.woff2",
};

async function copyLocalFonts() {
  const fontsDir = join(DIST, "fonts");
  await mkdir(fontsDir, { recursive: true });
  await Promise.all([
    cp(join(ROOT, "src/styles/fonts.css"), join(DIST, "fonts.css")),
    ...Object.entries(LOCAL_FONT_FILES).map(([fileName, modulePath]) =>
      cp(join(ROOT, "node_modules", modulePath), join(fontsDir, fileName))
    ),
  ]);
}

async function copyPublicAssets() {
  await Promise.all([
    cp(join(ROOT, "robots.txt"), join(DIST, "robots.txt")),
    cp(join(ROOT, "THIRD_PARTY_NOTICES.txt"), join(DIST, "THIRD_PARTY_NOTICES.txt")),
    copyLocalFonts(),
  ]);

  // Copy public folder contents to dist. The large gitignored asset pack is
  // CDN-hosted by default; bundle it only for explicit offline/local builds.
  try {
    const entries = (await readdir(PUBLIC)).filter((entry) => BUNDLE_ASSETS || entry !== "assets");
    await Promise.all(
      entries.map((entry) =>
        cp(join(PUBLIC, entry), join(DIST, entry), { recursive: true })
      )
    );
  } catch {
    // public folder may not exist or be empty
  }
}

async function build() {
  // Build directly from src/main.tsx (instead of index.html) because Bun 1.3.x's HTML
  // entrypoint rewriter mis-targets <script src> onto a split dynamic chunk when dynamic
  // imports also import CSS. Emitting index.html explicitly guarantees the exact entry-point
  // JS + consolidated entry CSS are linked and removes redundant unreferenced CSS sidecars.
  const result = await Bun.build({
    entrypoints: [join(ROOT, "src/main.tsx")],
    outdir: DIST,
    target: "browser",
    format: "esm",
    publicPath: "/",
    minify: true,
    sourcemap: E2E_BRIDGE ? "external" : "none",
    splitting: true,
    naming: {
      entry: "entry-[hash].[ext]",
      chunk: "chunk-[name]-[hash].[ext]",
      asset: "[name]-[hash].[ext]",
    },
    define: {
      "process.env.NODE_ENV": JSON.stringify("production"),
      "__MK_E2E__": JSON.stringify(E2E_BRIDGE),
      "import.meta.env": JSON.stringify({
        DEV: false,
        PROD: true,
        MK_ASSETS_BASE_URL: ASSETS_BASE_URL,
        MK_RUST_SERVER_URL: RUST_SERVER_URL,
      }),
    },
  });

  if (!result.success) {
    console.error("Build failed:");
    for (const log of result.logs) {
      console.error(log);
    }
    process.exit(1);
  }

  const entryJsOutput = result.outputs.find(
    (output) => output.kind === "entry-point" && output.path.endsWith(".js"),
  );
  if (!entryJsOutput) {
    throw new Error("Production build did not emit a JS entry-point bundle.");
  }

  // Bun consolidates all reachable CSS (including dynamic-chunk CSS) into the main
  // entrypoint stylesheet (`entry-*.css`), while also emitting unreferenced per-chunk
  // `.css` duplicates. Link the consolidated entry stylesheet and prune duplicates.
  const cssOutputs = result.outputs.filter((output) => output.path.endsWith(".css"));
  const entryCssOutput =
    cssOutputs.find((output) => basename(output.path).startsWith("entry-")) ??
    cssOutputs.sort((a, b) => b.size - a.size)[0];
  if (!entryCssOutput) {
    throw new Error("Production build did not emit an entry CSS stylesheet.");
  }

  await Promise.all(
    cssOutputs
      .filter((output) => output.path !== entryCssOutput.path)
      .map((output) => rm(output.path, { force: true })),
  );

  const entryJsName = basename(entryJsOutput.path);
  const entryCssName = basename(entryCssOutput.path);
  const templateHtml = await readFile(join(ROOT, "index.html"), "utf8");
  const devEntryTag = '<script type="module" src="/src/main.tsx"></script>';
  const headCloseTag = "</head>";
  const devTagIdx = templateHtml.indexOf(devEntryTag);
  if (devTagIdx === -1) {
    throw new Error(`Expected ${devEntryTag} in index.html`);
  }
  const withoutDevScript =
    templateHtml.slice(0, devTagIdx) +
    templateHtml.slice(devTagIdx + devEntryTag.length);
  const headCloseIdx = withoutDevScript.indexOf(headCloseTag);
  if (headCloseIdx === -1) {
    throw new Error(`Expected ${headCloseTag} in index.html`);
  }
  const fontPreloadTags =
    '<link rel="preload" as="font" type="font/woff2" href="/fonts/im-fell-english-sc-latin-400-normal.woff2" crossorigin>' +
    '<link rel="preload" as="font" type="font/woff2" href="/fonts/spectral-latin-400-normal.woff2" crossorigin>' +
    '<link rel="preload" as="font" type="font/woff2" href="/fonts/spectral-latin-600-normal.woff2" crossorigin>' +
    '<link rel="stylesheet" href="/fonts.css" data-mk-fonts="true">';
  const devFontStartTag = "<!-- MK_DEV_FONT_PRELOAD_START -->";
  const devFontEndTag = "<!-- MK_DEV_FONT_PRELOAD_END -->";
  const devFontStartIdx = withoutDevScript.indexOf(devFontStartTag);
  const devFontEndIdx = withoutDevScript.indexOf(devFontEndTag);
  if (devFontStartIdx === -1 || devFontEndIdx === -1 || devFontEndIdx < devFontStartIdx) {
    throw new Error(`Expected ${devFontStartTag} ... ${devFontEndTag} in index.html`);
  }
  const withProdFonts =
    withoutDevScript.slice(0, devFontStartIdx) +
    fontPreloadTags +
    withoutDevScript.slice(devFontEndIdx + devFontEndTag.length);
  const prodHeadCloseIdx = withProdFonts.indexOf(headCloseTag);
  if (prodHeadCloseIdx === -1) {
    throw new Error(`Expected ${headCloseTag} in index.html`);
  }
  const injectedTags = `  <link rel="stylesheet" crossorigin href="/${entryCssName}"><script type="module" crossorigin src="/${entryJsName}"></script>`;
  const builtHtml =
    withProdFonts.slice(0, prodHeadCloseIdx) +
    injectedTags +
    withProdFonts.slice(prodHeadCloseIdx);

  await writeFile(join(DIST, "index.html"), builtHtml, "utf8");

  return result;
}

const LEGACY_ENV_RENAMES: ReadonlyArray<readonly [string, string]> = [
  ["VITE_ASSETS_BASE_URL", "MK_ASSETS_BASE_URL"],
  ["VITE_RUST_SERVER_URL", "MK_RUST_SERVER_URL"],
];

function rejectLegacyViteEnvVars(): void {
  const present = LEGACY_ENV_RENAMES.filter(([legacy]) => process.env[legacy] !== undefined);
  if (present.length === 0) return;
  for (const [legacy, replacement] of present) {
    console.error(`Legacy env var ${legacy} is no longer supported; use ${replacement} instead.`);
  }
  process.exit(1);
}

async function main() {
  rejectLegacyViteEnvVars();

  const start = performance.now();

  await clean();
  await Promise.all([build(), copyPublicAssets()]);

  const elapsed = (performance.now() - start).toFixed(0);
  console.log(`✓ @mage-knight/client built in ${elapsed}ms`);
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
