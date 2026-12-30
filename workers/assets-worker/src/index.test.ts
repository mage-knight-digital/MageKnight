import { describe, expect, it } from "bun:test";
import worker, { resolveAssetKey } from "./index";

const BASE_URL = "https://mageknight-assets.eshaffer321.workers.dev";
const DEFAULT_UPLOADED = new Date("2026-12-20T00:00:00.500Z");

interface MockObjectOptions {
  body?: string;
  size?: number;
  etag?: string;
  uploaded?: Date;
  contentType?: string;
  range?: { offset: number; length: number };
  preconditionFailed?: boolean;
}

function makeR2Object(options: MockObjectOptions): R2Object | R2ObjectBody {
  const bytes = new TextEncoder().encode(options.body ?? "");
  const size = options.size ?? bytes.byteLength;
  const base = {
    size,
    httpEtag: options.etag ?? '"etag-123"',
    uploaded: options.uploaded ?? DEFAULT_UPLOADED,
    writeHttpMetadata(headers: Headers) {
      if (options.contentType !== undefined) {
        headers.set("Content-Type", options.contentType);
      }
    },
    ...(options.range !== undefined ? { range: options.range } : {}),
  };

  if (options.preconditionFailed) {
    return base as unknown as R2Object;
  }

  return {
    ...base,
    body: new ReadableStream({
      start(controller) {
        controller.enqueue(bytes);
        controller.close();
      },
    }),
  } as unknown as R2ObjectBody;
}

function makeEnv(overrides?: {
  get?: (key: string, options?: R2GetOptions) => Promise<R2Object | null>;
  head?: (key: string) => Promise<R2Object | null>;
}): Env {
  return {
    ASSETS_BUCKET: {
      get:
        overrides?.get ??
        (async () => null),
      head:
        overrides?.head ??
        (async () => null),
    } as unknown as R2Bucket,
  };
}

describe("mageknight-assets worker", () => {
  it("returns health status with CORS headers for allowed origin", async () => {
    const res = await worker.fetch(
      new Request(`${BASE_URL}/healthz`, {
        headers: { Origin: "http://localhost:3000" },
      }),
      makeEnv(),
    );
    expect(res.status).toBe(200);
    expect(res.headers.get("Access-Control-Allow-Origin")).toBe(
      "http://localhost:3000",
    );
    expect(res.headers.get("Vary")).toBe("Origin");
    expect(await res.json()).toEqual({
      ok: true,
      service: "mageknight-assets",
      prefix: "/mageknight/v3/assets/",
      prefixes: [
        "/mageknight/v3/assets/",
        "/mageknight/v2/assets/",
        "/mageknight/v1/assets/",
      ],
    });
  });

  it("omits Access-Control-Allow-Origin for disallowed origin on GET", async () => {
    const res = await worker.fetch(
      new Request(`${BASE_URL}/healthz`, {
        headers: { Origin: "https://evil.example" },
      }),
      makeEnv(),
    );
    expect(res.status).toBe(200);
    expect(res.headers.get("Access-Control-Allow-Origin")).toBeNull();
    expect(res.headers.get("Vary")).toBe("Origin");
  });

  it("handles OPTIONS preflight for allowed and disallowed origins", async () => {
    const allowed = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/atlas.json`, {
        method: "OPTIONS",
        headers: { Origin: "https://play.mageknightdigital.app" },
      }),
      makeEnv(),
    );
    expect(allowed.status).toBe(204);
    expect(allowed.headers.get("Access-Control-Allow-Origin")).toBe(
      "https://play.mageknightdigital.app",
    );

    const denied = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/atlas.json`, {
        method: "OPTIONS",
        headers: { Origin: "https://evil.example" },
      }),
      makeEnv(),
    );
    expect(denied.status).toBe(403);
    expect(denied.headers.get("Access-Control-Allow-Origin")).toBeNull();
  });

  it("rejects unsupported HTTP methods with 405", async () => {
    const res = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/atlas.json`, {
        method: "POST",
      }),
      makeEnv(),
    );
    expect(res.status).toBe(405);
    expect(res.headers.get("Allow")).toBe("GET, HEAD, OPTIONS");
  });

  it("rejects paths outside the allowed prefix and invalid segments", async () => {
    const lookups: string[] = [];
    const leakedEnv = makeEnv({
      get: async (key) => {
        lookups.push(key);
        return makeR2Object({ body: "leaked" });
      },
    });

    const outside = await worker.fetch(
      new Request(`${BASE_URL}/elsewhere/tiles/starting_a.png`),
      leakedEnv,
    );
    expect(outside.status).toBe(404);
    expect(lookups).toEqual([]);

    // URL parser normalizes %2e%2e before the Worker runs, so the prefix guard returns 404.
    const urlNormalizedTraversal = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/%2e%2e/secret.txt`),
      leakedEnv,
    );
    expect(urlNormalizedTraversal.status).toBe(404);
    expect(lookups).toEqual([]);

    const encodedSlash = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/foo%2fbar.png`),
      leakedEnv,
    );
    expect(encodedSlash.status).toBe(400);

    const encodedBackslash = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/foo%5cbar.png`),
      leakedEnv,
    );
    expect(encodedBackslash.status).toBe(400);

    const badEncoding = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/%E0%A4%A`),
      leakedEnv,
    );
    expect(badEncoding.status).toBe(400);

    const emptyAsset = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/`),
      leakedEnv,
    );
    expect(emptyAsset.status).toBe(404);
    expect(lookups).toEqual([]);
  });

  it("rejects dot segments and control characters in resolveAssetKey", () => {
    expect(resolveAssetKey("/mageknight/v1/assets/./secret.txt")).toEqual({
      ok: false,
      status: 400,
      message: "Invalid asset path",
    });
    expect(resolveAssetKey("/mageknight/v1/assets/../secret.txt")).toEqual({
      ok: false,
      status: 400,
      message: "Invalid asset path",
    });
    expect(resolveAssetKey("/mageknight/v1/assets/%2e%2e/secret.txt")).toEqual({
      ok: false,
      status: 400,
      message: "Invalid asset path",
    });
    expect(resolveAssetKey("/mageknight/v1/assets/foo//bar.png")).toEqual({
      ok: false,
      status: 400,
      message: "Invalid asset path",
    });
    expect(resolveAssetKey("/mageknight/v1/assets/foo%00bar.png")).toEqual({
      ok: false,
      status: 400,
      message: "Invalid asset path",
    });
    expect(resolveAssetKey("/mageknight/v1/assets/foo%01bar.png")).toEqual({
      ok: false,
      status: 400,
      message: "Invalid asset path",
    });
    expect(resolveAssetKey("/mageknight/v1/assets/foo%0abar.png")).toEqual({
      ok: false,
      status: 400,
      message: "Invalid asset path",
    });
    expect(resolveAssetKey("/mageknight/v1/assets/foo%1fbar.png")).toEqual({
      ok: false,
      status: 400,
      message: "Invalid asset path",
    });
    expect(resolveAssetKey("/mageknight/v1/assets/foo%7fbar.png")).toEqual({
      ok: false,
      status: 400,
      message: "Invalid asset path",
    });
    expect(
      resolveAssetKey("/mageknight/v1/assets/tiles/starting_a.png"),
    ).toEqual({
      ok: true,
      key: "mageknight/v1/assets/tiles/starting_a.png",
    });
    expect(
      resolveAssetKey("/mageknight/v2/assets/tiles/starting_a.png"),
    ).toEqual({
      ok: true,
      key: "mageknight/v2/assets/tiles/starting_a.png",
    });
    expect(resolveAssetKey("/mageknight/v2/assets/")).toEqual({
      ok: false,
      status: 404,
      message: "Not Found",
    });
    expect(
      resolveAssetKey("/mageknight/v3/assets/tiles/starting_a.png"),
    ).toEqual({
      ok: true,
      key: "mageknight/v3/assets/tiles/starting_a.png",
    });
    expect(resolveAssetKey("/mageknight/v3/assets/")).toEqual({
      ok: false,
      status: 404,
      message: "Not Found",
    });
    expect(
      resolveAssetKey("/mageknight/v4/assets/tiles/starting_a.png"),
    ).toEqual({
      ok: false,
      status: 404,
      message: "Not Found",
    });
  });

  it("serves objects under the v3 prefix as well as legacy v2 and v1", async () => {
    const seenKeys: string[] = [];
    const env = makeEnv({
      get: async (key) => {
        seenKeys.push(key);
        return makeR2Object({ body: `bytes:${key}`, contentType: "image/png" });
      },
    });

    const v3Res = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v3/assets/tiles/starting_a.png`),
      env,
    );
    expect(v3Res.status).toBe(200);
    expect(await v3Res.text()).toBe(
      "bytes:mageknight/v3/assets/tiles/starting_a.png",
    );

    const v2Res = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v2/assets/tiles/starting_a.png`),
      env,
    );
    expect(v2Res.status).toBe(200);
    expect(await v2Res.text()).toBe(
      "bytes:mageknight/v2/assets/tiles/starting_a.png",
    );

    const v1Res = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/tiles/starting_a.png`),
      env,
    );
    expect(v1Res.status).toBe(200);
    expect(await v1Res.text()).toBe(
      "bytes:mageknight/v1/assets/tiles/starting_a.png",
    );
    expect(seenKeys).toEqual([
      "mageknight/v3/assets/tiles/starting_a.png",
      "mageknight/v2/assets/tiles/starting_a.png",
      "mageknight/v1/assets/tiles/starting_a.png",
    ]);
  });

  it("falls back to extension content type when R2 metadata omits it", async () => {
    let seenKey: string | undefined;
    const res = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/atlas.json`, {
        headers: { Origin: "http://localhost:5173" },
      }),
      makeEnv({
        get: async (key) => {
          seenKey = key;
          return makeR2Object({ body: '{"ok":true}' });
        },
      }),
    );
    expect(seenKey).toBe("mageknight/v1/assets/atlas.json");
    expect(res.status).toBe(200);
    expect(res.headers.get("Content-Type")).toBe(
      "application/json; charset=utf-8",
    );
    expect(res.headers.get("Cache-Control")).toBe(
      "public, max-age=86400, stale-while-revalidate=604800",
    );
    expect(res.headers.get("Accept-Ranges")).toBe("bytes");
    expect(res.headers.get("Access-Control-Allow-Origin")).toBe(
      "http://localhost:5173",
    );
    expect(await res.text()).toBe('{"ok":true}');
  });

  it("preserves R2 Content-Type metadata when present", async () => {
    const res = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/tiles/starting_a.png`),
      makeEnv({
        get: async () =>
          makeR2Object({ body: "webp-bytes", contentType: "image/webp" }),
      }),
    );
    expect(res.status).toBe(200);
    expect(res.headers.get("Content-Type")).toBe("image/webp");
  });

  it("serves HEAD requests using bucket.head() and evaluates preconditions", async () => {
    let calledGet = false;
    let calledHead = false;
    const env = makeEnv({
      get: async () => {
        calledGet = true;
        return null;
      },
      head: async () => {
        calledHead = true;
        return makeR2Object({ size: 96902, contentType: "image/webp" });
      },
    });

    const okRes = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/tiles/starting_a.png`, {
        method: "HEAD",
      }),
      env,
    );
    expect(calledHead).toBe(true);
    expect(calledGet).toBe(false);
    expect(okRes.status).toBe(200);
    expect(okRes.headers.get("Content-Length")).toBe("96902");
    expect(okRes.headers.get("Content-Type")).toBe("image/webp");
    expect(okRes.headers.get("Last-Modified")).toBe(
      DEFAULT_UPLOADED.toUTCString(),
    );

    const notModifiedRes = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/tiles/starting_a.png`, {
        method: "HEAD",
        headers: { "If-None-Match": '"etag-123"' },
      }),
      env,
    );
    expect(notModifiedRes.status).toBe(304);
    expect(notModifiedRes.headers.get("Content-Length")).toBeNull();
    expect(calledGet).toBe(false);

    const failedIfMatchRes = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/tiles/starting_a.png`, {
        method: "HEAD",
        headers: { "If-Match": '"other-etag"' },
      }),
      env,
    );
    expect(failedIfMatchRes.status).toBe(412);
    expect(failedIfMatchRes.headers.get("Content-Length")).toBeNull();
    expect(calledGet).toBe(false);

    const failedUnmodifiedRes = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/tiles/starting_a.png`, {
        method: "HEAD",
        headers: { "If-Unmodified-Since": "Sat, 19 Dec 2026 23:59:59 GMT" },
      }),
      env,
    );
    expect(failedUnmodifiedRes.status).toBe(412);

    const notModifiedDateRes = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/tiles/starting_a.png`, {
        method: "HEAD",
        headers: { "If-Modified-Since": DEFAULT_UPLOADED.toUTCString() },
      }),
      env,
    );
    expect(notModifiedDateRes.status).toBe(304);
    expect(calledGet).toBe(false);

    // Weak comparison, quoted comma, and literal backslash (RFC 9110 §8.8.3) tested on HEAD
    // so GET's `?? 304` fallback cannot mask a broken precondition evaluator.
    const weakHeadRes = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/tiles/starting_a.png`, {
        method: "HEAD",
        headers: { "If-None-Match": 'W/"etag-123"' },
      }),
      env,
    );
    expect(weakHeadRes.status).toBe(304);

    const commaEtagRes = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/tiles/starting_a.png`, {
        method: "HEAD",
        headers: { "If-None-Match": '"x", "a,b"' },
      }),
      makeEnv({
        head: async () => makeR2Object({ size: 10, etag: '"a,b"' }),
      }),
    );
    expect(commaEtagRes.status).toBe(304);

    const backslashEtagRes = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/tiles/starting_a.png`, {
        method: "HEAD",
        headers: { "If-None-Match": '"foo\\", "other"' },
      }),
      makeEnv({
        head: async () => makeR2Object({ size: 10, etag: '"foo\\"' }),
      }),
    );
    expect(backslashEtagRes.status).toBe(304);

    // Non-HTTP-date values and impossible calendar dates must be ignored (RFC 9110 §5.6.7).
    for (const [headerName, headerValue] of [
      ["If-Unmodified-Since", "1"],
      ["If-Modified-Since", "9999"],
      ["If-Unmodified-Since", "2026-12-20T00:00:00Z"],
      ["If-Modified-Since", "Sun, 31 Feb 2026 00:00:00 GMT"],
    ] as const) {
      const ignoredDateRes = await worker.fetch(
        new Request(`${BASE_URL}/mageknight/v1/assets/tiles/starting_a.png`, {
          method: "HEAD",
          headers: { [headerName]: headerValue },
        }),
        env,
      );
      expect(ignoredDateRes.status).toBe(200);
    }

    // Valid rfc850-date and asctime-date formats are accepted.
    const rfc850Res = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/tiles/starting_a.png`, {
        method: "HEAD",
        headers: { "If-Modified-Since": "Sunday, 20-Dec-26 00:00:00 GMT" },
      }),
      env,
    );
    expect(rfc850Res.status).toBe(304);

    // Full-timestamp 50-year cutoff (RFC 9110 §5.6.7): +50 years + 10 days resolves to 1976, not 2076.
    const futureCutoffDate = new Date();
    futureCutoffDate.setUTCFullYear(futureCutoffDate.getUTCFullYear() + 50);
    futureCutoffDate.setUTCDate(futureCutoffDate.getUTCDate() + 10);
    const months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    const dd = String(futureCutoffDate.getUTCDate()).padStart(2, "0");
    const mmm = months[futureCutoffDate.getUTCMonth()];
    const yy = String(futureCutoffDate.getUTCFullYear() % 100).padStart(2, "0");
    const rfc850CutoffRes = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/tiles/starting_a.png`, {
        method: "HEAD",
        headers: {
          "If-Unmodified-Since": `Sunday, ${dd}-${mmm}-${yy} 00:00:00 GMT`,
        },
      }),
      env,
    );
    expect(rfc850CutoffRes.status).toBe(412);

    const asctimeRes = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/tiles/starting_a.png`, {
        method: "HEAD",
        headers: { "If-Modified-Since": "Sun Dec 20 00:00:00 2026" },
      }),
      env,
    );
    expect(asctimeRes.status).toBe(304);
  });

  it("sanitizes conditional headers before R2 get() and evaluates 304 vs 412 precedence", async () => {
    let seenOptions: R2GetOptions | undefined;
    const req1 = new Request(`${BASE_URL}/mageknight/v1/assets/atlas.json`, {
      headers: { "If-None-Match": '"etag-123"' },
    });
    const res1 = await worker.fetch(
      req1,
      makeEnv({
        get: async (_key, options) => {
          seenOptions = options;
          return makeR2Object({ preconditionFailed: true });
        },
      }),
    );
    expect(seenOptions?.onlyIf).toBeInstanceOf(Headers);
    expect((seenOptions?.onlyIf as Headers).get("If-None-Match")).toBe(
      '"etag-123"',
    );
    expect(seenOptions?.range).toBeUndefined();
    expect(res1.status).toBe(304);
    expect(res1.headers.get("ETag")).toBe('"etag-123"');
    expect(res1.headers.get("Last-Modified")).toBe(
      DEFAULT_UPLOADED.toUTCString(),
    );

    // Malformed ETag/date headers must be omitted before R2 get() so workerd never throws 502.
    for (const [headerName, headerValue] of [
      ["If-None-Match", "W/abc"],
      ["If-None-Match", '"unclosed'],
      ["If-Match", '"a" "b"'],
      ["If-None-Match", '""W/"abc""'],
      ["If-None-Match", '"W/\\"abc\\""'],
      ["If-Unmodified-Since", "1"],
    ] as const) {
      let seenMalformedOptions: R2GetOptions | undefined;
      const malformedRes = await worker.fetch(
        new Request(`${BASE_URL}/mageknight/v1/assets/atlas.json`, {
          headers: { [headerName]: headerValue },
        }),
        makeEnv({
          get: async (_key, options) => {
            seenMalformedOptions = options;
            return makeR2Object({ body: '{"ok":true}' });
          },
        }),
      );
      expect(seenMalformedOptions?.onlyIf).toBeUndefined();
      expect(malformedRes.status).toBe(200);
    }

    // Invalid If-Match is stripped while valid If-None-Match is still forwarded.
    let seenMixedOptions: R2GetOptions | undefined;
    const mixedRes = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/atlas.json`, {
        headers: {
          "If-Match": "W/abc",
          "If-None-Match": '"etag-123"',
        },
      }),
      makeEnv({
        get: async (_key, options) => {
          seenMixedOptions = options;
          return makeR2Object({ preconditionFailed: true });
        },
      }),
    );
    expect(seenMixedOptions?.onlyIf).toBeInstanceOf(Headers);
    expect((seenMixedOptions?.onlyIf as Headers).get("If-Match")).toBeNull();
    expect((seenMixedOptions?.onlyIf as Headers).get("If-None-Match")).toBe(
      '"etag-123"',
    );
    expect(mixedRes.status).toBe(304);

    const req2 = new Request(`${BASE_URL}/mageknight/v1/assets/atlas.json`, {
      headers: { "If-Match": '"other-etag"' },
    });
    const res2 = await worker.fetch(
      req2,
      makeEnv({
        get: async (_key, options) => {
          seenOptions = options;
          return makeR2Object({ preconditionFailed: true });
        },
      }),
    );
    expect((seenOptions?.onlyIf as Headers).get("If-Match")).toBe(
      '"other-etag"',
    );
    expect(res2.status).toBe(412);

    // Matching If-Match + matching If-None-Match must yield 304, not 412.
    const bothPassIfMatch = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/atlas.json`, {
        headers: {
          "If-Match": '"etag-123"',
          "If-None-Match": '"etag-123"',
        },
      }),
      makeEnv({
        get: async () => makeR2Object({ preconditionFailed: true }),
      }),
    );
    expect(bothPassIfMatch.status).toBe(304);

    // Passing If-Unmodified-Since + matching If-None-Match must yield 304, not 412.
    const unmodifiedAndNoneMatch = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/atlas.json`, {
        headers: {
          "If-Unmodified-Since": DEFAULT_UPLOADED.toUTCString(),
          "If-None-Match": '"etag-123"',
        },
      }),
      makeEnv({
        get: async () => makeR2Object({ preconditionFailed: true }),
      }),
    );
    expect(unmodifiedAndNoneMatch.status).toBe(304);

    // If-Match takes precedence over If-Unmodified-Since (RFC 9110 §13.2.2).
    const ifMatchOverridesDate = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/atlas.json`, {
        headers: {
          "If-Match": '"etag-123"',
          "If-Unmodified-Since": "Sat, 19 Dec 2026 00:00:00 GMT",
          "If-None-Match": '"etag-123"',
        },
      }),
      makeEnv({
        get: async () => makeR2Object({ preconditionFailed: true }),
      }),
    );
    expect(ifMatchOverridesDate.status).toBe(304);

    // Weak ETag fails strong If-Match (412) but matches weak If-None-Match (304).
    const weakIfMatch = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/atlas.json`, {
        headers: { "If-Match": 'W/"etag-123"' },
      }),
      makeEnv({
        get: async () => makeR2Object({ preconditionFailed: true }),
      }),
    );
    expect(weakIfMatch.status).toBe(412);

    const weakListIfNoneMatch = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/atlas.json`, {
        headers: { "If-None-Match": '"a,b", W/"etag-123"' },
      }),
      makeEnv({
        get: async () => makeR2Object({ preconditionFailed: true }),
      }),
    );
    expect(weakListIfNoneMatch.status).toBe(304);
  });

  it("forwards Range to R2 only without If-Range and handles partial vs full ranges", async () => {
    let seenOptions: R2GetOptions | undefined;
    const rangeReq = new Request(
      `${BASE_URL}/mageknight/v1/assets/audio/sounds/card_play.wav`,
      { headers: { Range: "bytes=0-3" } },
    );
    const partialRes = await worker.fetch(
      rangeReq,
      makeEnv({
        get: async (_key, options) => {
          seenOptions = options;
          return makeR2Object({
            body: "RIFF",
            size: 100,
            contentType: "audio/wav",
            range: { offset: 0, length: 4 },
          });
        },
      }),
    );
    expect(seenOptions?.onlyIf).toBeUndefined();
    expect(seenOptions?.range).toBe(rangeReq.headers);
    expect(partialRes.status).toBe(206);
    expect(partialRes.headers.get("Content-Range")).toBe("bytes 0-3/100");
    expect(partialRes.headers.get("Content-Length")).toBe("4");
    expect(await partialRes.text()).toBe("RIFF");

    const ifRangeReq = new Request(
      `${BASE_URL}/mageknight/v1/assets/audio/sounds/card_play.wav`,
      { headers: { Range: "bytes=0-3", "If-Range": '"etag-123"' } },
    );
    const ifRangeRes = await worker.fetch(
      ifRangeReq,
      makeEnv({
        get: async (_key, options) => {
          seenOptions = options;
          return makeR2Object({
            body: "FULL",
            size: 4,
            contentType: "audio/wav",
          });
        },
      }),
    );
    expect(seenOptions?.onlyIf).toBeUndefined();
    expect(seenOptions?.range).toBeUndefined();
    expect(ifRangeRes.status).toBe(200);
    expect(ifRangeRes.headers.get("Content-Range")).toBeNull();
    expect(await ifRangeRes.text()).toBe("FULL");

    const fullRangeRes = await worker.fetch(
      new Request(
        `${BASE_URL}/mageknight/v1/assets/audio/sounds/card_play.wav`,
        { headers: { Range: "bytes=0-3" } },
      ),
      makeEnv({
        get: async () =>
          makeR2Object({
            body: "RIFF",
            size: 4,
            contentType: "audio/wav",
            range: { offset: 0, length: 4 },
          }),
      }),
    );
    expect(fullRangeRes.status).toBe(200);
    expect(fullRangeRes.headers.get("Content-Range")).toBeNull();
    expect(fullRangeRes.headers.get("Content-Length")).toBe("4");
  });

  it("returns 416 Range Not Satisfiable when R2 rejects range with (10039)", async () => {
    let seenOptions: R2GetOptions | undefined;
    const req = new Request(
      `${BASE_URL}/mageknight/v1/assets/audio/sounds/card_play.wav`,
      { headers: { Range: "bytes=999999-" } },
    );
    const res = await worker.fetch(
      req,
      makeEnv({
        get: async (_key, options) => {
          seenOptions = options;
          throw new Error("The requested range is not satisfiable (10039)");
        },
        head: async () => makeR2Object({ size: 155106, contentType: "audio/wav" }),
      }),
    );
    expect(seenOptions?.range).toBe(req.headers);
    expect(res.status).toBe(416);
    expect(res.headers.get("Content-Range")).toBe("bytes */155106");
  });

  it("returns 502 JSON on unexpected R2 errors", async () => {
    const originalError = console.error;
    console.error = () => {};
    try {
      const res = await worker.fetch(
        new Request(`${BASE_URL}/mageknight/v1/assets/atlas.json`),
        makeEnv({
          get: async () => {
            throw new Error("boom");
          },
        }),
      );
      expect(res.status).toBe(502);
      expect(await res.json()).toEqual({ error: "Upstream storage error" });
    } finally {
      console.error = originalError;
    }
  });
});
