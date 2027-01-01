import { afterEach, describe, expect, it } from "bun:test";
import { mkdtemp, readdir, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { basename, join, resolve } from "node:path";

const repoRoot = resolve(import.meta.dir, "../../..");
const clientRoot = join(repoRoot, "packages/client");
const clientDistDir = join(clientRoot, "dist");
const bundleCheckScript = join(repoRoot, "scripts/check-client-production-bundle.sh");
let tempDirs: string[] = [];

function makeMinimalWoff2Bytes(totalBytes = 48): Uint8Array {
  const bytes = new Uint8Array(totalBytes);
  bytes.set([0x77, 0x4f, 0x46, 0x32], 0); // "wOF2"
  return bytes;
}

const MINIMAL_WOFF2_BYTES = makeMinimalWoff2Bytes(48);
const MINIMAL_WOFF2_B64 = Buffer.from(MINIMAL_WOFF2_BYTES).toString("base64");

afterEach(async () => {
  await Promise.all(tempDirs.map((dir) => rm(dir, { recursive: true, force: true })));
  tempDirs = [];
});

async function createValidBundleDir(): Promise<string> {
  const bundleDir = await mkdtemp(join(tmpdir(), "mk-client-bundle-"));
  tempDirs.push(bundleDir);

  await Promise.all([
    writeFile(join(bundleDir, "index.html"), "<!doctype html><html><head></head><body></body></html>"),
    writeFile(join(bundleDir, "chunk.js"), "const api = 'wss://api.mageknightdigital.app/ws';\n"),
    writeFile(
      join(bundleDir, "chunk.css"),
      [
        `@font-face{font-family:IM Fell English SC;font-weight:400;src:url(data:font/woff2;base64,${MINIMAL_WOFF2_B64})format(woff2)}`,
        `@font-face{font-family:JetBrains Mono;font-weight:400;src:url(data:font/woff2;base64,${MINIMAL_WOFF2_B64})format(woff2)}`,
        `@font-face{font-family:Spectral;font-weight:400;src:url(data:font/woff2;base64,${MINIMAL_WOFF2_B64})format(woff2)}`,
      ].join("\n")
    ),
    writeFile(join(bundleDir, "THIRD_PARTY_NOTICES.txt"), "SIL OPEN FONT LICENSE Version 1.1\n"),
  ]);

  return bundleDir;
}

function runBundleCheck(bundleDir: string) {
  return Bun.spawnSync(["bash", bundleCheckScript, bundleDir], {
    cwd: repoRoot,
    stderr: "pipe",
    stdout: "pipe",
  });
}

describe("production bundle check", () => {
  it("accepts a clean production bundle with large inlined woff2 payloads and notices", async () => {
    const bundleDir = await createValidBundleDir();
    const largePayload = Buffer.from(makeMinimalWoff2Bytes(128 * 1024)).toString("base64");
    await writeFile(
      join(bundleDir, "chunk.css"),
      [
        `@font-face{font-family:IM Fell English SC;font-weight:400;src:url(data:font/woff2;base64,${largePayload})format(woff2)}`,
        `@font-face{font-family:JetBrains Mono;font-weight:400;src:url(data:font/woff2;base64,${largePayload})format(woff2)}`,
        `@font-face{font-family:Spectral;font-weight:400;src:url(data:font/woff2;base64,${largePayload})format(woff2)}`,
      ].join("\n")
    );
    const result = runBundleCheck(bundleDir);

    expect(result.exitCode).toBe(0);
  });

  it("rejects React development-mode references", async () => {
    const bundleDir = await createValidBundleDir();

    await writeFile(
      join(bundleDir, "chunk.js"),
      [
        "const api = 'wss://api.mageknightdigital.app/ws';",
        "console.info('Download the React DevTools for a better development experience');",
      ].join("\n")
    );

    const result = runBundleCheck(bundleDir);

    expect(result.exitCode).toBe(1);
    expect(result.stderr.toString()).toContain("React development-mode references");
  });

  it("rejects Google Fonts stylesheet and preconnect references in HTML", async () => {
    const bundleDir = await createValidBundleDir();

    await writeFile(
      join(bundleDir, "index.html"),
      '<link rel="preconnect" href="https://fonts.gstatic.com" crossorigin />'
    );

    const result = runBundleCheck(bundleDir);

    expect(result.exitCode).toBe(1);
    expect(result.stderr.toString()).toContain("external font CDN references");
  });

  it("rejects remote font file URLs in CSS", async () => {
    const bundleDir = await createValidBundleDir();

    await writeFile(
      join(bundleDir, "chunk.css"),
      "@font-face{font-family:Spectral;src:url(https://cdn.example.com/spectral.woff2) format(woff2)}"
    );

    const result = runBundleCheck(bundleDir);

    expect(result.exitCode).toBe(1);
    expect(result.stderr.toString()).toContain("external font file URLs");
  });

  it("rejects external CSS @import statements with, without whitespace, and across newlines", async () => {
    const bundleDir = await createValidBundleDir();

    await writeFile(
      join(bundleDir, "chunk.css"),
      '@import url("https://cdn.example.com/fonts.css");\n'
    );

    const urlResult = runBundleCheck(bundleDir);
    expect(urlResult.exitCode).toBe(1);
    expect(urlResult.stderr.toString()).toContain("external CSS @import references");

    await writeFile(
      join(bundleDir, "chunk.css"),
      [
        '@import"https://cdn.example.com/fonts.css";',
        `@font-face{font-family:IM Fell English SC;font-weight:400;src:url(data:font/woff2;base64,${MINIMAL_WOFF2_B64})format(woff2)}`,
        `@font-face{font-family:JetBrains Mono;font-weight:400;src:url(data:font/woff2;base64,${MINIMAL_WOFF2_B64})format(woff2)}`,
        `@font-face{font-family:Spectral;font-weight:400;src:url(data:font/woff2;base64,${MINIMAL_WOFF2_B64})format(woff2)}`,
      ].join("\n")
    );

    const compactResult = runBundleCheck(bundleDir);
    expect(compactResult.exitCode).toBe(1);
    expect(compactResult.stderr.toString()).toContain("external CSS @import references");

    await writeFile(
      join(bundleDir, "chunk.css"),
      [
        "@import",
        'url("https://cdn.example.com/fonts.css");',
        `@font-face{font-family:IM Fell English SC;font-weight:400;src:url(data:font/woff2;base64,${MINIMAL_WOFF2_B64})format(woff2)}`,
        `@font-face{font-family:JetBrains Mono;font-weight:400;src:url(data:font/woff2;base64,${MINIMAL_WOFF2_B64})format(woff2)}`,
        `@font-face{font-family:Spectral;font-weight:400;src:url(data:font/woff2;base64,${MINIMAL_WOFF2_B64})format(woff2)}`,
      ].join("\n")
    );

    const multilineResult = runBundleCheck(bundleDir);
    expect(multilineResult.exitCode).toBe(1);
    expect(multilineResult.stderr.toString()).toContain("external CSS @import references");
  });

  it("validates file-backed @font-face payloads per face and rejects missing, empty, or truncated files", async () => {
    const bundleDir = await createValidBundleDir();
    await Promise.all([
      writeFile(join(bundleDir, "fell.woff2"), MINIMAL_WOFF2_BYTES),
      writeFile(join(bundleDir, "mono.woff2"), MINIMAL_WOFF2_BYTES),
      writeFile(
        join(bundleDir, "chunk.css"),
        [
          "@font-face{font-family:IM Fell English SC;src:url(./fell.woff2)format(woff2)}",
          "@font-face{font-family:JetBrains Mono;src:url(./mono.woff2)format(woff2)}",
          `@font-face{font-family:Spectral;src:url(data:font/woff2;base64,${MINIMAL_WOFF2_B64})format(woff2)}`,
        ].join("\n")
      ),
    ]);

    expect(runBundleCheck(bundleDir).exitCode).toBe(0);

    // Empty .woff2 file
    await writeFile(join(bundleDir, "mono.woff2"), new Uint8Array(0));
    const emptyResult = runBundleCheck(bundleDir);
    expect(emptyResult.exitCode).toBe(1);
    expect(emptyResult.stderr.toString()).toContain("mono.woff2");

    // 4-byte file containing only "wOF2" (< 48-byte WOFF2 header minimum)
    await writeFile(join(bundleDir, "mono.woff2"), "wOF2");
    const shortResult = runBundleCheck(bundleDir);
    expect(shortResult.exitCode).toBe(1);
    expect(shortResult.stderr.toString()).toContain("mono.woff2");

    // 48-byte file with wrong magic header
    await writeFile(join(bundleDir, "mono.woff2"), new Uint8Array(48));
    const badMagicResult = runBundleCheck(bundleDir);
    expect(badMagicResult.exitCode).toBe(1);
    expect(badMagicResult.stderr.toString()).toContain("invalid WOFF2 header");
    expect(badMagicResult.stderr.toString()).toContain("mono.woff2");

    // Missing referenced file while another file + inline payload remain
    await rm(join(bundleDir, "mono.woff2"));
    const missingResult = runBundleCheck(bundleDir);
    expect(missingResult.exitCode).toBe(1);
    expect(missingResult.stderr.toString()).toContain("missing font file: ./mono.woff2");
  });

  it("rejects invalid inline WOFF2 payloads such as AA==", async () => {
    const bundleDir = await createValidBundleDir();
    await writeFile(
      join(bundleDir, "chunk.css"),
      [
        "@font-face{font-family:IM Fell English SC;src:url(data:font/woff2;base64,AA==)format(woff2)}",
        `@font-face{font-family:JetBrains Mono;src:url(data:font/woff2;base64,${MINIMAL_WOFF2_B64})format(woff2)}`,
        `@font-face{font-family:Spectral;src:url(data:font/woff2;base64,${MINIMAL_WOFF2_B64})format(woff2)}`,
      ].join("\n")
    );

    const result = runBundleCheck(bundleDir);

    expect(result.exitCode).toBe(1);
    expect(result.stderr.toString()).toContain("chunk.css");
  });

  it("rejects bundles missing THIRD_PARTY_NOTICES.txt", async () => {
    const bundleDir = await createValidBundleDir();
    await rm(join(bundleDir, "THIRD_PARTY_NOTICES.txt"));

    const result = runBundleCheck(bundleDir);

    expect(result.exitCode).toBe(1);
    expect(result.stderr.toString()).toContain("THIRD_PARTY_NOTICES.txt");
  });

  it("rejects bundles missing a required local @font-face even if font-family is referenced", async () => {
    const bundleDir = await createValidBundleDir();
    await writeFile(
      join(bundleDir, "chunk.css"),
      [
        `@font-face{font-family:IM Fell English SC;src:url(data:font/woff2;base64,${MINIMAL_WOFF2_B64})format(woff2)}`,
        `@font-face{font-family:Spectral;src:url(data:font/woff2;base64,${MINIMAL_WOFF2_B64})format(woff2)}`,
        'code{font-family:"JetBrains Mono",monospace}',
      ].join("\n")
    );

    const result = runBundleCheck(bundleDir);

    expect(result.exitCode).toBe(1);
    expect(result.stderr.toString()).toContain("missing local @font-face for: JetBrains Mono");
  });

  it("builds the real client production bundle with MK_* env vars, all 8 local font faces, notices, and zero Google Fonts", async () => {
    const customAssetsBase = "https://cdn.example.invalid/mk-assets";
    const buildEnv: Record<string, string | undefined> = {
      ...process.env,
      MK_ASSETS_BASE_URL: customAssetsBase,
      MK_RUST_SERVER_URL: "wss://api.mageknightdigital.app/ws",
    };
    delete buildEnv["MK_BUNDLE_ASSETS"];
    delete buildEnv["MK_E2E_BRIDGE"];
    delete buildEnv["MK_CLIENT_OUT_DIR"];

    const buildResult = Bun.spawnSync(["bun", "run", "./build.ts"], {
      cwd: clientRoot,
      env: buildEnv,
      stderr: "pipe",
      stdout: "pipe",
    });
    expect(buildResult.exitCode).toBe(0);

    const checkResult = runBundleCheck(clientDistDir);
    expect(checkResult.exitCode).toBe(0);

    const [sourceNotices, distNotices, distHtml, distEntries] = await Promise.all([
      readFile(join(clientRoot, "THIRD_PARTY_NOTICES.txt"), "utf8"),
      readFile(join(clientDistDir, "THIRD_PARTY_NOTICES.txt"), "utf8"),
      readFile(join(clientDistDir, "index.html"), "utf8"),
      readdir(clientDistDir),
    ]);

    expect(distNotices).toBe(sourceNotices);
    expect(distHtml).not.toMatch(/fonts\.googleapis\.com|fonts\.gstatic\.com/i);
    expect(distHtml).not.toContain("MK_DEV_FONT_PRELOAD_START");
    expect((distHtml.match(/rel="preload"\s+as="font"/g) ?? []).length).toBe(3);
    expect((distHtml.match(/data-mk-fonts="true"/g) ?? []).length).toBe(1);

    const jsFiles = distEntries.filter((name) => name.endsWith(".js"));
    expect(jsFiles.length).toBeGreaterThan(0);
    const builtJs = (
      await Promise.all(jsFiles.map((name) => readFile(join(clientDistDir, name), "utf8")))
    ).join("\n");
    expect(builtJs).toContain(customAssetsBase);

    const cssFiles = distEntries.filter((name) => name.endsWith(".css"));
    expect(cssFiles.length).toBeGreaterThan(0);

    const builtCss = (
      await Promise.all(cssFiles.map((name) => readFile(join(clientDistDir, name), "utf8")))
    ).join("\n");

    const faceBlocks = builtCss.match(/@font-face\s*\{[^}]+\}/g) ?? [];
    const declared = faceBlocks.map((block) => ({
      family: block
        .match(/font-family:\s*([^;]+)/)?.[1]
        ?.trim()
        .replace(/^["']|["']$/g, ""),
      style: block.match(/font-style:\s*([^;]+)/)?.[1]?.trim(),
      weight: block.match(/font-weight:\s*([^;]+)/)?.[1]?.trim(),
      display: block.match(/font-display:\s*([^;]+)/)?.[1]?.trim(),
    }));

    expect(declared).toEqual([
      { family: "IM Fell English SC", style: "normal", weight: "400", display: "swap" },
      { family: "JetBrains Mono", style: "normal", weight: "400", display: "swap" },
      { family: "JetBrains Mono", style: "normal", weight: "700", display: "swap" },
      { family: "Spectral", style: "normal", weight: "400", display: "swap" },
      { family: "Spectral", style: "italic", weight: "400", display: "swap" },
      { family: "Spectral", style: "normal", weight: "600", display: "swap" },
      { family: "Spectral", style: "normal", weight: "700", display: "swap" },
      { family: "Spectral", style: "normal", weight: "800", display: "swap" },
    ]);
  });

  it("fails build.ts loudly when legacy VITE_* env vars are supplied", () => {
    for (const [legacy, replacement] of [
      ["VITE_ASSETS_BASE_URL", "MK_ASSETS_BASE_URL"],
      ["VITE_RUST_SERVER_URL", "MK_RUST_SERVER_URL"],
    ] as const) {
      const buildEnv: Record<string, string | undefined> = {
        ...process.env,
        [legacy]: "https://legacy.example.invalid",
      };
      const result = Bun.spawnSync(["bun", "run", "./build.ts"], {
        cwd: clientRoot,
        env: buildEnv,
        stderr: "pipe",
        stdout: "pipe",
      });
      expect(result.exitCode).toBe(1);
      const stderr = result.stderr.toString();
      expect(stderr).toContain(legacy);
      expect(stderr).toContain(replacement);
    }
  });

  it("rejects bundles containing E2E bridge symbols", async () => {
    for (const marker of ["__MK_E2E__", "__mkE2E__", "mk-e2e-bridge"] as const) {
      const bundleDir = await createValidBundleDir();
      await writeFile(
        join(bundleDir, "chunk.js"),
        `const api = 'wss://api.mageknightdigital.app/ws';\nwindow.${marker.replaceAll("-", "_")} = "${marker}";\n`
      );
      const result = runBundleCheck(bundleDir);
      expect(result.exitCode).toBe(1);
      expect(result.stderr.toString()).toContain("E2E bridge references");
    }
  });

  it("rejects sourcemaps containing E2E bridge references", async () => {
    const bundleDir = await createValidBundleDir();
    await writeFile(
      join(bundleDir, "chunk.js.map"),
      JSON.stringify({ version: 3, sources: ["../src/e2e/bridge.ts"], sourcesContent: ["__MK_E2E__"] })
    );
    const result = runBundleCheck(bundleDir);
    expect(result.exitCode).toBe(1);
    expect(result.stderr.toString()).toContain("E2E bridge references");
  });

  it("keeps dist-e2e bridge build separate from ordinary dist and strips bridge symbols from dist", async () => {
    const e2eOutDir = await mkdtemp(join(clientRoot, ".tmp-dist-e2e-"));
    tempDirs.push(e2eOutDir);

    const e2eBuild = Bun.spawnSync(["bun", "run", "./build.ts"], {
      cwd: clientRoot,
      env: {
        ...process.env,
        MK_CLIENT_OUT_DIR: basename(e2eOutDir),
        MK_E2E_BRIDGE: "1",
        MK_ASSETS_BASE_URL: "/assets",
        MK_RUST_SERVER_URL: "ws://invalid.invalid/ws",
      },
      stderr: "pipe",
      stdout: "pipe",
    });
    expect(e2eBuild.exitCode).toBe(0);

    const e2eEntries = await readdir(e2eOutDir);
    const e2eJs = (
      await Promise.all(
        e2eEntries.filter((n) => n.endsWith(".js")).map((n) => readFile(join(e2eOutDir, n), "utf8"))
      )
    ).join("\n");
    expect(e2eJs).toContain("__mkE2E__");

    const prodEnv: Record<string, string | undefined> = {
      ...process.env,
      MK_RUST_SERVER_URL: "wss://api.mageknightdigital.app/ws",
    };
    delete prodEnv["MK_E2E_BRIDGE"];
    delete prodEnv["MK_CLIENT_OUT_DIR"];
    delete prodEnv["MK_BUNDLE_ASSETS"];

    const prodBuild = Bun.spawnSync(["bun", "run", "./build.ts"], {
      cwd: clientRoot,
      env: prodEnv,
      stderr: "pipe",
      stdout: "pipe",
    });
    expect(prodBuild.exitCode).toBe(0);
    const distEntries = await readdir(clientDistDir);
    expect(distEntries.some((name) => name.endsWith(".map"))).toBe(false);
    expect(runBundleCheck(clientDistDir).exitCode).toBe(0);
  });

  it("rejects relative asset URLs in index.html that break /game/<id> deep links", async () => {
    const bundleDir = await createValidBundleDir();
    for (const snippet of [
      '<script type="module" src="./chunk-abc.js"></script>',
      "<script type='module' src='./chunk-abc.js'></script>",
      '<SCRIPT SRC="./chunk-abc.js"></SCRIPT>',
      '<script src = "./chunk-abc.js"></script>',
      '<script src="../chunk-abc.js"></script>',
      '<script src="chunk-abc.js"></script>',
      '<link rel="stylesheet" href="./chunk-abc.css">',
    ]) {
      await writeFile(join(bundleDir, "index.html"), `<!doctype html><html><head>${snippet}</head><body></body></html>`);
      const result = runBundleCheck(bundleDir);
      expect(result.exitCode).not.toBe(0);
      expect(result.stderr.toString()).toContain("relative asset URLs");
    }
    await writeFile(
      join(bundleDir, "index.html"),
      '<!doctype html><html><head><script type="module" src="/chunk-abc.js"></script></head><body><a href="./about">About</a></body></html>',
    );
    expect(runBundleCheck(bundleDir).exitCode).toBe(0);
  });

  it("rejects MK_CLIENT_OUT_DIR values that do not resolve to a subdirectory", () => {
    for (const invalidOutDir of [".", "../x"] as const) {
      const result = Bun.spawnSync(["bun", "run", "./build.ts"], {
        cwd: clientRoot,
        env: {
          ...process.env,
          MK_CLIENT_OUT_DIR: invalidOutDir,
          MK_RUST_SERVER_URL: "wss://api.mageknightdigital.app/ws",
        },
        stderr: "pipe",
        stdout: "pipe",
      });
      expect(result.exitCode).not.toBe(0);
      expect(result.stderr.toString()).toContain("must resolve to a subdirectory");
    }
  });
});
