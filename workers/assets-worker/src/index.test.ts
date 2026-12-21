import { describe, expect, it } from "bun:test";
import worker from "./index";

const BASE_URL = "https://mageknight-assets.eshaffer321.workers.dev";

interface MockObjectOptions {
  body?: string;
  size?: number;
  etag?: string;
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

  it("rejects paths outside the allowed prefix and traversal attempts", async () => {
    const outside = await worker.fetch(
      new Request(`${BASE_URL}/other/file.png`),
      makeEnv(),
    );
    expect(outside.status).toBe(404);

    const encodedTraversal = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/%2e%2e/secret.txt`),
      makeEnv(),
    );
    expect(encodedTraversal.status).toBe(404);

    const encodedSlash = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/foo%2fbar.png`),
      makeEnv(),
    );
    expect(encodedSlash.status).toBe(400);

    const encodedBackslash = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/foo%5cbar.png`),
      makeEnv(),
    );
    expect(encodedBackslash.status).toBe(400);

    const badEncoding = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/%E0%A4%A`),
      makeEnv(),
    );
    expect(badEncoding.status).toBe(400);

    const emptyAsset = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/`),
      makeEnv(),
    );
    expect(emptyAsset.status).toBe(404);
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

  it("serves HEAD requests using bucket.head()", async () => {
    let calledGet = false;
    let calledHead = false;
    const res = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/tiles/starting_a.png`, {
        method: "HEAD",
      }),
      makeEnv({
        get: async () => {
          calledGet = true;
          return null;
        },
        head: async () => {
          calledHead = true;
          return makeR2Object({ size: 96902, contentType: "image/webp" });
        },
      }),
    );
    expect(calledHead).toBe(true);
    expect(calledGet).toBe(false);
    expect(res.status).toBe(200);
    expect(res.headers.get("Content-Length")).toBe("96902");
    expect(res.headers.get("Content-Type")).toBe("image/webp");
  });

  it("returns 304 when If-None-Match precondition fails", async () => {
    const res = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/atlas.json`, {
        headers: { "If-None-Match": '"etag-123"' },
      }),
      makeEnv({
        get: async () => makeR2Object({ preconditionFailed: true }),
      }),
    );
    expect(res.status).toBe(304);
    expect(res.headers.get("ETag")).toBe('"etag-123"');
  });

  it("returns 412 when If-Match precondition fails", async () => {
    const res = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/atlas.json`, {
        headers: { "If-Match": '"other-etag"' },
      }),
      makeEnv({
        get: async () => makeR2Object({ preconditionFailed: true }),
      }),
    );
    expect(res.status).toBe(412);
  });

  it("returns 206 Partial Content for valid byte range requests", async () => {
    const res = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/audio/sounds/card_play.wav`, {
        headers: { Range: "bytes=0-3" },
      }),
      makeEnv({
        get: async () =>
          makeR2Object({
            body: "RIFF",
            size: 100,
            contentType: "audio/wav",
            range: { offset: 0, length: 4 },
          }),
      }),
    );
    expect(res.status).toBe(206);
    expect(res.headers.get("Content-Range")).toBe("bytes 0-3/100");
    expect(res.headers.get("Content-Length")).toBe("4");
    expect(await res.text()).toBe("RIFF");
  });

  it("returns 416 Range Not Satisfiable when R2 rejects range with (10039)", async () => {
    const res = await worker.fetch(
      new Request(`${BASE_URL}/mageknight/v1/assets/audio/sounds/card_play.wav`, {
        headers: { Range: "bytes=999999-" },
      }),
      makeEnv({
        get: async () => {
          throw new Error("The requested range is not satisfiable (10039)");
        },
        head: async () => makeR2Object({ size: 155106, contentType: "audio/wav" }),
      }),
    );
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
