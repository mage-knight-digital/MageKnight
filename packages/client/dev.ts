#!/usr/bin/env bun
/**
 * Bun fullstack dev server with HMR.
 *
 * Port: defaults to 3000. If busy, tries 3001, 3002, … Prefer
 * CLIENT_DEV_PORT (SERVER also honors PORT via mk-server — use CLIENT_DEV_PORT
 * to target only this dev server). From this package: `bun run dev`.
 */

import homepage from "./index.html";
import { readdir, stat } from "node:fs/promises";
import { join, relative } from "node:path";

// ---------------------------------------------------------------------------
// Artifact serving for the replay viewer
// ---------------------------------------------------------------------------

const REPO_ROOT = join(import.meta.dir, "../..");

/** Directories to scan for artifact .json files. */
const ARTIFACT_DIRS = [
  join(REPO_ROOT, "sim-artifacts"),
  join(REPO_ROOT, "packages/python-sdk/sim-artifacts"),
];

async function walkJson(dir: string): Promise<string[]> {
  const results: string[] = [];
  let entries;
  try {
    entries = await readdir(dir, { withFileTypes: true });
  } catch {
    return results;
  }
  for (const entry of entries) {
    const full = join(dir, entry.name);
    if (entry.isDirectory()) {
      results.push(...(await walkJson(full)));
    } else if (entry.name.endsWith(".json")) {
      results.push(full);
    }
  }
  return results;
}

async function handleArtifactRequest(url: URL): Promise<Response | null> {
  if (!url.pathname.startsWith("/__artifacts")) return null;

  // Serve a specific file: /__artifacts?dir=1&path=some/file.json
  const dirParam = url.searchParams.get("dir");
  const pathParam = url.searchParams.get("path");
  if (dirParam !== null && pathParam !== null) {
    const dirIndex = parseInt(dirParam, 10);
    const root = ARTIFACT_DIRS[dirIndex];
    if (!root) return new Response("Invalid dir index", { status: 400 });

    const filePath = join(root, decodeURIComponent(pathParam));
    if (!filePath.startsWith(root)) return new Response("Forbidden", { status: 403 });

    const file = Bun.file(filePath);
    if (await file.exists()) {
      return new Response(file, {
        headers: { "Content-Type": "application/json" },
      });
    }
    return new Response("Not found", { status: 404 });
  }

  // Index endpoint: /__artifacts
  const allItems: { path: string; name: string; dir: number; size: number; mtime: string }[] = [];
  for (let i = 0; i < ARTIFACT_DIRS.length; i++) {
    const root = ARTIFACT_DIRS[i];
    const files = await walkJson(root);
    const items = await Promise.all(
      files.map(async (f) => {
        const s = await stat(f);
        const relPath = relative(root, f);
        return { path: relPath, name: relPath, dir: i, size: s.size, mtime: s.mtime.toISOString() };
      })
    );
    allItems.push(...items);
  }
  allItems.sort((a, b) => b.mtime.localeCompare(a.mtime));
  return Response.json(allItems);
}

// ---------------------------------------------------------------------------
// Dev server
// ---------------------------------------------------------------------------

const DEFAULT_CLIENT_DEV_PORT = 3000;
/** How many ports to try (base, base+1, …) when the preferred port is taken. */
const CLIENT_DEV_PORT_TRIES = 64;

const ASSET_PATH_PREFIX = "/assets/";
const ATLAS_MANIFEST_PATH = "/assets/atlas.json";
const ATLAS_CACHE_CONTROL = "no-cache";
const IMMUTABLE_ASSET_CACHE_CONTROL = "public, max-age=3600";
const FONT_CACHE_CONTROL = "public, max-age=86400";
const FONT_PATH_PREFIX = "/fonts/";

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

function matchesIfNoneMatch(header: string | null, etag: string): boolean {
  if (!header) return false;
  if (header.trim() === "*") return true;
  return header
    .split(",")
    .map((candidate) => candidate.trim())
    .some((candidate) => candidate === etag || candidate === etag.replace(/^W\//, ""));
}

async function cachedFileResponse(
  req: Request,
  filePath: string,
  cacheControl: string,
  contentType?: string,
): Promise<Response | null> {
  const file = Bun.file(filePath);
  if (!(await file.exists())) return null;

  const fileStat = await stat(filePath);
  const etag = `W/"${fileStat.size}-${Math.floor(fileStat.mtimeMs)}"`;
  const lastModified = fileStat.mtime.toUTCString();
  const headers: Record<string, string> = {
    "Cache-Control": cacheControl,
    ETag: etag,
    "Last-Modified": lastModified,
    "Content-Length": String(fileStat.size),
  };
  if (contentType) {
    headers["Content-Type"] = contentType;
  } else if (file.type) {
    headers["Content-Type"] = file.type;
  }

  const ifNoneMatch = req.headers.get("if-none-match");
  if (matchesIfNoneMatch(ifNoneMatch, etag)) {
    return new Response(null, { status: 304, headers });
  }
  if (!ifNoneMatch) {
    const ifModifiedSince = req.headers.get("if-modified-since");
    if (ifModifiedSince && Date.parse(ifModifiedSince) >= Math.floor(fileStat.mtimeMs / 1000) * 1000) {
      return new Response(null, { status: 304, headers });
    }
  }

  return new Response(file, { headers });
}

async function assetResponse(req: Request, filePath: string, pathname: string): Promise<Response | null> {
  const normalizedPath = pathname.replace(/\/{2,}/g, "/");
  if (normalizedPath === ATLAS_MANIFEST_PATH) {
    return cachedFileResponse(req, filePath, ATLAS_CACHE_CONTROL);
  }
  if (normalizedPath.startsWith(ASSET_PATH_PREFIX)) {
    return cachedFileResponse(req, filePath, IMMUTABLE_ASSET_CACHE_CONTROL);
  }
  const file = Bun.file(filePath);
  if (!(await file.exists())) return null;
  return new Response(file);
}

function parseTcpPort(raw: string | undefined): number | undefined {
  if (raw === undefined || raw === "") return undefined;
  const n = Number.parseInt(raw, 10);
  return Number.isFinite(n) && n >= 1 && n <= 65535 ? n : undefined;
}

function errnoCode(err: unknown): string | undefined {
  return typeof err === "object" && err !== null && "code" in err
    ? String((err as { code?: unknown }).code)
    : undefined;
}

/** Prefer CLIENT_DEV_PORT. PORT matches mk-server convention but both read it if set in `.env`. */
const preferredClientDevPort =
  parseTcpPort(process.env["CLIENT_DEV_PORT"]) ??
  parseTcpPort(process.env["PORT"]) ??
  DEFAULT_CLIENT_DEV_PORT;

let server: ReturnType<typeof Bun.serve>;
for (let offset = 0; offset < CLIENT_DEV_PORT_TRIES; offset++) {
  const port = preferredClientDevPort + offset;
  if (port > 65535) break;
  try {
    server = Bun.serve({
      port,

      // Enable HMR and dev features
      development: {
        hmr: true,
        console: true,
      },

      routes: {
        // Serve the SPA at root and shareable online game URLs
        "/": homepage,
        "/game/:gameId": homepage,
        "/game/:gameId/": homepage,
      },

      // Handle API routes and static files
      async fetch(req) {
        const url = new URL(req.url);

        // Artifact API for replay viewer
        const artifactResponse = await handleArtifactRequest(url);
        if (artifactResponse) return artifactResponse;

        // Serve standalone local @fontsource stylesheet and .woff2 files
        if (url.pathname === "/fonts.css") {
          const cssPath = join(import.meta.dir, "src/styles/fonts.css");
          const res = await cachedFileResponse(req, cssPath, ATLAS_CACHE_CONTROL, "text/css; charset=utf-8");
          if (res) return res;
        }
        if (url.pathname.startsWith(FONT_PATH_PREFIX)) {
          const fontName = url.pathname.slice(FONT_PATH_PREFIX.length);
          const modulePath = LOCAL_FONT_FILES[fontName];
          if (modulePath) {
            const fontFilePath = join(import.meta.dir, "node_modules", modulePath);
            const res = await cachedFileResponse(req, fontFilePath, FONT_CACHE_CONTROL, "font/woff2");
            if (res) return res;
          }
          return new Response("Not Found", { status: 404 });
        }

        // Serve static files from public folder
        if (url.pathname.startsWith("/public/")) {
          const publicPath = url.pathname.slice(7);
          const filePath = `./public${publicPath}`;
          const res = await assetResponse(req, filePath, publicPath);
          if (res) return res;
        }

        // Serve files directly from public without /public prefix
        const res = await assetResponse(req, `./public${url.pathname}`, url.pathname);
        if (res) return res;

        // 404 for unhandled routes
        return new Response("Not Found", { status: 404 });
      },
    });
    if (offset > 0) {
      console.warn(
        `[client dev] port ${preferredClientDevPort} in use; listening on ${port} (set CLIENT_DEV_PORT to pick a port)`,
      );
    }
    break;
  } catch (err) {
    if (errnoCode(err) === "EADDRINUSE" && offset < CLIENT_DEV_PORT_TRIES - 1) {
      continue;
    }
    throw err;
  }
}

if (typeof server === "undefined") {
  throw new Error(
    `[client dev] no free TCP port in ${preferredClientDevPort}..${Math.min(
      preferredClientDevPort + CLIENT_DEV_PORT_TRIES - 1,
      65535,
    )}; set CLIENT_DEV_PORT`,
  );
}

console.log(`
  🚀 Bun dev server running at http://localhost:${server.port}

  Features:
  • Hot Module Replacement (HMR)
  • Browser console logs in terminal
  • Fast TypeScript/JSX transpilation

  Press Ctrl+C to stop
`);
