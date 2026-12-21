import { createReadStream, existsSync, realpathSync, statSync } from "node:fs";
import { createServer, type IncomingMessage, type ServerResponse } from "node:http";
import type { AddressInfo, Socket } from "node:net";
import { extname, resolve, sep } from "node:path";

export interface StaticServerOptions {
  readonly distDir: string;
  readonly assetsDir: string;
  readonly host?: string;
  readonly port?: number;
}

export interface StaticServerHandle {
  readonly origin: string;
  readonly port: number;
  close(): Promise<void>;
}

const MIME_TYPES: Readonly<Record<string, string>> = {
  ".css": "text/css; charset=utf-8",
  ".html": "text/html; charset=utf-8",
  ".jpeg": "image/jpeg",
  ".jpg": "image/jpeg",
  ".js": "text/javascript; charset=utf-8",
  ".json": "application/json; charset=utf-8",
  ".map": "application/json; charset=utf-8",
  ".mjs": "text/javascript; charset=utf-8",
  ".png": "image/png",
  ".svg": "image/svg+xml",
  ".txt": "text/plain; charset=utf-8",
  ".wav": "audio/wav",
  ".webp": "image/webp",
  ".woff2": "font/woff2",
};

const ASSET_CACHE_CONTROL = "public, max-age=31536000, immutable";

function sendStatus(res: ServerResponse, status: number, message: string): void {
  res.writeHead(status, { "Content-Type": "text/plain; charset=utf-8" });
  res.end(message);
}

function resolveContainedFile(
  rootReal: string,
  relativePath: string,
): { status: 200; filePath: string } | { status: 403 | 404 } {
  if (relativePath.includes("\0")) return { status: 403 };
  const candidate = resolve(rootReal, `.${sep}${relativePath}`);
  if (candidate !== rootReal && !candidate.startsWith(`${rootReal}${sep}`)) {
    return { status: 403 };
  }
  if (!existsSync(candidate)) {
    return { status: 404 };
  }
  let realCandidate: string;
  try {
    realCandidate = realpathSync(candidate);
  } catch {
    return { status: 404 };
  }
  if (realCandidate !== rootReal && !realCandidate.startsWith(`${rootReal}${sep}`)) {
    return { status: 403 };
  }
  try {
    const stat = statSync(realCandidate);
    if (!stat.isFile()) return { status: 404 };
  } catch {
    return { status: 404 };
  }
  return { status: 200, filePath: realCandidate };
}

function serveFile(
  req: IncomingMessage,
  res: ServerResponse,
  filePath: string,
  extraHeaders: Record<string, string> = {},
): void {
  const mime = MIME_TYPES[extname(filePath).toLowerCase()] ?? "application/octet-stream";
  let size: number;
  try {
    size = statSync(filePath).size;
  } catch {
    sendStatus(res, 404, "Not Found");
    return;
  }
  res.writeHead(200, {
    "Content-Type": mime,
    "Content-Length": String(size),
    ...extraHeaders,
  });
  if (req.method === "HEAD") {
    res.end();
    return;
  }
  const stream = createReadStream(filePath);
  stream.on("error", () => {
    if (!res.headersSent) {
      sendStatus(res, 500, "Read Error");
    } else {
      res.destroy();
    }
  });
  res.on("close", () => {
    if (!stream.destroyed) stream.destroy();
  });
  stream.pipe(res);
}

function isSpaRoute(pathname: string): boolean {
  return pathname === "/" || pathname === "/game" || pathname.startsWith("/game/");
}

export async function startStaticServer(
  options: StaticServerOptions,
): Promise<StaticServerHandle> {
  const host = options.host ?? "127.0.0.1";
  const port = options.port ?? 0;
  const distReal = realpathSync(options.distDir);
  const assetsReal = realpathSync(options.assetsDir);
  const indexHtml = resolve(distReal, "index.html");
  if (!existsSync(indexHtml)) {
    throw new Error(`Missing built client entrypoint: ${indexHtml}`);
  }

  const sockets = new Set<Socket>();
  const server = createServer((req, res) => {
    if (req.method !== "GET" && req.method !== "HEAD") {
      sendStatus(res, 405, "Method Not Allowed");
      return;
    }

    const rawUrl = req.url ?? "/";
    const rawTargetPath = rawUrl.split("?", 1)[0] ?? "/";
    const lowerRawTargetPath = rawTargetPath.toLowerCase();
    let decodedRawTargetPath = rawTargetPath;
    if (lowerRawTargetPath.startsWith("/assets/") || lowerRawTargetPath === "/assets") {
      try {
        decodedRawTargetPath = decodeURIComponent(rawTargetPath);
      } catch {
        sendStatus(res, 400, "Bad Request");
        return;
      }
      // Reject raw and mixed-encoded traversal segments (e.g. `..`, `.%2e`, `%2e.`, `%2f`)
      // before WHATWG URL parsing flattens `/assets/../`.
      if (
        rawTargetPath.includes("..") ||
        decodedRawTargetPath.includes("..") ||
        lowerRawTargetPath.includes("%2e") ||
        lowerRawTargetPath.includes("%2f") ||
        decodedRawTargetPath.includes("\\")
      ) {
        sendStatus(res, 403, "Forbidden");
        return;
      }
    }

    let rawPathname: string;
    try {
      rawPathname = new URL(rawUrl, "http://127.0.0.1").pathname;
    } catch {
      sendStatus(res, 400, "Bad Request");
      return;
    }
    let pathname: string;
    try {
      pathname = decodeURIComponent(rawPathname);
    } catch {
      sendStatus(res, 400, "Bad Request");
      return;
    }

    if (pathname.startsWith("/assets/")) {
      const relative = pathname.slice("/assets/".length);
      const resolved = resolveContainedFile(assetsReal, relative);
      if (resolved.status !== 200) {
        sendStatus(res, resolved.status, resolved.status === 403 ? "Forbidden" : "Not Found");
        return;
      }
      serveFile(req, res, resolved.filePath, { "Cache-Control": ASSET_CACHE_CONTROL });
      return;
    }

    if (isSpaRoute(pathname)) {
      serveFile(req, res, indexHtml, { "Cache-Control": "no-store" });
      return;
    }

    const relativeDist = pathname.replace(/^\/+/, "");
    const resolvedDist = resolveContainedFile(distReal, relativeDist);
    if (resolvedDist.status !== 200) {
      sendStatus(res, resolvedDist.status, resolvedDist.status === 403 ? "Forbidden" : "Not Found");
      return;
    }
    serveFile(req, res, resolvedDist.filePath, { "Cache-Control": "no-store" });
  });

  server.on("connection", (socket) => {
    sockets.add(socket);
    socket.on("close", () => {
      sockets.delete(socket);
    });
  });

  await new Promise<void>((resolveListen, rejectListen) => {
    server.once("error", rejectListen);
    server.listen(port, host, () => {
      server.removeListener("error", rejectListen);
      resolveListen();
    });
  });

  const addr = server.address() as AddressInfo | null;
  if (!addr) {
    server.close();
    throw new Error("Static server failed to acquire a bound address");
  }

  const urlHost =
    host === "0.0.0.0"
      ? "127.0.0.1"
      : host === "::" || host === "[::]"
        ? "[::1]"
        : host.includes(":") && !host.startsWith("[")
          ? `[${host}]`
          : host;
  let closed = false;
  return {
    origin: `http://${urlHost}:${addr.port}`,
    port: addr.port,
    close: async () => {
      if (closed) return;
      closed = true;
      for (const socket of sockets) {
        socket.destroy();
      }
      await new Promise<void>((resolveClose) => {
        server.close(() => resolveClose());
      });
    },
  };
}
