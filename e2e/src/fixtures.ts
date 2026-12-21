import { existsSync, mkdirSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { test as base, expect } from "@playwright/test";
import type { MkE2EBridge } from "../../packages/client/src/e2e/types";
import { verifyAssetCache, type VerifiedAssetSummary } from "./assets";
import { resolveMkServerBinPath, startMkServer, type MkServerHandle } from "./mkServer";
import { NetworkObserver } from "./networkObserver";
import { startStaticServer, type StaticServerHandle } from "./staticServer";

declare global {
  interface Window {
    __mkE2E__?: MkE2EBridge;
  }
}

export interface EntryUrlParams {
  readonly seed?: number;
  readonly path?: string;
}

export interface MkE2ETestFixtures {
  readonly mkServer: MkServerHandle;
  readonly staticServer: StaticServerHandle;
  readonly observer: NetworkObserver;
  readonly entryUrl: (params?: EntryUrlParams) => string;
}

export interface MkE2EWorkerFixtures {
  readonly assetSummary: VerifiedAssetSummary;
  readonly assetsDir: string;
  readonly distDir: string;
  readonly mkServerBin: string;
}

const REPO_ROOT = resolve(import.meta.dirname, "../..");
const MANIFEST_PATH = resolve(REPO_ROOT, "e2e/assets-manifest.json");

function resolveAssetsDir(): string {
  const explicit = process.env["MK_E2E_ASSETS_DIR"]?.trim();
  if (explicit) return resolve(explicit);
  const publicAssets = resolve(REPO_ROOT, "packages/client/public/assets");
  if (existsSync(resolve(publicAssets, "atlas.json"))) return publicAssets;
  return resolve(REPO_ROOT, "e2e/.assets");
}

function resolveDistDir(): string {
  const explicit = process.env["MK_E2E_DIST_DIR"]?.trim();
  if (explicit) return resolve(explicit);
  return resolve(REPO_ROOT, "packages/client/dist-e2e");
}

async function readBridgeSnapshot(page: import("@playwright/test").Page) {
  return page
    .evaluate(() => {
      const bridge = window.__mkE2E__;
      if (!bridge) return null;
      return {
        intro: bridge.getIntroStatus(),
        board: bridge.getBoardStatus(),
        hand: bridge.getHandTargets(),
        renderer: bridge.getRendererHealth(),
      };
    })
    .catch(() => null);
}

export const test = base.extend<MkE2ETestFixtures, MkE2EWorkerFixtures>({
  assetsDir: [
    async ({}, use) => {
      await use(resolveAssetsDir());
    },
    { scope: "worker" },
  ],

  distDir: [
    async ({}, use) => {
      const dir = resolveDistDir();
      if (!existsSync(resolve(dir, "index.html"))) {
        throw new Error(
          `Missing E2E client bundle at ${dir}. Build with MK_CLIENT_OUT_DIR=dist-e2e MK_E2E_BRIDGE=1 MK_ASSETS_BASE_URL=/assets MK_RUST_SERVER_URL=ws://invalid.invalid/ws bun run --filter @mage-knight/client build`,
        );
      }
      await use(dir);
    },
    { scope: "worker" },
  ],

  mkServerBin: [
    async ({}, use) => {
      await use(resolveMkServerBinPath(REPO_ROOT));
    },
    { scope: "worker" },
  ],

  assetSummary: [
    async ({ assetsDir }, use) => {
      const summary = verifyAssetCache(MANIFEST_PATH, assetsDir);
      await use(summary);
    },
    { scope: "worker" },
  ],

  staticServer: async ({ distDir, assetsDir, assetSummary: _verified }, use) => {
    const server = await startStaticServer({ distDir, assetsDir, port: 0 });
    try {
      await use(server);
    } finally {
      await server.close();
    }
  },

  mkServer: async ({ mkServerBin }, use) => {
    // Fresh mk-server per test/repeat/retry avoids the 8-session-per-IP cap in local_sessions.rs.
    const server = await startMkServer({ binPath: mkServerBin, port: 0 });
    try {
      await use(server);
    } finally {
      await server.stop();
    }
  },

  observer: async ({ context, page, staticServer, mkServer, assetSummary }, use, testInfo) => {
    const observer = new NetworkObserver({
      staticOrigin: staticServer.origin,
      mkServerOrigin: mkServer.origin,
      mkServerWsUrl: mkServer.wsUrl,
      allowedAssets: assetSummary.allowedPaths,
    });
    await observer.attach(context, page);

    let testError: unknown = null;
    try {
      await use(observer);
      const rendererHealth = await page
        .evaluate(() => window.__mkE2E__?.getRendererHealth() ?? null)
        .catch(() => null);
      if (rendererHealth) {
        if (rendererHealth.glError !== null && rendererHealth.glError !== 0) {
          throw new Error(`WebGL error detected: gl.getError()=${rendererHealth.glError}`);
        }
        if (rendererHealth.placeholderTexturesDetected > 0) {
          throw new Error(
            `Placeholder texture fallback detected: ${rendererHealth.placeholderTexturesDetected}`,
          );
        }
      }
      observer.assertClean();
    } catch (err) {
      testError = err;
      throw err;
    } finally {
      const failed = testError !== null || testInfo.status !== testInfo.expectedStatus;
      if (failed) {
        const snapshot = await readBridgeSnapshot(page);
        const diagnosticsPath = testInfo.outputPath("diagnostics.json");
        mkdirSync(testInfo.outputDir, { recursive: true });
        const diagnostics = {
          title: testInfo.title,
          status: testInfo.status,
          error:
            testError instanceof Error
              ? testError.message
              : testError
                ? String(testError)
                : testInfo.error?.message ?? null,
          staticOrigin: staticServer.origin,
          mkServerWsUrl: mkServer.wsUrl,
          manifestSha256: assetSummary.manifestSha256,
          bridgeSnapshot: snapshot,
          observerErrors: observer.getErrors(),
          observerWarnings: observer.getWarnings(),
          requestedAssetsCount: observer.getRequestedAssets().length,
          wsFrameTail: observer.getFrames().slice(-40),
          mkServerStdoutTail: mkServer.logs.stdout().slice(-8_192),
          mkServerStderrTail: mkServer.logs.stderr().slice(-8_192),
        };
        writeFileSync(diagnosticsPath, JSON.stringify(diagnostics, null, 2));
        await testInfo.attach("diagnostics.json", {
          path: diagnosticsPath,
          contentType: "application/json",
        });
      }
      observer.dispose();
    }
  },

  entryUrl: async ({ staticServer, mkServer }, use) => {
    const buildUrl = (params: EntryUrlParams = {}) => {
      const url = new URL(params.path ?? "/", staticServer.origin);
      url.searchParams.set("serverUrl", mkServer.wsUrl);
      if (params.seed !== undefined) {
        url.searchParams.set("seed", String(params.seed));
      }
      return url.toString();
    };
    await use(buildUrl);
  },
});

export { expect };
