import { spawn, type ChildProcess } from "node:child_process";
import { existsSync } from "node:fs";
import { resolve } from "node:path";

export interface MkServerOptions {
  readonly binPath: string;
  readonly host?: string;
  readonly port?: number;
  readonly readyTimeoutMs?: number;
}

export interface MkServerHandle {
  readonly wsUrl: string;
  readonly httpUrl: string;
  readonly origin: string;
  readonly port: number;
  readonly pid: number;
  readonly logs: {
    readonly stdout: () => string;
    readonly stderr: () => string;
  };
  stop(): Promise<void>;
}

const MAX_LOG_CHARS = 32_768;
const STOP_GRACE_MS = 3_000;
const HEALTH_POLL_INTERVAL_MS = 50;
const LISTEN_RE = /mk-server listening on (?:\[[^\]]+\]|[^\s:]+):(\d+)/;

function formatUrlHost(host: string): string {
  const trimmed = host.trim();
  if (trimmed === "0.0.0.0") return "127.0.0.1";
  if (trimmed === "::" || trimmed === "[::]") return "[::1]";
  return trimmed.includes(":") && !trimmed.startsWith("[") ? `[${trimmed}]` : trimmed;
}

const activeChildren = new Set<ChildProcess>();
let signalHandlersInstalled = false;

function installSignalCleanup(): void {
  if (signalHandlersInstalled) return;
  signalHandlersInstalled = true;
  const terminateAll = () => {
    for (const child of activeChildren) {
      if (child.exitCode === null && child.signalCode === null) {
        child.kill("SIGKILL");
      }
    }
  };
  // Only claim SIGINT/SIGTERM in standalone scripts; leave Playwright worker IPC teardown intact.
  if (process.listenerCount("SIGINT") === 0) {
    process.on("SIGINT", () => {
      terminateAll();
      process.exit(130);
    });
  }
  if (process.listenerCount("SIGTERM") === 0) {
    process.on("SIGTERM", () => {
      terminateAll();
      process.exit(143);
    });
  }
  process.on("exit", terminateAll);
}

function appendTail(buffer: string, chunk: string): string {
  const next = buffer + chunk;
  return next.length > MAX_LOG_CHARS ? next.slice(next.length - MAX_LOG_CHARS) : next;
}

export function resolveMkServerBinPath(repoRoot: string): string {
  const explicit = process.env["MK_SERVER_BIN"]?.trim();
  if (explicit) {
    if (!existsSync(explicit)) {
      throw new Error(`MK_SERVER_BIN does not exist: ${explicit}`);
    }
    return explicit;
  }

  const cargoTargetDir = process.env["CARGO_TARGET_DIR"]?.trim();
  const candidates = [
    ...(cargoTargetDir
      ? [resolve(cargoTargetDir, "release/mk-server"), resolve(cargoTargetDir, "debug/mk-server")]
      : []),
    resolve(repoRoot, "packages/engine-rs/target/release/mk-server"),
    resolve(repoRoot, "packages/engine-rs/target/debug/mk-server"),
  ];

  const match = candidates.find((candidate) => existsSync(candidate));
  if (!match) {
    throw new Error(
      `Could not locate mk-server binary. Checked: ${candidates.join(", ")}. Set MK_SERVER_BIN or build mk-server first.`,
    );
  }
  return match;
}

async function waitForHealth(httpUrl: string, deadlineMs: number, child: ChildProcess): Promise<void> {
  while (Date.now() < deadlineMs) {
    if (child.exitCode !== null || child.signalCode !== null) {
      throw new Error(`mk-server exited before /health passed (code=${child.exitCode}, signal=${child.signalCode})`);
    }
    try {
      const response = await fetch(`${httpUrl}/health`, {
        signal: AbortSignal.timeout(Math.max(100, Math.min(1_000, deadlineMs - Date.now()))),
      });
      if (response.ok) {
        const body = (await response.text()).trim();
        if (body === "mk-server ok") return;
      }
    } catch {
      // Server may still be entering axum::serve immediately after printing listen line.
    }
    await new Promise((resolveSleep) => setTimeout(resolveSleep, HEALTH_POLL_INTERVAL_MS));
  }
  throw new Error(`Timed out waiting for ${httpUrl}/health`);
}

async function stopChild(child: ChildProcess): Promise<void> {
  if (child.exitCode !== null || child.signalCode !== null) {
    activeChildren.delete(child);
    return;
  }

  await new Promise<void>((resolveStop, rejectStop) => {
    let settled = false;
    let killTimer: ReturnType<typeof setTimeout> | undefined;
    let safetyTimer: ReturnType<typeof setTimeout> | undefined;
    const clearTimers = () => {
      if (killTimer) clearTimeout(killTimer);
      if (safetyTimer) clearTimeout(safetyTimer);
    };
    const onExit = () => {
      clearTimers();
      activeChildren.delete(child);
      if (!settled) {
        settled = true;
        resolveStop();
      }
    };
    child.once("exit", onExit);
    child.kill("SIGTERM");
    killTimer = setTimeout(() => {
      if (child.exitCode === null && child.signalCode === null) {
        child.kill("SIGKILL");
        // Wait for exit after SIGKILL; reject and keep tracking in activeChildren if it never exits.
        safetyTimer = setTimeout(() => {
          if (!settled) {
            settled = true;
            rejectStop(
              new Error(
                `mk-server PID ${child.pid ?? "unknown"} did not exit within ${STOP_GRACE_MS}ms after SIGKILL`,
              ),
            );
          }
        }, STOP_GRACE_MS);
      } else {
        onExit();
      }
    }, STOP_GRACE_MS);
  });
}

export async function startMkServer(options: MkServerOptions): Promise<MkServerHandle> {
  installSignalCleanup();
  const host = options.host ?? "127.0.0.1";
  const port = options.port ?? 0;
  const readyTimeoutMs = options.readyTimeoutMs ?? 10_000;
  const deadlineMs = Date.now() + readyTimeoutMs;

  const child = spawn(options.binPath, [], {
    env: {
      ...process.env,
      HOST: host,
      PORT: String(port),
    },
    stdio: ["ignore", "pipe", "pipe"],
  });

  // Attach error handling before waiting on stdout so ENOENT/EACCES spawns report the real OS error.
  let spawnError: Error | null = null;
  let onSpawnError: ((err: Error) => void) | null = null;
  child.once("error", (err) => {
    const wrapped = new Error(`mk-server spawn error: ${err.message}`);
    spawnError = wrapped;
    onSpawnError?.(wrapped);
  });

  if (child.pid !== undefined) {
    activeChildren.add(child);
  }

  let stdoutLog = "";
  let stderrLog = "";
  let lineBuffer = "";

  const boundPort = await new Promise<number>((resolvePort, rejectPort) => {
    let settled = false;
    const timer = setTimeout(() => {
      if (settled) return;
      settled = true;
      rejectPort(
        new Error(
          `Timed out waiting for mk-server listen line after ${readyTimeoutMs}ms.\nstdout:\n${stdoutLog}\nstderr:\n${stderrLog}`,
        ),
      );
    }, readyTimeoutMs);

    const fail = (err: Error) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      rejectPort(err);
    };
    onSpawnError = fail;
    if (spawnError) {
      fail(spawnError);
      return;
    }

    child.stdout?.setEncoding("utf8");
    child.stdout?.on("data", (chunk: string) => {
      stdoutLog = appendTail(stdoutLog, chunk);
      lineBuffer += chunk;
      const lines = lineBuffer.split(/\r?\n/);
      lineBuffer = lines.pop() ?? "";
      for (const line of lines) {
        const match = LISTEN_RE.exec(line);
        if (match && !settled) {
          settled = true;
          clearTimeout(timer);
          resolvePort(Number.parseInt(match[1] ?? "", 10));
          return;
        }
      }
    });

    child.stderr?.setEncoding("utf8");
    child.stderr?.on("data", (chunk: string) => {
      stderrLog = appendTail(stderrLog, chunk);
    });

    child.once("exit", (code, signal) => {
      fail(
        new Error(
          `mk-server exited before listening (code=${code}, signal=${signal}).\nstdout:\n${stdoutLog}\nstderr:\n${stderrLog}`,
        ),
      );
    });
  }).catch(async (err) => {
    await stopChild(child);
    throw err;
  });

  const urlHost = formatUrlHost(host);
  const origin = `http://${urlHost}:${boundPort}`;
  const wsUrl = `ws://${urlHost}:${boundPort}/ws`;
  try {
    await waitForHealth(origin, deadlineMs, child);
  } catch (err) {
    await stopChild(child);
    throw new Error(
      `${err instanceof Error ? err.message : String(err)}\nstdout:\n${stdoutLog}\nstderr:\n${stderrLog}`,
    );
  }

  if (child.pid === undefined) {
    throw new Error(`mk-server started without a PID: ${options.binPath}`);
  }
  const pid = child.pid;
  let stopped = false;
  return {
    wsUrl,
    httpUrl: origin,
    origin,
    port: boundPort,
    pid,
    logs: {
      stdout: () => stdoutLog,
      stderr: () => stderrLog,
    },
    stop: async () => {
      if (stopped) return;
      stopped = true;
      await stopChild(child);
    },
  };
}
