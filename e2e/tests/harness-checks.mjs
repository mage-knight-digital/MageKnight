import assert from "node:assert/strict";
import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { verifyAssetCache } from "../src/assets.ts";
import { resolveMkServerBinPath, startMkServer } from "../src/mkServer.ts";
import {
  finalizeTwoPlayerSession,
  isAutoTraceActive,
  isVideoActiveForRun,
  isVideoRetainedOnlyOnFailure,
} from "../src/twoPlayerLifecycle.ts";
import {
  isAllowedHttpOrigin,
  isAllowedWsUrl,
  NetworkObserver,
  redactSensitiveText,
  redactUrl,
} from "../src/networkObserver.ts";
import { startStaticServer } from "../src/staticServer.ts";
import { installWsDisconnectController, sanitizeCloseOptions } from "../src/wsDisconnectController.ts";

function rawGetStatus(port, path) {
  return new Promise((resolveStatus, rejectStatus) => {
    const req = http.get({ host: "127.0.0.1", port, path }, (res) => {
      res.resume();
      res.on("end", () => resolveStatus(res.statusCode ?? 0));
    });
    req.on("error", rejectStatus);
  });
}

const repoRoot = resolve(import.meta.dirname, "../..");

function isPidAlive(pid) {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
}

async function main() {
  const tempRoot = mkdtempSync(join(tmpdir(), "mk-e2e-harness-"));
  try {
    const distDir = join(tempRoot, "dist");
    const assetsDir = join(tempRoot, "assets");
    mkdirSync(distDir, { recursive: true });
    mkdirSync(assetsDir, { recursive: true });
    writeFileSync(join(distDir, "index.html"), "<!doctype html><title>ok</title>");
    writeFileSync(join(assetsDir, "present.txt"), "hello");

    // 1. Static server route strictness + occupied port throws immediately.
    const staticServer = await startStaticServer({ distDir, assetsDir, port: 0 });
    try {
      const rootRes = await fetch(`${staticServer.origin}/`);
      assert.equal(rootRes.status, 200);
      assert.match(await rootRes.text(), /<title>ok<\/title>/);

      const gameRes = await fetch(`${staticServer.origin}/game/ABC123`);
      assert.equal(gameRes.status, 200);
      assert.match(await gameRes.text(), /<title>ok<\/title>/);

      const presentRes = await fetch(`${staticServer.origin}/assets/present.txt`);
      assert.equal(presentRes.status, 200);
      assert.equal(await presentRes.text(), "hello");
      assert.equal(
        presentRes.headers.get("cache-control"),
        "public, max-age=31536000, immutable",
      );

      const missingAsset = await fetch(`${staticServer.origin}/assets/missing.png`);
      assert.equal(missingAsset.status, 404);
      assert.doesNotMatch(await missingAsset.text(), /<title>ok<\/title>/);

      const encodedTraversal = await rawGetStatus(staticServer.port, "/assets/%2e%2e/index.html");
      assert.equal(encodedTraversal, 403);
      const rawTraversal = await rawGetStatus(staticServer.port, "/assets/../index.html");
      assert.equal(rawTraversal, 403);
      const encodedSlashTraversal = await rawGetStatus(staticServer.port, "/assets/%2e%2e%2findex.html");
      assert.equal(encodedSlashTraversal, 403);
      const leftMixedTraversal = await rawGetStatus(staticServer.port, "/assets/.%2e/index.html");
      assert.equal(leftMixedTraversal, 403);
      const rightMixedTraversal = await rawGetStatus(staticServer.port, "/assets/%2e./index.html");
      assert.equal(rightMixedTraversal, 403);

      const unknownRoute = await fetch(`${staticServer.origin}/does-not-exist`);
      assert.equal(unknownRoute.status, 404);

      await assert.rejects(
        () => startStaticServer({ distDir, assetsDir, port: staticServer.port }),
        /EADDRINUSE/,
      );
    } finally {
      await staticServer.close();
    }

    // 2. Concurrent mk-server instances + early exit failure + clean stop.
    const binPath = resolveMkServerBinPath(repoRoot);
    const serverA = await startMkServer({ binPath, port: 0 });
    const serverB = await startMkServer({ binPath, port: 0 });
    const pidA = serverA.pid;
    const pidB = serverB.pid;
    try {
      assert.notEqual(serverA.port, serverB.port);
      const healthA = await fetch(`${serverA.httpUrl}/health`);
      const healthB = await fetch(`${serverB.httpUrl}/health`);
      assert.equal((await healthA.text()).trim(), "mk-server ok");
      assert.equal((await healthB.text()).trim(), "mk-server ok");

      await assert.rejects(
        () => startMkServer({ binPath, port: serverA.port, readyTimeoutMs: 5_000 }),
        /exited before listening/,
      );
    } finally {
      await serverA.stop();
      if (isPidAlive(pidB)) process.kill(pidB, "SIGSTOP");
      await serverB.stop();
    }
    assert.equal(isPidAlive(pidA), false, `serverA PID ${pidA} should be gone after stop()`);
    assert.equal(isPidAlive(pidB), false, `serverB PID ${pidB} should be gone after SIGSTOP + stop()`);

    // 3. Origin/WS endpoint enforcement checks.
    assert.equal(
      isAllowedHttpOrigin("http://127.0.0.1:4123/assets/a.jpg", "http://127.0.0.1:4123", "http://127.0.0.1:5123"),
      true,
    );
    assert.equal(
      isAllowedHttpOrigin("https://assets.mageknightdigital.app/a.jpg", "http://127.0.0.1:4123", "http://127.0.0.1:5123"),
      false,
    );
    assert.equal(
      isAllowedWsUrl("ws://127.0.0.1:5123/ws?protocolVersion=1", "ws://127.0.0.1:5123/ws"),
      true,
    );
    assert.equal(
      isAllowedWsUrl("ws://localhost:3030/ws", "ws://127.0.0.1:5123/ws"),
      false,
    );
    assert.equal(
      isAllowedWsUrl("ws://invalid.invalid/ws", "ws://127.0.0.1:5123/ws"),
      false,
    );

    // 4. Corrupt manifest fails verification loudly.
    const badManifest = join(tempRoot, "bad-manifest.json");
    writeFileSync(badManifest, JSON.stringify({ version: 1, sourceBaseUrl: "https://example.invalid", manifestSha256: "bad", files: [] }));
    assert.throws(() => verifyAssetCache(badManifest, assetsDir), /mismatch/);

    // 5. NetworkObserver cursor ignores stale frames and handles malformed /assets URLs without throwing.
    let requestHandler = null;
    let wsHandler = null;
    let frameSentHandler = null;
    const obs = new NetworkObserver({
      staticOrigin: "http://127.0.0.1:4123",
      mkServerOrigin: "http://127.0.0.1:5123",
      mkServerWsUrl: "ws://127.0.0.1:5123/ws",
      allowedAssets: new Set(["atlas.json"]),
    });
    await obs.attach(
      {
        on: (event, fn) => {
          if (event === "request") requestHandler = fn;
        },
      },
      {
        addInitScript: async () => {},
        on: (event, fn) => {
          if (event === "websocket") wsHandler = fn;
        },
      },
    );
    wsHandler({
      url: () => "ws://127.0.0.1:5123/ws",
      on: (event, fn) => {
        if (event === "framesent") frameSentHandler = fn;
      },
    });
    frameSentHandler({ payload: JSON.stringify({ type: "action", action: { PlayCardBasic: { hand_index: 0 } } }) });
    const cursor = obs.getFrameCursor();
    const waitPromise = obs.waitForOutboundMessage((msg) => msg.type === "action", 2_000, cursor);
    frameSentHandler({ payload: JSON.stringify({ type: "action", action: { PlayCardBasic: { hand_index: 3 } } }) });
    const nextMsg = await waitPromise;
    assert.equal(nextMsg.action.PlayCardBasic.hand_index, 3);
    requestHandler({ url: () => "http://127.0.0.1:4123/assets/%ZZ.png" });
    assert.ok(obs.getErrors().some((e) => e.includes("malformed asset request URL")));
    obs.dispose();

    // 6. Token redaction in URLs, error messages, warnings, and JSON/raw WS frame payloads.
    const rawSecret = "tok_SUPER_SECRET_987654";
    assert.equal(
      redactUrl(`ws://127.0.0.1:5123/ws?gameId=ABC123&sessionToken=${rawSecret}&protocolVersion=1`),
      "ws://127.0.0.1:5123/ws?gameId=ABC123&sessionToken=<redacted>&protocolVersion=1",
    );
    assert.equal(
      redactUrl(`ws://127.0.0.1:5123/ws?SESSIONTOKEN=${rawSecret}`),
      "ws://127.0.0.1:5123/ws?SESSIONTOKEN=<redacted>",
    );
    assert.equal(
      redactUrl(`http://127.0.0.1:4123/?next=ws%3A%2F%2F127.0.0.1%3A5123%2Fws%3FsessionToken%3D${rawSecret}%26v%3D1`),
      "http://127.0.0.1:4123/?next=ws%3A%2F%2F127.0.0.1%3A5123%2Fws%3FsessionToken%3D<redacted>%26v%3D1",
    );
    assert.equal(
      redactSensitiveText(`payload {"sessionToken":"${rawSecret}","sessionId":"sid_123"}`),
      'payload {"sessionToken":"<redacted>","sessionId":"<redacted>"}',
    );
    assert.equal(
      redactSensitiveText(`nested "{\\"sessionToken\\":\\"${rawSecret}\\",\\"session_id\\":\\"sid_123\\"}"`),
      'nested "{\\"sessionToken\\":\\"<redacted>\\",\\"session_id\\":\\"<redacted>\\"}"',
    );
    assert.equal(
      redactSensitiveText(`ctx:{sessionToken=${rawSecret},session-token=${rawSecret}}`),
      "ctx:{sessionToken=<redacted>,session-token=<redacted>}",
    );
    assert.equal(
      redactSensitiveText(`\`sessionToken=${rawSecret}\` url%253FsessionToken%253D${rawSecret}%2526ok%253D1`),
      "`sessionToken=<redacted>` url%253FsessionToken%253D<redacted>%2526ok%253D1",
    );
    assert.equal(
      redactSensitiveText(`{"sessionToken":"part1\\"part2_${rawSecret}"}`),
      '{"sessionToken":"<redacted>"}',
    );
    assert.equal(
      redactSensitiveText(`x:sessionToken=${rawSecret}`),
      "x:sessionToken=<redacted>",
    );

    const redactHandlers = {
      requestfailed: null,
      response: null,
      console: null,
      websocket: null,
      framesent: null,
      framereceived: null,
    };
    const redactObs = new NetworkObserver({
      staticOrigin: "http://127.0.0.1:4123",
      mkServerOrigin: "http://127.0.0.1:5123",
      mkServerWsUrl: "ws://127.0.0.1:5123/ws",
      allowedAssets: new Set(["atlas.json"]),
    });
    await redactObs.attach(
      {
        on: (event, fn) => {
          if (event === "requestfailed") redactHandlers.requestfailed = fn;
          if (event === "response") redactHandlers.response = fn;
        },
      },
      {
        addInitScript: async () => {},
        on: (event, fn) => {
          if (event === "console") redactHandlers.console = fn;
          if (event === "websocket") redactHandlers.websocket = fn;
        },
      },
    );
    redactHandlers.requestfailed({
      url: () => `http://127.0.0.1:5123/games?gameId=ABC123&sessionToken=${rawSecret}`,
      failure: () => ({ errorText: `ERR_FAILED?sessionToken=${rawSecret}` }),
    });
    redactHandlers.response({
      status: () => 403,
      url: () => `http://127.0.0.1:5123/games?SESSIONTOKEN=${rawSecret}`,
    });
    redactHandlers.console({
      type: () => "error",
      text: () => `WebSocket connection to 'ws://127.0.0.1:5123/ws?gameId=ABC123&sessionToken=${rawSecret}' failed`,
    });
    redactHandlers.console({
      type: () => "warning",
      text: () => `Retry URL ws://127.0.0.1:5123/ws?sessionToken=${rawSecret}`,
    });
    redactHandlers.websocket({
      url: () => `ws://evil.invalid/ws?gameId=ABC123&sessionToken=${rawSecret}`,
      on: (event, fn) => {
        if (event === "framesent") redactHandlers.framesent = fn;
        if (event === "framereceived") redactHandlers.framereceived = fn;
      },
    });
    redactHandlers.framesent({
      payload: JSON.stringify({
        type: "resume",
        sessionToken: rawSecret,
        session_token: rawSecret,
        "session-token": rawSecret,
        nestedUrl: `ws://127.0.0.1:5123/ws?sessionToken=${rawSecret}`,
        nestedJson: JSON.stringify({ sessionToken: rawSecret }),
      }),
    });
    redactHandlers.framereceived({
      payload: `not-json ws://127.0.0.1:5123/ws?sessionToken=${rawSecret}`,
    });

    const combinedDiagnostics = JSON.stringify({
      errors: redactObs.getErrors(),
      warnings: redactObs.getWarnings(),
      frames: redactObs.getFrames(),
    });
    assert.equal(combinedDiagnostics.includes(rawSecret), false, "Raw sessionToken must be redacted");
    assert.equal(combinedDiagnostics.includes("sid_123"), false, "Raw sessionId must be redacted");
    assert.ok(redactObs.getErrors().every((entry) => entry.includes("<redacted>")));
    assert.ok(redactObs.getWarnings().every((entry) => entry.includes("<redacted>")));
    redactObs.dispose();

    // 7. Two-context teardown closes contextB then contextA before server stop and preserves primaryError.
    const events = [];
    const runWithMockServers = async (failBody, failCloseB) => {
      const ctxA = { close: async () => { events.push("contextA.close"); } };
      const ctxB = {
        close: async () => {
          events.push("contextB.close");
          if (failCloseB) throw new Error("close B failed");
        },
      };
      const obsA = { dispose: () => events.push("observerA.dispose") };
      const obsB = { dispose: () => events.push("observerB.dispose") };
      const mockMkServer = { stop: async () => { events.push("mkServer.stop"); } };
      const mockStatic = { close: async () => { events.push("staticServer.close"); } };
      let primaryError = null;
      try {
        try {
          if (failBody) throw new Error("test body failed");
        } catch (err) {
          primaryError = err;
          throw err;
        } finally {
          await finalizeTwoPlayerSession(
            {
              contextA: ctxA,
              contextB: ctxB,
              observerA: obsA,
              observerB: obsB,
            },
            primaryError,
          );
        }
      } finally {
        await mockMkServer.stop();
        await mockStatic.close();
      }
    };
    await assert.rejects(
      () => runWithMockServers(true, true),
      (err) => {
        assert.ok(err instanceof AggregateError);
        assert.match(err.message, /test body failed/);
        assert.equal(err.errors[0].message, "test body failed");
        assert.equal(err.errors[1].message, "close B failed");
        return true;
      },
    );
    assert.deepEqual(events, [
      "contextB.close",
      "contextA.close",
      "observerB.dispose",
      "observerA.dispose",
      "mkServer.stop",
      "staticServer.close",
    ]);

    events.length = 0;
    await assert.rejects(() => runWithMockServers(false, true), /^Error: close B failed$/);
    assert.deepEqual(events, [
      "contextB.close",
      "contextA.close",
      "observerB.dispose",
      "observerA.dispose",
      "mkServer.stop",
      "staticServer.close",
    ]);

    // Trace/video mode normalization matches Playwright retry semantics.
    assert.equal(isAutoTraceActive({ mode: "off" }, 0), false);
    assert.equal(isAutoTraceActive("off", 0), false);
    assert.equal(isAutoTraceActive("retain-on-failure", 0), true);
    assert.equal(isAutoTraceActive("retry-with-trace", 0), false);
    assert.equal(isAutoTraceActive("retry-with-trace", 1), true);
    assert.equal(isAutoTraceActive({ mode: "on-first-retry" }, 0), false);
    assert.equal(isAutoTraceActive({ mode: "on-first-retry" }, 1), true);
    assert.equal(isAutoTraceActive("on-all-retries", 0), false);
    assert.equal(isAutoTraceActive("on-all-retries", 2), true);
    assert.equal(isAutoTraceActive("retain-on-first-failure", 0), true);
    assert.equal(isAutoTraceActive("retain-on-first-failure", 1), false);
    assert.equal(isVideoActiveForRun({ mode: "off" }, 0), false);
    assert.equal(isVideoActiveForRun("retain-on-failure", 0), true);
    assert.equal(isVideoActiveForRun("on-first-retry", 0), false);
    assert.equal(isVideoActiveForRun("on-first-retry", 1), true);
    assert.equal(isVideoRetainedOnlyOnFailure("retain-on-failure"), true);
    assert.equal(isVideoRetainedOnlyOnFailure("on"), false);

    // 8. Non-executable spawn fails cleanly without uncaught error event.
    const nonExec = join(tempRoot, "not-exec");
    writeFileSync(nonExec, "#!/bin/sh\necho hi\n");
    await assert.rejects(() => startMkServer({ binPath: nonExec, port: 0 }), /spawn error/);

    // 9. wsDisconnectController: reconnectGate, FIFO frame release, secret redaction, and clean dispose().
    const wsObs = new NetworkObserver({
      staticOrigin: "http://127.0.0.1:4123",
      mkServerOrigin: "http://127.0.0.1:5123",
      mkServerWsUrl: "ws://127.0.0.1:5123/ws",
      allowedAssets: new Set(),
    });
    let registeredPattern = null;
    let routeHandler = null;
    let unrouteAllCalled = 0;
    const makeFakeRoute = (url) => {
      let pageMsg = null;
      let serverMsg = null;
      let pageClose = null;
      let serverClose = null;
      const sentToPage = [];
      const sentToServer = [];
      let connectCount = 0;
      let closedPageCount = 0;
      let closedServerCount = 0;
      const closePageCalls = [];
      const closeServerCalls = [];
      const serverSide = {
        url: () => url,
        send: (msg) => sentToServer.push(msg),
        onMessage: (fn) => { serverMsg = fn; },
        onClose: (fn) => { serverClose = fn; },
        close: async (opts) => {
          closedServerCount += 1;
          closeServerCalls.push(opts);
        },
      };
      const pageSide = {
        url: () => url,
        send: (msg) => sentToPage.push(msg),
        onMessage: (fn) => { pageMsg = fn; },
        onClose: (fn) => { pageClose = fn; },
        connectToServer: () => {
          connectCount += 1;
          return serverSide;
        },
        close: async (opts) => {
          closedPageCount += 1;
          closePageCalls.push(opts);
        },
      };
      return {
        pageSide,
        sentToPage,
        sentToServer,
        closePageCalls,
        closeServerCalls,
        getConnectCount: () => connectCount,
        getClosedCounts: () => ({ page: closedPageCount, server: closedServerCount }),
        emitFromPage: (msg) => pageMsg?.(msg),
        emitFromServer: (msg) => serverMsg?.(msg),
        emitPageClose: (code, reason) => pageClose?.(code, reason),
        emitServerClose: (code, reason) => serverClose?.(code, reason),
      };
    };
    const fakePage = {
      routeWebSocket: async (pattern, handler) => {
        registeredPattern = pattern;
        routeHandler = handler;
      },
      unrouteAll: async () => {
        unrouteAllCalled += 1;
      },
    };
    const controller = await installWsDisconnectController(
      fakePage,
      "ws://127.0.0.1:5123/ws",
      wsObs,
    );
    assert.ok(registeredPattern instanceof RegExp);
    assert.equal(registeredPattern.test("ws://127.0.0.1:5123/ws?protocolVersion=1"), true);
    assert.equal(registeredPattern.test("ws://127.0.0.1:9999/ws"), false);

    // sanitizeCloseOptions permits only browser-valid close codes (1000 or 3000-4999).
    assert.deepEqual(sanitizeCloseOptions(1000, "ok"), { code: 1000, reason: "ok" });
    assert.deepEqual(sanitizeCloseOptions(3000), { code: 3000 });
    assert.deepEqual(sanitizeCloseOptions(4999, "app"), { code: 4999, reason: "app" });
    assert.equal(sanitizeCloseOptions(1001), undefined);
    assert.equal(sanitizeCloseOptions(1005), undefined);
    assert.equal(sanitizeCloseOptions(1006), undefined);
    assert.deepEqual(sanitizeCloseOptions(1008, "policy"), { reason: "policy" });
    assert.equal(sanitizeCloseOptions(1015), undefined);
    assert.equal(sanitizeCloseOptions(2999), undefined);
    assert.equal(sanitizeCloseOptions(5000), undefined);
    assert.equal(sanitizeCloseOptions(3000.5), undefined);
    assert.equal(sanitizeCloseOptions(Number.NaN), undefined);

    const secretSessionId = "super-secret-session-id-12345";
    const secretSessionToken = "super-secret-session-token-98765";

    const conn1 = makeFakeRoute("ws://127.0.0.1:5123/ws?protocolVersion=1");
    await routeHandler(conn1.pageSide);
    assert.equal(conn1.getConnectCount(), 1);
    conn1.emitFromServer(
      JSON.stringify({
        type: "local_session_created",
        sessionId: secretSessionId,
        sessionToken: secretSessionToken,
      }),
    );

    // Ensure observer redacted raw credentials from routed frame history.
    const serializedObsFrames = JSON.stringify(wsObs.getFrames());
    assert.equal(serializedObsFrames.includes(secretSessionId), false);
    assert.equal(serializedObsFrames.includes(secretSessionToken), false);
    assert.equal(serializedObsFrames.includes("<redacted>"), true);

    await controller.disconnectBothSides({ holdNextConnect: true, holdNextServerSnapshots: true });
    assert.deepEqual(conn1.getClosedCounts(), { page: 1, server: 1 });

    // Start connection #2 while reconnectGate is held: connectToServer() must not run yet.
    const conn2 = makeFakeRoute("ws://127.0.0.1:5123/ws?protocolVersion=1");
    const conn2Promise = routeHandler(conn2.pageSide);
    await Promise.resolve();
    assert.equal(conn2.getConnectCount(), 0);
    assert.deepEqual(wsObs.getErrors(), []);

    controller.allowReconnect();
    await conn2Promise;
    assert.equal(conn2.getConnectCount(), 1);

    // Non-snapshot hello forwards immediately; state_update + trailing frames buffer in FIFO order.
    const helloFrame = JSON.stringify({ type: "hello", protocolVersion: 1 });
    conn2.emitFromServer(helloFrame);
    assert.deepEqual(conn2.sentToPage, [helloFrame]);

    conn2.emitFromPage(
      JSON.stringify({
        type: "resume_local_game",
        sessionId: secretSessionId,
        sessionToken: secretSessionToken,
        lastEpoch: 2,
      }),
    );
    await controller.waitForResumeRequest(1_000);
    const okCheck = controller.verifyResumeRequest(2);
    assert.equal(okCheck.ok, true);
    assert.equal(okCheck.sessionIdMatches, true);
    assert.equal(okCheck.sessionTokenMatches, true);
    assert.equal(okCheck.lastEpochMatches, true);
    const serializedOkCheck = JSON.stringify(okCheck);
    assert.equal(serializedOkCheck.includes(secretSessionId), false);
    assert.equal(serializedOkCheck.includes(secretSessionToken), false);
    assert.match(okCheck.expectedSessionIdFingerprint ?? "", /^[0-9a-f]{8}$/);
    assert.match(okCheck.expectedSessionTokenFingerprint ?? "", /^[0-9a-f]{8}$/);

    const mismatchCheck = controller.verifyResumeRequest(99);
    assert.equal(mismatchCheck.ok, false);
    assert.equal(mismatchCheck.lastEpochMatches, false);

    const snapFrame = JSON.stringify({ type: "state_update", epoch: 2, events: [], state: {} });
    const pongFrame = JSON.stringify({ type: "pong" });
    conn2.emitFromServer(snapFrame);
    conn2.emitFromServer(pongFrame);
    const held = await controller.waitForHeldStateUpdate(1_000);
    assert.equal(held.heldCount, 2);
    assert.deepEqual(conn2.sentToPage, [helloFrame]);

    const releasedCount = controller.releaseHeldServerFrames();
    assert.equal(releasedCount, 2);
    assert.deepEqual(conn2.sentToPage, [helloFrame, snapFrame, pongFrame]);
    assert.deepEqual(wsObs.getErrors(), []);

    // Disconnecting a second time resets cached resume summary and honors resume cursor.
    const firstResumeCursor = controller.getResumeCursor();
    assert.equal(firstResumeCursor, 1);
    const staleWait = controller.waitForResumeRequest(1_000, firstResumeCursor);

    await controller.disconnectBothSides({ holdNextConnect: false, holdNextServerSnapshots: false });
    assert.equal(controller.verifyResumeRequest(2).hasResumeRequest, false);

    const conn2b = makeFakeRoute("ws://127.0.0.1:5123/ws?protocolVersion=1");
    await routeHandler(conn2b.pageSide);
    assert.equal(conn2b.getConnectCount(), 1);
    conn2b.emitFromPage(
      JSON.stringify({
        type: "resume_local_game",
        sessionId: secretSessionId,
        sessionToken: secretSessionToken,
        lastEpoch: 3,
      }),
    );
    const secondResume = await staleWait;
    assert.equal(secondResume.seq, 2);
    assert.equal(secondResume.lastEpoch, 3);
    assert.equal(controller.verifyResumeRequest(3).ok, true);

    // Gated route closed by browser before reconnect is released must never connect or overwrite activeConnection.
    await controller.disconnectBothSides({ holdNextConnect: true, holdNextServerSnapshots: true });
    const connGatedClosed = makeFakeRoute("ws://127.0.0.1:5123/ws?protocolVersion=1");
    const gatedClosedPromise = routeHandler(connGatedClosed.pageSide);
    await Promise.resolve();
    connGatedClosed.emitPageClose(1000, "navigated");
    controller.allowReconnect();
    await gatedClosedPromise;
    assert.equal(connGatedClosed.getConnectCount(), 0);

    // Server-to-page close preserves non-browser close codes (e.g. 1008 policy violation)
    // via synthetic CloseEvent, while page-to-server close sanitizes them.
    const serverCloseConn = makeFakeRoute("ws://127.0.0.1:5123/ws?protocolVersion=1");
    await routeHandler(serverCloseConn.pageSide);
    serverCloseConn.emitServerClose(1008, "policy violation");
    await Promise.resolve();
    assert.deepEqual(serverCloseConn.closePageCalls, [{ code: 1008, reason: "policy violation" }]);

    const pageCloseConn = makeFakeRoute("ws://127.0.0.1:5123/ws?protocolVersion=1");
    await routeHandler(pageCloseConn.pageSide);
    pageCloseConn.emitPageClose(1008, "policy violation");
    await Promise.resolve();
    assert.deepEqual(pageCloseConn.closeServerCalls, [{ reason: "policy violation" }]);

    // Disposing while a gated reconnect is pending clears state, never calls unrouteAll(),
    // never connects the pending route, and passes through subsequent connections cleanly.
    const conn3 = makeFakeRoute("ws://127.0.0.1:5123/ws?protocolVersion=1");
    await routeHandler(conn3.pageSide);
    await controller.disconnectBothSides({ holdNextConnect: true, holdNextServerSnapshots: true });
    const conn4 = makeFakeRoute("ws://127.0.0.1:5123/ws?protocolVersion=1");
    const conn4Promise = routeHandler(conn4.pageSide);
    await Promise.resolve();
    assert.equal(conn4.getConnectCount(), 0);
    await controller.dispose();
    await conn4Promise;
    assert.equal(conn4.getConnectCount(), 0);
    assert.equal(unrouteAllCalled, 0);
    // dispose() is idempotent.
    await controller.dispose();
    assert.equal(unrouteAllCalled, 0);

    // Post-dispose matching WS route passes through via connectToServer().
    const connPostDispose = makeFakeRoute("ws://127.0.0.1:5123/ws?protocolVersion=1");
    await routeHandler(connPostDispose.pageSide);
    assert.equal(connPostDispose.getConnectCount(), 1);
    wsObs.dispose();

    // Post-dispose observer unmarks routed endpoint so same-page WS connections still record frames.
    const postDisposeObs = new NetworkObserver({
      staticOrigin: "http://127.0.0.1:4123",
      mkServerOrigin: "http://127.0.0.1:5123",
      mkServerWsUrl: "ws://127.0.0.1:5123/ws",
      allowedAssets: new Set(),
    });
    let pdWsHandler = null;
    await postDisposeObs.attach(
      { on: () => {} },
      { addInitScript: async () => {}, on: (event, fn) => { if (event === "websocket") pdWsHandler = fn; } },
    );
    const pdCtrl = await installWsDisconnectController(
      { routeWebSocket: async () => {} },
      "ws://127.0.0.1:5123/ws",
      postDisposeObs,
    );
    // Different pathname on same host/port is not suppressed while /ws is routed.
    let otherPathSent = null;
    pdWsHandler({
      url: () => "ws://127.0.0.1:5123/other",
      on: (event, fn) => { if (event === "framesent") otherPathSent = fn; },
    });
    otherPathSent({ payload: JSON.stringify({ type: "ping" }) });
    assert.equal(postDisposeObs.getFrames().length, 1);

    await pdCtrl.dispose();
    let resumedAfterDisposeSent = null;
    pdWsHandler({
      url: () => "ws://127.0.0.1:5123/ws",
      on: (event, fn) => { if (event === "framesent") resumedAfterDisposeSent = fn; },
    });
    resumedAfterDisposeSent({ payload: JSON.stringify({ type: "pong" }) });
    assert.equal(postDisposeObs.getFrames().length, 2);
    postDisposeObs.dispose();

    // dispose() still clears credentials and unmarks endpoint even when close() throws unexpectedly.
    const throwingObs = new NetworkObserver({
      staticOrigin: "http://127.0.0.1:4123",
      mkServerOrigin: "http://127.0.0.1:5123",
      mkServerWsUrl: "ws://127.0.0.1:5123/ws",
      allowedAssets: new Set(),
    });
    let throwRouteHandler = null;
    const throwCtrl = await installWsDisconnectController(
      { routeWebSocket: async (_pattern, handler) => { throwRouteHandler = handler; } },
      "ws://127.0.0.1:5123/ws",
      throwingObs,
    );
    const throwRoute = makeFakeRoute("ws://127.0.0.1:5123/ws?protocolVersion=1");
    throwRoute.pageSide.close = async () => { throw new Error("unexpected close failure"); };
    await throwRouteHandler(throwRoute.pageSide);
    throwRoute.emitFromServer(
      JSON.stringify({
        type: "local_session_created",
        sessionId: secretSessionId,
        sessionToken: secretSessionToken,
      }),
    );
    await assert.rejects(() => throwCtrl.dispose(), /unexpected close failure/);
    assert.equal(throwCtrl.verifyResumeRequest(0).hasCapturedSession, false);
    assert.equal(
      throwingObs.getErrors().length,
      0,
    );
    throwingObs.recordRoutedFrame("sent", JSON.stringify({ type: "ping" }));
    assert.ok(throwingObs.getErrors().some((e) => e.includes("before markRoutedOrigin")));
    throwingObs.dispose();

    // Disallowed routed endpoint (wrong origin or wrong pathname) is flagged immediately.
    const badOriginObs = new NetworkObserver({
      staticOrigin: "http://127.0.0.1:4123",
      mkServerOrigin: "http://127.0.0.1:5123",
      mkServerWsUrl: "ws://127.0.0.1:5123/ws",
      allowedAssets: new Set(),
    });
    badOriginObs.markRoutedOrigin("ws://127.0.0.1:9999/ws");
    assert.ok(badOriginObs.getErrors().some((e) => e.includes("disallowed routed WebSocket endpoint")));
    badOriginObs.dispose();

    console.log("✓ harness negative checks passed");
  } finally {
    rmSync(tempRoot, { recursive: true, force: true });
  }
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
