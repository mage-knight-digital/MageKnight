import { existsSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { test as base, expect, type BrowserContext, type Page, type TestInfo } from "@playwright/test";
import type { MkE2EBridge } from "../../packages/client/src/e2e/types";
import { verifyAssetCache, type VerifiedAssetSummary } from "./assets";
import { resolveMkServerBinPath, startMkServer, type MkServerHandle } from "./mkServer";
import {
  attachNetworkObserver,
  redactSensitiveText,
  type NetworkObserver,
} from "./networkObserver";
import { startStaticServer, type StaticServerHandle } from "./staticServer";
import {
  finalizeTwoPlayerSession,
  isAutoTraceActive,
  isVideoActiveForRun,
  isVideoRetainedOnlyOnFailure,
} from "./twoPlayerLifecycle";

export {
  finalizeTwoPlayerSession,
  isAutoTraceActive,
  isVideoActiveForRun,
  isVideoRetainedOnlyOnFailure,
  normalizePlaywrightMode,
  type ClosableContext,
  type DisposableObserver,
  type TwoPlayerTeardownTargets,
} from "./twoPlayerLifecycle";

declare global {
  interface Window {
    __mkE2E__?: MkE2EBridge;
  }
}

export interface EntryUrlParams {
  readonly seed?: number;
  readonly path?: string;
}

export interface TwoPlayerSession {
  readonly contextA: BrowserContext;
  readonly contextB: BrowserContext;
  readonly pageA: Page;
  readonly pageB: Page;
  readonly observerA: NetworkObserver;
  readonly observerB: NetworkObserver;
  readonly entryUrl: (params?: EntryUrlParams) => string;
  readonly mkServer: MkServerHandle;
  readonly staticServer: StaticServerHandle;
}

export interface MkE2ETestFixtures {
  readonly mkServer: MkServerHandle;
  readonly staticServer: StaticServerHandle;
  readonly observer: NetworkObserver;
  readonly twoPlayerSession: TwoPlayerSession;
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

async function readBridgeSnapshot(page: Page) {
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

async function assertPageAndObserverHealthy(
  page: Page,
  observer: NetworkObserver,
  label?: string,
): Promise<void> {
  const prefix = label ? `[${label}] ` : "";
  const rendererHealth = await page
    .evaluate(() => window.__mkE2E__?.getRendererHealth() ?? null)
    .catch(() => null);
  if (rendererHealth) {
    if (rendererHealth.glError !== null && rendererHealth.glError !== 0) {
      throw new Error(`${prefix}WebGL error detected: gl.getError()=${rendererHealth.glError}`);
    }
    if (rendererHealth.placeholderTexturesDetected > 0) {
      throw new Error(
        `${prefix}Placeholder texture fallback detected: ${rendererHealth.placeholderTexturesDetected}`,
      );
    }
  }
  try {
    observer.assertClean();
  } catch (err) {
    const message = err instanceof Error ? err.message : String(err);
    throw new Error(`${prefix}${message}`);
  }
}

async function writeDiagnosticsArtifact(params: {
  readonly testInfo: TestInfo;
  readonly fileName: string;
  readonly page: Page;
  readonly observer: NetworkObserver;
  readonly staticServer: StaticServerHandle;
  readonly mkServer: MkServerHandle;
  readonly assetSummary: VerifiedAssetSummary;
  readonly testError: unknown;
}): Promise<void> {
  const { testInfo, fileName, page, observer, staticServer, mkServer, assetSummary, testError } =
    params;
  const snapshot = await readBridgeSnapshot(page);
  const diagnosticsPath = testInfo.outputPath(fileName);
  mkdirSync(testInfo.outputDir, { recursive: true });
  const rawError =
    testError instanceof Error
      ? testError.message
      : testError
        ? String(testError)
        : testInfo.error?.message ?? null;
  const diagnostics = {
    title: testInfo.title,
    status: testInfo.status,
    error: rawError ? redactSensitiveText(rawError) : null,
    staticOrigin: staticServer.origin,
    mkServerWsUrl: redactSensitiveText(mkServer.wsUrl),
    manifestSha256: assetSummary.manifestSha256,
    bridgeSnapshot: snapshot,
    observerErrors: observer.getErrors(),
    observerWarnings: observer.getWarnings(),
    requestedAssetsCount: observer.getRequestedAssets().length,
    wsFrameTail: observer.getFrames().slice(-40),
    mkServerStdoutTail: redactSensitiveText(mkServer.logs.stdout()).slice(-8_192),
    mkServerStderrTail: redactSensitiveText(mkServer.logs.stderr()).slice(-8_192),
  };
  writeFileSync(diagnosticsPath, JSON.stringify(diagnostics, null, 2));
  await testInfo.attach(fileName, {
    path: diagnosticsPath,
    contentType: "application/json",
  });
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
    const observer = await attachNetworkObserver(context, page, {
      staticOrigin: staticServer.origin,
      mkServerOrigin: mkServer.origin,
      mkServerWsUrl: mkServer.wsUrl,
      allowedAssets: assetSummary.allowedPaths,
    });

    let testError: unknown = null;
    try {
      await use(observer);
      await assertPageAndObserverHealthy(page, observer);
    } catch (err) {
      testError = err;
      throw err;
    } finally {
      const failed = testError !== null || testInfo.status !== testInfo.expectedStatus;
      if (failed) {
        await writeDiagnosticsArtifact({
          testInfo,
          fileName: "diagnostics.json",
          page,
          observer,
          staticServer,
          mkServer,
          assetSummary,
          testError,
        });
      }
      observer.dispose();
    }
  },

  twoPlayerSession: async (
    { browser, staticServer, mkServer, assetSummary, entryUrl },
    use,
    testInfo,
  ) => {
    const videosDir = testInfo.outputPath("videos");
    const recordVideoEnabled = isVideoActiveForRun(testInfo.project.use.video, testInfo.retry);
    const contextOptions = {
      viewport: { width: 1280, height: 800 },
      deviceScaleFactor: 1,
      ...(recordVideoEnabled ? { recordVideo: { dir: videosDir } } : {}),
    };

    let contextA: BrowserContext | null = null;
    let contextB: BrowserContext | null = null;
    let pageA: Page | null = null;
    let pageB: Page | null = null;
    let observerA: NetworkObserver | null = null;
    let observerB: NetworkObserver | null = null;
    let testError: unknown = null;

    const observerOptions = {
      staticOrigin: staticServer.origin,
      mkServerOrigin: mkServer.origin,
      mkServerWsUrl: mkServer.wsUrl,
      allowedAssets: assetSummary.allowedPaths,
    };

    const autoTrace = isAutoTraceActive(testInfo.project.use.trace, testInfo.retry);
    const startContextTracing = async (ctx: BrowserContext) => {
      if (!autoTrace) {
        await ctx.tracing.start({ screenshots: true, snapshots: true });
      }
    };

    try {
      contextA = await browser.newContext(contextOptions);
      await startContextTracing(contextA);
      pageA = await contextA.newPage();
      observerA = await attachNetworkObserver(contextA, pageA, observerOptions);

      contextB = await browser.newContext(contextOptions);
      await startContextTracing(contextB);
      pageB = await contextB.newPage();
      observerB = await attachNetworkObserver(contextB, pageB, observerOptions);

      await use({
        contextA,
        contextB,
        pageA,
        pageB,
        observerA,
        observerB,
        entryUrl,
        mkServer,
        staticServer,
      });

      const healthErrors: string[] = [];
      for (const [label, page, observer] of [
        ["client-a", pageA, observerA],
        ["client-b", pageB, observerB],
      ] as const) {
        try {
          await assertPageAndObserverHealthy(page, observer, label);
        } catch (err) {
          healthErrors.push(err instanceof Error ? err.message : String(err));
        }
      }
      if (healthErrors.length > 0) {
        throw new Error(healthErrors.join("\n"));
      }
    } catch (err) {
      testError = err;
      throw err;
    } finally {
      const failed = testError !== null || testInfo.status !== testInfo.expectedStatus;
      const clients = [
        { label: "client-a", context: contextA, page: pageA, observer: observerA },
        { label: "client-b", context: contextB, page: pageB, observer: observerB },
      ] as const;

      const videoHandles: Array<{ label: string; video: ReturnType<Page["video"]> }> = [];
      if (failed) {
        mkdirSync(testInfo.outputDir, { recursive: true });
        for (const client of clients) {
          if (client.page && client.observer) {
            await writeDiagnosticsArtifact({
              testInfo,
              fileName: `diagnostics-${client.label}.json`,
              page: client.page,
              observer: client.observer,
              staticServer,
              mkServer,
              assetSummary,
              testError,
            }).catch(() => undefined);
          }
          if (client.page) {
            const screenshotPath = testInfo.outputPath(`failure-${client.label}.png`);
            await client.page
              .screenshot({ path: screenshotPath, fullPage: true })
              .then(() =>
                testInfo.attach(`failure-${client.label}.png`, {
                  path: screenshotPath,
                  contentType: "image/png",
                }),
              )
              .catch(() => undefined);
            videoHandles.push({ label: client.label, video: client.page.video() });
          }
        }
      }

      for (const client of clients) {
        if (!client.context) continue;
        if (failed) {
          const tracePath = testInfo.outputPath(`trace-${client.label}.zip`);
          if (autoTrace) {
            const stopped = await client.context.tracing
              .stopChunk({ path: tracePath })
              .then(() => true)
              .catch(() => false);
            if (stopped) {
              await testInfo
                .attach(`trace-${client.label}.zip`, {
                  path: tracePath,
                  contentType: "application/zip",
                })
                .catch(() => undefined);
              // Re-open an empty chunk so Playwright's auto-tracer teardown closes cleanly.
              await client.context.tracing.startChunk().catch(() => undefined);
            }
          } else {
            await client.context.tracing
              .stop({ path: tracePath })
              .then(() =>
                testInfo.attach(`trace-${client.label}.zip`, {
                  path: tracePath,
                  contentType: "application/zip",
                }),
              )
              .catch(() => undefined);
          }
        } else if (!autoTrace) {
          await client.context.tracing.stop().catch(() => undefined);
        }
      }

      // Close contextB then contextA before Playwright tears down mkServer and staticServer.
      try {
        await finalizeTwoPlayerSession({ contextA, contextB, observerA, observerB }, testError);
      } finally {
        if (failed) {
          for (const { label, video } of videoHandles) {
            if (!video) continue;
            const videoPath = await video.path().catch(() => null);
            if (videoPath && existsSync(videoPath)) {
              await testInfo
                .attach(`video-${label}.webm`, {
                  path: videoPath,
                  contentType: "video/webm",
                })
                .catch(() => undefined);
            }
          }
        } else if (recordVideoEnabled && isVideoRetainedOnlyOnFailure(testInfo.project.use.video)) {
          rmSync(videosDir, { recursive: true, force: true });
        }
      }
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
