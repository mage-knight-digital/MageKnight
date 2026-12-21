const ASSET_PREFIX = "mageknight/v1/assets/";
const HEALTH_PATH = "/healthz";
const CACHE_CONTROL = "public, max-age=86400, stale-while-revalidate=604800";
const ALLOW_METHODS = "GET, HEAD, OPTIONS";
const CORS_MAX_AGE = "3600";

const ALLOWED_ORIGINS = new Set<string>([
  "https://play.mageknightdigital.app",
  "http://localhost:3000",
  "http://localhost:3001",
  "http://localhost:3002",
  "http://localhost:3003",
  "http://localhost:3004",
  "http://localhost:3005",
  "http://localhost:5173",
]);

const CONTENT_TYPES_BY_EXT = new Map<string, string>([
  [".json", "application/json; charset=utf-8"],
  [".png", "image/png"],
  [".jpg", "image/jpeg"],
  [".jpeg", "image/jpeg"],
  [".webp", "image/webp"],
  [".gif", "image/gif"],
  [".svg", "image/svg+xml"],
  [".ico", "image/x-icon"],
  [".wav", "audio/wav"],
  [".mp3", "audio/mpeg"],
  [".ogg", "audio/ogg"],
  [".txt", "text/plain; charset=utf-8"],
]);

function appendVaryOrigin(headers: Headers): void {
  const existing = headers.get("Vary");
  if (!existing) {
    headers.set("Vary", "Origin");
    return;
  }
  const tokens = existing.split(",").map((part) => part.trim().toLowerCase());
  if (!tokens.includes("origin")) {
    headers.set("Vary", `${existing}, Origin`);
  }
}

function applyCorsHeaders(headers: Headers, request: Request): void {
  appendVaryOrigin(headers);
  const origin = request.headers.get("Origin");
  if (origin !== null && ALLOWED_ORIGINS.has(origin)) {
    headers.set("Access-Control-Allow-Origin", origin);
    headers.set(
      "Access-Control-Expose-Headers",
      "ETag, Content-Length, Content-Range, Accept-Ranges",
    );
  }
}

function inferContentType(key: string): string | null {
  const lastDot = key.lastIndexOf(".");
  if (lastDot === -1) return null;
  const ext = key.slice(lastDot).toLowerCase();
  return CONTENT_TYPES_BY_EXT.get(ext) ?? null;
}

export function resolveAssetKey(
  pathname: string,
): { ok: true; key: string } | { ok: false; status: 400 | 404; message: string } {
  const rawPath = pathname.startsWith("/") ? pathname.slice(1) : pathname;
  if (!rawPath.startsWith(ASSET_PREFIX)) {
    return { ok: false, status: 404, message: "Not Found" };
  }

  const relativeRaw = rawPath.slice(ASSET_PREFIX.length);
  if (relativeRaw.length === 0) {
    return { ok: false, status: 404, message: "Not Found" };
  }

  const decodedSegments: string[] = [];
  for (const segment of relativeRaw.split("/")) {
    let decoded: string;
    try {
      decoded = decodeURIComponent(segment);
    } catch {
      return { ok: false, status: 400, message: "Invalid URL encoding" };
    }
    if (
      decoded.length === 0 ||
      decoded === "." ||
      decoded === ".." ||
      decoded.includes("/") ||
      decoded.includes("\\") ||
      decoded.includes("\0")
    ) {
      return { ok: false, status: 400, message: "Invalid asset path" };
    }
    decodedSegments.push(decoded);
  }

  return { ok: true, key: `${ASSET_PREFIX}${decodedSegments.join("/")}` };
}

function buildObjectHeaders(
  object: R2Object,
  key: string,
  request: Request,
): Headers {
  const headers = new Headers();
  object.writeHttpMetadata(headers);
  if (!headers.has("Content-Type")) {
    const inferred = inferContentType(key);
    if (inferred !== null) {
      headers.set("Content-Type", inferred);
    }
  }
  headers.set("ETag", object.httpEtag);
  headers.set("Last-Modified", object.uploaded.toUTCString());
  headers.set("Accept-Ranges", "bytes");
  headers.set("Cache-Control", CACHE_CONTROL);
  applyCorsHeaders(headers, request);
  return headers;
}

function textResponse(
  message: string,
  status: number,
  request: Request,
  extraHeaders?: Record<string, string>,
): Response {
  const headers = new Headers(extraHeaders);
  headers.set("Content-Type", "text/plain; charset=utf-8");
  applyCorsHeaders(headers, request);
  return new Response(message, { status, headers });
}

function jsonResponse(
  payload: unknown,
  status: number,
  request: Request,
): Response {
  const headers = new Headers({
    "Content-Type": "application/json; charset=utf-8",
    "Cache-Control": "no-store",
  });
  applyCorsHeaders(headers, request);
  return new Response(JSON.stringify(payload), { status, headers });
}

function hasBody(object: R2Object): object is R2ObjectBody {
  return "body" in object && object.body !== undefined;
}

function isRangeNotSatisfiableError(error: unknown): boolean {
  return error instanceof Error && error.message.endsWith("(10039)");
}

function handleOptions(request: Request): Response {
  const origin = request.headers.get("Origin");
  if (origin !== null && !ALLOWED_ORIGINS.has(origin)) {
    return textResponse("Origin Not Allowed", 403, request);
  }
  const headers = new Headers({
    "Access-Control-Allow-Methods": ALLOW_METHODS,
    "Access-Control-Allow-Headers": "*",
    "Access-Control-Max-Age": CORS_MAX_AGE,
  });
  applyCorsHeaders(headers, request);
  return new Response(null, { status: 204, headers });
}

function logStorageError(method: string, key: string, error: unknown): void {
  console.error(
    JSON.stringify({
      level: "error",
      event: "r2_request_failed",
      method,
      key,
      error: error instanceof Error ? error.message : String(error),
    }),
  );
}

function parseEntityTagList(headerValue: string): string[] {
  const tags: string[] = [];
  let i = 0;
  while (i < headerValue.length) {
    while (
      i < headerValue.length &&
      (headerValue[i] === " " ||
        headerValue[i] === "\t" ||
        headerValue[i] === ",")
    ) {
      i += 1;
    }
    if (i >= headerValue.length) break;

    const start = i;
    if (headerValue.startsWith('W/"', i)) {
      i += 3;
    } else if (headerValue[i] === '"') {
      i += 1;
    } else {
      while (i < headerValue.length && headerValue[i] !== ",") {
        i += 1;
      }
      const token = headerValue.slice(start, i).trim();
      if (token.length > 0) tags.push(token);
      continue;
    }

    while (i < headerValue.length) {
      const ch = headerValue[i];
      if (ch === "\\" && i + 1 < headerValue.length) {
        i += 2;
        continue;
      }
      i += 1;
      if (ch === '"') break;
    }
    tags.push(headerValue.slice(start, i));
  }
  return tags;
}

function matchesEntityTag(
  headerValue: string,
  objectEtag: string,
  weakComparison: boolean,
): boolean {
  const tags = parseEntityTagList(headerValue);
  if (tags.includes("*")) return true;

  const objectIsWeak = objectEtag.startsWith("W/");
  const objectOpaque = objectIsWeak ? objectEtag.slice(2) : objectEtag;

  return tags.some((tag) => {
    const tagIsWeak = tag.startsWith("W/");
    const tagOpaque = tagIsWeak ? tag.slice(2) : tag;
    if (weakComparison) {
      return tagOpaque === objectOpaque;
    }
    return !tagIsWeak && !objectIsWeak && tagOpaque === objectOpaque;
  });
}

function parseHttpDate(value: string | null): number | null {
  if (value === null) return null;
  const parsed = Date.parse(value);
  return Number.isNaN(parsed) ? null : parsed;
}

function evaluatePreconditions(
  headers: Headers,
  object: R2Object,
): 304 | 412 | null {
  const lastModifiedMs = Math.floor(object.uploaded.getTime() / 1000) * 1000;

  const ifMatch = headers.get("If-Match");
  if (ifMatch !== null) {
    if (!matchesEntityTag(ifMatch, object.httpEtag, false)) {
      return 412;
    }
  } else {
    const ifUnmodifiedSince = parseHttpDate(
      headers.get("If-Unmodified-Since"),
    );
    if (ifUnmodifiedSince !== null && lastModifiedMs > ifUnmodifiedSince) {
      return 412;
    }
  }

  const ifNoneMatch = headers.get("If-None-Match");
  if (ifNoneMatch !== null) {
    if (matchesEntityTag(ifNoneMatch, object.httpEtag, true)) {
      return 304;
    }
  } else {
    const ifModifiedSince = parseHttpDate(headers.get("If-Modified-Since"));
    if (ifModifiedSince !== null && lastModifiedMs <= ifModifiedSince) {
      return 304;
    }
  }

  return null;
}

async function handleHead(
  key: string,
  request: Request,
  env: Env,
): Promise<Response> {
  const object = await env.ASSETS_BUCKET.head(key);
  if (object === null) {
    return textResponse("Object Not Found", 404, request);
  }
  const headers = buildObjectHeaders(object, key, request);
  const failedStatus = evaluatePreconditions(request.headers, object);
  if (failedStatus !== null) {
    return new Response(null, { status: failedStatus, headers });
  }
  headers.set("Content-Length", String(object.size));
  return new Response(null, { status: 200, headers });
}

async function handleGet(
  key: string,
  request: Request,
  env: Env,
): Promise<Response> {
  const useRange =
    request.headers.has("Range") && !request.headers.has("If-Range");

  let object: R2Object | null;
  try {
    object = await env.ASSETS_BUCKET.get(key, {
      onlyIf: request.headers,
      ...(useRange ? { range: request.headers } : {}),
    });
  } catch (error) {
    if (isRangeNotSatisfiableError(error)) {
      const head = await env.ASSETS_BUCKET.head(key);
      if (head === null) {
        return textResponse("Object Not Found", 404, request);
      }
      return textResponse("Range Not Satisfiable", 416, request, {
        "Content-Range": `bytes */${head.size}`,
      });
    }
    throw error;
  }

  if (object === null) {
    return textResponse("Object Not Found", 404, request);
  }

  const headers = buildObjectHeaders(object, key, request);

  if (!hasBody(object)) {
    const failedStatus = evaluatePreconditions(request.headers, object) ?? 304;
    return new Response(null, { status: failedStatus, headers });
  }

  const range = object.range;
  if (
    range !== undefined &&
    "offset" in range &&
    typeof range.offset === "number" &&
    typeof range.length === "number" &&
    range.length > 0 &&
    range.length < object.size
  ) {
    const end = range.offset + range.length - 1;
    headers.set("Content-Range", `bytes ${range.offset}-${end}/${object.size}`);
    headers.set("Content-Length", String(range.length));
    return new Response(object.body, { status: 206, headers });
  }

  headers.set("Content-Length", String(object.size));
  return new Response(object.body, { status: 200, headers });
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    if (request.method === "OPTIONS") {
      return handleOptions(request);
    }

    if (request.method !== "GET" && request.method !== "HEAD") {
      return textResponse("Method Not Allowed", 405, request, {
        Allow: ALLOW_METHODS,
      });
    }

    const url = new URL(request.url);
    if (url.pathname === HEALTH_PATH) {
      return jsonResponse(
        {
          ok: true,
          service: "mageknight-assets",
          prefix: `/${ASSET_PREFIX}`,
        },
        200,
        request,
      );
    }

    const resolved = resolveAssetKey(url.pathname);
    if (!resolved.ok) {
      return textResponse(resolved.message, resolved.status, request);
    }

    try {
      if (request.method === "HEAD") {
        return await handleHead(resolved.key, request, env);
      }
      return await handleGet(resolved.key, request, env);
    } catch (error) {
      logStorageError(request.method, resolved.key, error);
      return jsonResponse({ error: "Upstream storage error" }, 502, request);
    }
  },
} satisfies ExportedHandler<Env>;
