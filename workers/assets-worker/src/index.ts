const PRIMARY_ASSET_PREFIX = "mageknight/v3/assets/";
const ALLOWED_ASSET_PREFIXES = [
  PRIMARY_ASSET_PREFIX,
  "mageknight/v2/assets/",
  "mageknight/v1/assets/",
] as const;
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

function hasControlChar(value: string): boolean {
  for (let i = 0; i < value.length; i += 1) {
    const code = value.charCodeAt(i);
    if (code <= 0x1f || code === 0x7f) {
      return true;
    }
  }
  return false;
}

export function resolveAssetKey(
  pathname: string,
): { ok: true; key: string } | { ok: false; status: 400 | 404; message: string } {
  const rawPath = pathname.startsWith("/") ? pathname.slice(1) : pathname;
  const matchedPrefix = ALLOWED_ASSET_PREFIXES.find((prefix) =>
    rawPath.startsWith(prefix),
  );
  if (matchedPrefix === undefined) {
    return { ok: false, status: 404, message: "Not Found" };
  }

  const relativeRaw = rawPath.slice(matchedPrefix.length);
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
      hasControlChar(decoded)
    ) {
      return { ok: false, status: 400, message: "Invalid asset path" };
    }
    decodedSegments.push(decoded);
  }

  return { ok: true, key: `${matchedPrefix}${decodedSegments.join("/")}` };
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

const HTTP_MONTHS = new Map<string, number>([
  ["Jan", 0],
  ["Feb", 1],
  ["Mar", 2],
  ["Apr", 3],
  ["May", 4],
  ["Jun", 5],
  ["Jul", 6],
  ["Aug", 7],
  ["Sep", 8],
  ["Oct", 9],
  ["Nov", 10],
  ["Dec", 11],
]);

// RFC 9110 §5.6.7 HTTP-date formats.
const IMF_FIXDATE_RE =
  /^(?:Mon|Tue|Wed|Thu|Fri|Sat|Sun), (\d{2}) (Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec) (\d{4}) (\d{2}):(\d{2}):(\d{2}) GMT$/;
const RFC850_DATE_RE =
  /^(?:Monday|Tuesday|Wednesday|Thursday|Friday|Saturday|Sunday), (\d{2})-(Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec)-(\d{2}) (\d{2}):(\d{2}):(\d{2}) GMT$/;
const ASCTIME_DATE_RE =
  /^(?:Mon|Tue|Wed|Thu|Fri|Sat|Sun) (Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec) ( \d|\d{2}) (\d{2}):(\d{2}):(\d{2}) (\d{4})$/;

function isEtagChar(code: number): boolean {
  // RFC 9110 §8.8.3: etagc = %x21 / %x23-7E / obs-text (backslash is literal, not an escape).
  return (
    code === 0x21 ||
    (code >= 0x23 && code <= 0x7e) ||
    (code >= 0x80 && code <= 0xff)
  );
}

function parseEntityTagList(headerValue: string): string[] | null {
  if (headerValue.trim() === "*") {
    return ["*"];
  }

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
      return null;
    }

    let closed = false;
    while (i < headerValue.length) {
      const code = headerValue.charCodeAt(i);
      if (code === 0x22) {
        i += 1;
        closed = true;
        break;
      }
      if (!isEtagChar(code)) {
        return null;
      }
      i += 1;
    }
    if (!closed) {
      return null;
    }
    tags.push(headerValue.slice(start, i));

    while (
      i < headerValue.length &&
      (headerValue[i] === " " || headerValue[i] === "\t")
    ) {
      i += 1;
    }
    if (i < headerValue.length) {
      if (headerValue[i] !== ",") {
        return null;
      }
      i += 1;
    }
  }
  return tags.length > 0 ? tags : null;
}

function matchesEntityTag(
  tags: string[],
  objectEtag: string,
  weakComparison: boolean,
): boolean {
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

function buildValidatedUtcTimestamp(
  year: number,
  monthName: string,
  day: number,
  hour: number,
  minute: number,
  second: number,
): number | null {
  const month = HTTP_MONTHS.get(monthName);
  if (month === undefined) return null;
  if (
    day < 1 ||
    day > 31 ||
    hour > 23 ||
    minute > 59 ||
    second > 59
  ) {
    return null;
  }
  const ms = Date.UTC(year, month, day, hour, minute, second);
  const check = new Date(ms);
  if (
    check.getUTCFullYear() !== year ||
    check.getUTCMonth() !== month ||
    check.getUTCDate() !== day ||
    check.getUTCHours() !== hour ||
    check.getUTCMinutes() !== minute ||
    check.getUTCSeconds() !== second
  ) {
    return null;
  }
  return ms;
}

function parseHttpDate(value: string | null): number | null {
  if (value === null) return null;
  const trimmed = value.trim();

  let match = IMF_FIXDATE_RE.exec(trimmed);
  if (match !== null) {
    return buildValidatedUtcTimestamp(
      Number(match[3]),
      match[2] ?? "",
      Number(match[1]),
      Number(match[4]),
      Number(match[5]),
      Number(match[6]),
    );
  }

  match = RFC850_DATE_RE.exec(trimmed);
  if (match !== null) {
    const twoDigitYear = Number(match[3]);
    const monthName = match[2] ?? "";
    const day = Number(match[1]);
    const hour = Number(match[4]);
    const minute = Number(match[5]);
    const second = Number(match[6]);
    const now = new Date();
    const currentYear = now.getUTCFullYear();
    const centuryBase = Math.floor(currentYear / 100) * 100;
    const fiftyYearsAheadMs = Date.UTC(
      currentYear + 50,
      now.getUTCMonth(),
      now.getUTCDate(),
      now.getUTCHours(),
      now.getUTCMinutes(),
      now.getUTCSeconds(),
    );
    let year = centuryBase + twoDigitYear;
    const candidateMs = buildValidatedUtcTimestamp(
      year,
      monthName,
      day,
      hour,
      minute,
      second,
    );
    if (candidateMs !== null && candidateMs > fiftyYearsAheadMs) {
      year -= 100;
    } else if (candidateMs === null && year - currentYear > 50) {
      year -= 100;
    } else if (currentYear - year > 50) {
      year += 100;
    }
    return buildValidatedUtcTimestamp(
      year,
      monthName,
      day,
      hour,
      minute,
      second,
    );
  }

  match = ASCTIME_DATE_RE.exec(trimmed);
  if (match !== null) {
    return buildValidatedUtcTimestamp(
      Number(match[6]),
      match[1] ?? "",
      Number((match[2] ?? "").trim()),
      Number(match[3]),
      Number(match[4]),
      Number(match[5]),
    );
  }

  return null;
}

function sanitizeConditionalHeaders(headers: Headers): Headers | undefined {
  const sanitized = new Headers();
  let hasAny = false;

  for (const name of ["If-Match", "If-None-Match"]) {
    const value = headers.get(name);
    if (value !== null && parseEntityTagList(value) !== null) {
      sanitized.set(name, value);
      hasAny = true;
    }
  }

  for (const name of ["If-Unmodified-Since", "If-Modified-Since"]) {
    const value = headers.get(name);
    if (value !== null && parseHttpDate(value) !== null) {
      sanitized.set(name, value);
      hasAny = true;
    }
  }

  return hasAny ? sanitized : undefined;
}

function evaluatePreconditions(
  headers: Headers,
  object: R2Object,
): 304 | 412 | null {
  const lastModifiedMs = Math.floor(object.uploaded.getTime() / 1000) * 1000;

  const ifMatch = headers.get("If-Match");
  const ifMatchTags = ifMatch !== null ? parseEntityTagList(ifMatch) : null;
  if (ifMatchTags !== null) {
    if (!matchesEntityTag(ifMatchTags, object.httpEtag, false)) {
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
  const ifNoneMatchTags =
    ifNoneMatch !== null ? parseEntityTagList(ifNoneMatch) : null;
  if (ifNoneMatchTags !== null) {
    if (matchesEntityTag(ifNoneMatchTags, object.httpEtag, true)) {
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
  const sanitizedOnlyIf = sanitizeConditionalHeaders(request.headers);
  const useRange =
    request.headers.has("Range") && !request.headers.has("If-Range");

  let object: R2Object | null;
  try {
    object = await env.ASSETS_BUCKET.get(key, {
      ...(sanitizedOnlyIf !== undefined ? { onlyIf: sanitizedOnlyIf } : {}),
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
    const failedStatus =
      evaluatePreconditions(sanitizedOnlyIf ?? new Headers(), object) ?? 304;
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
          prefix: `/${PRIMARY_ASSET_PREFIX}`,
          prefixes: ALLOWED_ASSET_PREFIXES.map((prefix) => `/${prefix}`),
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
