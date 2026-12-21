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
      prefix: "/mageknight/v1/assets/",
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
    expect(
      resolveAssetKey("/mageknight/v1/assets/tiles/starting_a.png"),
    ).toEqual({
      ok: true,
      key: "mageknight/v1/assets/tiles/starting_a.png",
    });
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
  });

  it("forwards onlyIf to R2 and evaluates precondition precedence for 304 vs 412", async () => {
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
    expect(seenOptions?.onlyIf).toBe(req1.headers);
    expect(seenOptions?.range).toBeUndefined();
    expect(res1.status).toBe(304);
    expect(res1.headers.get("ETag")).toBe('"etag-123"');
    expect(res1.headers.get("Last-Modified")).toBe(
      DEFAULT_UPLOADED.toUTCString(),
    );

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
    expect(seenOptions?.onlyIf).toBe(req2.headers);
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
    expect(seenOptions?.onlyIf).toBe(rangeReq.headers);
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
    expect(seenOptions?.onlyIf).toBe(ifRangeReq.headers);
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
