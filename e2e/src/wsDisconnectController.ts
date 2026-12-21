import { createHash } from "node:crypto";
import type { Page, WebSocketRoute } from "@playwright/test";
import { isAllowedWsUrl, type NetworkObserver } from "./networkObserver.ts";

export type WsRoutePage = Pick<Page, "routeWebSocket">;

export interface DisconnectBothSidesOptions {
  readonly holdNextConnect?: boolean;
  readonly holdNextServerSnapshots?: boolean;
}

export interface ResumeVerificationResult {
  readonly ok: boolean;
  readonly hasCapturedSession: boolean;
  readonly hasResumeRequest: boolean;
  readonly sessionIdMatches: boolean;
  readonly sessionTokenMatches: boolean;
  readonly lastEpochMatches: boolean;
  readonly expectedEpoch: number;
  readonly actualLastEpoch: number | null;
  readonly expectedSessionIdFingerprint: string | null;
  readonly actualSessionIdFingerprint: string | null;
  readonly expectedSessionTokenFingerprint: string | null;
  readonly actualSessionTokenFingerprint: string | null;
}

export interface ObservedResumeSummary {
  readonly seq: number;
  readonly lastEpoch: number | null;
  readonly sessionIdMatches: boolean;
  readonly sessionTokenMatches: boolean;
  readonly sessionIdFingerprint: string | null;
  readonly sessionTokenFingerprint: string | null;
}

export interface WsDisconnectController {
  disconnectBothSides(options?: DisconnectBothSidesOptions): Promise<void>;
  allowReconnect(): void;
  getResumeCursor(): number;
  waitForResumeRequest(timeoutMs?: number, afterSeq?: number): Promise<ObservedResumeSummary>;
  waitForHeldStateUpdate(timeoutMs?: number): Promise<{ readonly heldCount: number }>;
  releaseHeldServerFrames(): number;
  verifyResumeRequest(expectedEpoch: number): ResumeVerificationResult;
  dispose(): Promise<void>;
}

interface Deferred<T> {
  readonly promise: Promise<T>;
  resolve(value: T): void;
  reject(err: Error): void;
}

interface ReconnectGate {
  readonly deferred: Deferred<void>;
  superseded: boolean;
}

function createDeferred<T>(): Deferred<T> {
  let resolve!: (value: T) => void;
  let reject!: (err: Error) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function fingerprintSecret(value: string): string {
  return createHash("sha256").update(value).digest("hex").slice(0, 8);
}

function parseJsonObject(raw: string | Buffer): Record<string, unknown> | null {
  const text = typeof raw === "string" ? raw : raw.toString("utf8");
  try {
    const parsed: unknown = JSON.parse(text);
    return typeof parsed === "object" && parsed !== null && !Array.isArray(parsed)
      ? (parsed as Record<string, unknown>)
      : null;
  } catch {
    return null;
  }
}

function escapeRegExp(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

function buildWsRoutePattern(mkServerWsUrl: string): RegExp {
  const parsed = new URL(mkServerWsUrl);
  const base = `${parsed.protocol}//${parsed.host}${parsed.pathname}`;
  return new RegExp(`^${escapeRegExp(base)}(?:\\?.*)?$`);
}

export function sanitizeCloseOptions(
  code?: number,
  reason?: string,
): { code?: number; reason?: string } | undefined {
  // Browser WebSocket.close() only permits status code 1000 or 3000-4999.
  const validCode =
    code === 1000 || (code !== undefined && Number.isInteger(code) && code >= 3000 && code <= 4999)
      ? code
      : undefined;
  if (validCode === undefined && reason === undefined) return undefined;
  return {
    ...(validCode !== undefined ? { code: validCode } : {}),
    ...(reason !== undefined ? { reason } : {}),
  };
}

function isNarrowCloseError(err: unknown): boolean {
  const message = err instanceof Error ? err.message : String(err);
  return /target (?:page, context or browser has been )?closed|websocket.*closed|route is already handled|connection closed/i.test(
    message,
  );
}

async function safeCloseRouteSide(
  side: Pick<WebSocketRoute, "close">,
  options?: { code?: number; reason?: string },
): Promise<void> {
  try {
    await (options ? side.close(options) : side.close());
  } catch (err) {
    if (!isNarrowCloseError(err)) {
      throw err;
    }
  }
}

function buildRawCloseOptions(
  code?: number,
  reason?: string,
): { code?: number; reason?: string } | undefined {
  if (code === undefined && reason === undefined) return undefined;
  return {
    ...(code !== undefined ? { code } : {}),
    ...(reason !== undefined ? { reason } : {}),
  };
}

function closePeerInBackground(
  side: Pick<WebSocketRoute, "close">,
  options: { code?: number; reason?: string } | undefined,
): void {
  void safeCloseRouteSide(side, options).catch((err) => {
    const message = err instanceof Error ? err.message : String(err);
    console.warn(`[wsDisconnectController] peer close failed: ${message}`);
  });
}

interface TrackedConnection {
  readonly index: number;
  readonly route: WebSocketRoute;
  readonly server: WebSocketRoute;
  closedByController: boolean;
  holdingSnapshots: boolean;
  readonly heldFrames: Array<string | Buffer>;
}

interface ResumeWaiter {
  readonly afterSeq: number;
  readonly resolve: (value: ObservedResumeSummary) => void;
  readonly reject: (err: Error) => void;
  readonly timer: ReturnType<typeof setTimeout>;
}

interface Waiter<T> {
  readonly resolve: (value: T) => void;
  readonly reject: (err: Error) => void;
  readonly timer: ReturnType<typeof setTimeout>;
}

/**
 * Intercepts WebSocket traffic to `mkServerWsUrl` via `page.routeWebSocket`,
 * forwards frames explicitly into `observer`, and lets tests deterministically
 * drop both sides, hold reconnection and server `state_update` snapshots, and
 * verify `resume_local_game` credentials strictly in memory without raw secret exposure.
 *
 * Note on Playwright tracing: `e2e/playwright.config.ts` keeps `trace: "retain-on-failure"`
 * for parity with the suite's failure diagnostics. Playwright 1.58.2 writes internal
 * `WebSocketRoute.sendToPage`/`sendToServer` channel params verbatim into failure trace zips
 * (ephemeral per-test loopback `127.0.0.1:0` tokens only). `diagnostics.json`, assertion diffs,
 * and `NetworkObserver` frame history remain fully redacted.
 */
export async function installWsDisconnectController(
  page: WsRoutePage,
  mkServerWsUrl: string,
  observer: NetworkObserver,
): Promise<WsDisconnectController> {
  const routePattern = buildWsRoutePattern(mkServerWsUrl);
  observer.markRoutedOrigin(mkServerWsUrl);

  let disposed = false;
  let nextConnectionIndex = 1;
  let activeConnection: TrackedConnection | null = null;
  let holdNextConnection = false;
  let holdNextConnectionSnapshots = false;
  let reconnectGate: ReconnectGate | null = null;

  // Credentials captured from connection #1 stay strictly inside this closure.
  let expectedSessionId: string | null = null;
  let expectedSessionToken: string | null = null;
  let expectedSessionIdFp: string | null = null;
  let expectedSessionTokenFp: string | null = null;

  let lastResumeSummary: ObservedResumeSummary | null = null;
  let resumeSeq = 0;

  const resumeWaiters: ResumeWaiter[] = [];
  const heldSnapshotWaiters: Array<Waiter<{ readonly heldCount: number }>> = [];

  const rejectAllWaiters = (reason: Error) => {
    for (const waiter of resumeWaiters.splice(0)) {
      clearTimeout(waiter.timer);
      waiter.reject(reason);
    }
    for (const waiter of heldSnapshotWaiters.splice(0)) {
      clearTimeout(waiter.timer);
      waiter.reject(reason);
    }
  };

  const resolveResumeWaiters = (summary: ObservedResumeSummary) => {
    for (let i = resumeWaiters.length - 1; i >= 0; i -= 1) {
      const waiter = resumeWaiters[i];
      if (!waiter || summary.seq <= waiter.afterSeq) continue;
      clearTimeout(waiter.timer);
      resumeWaiters.splice(i, 1);
      waiter.resolve(summary);
    }
  };

  const resolveHeldSnapshotWaiters = (heldCount: number) => {
    for (const waiter of heldSnapshotWaiters.splice(0)) {
      clearTimeout(waiter.timer);
      waiter.resolve({ heldCount });
    }
  };

  const releaseReconnectGate = (superseded: boolean) => {
    const gate = reconnectGate;
    reconnectGate = null;
    if (!gate) return;
    if (superseded) {
      gate.superseded = true;
    }
    gate.deferred.resolve();
  };

  await page.routeWebSocket(routePattern, async (route) => {
    if (disposed) {
      // Playwright 1.58.2 has no unrouteWebSocket() and unrouteAll() only clears HTTP routes;
      // pass through matching connections cleanly after dispose() without interfering with HTTP routes.
      route.connectToServer();
      return;
    }

    if (!isAllowedWsUrl(route.url(), mkServerWsUrl)) {
      await safeCloseRouteSide(route);
      return;
    }

    if (holdNextConnection && reconnectGate) {
      holdNextConnection = false;
      const gate = reconnectGate;
      let routeClosedWhileGated = false;
      route.onClose(() => {
        routeClosedWhileGated = true;
      });
      await gate.deferred.promise;
      if (routeClosedWhileGated) {
        return;
      }
      if (disposed || gate.superseded) {
        await safeCloseRouteSide(route);
        return;
      }
    }

    const holdSnapshots = holdNextConnectionSnapshots;
    holdNextConnectionSnapshots = false;

    const server = route.connectToServer();
    const conn: TrackedConnection = {
      index: nextConnectionIndex++,
      route,
      server,
      closedByController: false,
      holdingSnapshots: holdSnapshots,
      heldFrames: [],
    };
    activeConnection = conn;

    // Install all four handlers synchronously after connectToServer() so no frame or close is lost.
    route.onMessage((raw) => {
      if (disposed || conn.closedByController) return;
      observer.recordRoutedFrame("sent", raw);

      const msg = parseJsonObject(raw);
      if (msg && msg["type"] === "resume_local_game") {
        const rawId = typeof msg["sessionId"] === "string" ? msg["sessionId"] : null;
        const rawToken = typeof msg["sessionToken"] === "string" ? msg["sessionToken"] : null;
        const rawEpoch = typeof msg["lastEpoch"] === "number" ? msg["lastEpoch"] : null;
        const summary: ObservedResumeSummary = {
          seq: ++resumeSeq,
          lastEpoch: rawEpoch,
          sessionIdMatches: expectedSessionId !== null && rawId === expectedSessionId,
          sessionTokenMatches: expectedSessionToken !== null && rawToken === expectedSessionToken,
          sessionIdFingerprint: rawId !== null ? fingerprintSecret(rawId) : null,
          sessionTokenFingerprint: rawToken !== null ? fingerprintSecret(rawToken) : null,
        };
        lastResumeSummary = summary;
        resolveResumeWaiters(summary);
      }

      server.send(raw);
    });

    server.onMessage((raw) => {
      if (disposed || conn.closedByController) return;

      const msg = parseJsonObject(raw);
      if (conn.index === 1 && msg && msg["type"] === "local_session_created") {
        const rawId = typeof msg["sessionId"] === "string" ? msg["sessionId"] : null;
        const rawToken = typeof msg["sessionToken"] === "string" ? msg["sessionToken"] : null;
        if (rawId && rawToken) {
          expectedSessionId = rawId;
          expectedSessionToken = rawToken;
          expectedSessionIdFp = fingerprintSecret(rawId);
          expectedSessionTokenFp = fingerprintSecret(rawToken);
        }
      }

      if (conn.holdingSnapshots && (conn.heldFrames.length > 0 || msg?.["type"] === "state_update")) {
        conn.heldFrames.push(raw);
        resolveHeldSnapshotWaiters(conn.heldFrames.length);
        return;
      }

      observer.recordRoutedFrame("received", raw);
      route.send(raw);
    });

    route.onClose((code, reason) => {
      if (activeConnection === conn) {
        activeConnection = null;
      }
      if (disposed || conn.closedByController) return;
      conn.closedByController = true;
      closePeerInBackground(server, sanitizeCloseOptions(code, reason));
    });

    server.onClose((code, reason) => {
      if (activeConnection === conn) {
        activeConnection = null;
      }
      if (disposed || conn.closedByController) return;
      conn.closedByController = true;
      // Playwright 1.58.2's webSocketMockSource.js dispatches a synthetic CloseEvent on
      // closePage, so server-to-page close codes like 1008 are preserved verbatim.
      closePeerInBackground(route, buildRawCloseOptions(code, reason));
    });
  });

  const controller: WsDisconnectController = {
    async disconnectBothSides(options: DisconnectBothSidesOptions = {}): Promise<void> {
      const conn = activeConnection;
      if (!conn) {
        throw new Error("Cannot disconnect WebSocket: no active routed connection");
      }

      const holdNextConnect = options.holdNextConnect ?? true;
      const holdNextServerSnapshots = options.holdNextServerSnapshots ?? true;
      releaseReconnectGate(true);
      lastResumeSummary = null;
      holdNextConnection = holdNextConnect;
      holdNextConnectionSnapshots = holdNextServerSnapshots;
      if (holdNextConnect) {
        reconnectGate = {
          deferred: createDeferred<void>(),
          superseded: false,
        };
      }

      conn.closedByController = true;
      activeConnection = null;
      await Promise.all([
        // Playwright 1.58.2 types omit `wasClean` and always pass clean=true on closePage,
        // and RFC 6455 forbids passing code 1006.
        safeCloseRouteSide(conn.route),
        safeCloseRouteSide(conn.server),
      ]);
    },

    allowReconnect(): void {
      releaseReconnectGate(false);
    },

    getResumeCursor(): number {
      return resumeSeq;
    },

    waitForResumeRequest(timeoutMs = 20_000, afterSeq = 0): Promise<ObservedResumeSummary> {
      if (lastResumeSummary && lastResumeSummary.seq > afterSeq) {
        return Promise.resolve(lastResumeSummary);
      }
      if (disposed) {
        return Promise.reject(new Error("wsDisconnectController disposed before resume_local_game arrived"));
      }
      return new Promise<ObservedResumeSummary>((resolveWait, rejectWait) => {
        const timer = setTimeout(() => {
          const idx = resumeWaiters.indexOf(waiter);
          if (idx >= 0) resumeWaiters.splice(idx, 1);
          rejectWait(new Error(`Timed out after ${timeoutMs}ms waiting for resume_local_game`));
        }, timeoutMs);
        const waiter: ResumeWaiter = {
          afterSeq,
          resolve: resolveWait,
          reject: rejectWait,
          timer,
        };
        resumeWaiters.push(waiter);
      });
    },

    waitForHeldStateUpdate(timeoutMs = 20_000): Promise<{ readonly heldCount: number }> {
      if (activeConnection && activeConnection.heldFrames.length > 0) {
        return Promise.resolve({ heldCount: activeConnection.heldFrames.length });
      }
      if (disposed) {
        return Promise.reject(new Error("wsDisconnectController disposed before held state_update arrived"));
      }
      return new Promise<{ readonly heldCount: number }>((resolveWait, rejectWait) => {
        const timer = setTimeout(() => {
          const idx = heldSnapshotWaiters.indexOf(waiter);
          if (idx >= 0) heldSnapshotWaiters.splice(idx, 1);
          rejectWait(new Error(`Timed out after ${timeoutMs}ms waiting for held state_update`));
        }, timeoutMs);
        const waiter: Waiter<{ readonly heldCount: number }> = {
          resolve: resolveWait,
          reject: rejectWait,
          timer,
        };
        heldSnapshotWaiters.push(waiter);
      });
    },

    releaseHeldServerFrames(): number {
      const conn = activeConnection;
      if (!conn) return 0;
      conn.holdingSnapshots = false;
      const frames = conn.heldFrames.splice(0);
      for (const frame of frames) {
        observer.recordRoutedFrame("received", frame);
        conn.route.send(frame);
      }
      return frames.length;
    },

    verifyResumeRequest(expectedEpoch: number): ResumeVerificationResult {
      const hasCapturedSession = expectedSessionId !== null && expectedSessionToken !== null;
      const resume = lastResumeSummary;
      const hasResumeRequest = resume !== null;
      const sessionIdMatches = resume?.sessionIdMatches ?? false;
      const sessionTokenMatches = resume?.sessionTokenMatches ?? false;
      const lastEpochMatches = resume !== null && resume.lastEpoch === expectedEpoch;
      return {
        ok: hasCapturedSession && hasResumeRequest && sessionIdMatches && sessionTokenMatches && lastEpochMatches,
        hasCapturedSession,
        hasResumeRequest,
        sessionIdMatches,
        sessionTokenMatches,
        lastEpochMatches,
        expectedEpoch,
        actualLastEpoch: resume?.lastEpoch ?? null,
        expectedSessionIdFingerprint: expectedSessionIdFp,
        actualSessionIdFingerprint: resume?.sessionIdFingerprint ?? null,
        expectedSessionTokenFingerprint: expectedSessionTokenFp,
        actualSessionTokenFingerprint: resume?.sessionTokenFingerprint ?? null,
      };
    },

    async dispose(): Promise<void> {
      if (disposed) return;
      disposed = true;
      holdNextConnection = false;
      holdNextConnectionSnapshots = false;

      // Clear credentials and reject waiters before awaiting any close calls.
      expectedSessionId = null;
      expectedSessionToken = null;
      expectedSessionIdFp = null;
      expectedSessionTokenFp = null;
      lastResumeSummary = null;

      releaseReconnectGate(true);
      rejectAllWaiters(new Error("wsDisconnectController disposed"));

      const conn = activeConnection;
      activeConnection = null;
      try {
        if (conn) {
          conn.closedByController = true;
          conn.holdingSnapshots = false;
          conn.heldFrames.length = 0;
          await Promise.all([
            safeCloseRouteSide(conn.route),
            safeCloseRouteSide(conn.server),
          ]);
        }
      } finally {
        observer.unmarkRoutedOrigin(mkServerWsUrl);
      }
    },
  };

  return controller;
}
