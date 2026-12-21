import type { BrowserContext, Page, WebSocket } from "@playwright/test";

export type WsDirection = "sent" | "received";

export interface ObservedWsFrame {
  readonly seq: number;
  readonly direction: WsDirection;
  readonly timestampMs: number;
  readonly payload: unknown;
}

export interface NetworkObserverOptions {
  readonly staticOrigin: string;
  readonly mkServerOrigin: string;
  readonly mkServerWsUrl: string;
  readonly allowedAssets?: ReadonlySet<string>;
}

const FATAL_CONSOLE_RE =
  /Failed to warm sprite sheets:|\[pixiTextureLoader\] (Failed|No sprite data|Card not found|Sheet not found)|\[useGameBoardRenderer\] (Intro|Map) render failed|Failed to load (tile texture|enemy texture|hero token|ruins token texture)|WebGL: (INVALID_|OUT_OF_MEMORY|CONTEXT_LOST)|GL_(INVALID_|OUT_OF_MEMORY|CONTEXT_LOST)|webglcontextlost|unhandledrejection/i;

const MAX_RETAINED_FRAMES = 250;
const REDACTED_KEYS_LOWER = new Set([
  "sessionid",
  "sessiontoken",
  "abandonsessionid",
  "abandonsessiontoken",
]);

const QUERY_SECRET_RE =
  /((?:[?&#;\s"'(\[,:`{]|^|%3[fF]|%26|%253[fF]|%2526)(?:abandon[_-]?)?session[_-]?(?:token|id)(?:=|%3[dD]|%253[dD]))(?:(?!%26|%23|%2526|%2523)[^&#;\s"'<>)\],}`])+/gi;
const JSON_SECRET_RE =
  /(\\"(?:abandon[_-]?)?session[_-]?(?:token|id)\\"\s*:\s*\\")((?:\\(?!["])|[^"\\])*)(\\")|("(?:abandon[_-]?)?session[_-]?(?:token|id)"\s*:\s*")((?:\\.|[^"\\])*)(")/gi;

export function redactSensitiveText(text: string): string {
  return text
    .replace(QUERY_SECRET_RE, "$1<redacted>")
    .replace(
      JSON_SECRET_RE,
      (_match, escapedPrefix?: string, _escapedVal?: string, escapedSuffix?: string, plainPrefix?: string, _plainVal?: string, plainSuffix?: string) =>
        escapedPrefix ? `${escapedPrefix}<redacted>${escapedSuffix ?? '\\"'}` : `${plainPrefix ?? ""}<redacted>${plainSuffix ?? '"'}`,
    );
}

export function redactUrl(urlString: string): string {
  return redactSensitiveText(urlString);
}

function redactSensitive(value: unknown): unknown {
  if (typeof value === "string") {
    return redactSensitiveText(value);
  }
  if (Array.isArray(value)) {
    return value.map(redactSensitive);
  }
  if (value && typeof value === "object") {
    const out: Record<string, unknown> = {};
    for (const [k, v] of Object.entries(value)) {
      out[k] = REDACTED_KEYS_LOWER.has(k.toLowerCase().replaceAll(/[_-]/g, ""))
        ? "<redacted>"
        : redactSensitive(v);
    }
    return out;
  }
  return value;
}

function parseFrameJson(payload: string | Buffer): unknown {
  const text = typeof payload === "string" ? payload : payload.toString("utf8");
  try {
    return redactSensitive(JSON.parse(text));
  } catch {
    return redactSensitiveText(text).slice(0, 500);
  }
}

export function isAllowedHttpOrigin(
  urlString: string,
  staticOrigin: string,
  mkServerOrigin: string,
): boolean {
  if (urlString.startsWith("data:") || urlString.startsWith("blob:")) return true;
  try {
    const origin = new URL(urlString).origin;
    return origin === staticOrigin || origin === mkServerOrigin;
  } catch {
    return false;
  }
}

export function isAllowedWsUrl(urlString: string, mkServerWsUrl: string): boolean {
  try {
    const actual = new URL(urlString);
    const expected = new URL(mkServerWsUrl);
    return (
      actual.protocol === expected.protocol &&
      actual.host === expected.host &&
      actual.pathname === expected.pathname
    );
  } catch {
    return false;
  }
}

interface PendingWaiter {
  readonly predicate: (frame: ObservedWsFrame) => boolean;
  readonly resolve: (frame: ObservedWsFrame) => void;
  readonly reject: (err: Error) => void;
  readonly timer: ReturnType<typeof setTimeout>;
}

function normalizeWsEndpointKey(urlString: string): string | null {
  try {
    const parsed = new URL(urlString);
    if (parsed.protocol !== "ws:" && parsed.protocol !== "wss:") {
      return null;
    }
    return `${parsed.protocol}//${parsed.host}${parsed.pathname}`;
  } catch {
    return null;
  }
}

export class NetworkObserver {
  private readonly errors: string[] = [];
  private readonly warnings: string[] = [];
  private readonly frames: ObservedWsFrame[] = [];
  private readonly waiters: PendingWaiter[] = [];
  private readonly requestedAssets = new Set<string>();
  private readonly routedEndpoints = new Set<string>();
  private readonly options: NetworkObserverOptions;
  private nextSeq = 0;

  constructor(options: NetworkObserverOptions) {
    this.options = options;
  }

  private recordError(message: string): void {
    this.errors.push(redactSensitiveText(message));
  }

  markRoutedOrigin(wsUrl: string): void {
    const key = normalizeWsEndpointKey(wsUrl);
    const expectedKey = normalizeWsEndpointKey(this.options.mkServerWsUrl);
    if (!key || !expectedKey || key !== expectedKey) {
      this.recordError(`disallowed routed WebSocket endpoint: ${wsUrl}`);
      return;
    }
    this.routedEndpoints.add(key);
  }

  unmarkRoutedOrigin(wsUrl: string): void {
    const key = normalizeWsEndpointKey(wsUrl);
    if (key) {
      this.routedEndpoints.delete(key);
    }
  }

  recordRoutedFrame(direction: WsDirection, rawPayload: string | Buffer): void {
    const expectedKey = normalizeWsEndpointKey(this.options.mkServerWsUrl);
    if (!expectedKey || !this.routedEndpoints.has(expectedKey)) {
      this.recordError(
        `routed WS frame recorded before markRoutedOrigin for ${this.options.mkServerWsUrl}`,
      );
      return;
    }
    this.recordFrame(direction, rawPayload);
  }

  private recordFrame(direction: WsDirection, rawPayload: string | Buffer): void {
    const frame: ObservedWsFrame = {
      seq: this.nextSeq++,
      direction,
      timestampMs: Date.now(),
      payload: parseFrameJson(rawPayload),
    };
    this.frames.push(frame);
    if (this.frames.length > MAX_RETAINED_FRAMES) {
      this.frames.shift();
    }
    for (let i = this.waiters.length - 1; i >= 0; i -= 1) {
      const waiter = this.waiters[i];
      if (!waiter) continue;
      if (waiter.predicate(frame)) {
        clearTimeout(waiter.timer);
        this.waiters.splice(i, 1);
        waiter.resolve(frame);
      }
    }
  }

  async attach(context: BrowserContext, page: Page): Promise<void> {
    await page.addInitScript(() => {
      window.addEventListener("webglcontextlost", () => console.error("webglcontextlost"), true);
      window.addEventListener("unhandledrejection", (event) =>
        console.error("unhandledrejection", event.reason),
      );
    });

    page.on("pageerror", (err) => {
      this.recordError(`pageerror: ${err.stack ?? err.message}`);
    });
    page.on("crash", () => {
      this.recordError("Chromium renderer crashed");
    });
    page.on("console", (msg) => {
      const text = msg.text();
      if (FATAL_CONSOLE_RE.test(text)) {
        this.recordError(`console.${msg.type()}: ${text}`);
      } else if (msg.type() === "error") {
        this.recordError(`console.error: ${text}`);
      } else if (msg.type() === "warning") {
        this.warnings.push(redactSensitiveText(text));
      }
    });

    context.on("request", (req) => {
      const url = req.url();
      if (
        !isAllowedHttpOrigin(url, this.options.staticOrigin, this.options.mkServerOrigin)
      ) {
        this.recordError(`disallowed HTTP origin: ${redactUrl(url)}`);
        return;
      }
      if (this.options.allowedAssets && url.startsWith(`${this.options.staticOrigin}/assets/`)) {
        let assetPath: string;
        try {
          assetPath = decodeURIComponent(new URL(url).pathname.slice("/assets/".length));
        } catch {
          this.recordError(`malformed asset request URL: ${redactUrl(url)}`);
          return;
        }
        this.requestedAssets.add(assetPath);
        if (!this.options.allowedAssets.has(assetPath)) {
          this.recordError(`unmanifested asset request: ${assetPath}`);
        }
      }
    });
    context.on("requestfailed", (req) => {
      this.recordError(`requestfailed: ${redactUrl(req.url())} (${req.failure()?.errorText ?? "unknown"})`);
    });
    context.on("response", (res) => {
      if (res.status() >= 400) {
        this.recordError(`HTTP ${res.status()}: ${redactUrl(res.url())}`);
      }
    });

    page.on("websocket", (ws: WebSocket) => {
      const wsUrl = ws.url();
      if (!isAllowedWsUrl(wsUrl, this.options.mkServerWsUrl)) {
        this.recordError(`disallowed WebSocket endpoint: ${redactUrl(wsUrl)}`);
      }
      const wsKey = normalizeWsEndpointKey(wsUrl);
      if (wsKey && this.routedEndpoints.has(wsKey)) {
        return;
      }
      ws.on("framesent", (event) => {
        this.recordFrame("sent", event.payload);
      });
      ws.on("framereceived", (event) => {
        this.recordFrame("received", event.payload);
      });
    });
  }

  getFrames(): readonly ObservedWsFrame[] {
    return [...this.frames];
  }

  getErrors(): readonly string[] {
    return [...this.errors];
  }

  getWarnings(): readonly string[] {
    return [...this.warnings];
  }

  getRequestedAssets(): readonly string[] {
    return [...this.requestedAssets].sort();
  }

  getFrameCursor(): number {
    return this.nextSeq;
  }

  waitForFrame(
    predicate: (frame: ObservedWsFrame) => boolean,
    timeoutMs = 20_000,
    label = "matching WS frame",
    afterSeq = 0,
  ): Promise<ObservedWsFrame> {
    const matchesAfter = (frame: ObservedWsFrame) => frame.seq >= afterSeq && predicate(frame);
    const existing = this.frames.find(matchesAfter);
    if (existing) return Promise.resolve(existing);

    return new Promise<ObservedWsFrame>((resolveFrame, rejectFrame) => {
      const timer = setTimeout(() => {
        const idx = this.waiters.indexOf(waiter);
        if (idx >= 0) this.waiters.splice(idx, 1);
        rejectFrame(new Error(`Timed out after ${timeoutMs}ms waiting for ${label}`));
      }, timeoutMs);
      const waiter: PendingWaiter = {
        predicate: matchesAfter,
        resolve: resolveFrame,
        reject: rejectFrame,
        timer,
      };
      this.waiters.push(waiter);
    });
  }

  waitForOutboundMessage(
    predicate: (payload: Record<string, unknown>) => boolean,
    timeoutMs = 20_000,
    afterSeq = 0,
  ): Promise<Record<string, unknown>> {
    return this.waitForFrame(
      (frame) =>
        frame.direction === "sent" &&
        typeof frame.payload === "object" &&
        frame.payload !== null &&
        predicate(frame.payload as Record<string, unknown>),
      timeoutMs,
      "outbound WS message",
      afterSeq,
    ).then((frame) => frame.payload as Record<string, unknown>);
  }

  waitForStateUpdate(
    predicate: (payload: Record<string, unknown>) => boolean,
    timeoutMs = 20_000,
    afterSeq = 0,
  ): Promise<Record<string, unknown>> {
    return this.waitForFrame(
      (frame) =>
        frame.direction === "received" &&
        typeof frame.payload === "object" &&
        frame.payload !== null &&
        (frame.payload as Record<string, unknown>)["type"] === "state_update" &&
        predicate(frame.payload as Record<string, unknown>),
      timeoutMs,
      "state_update WS message",
      afterSeq,
    ).then((frame) => frame.payload as Record<string, unknown>);
  }

  assertClean(): void {
    if (this.errors.length > 0) {
      throw new Error(`Network/console/runtime observer recorded errors:\n- ${this.errors.join("\n- ")}`);
    }
  }

  dispose(): void {
    for (const waiter of this.waiters.splice(0)) {
      clearTimeout(waiter.timer);
      waiter.reject(new Error("NetworkObserver disposed before matching frame arrived"));
    }
  }
}

export async function attachNetworkObserver(
  context: BrowserContext,
  page: Page,
  options: NetworkObserverOptions,
): Promise<NetworkObserver> {
  const observer = new NetworkObserver(options);
  await observer.attach(context, page);
  return observer;
}
