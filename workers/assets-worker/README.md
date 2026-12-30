# Mage Knight Assets Worker

Read-only Cloudflare Worker serving the `mageknight-assets-prod` R2 bucket over
`workers.dev`, without requiring a custom domain.

## Live URL

- Asset base URL (`MK_ASSETS_BASE_URL`):
  `https://mageknight-assets.eshaffer321.workers.dev/mageknight/v3/assets`
- Health check:
  `https://mageknight-assets.eshaffer321.workers.dev/healthz`

## Behavior

- Binds directly to R2 bucket `mageknight-assets-prod` via `ASSETS_BUCKET`.
- Serves only `GET`, `HEAD`, and `OPTIONS` under `/mageknight/v3/assets/`
  (and legacy `/mageknight/v2/assets/` & `/mageknight/v1/assets/` for zero-downtime transition/rollback).
  Rejects traversal attempts, invalid percent-encoding, and non-matching paths.
- Honors stored R2 `Content-Type` metadata first (e.g., `.png` keys stored as
  `image/webp`) and falls back to file-extension MIME types when metadata is
  absent (e.g., `atlas.json`).
- Supports `ETag`, `Last-Modified`, conditional requests on `GET` and `HEAD`
  (`If-None-Match` / `If-Modified-Since` → `304`, `If-Match` /
  `If-Unmodified-Since` → `412`), and byte-range requests (`206` / `416`) for
  audio streaming.
- Restricts CORS to `https://play.mageknightdigital.app` and localhost dev ports
  (`http://localhost:3000`–`3005`, `http://localhost:5173`), always emitting
  `Vary: Origin`.
- Sets `Cache-Control: public, max-age=86400, stale-while-revalidate=604800`
  (Workers Caching is intentionally left off here so `Vary: Origin` CORS
  headers and `206` range responses stay exact without a separate gateway
  entrypoint).
- Enables Workers Logs and Traces (`observability.enabled` and
  `observability.traces.enabled`).

## Commands

Run from `workers/assets-worker/`:

```bash
bunx wrangler types      # Regenerate worker-configuration.d.ts after config changes
bun test                 # Run unit tests
bunx tsc --noEmit        # Type-check against generated Env types
bunx wrangler deploy     # Deploy updates to Cloudflare
```

## Using with the client

Without changing client code, build with `MK_ASSETS_BASE_URL` (the Bun dev server in `packages/client/dev.ts` currently serves local `./public` and does not inject `MK_ASSETS_BASE_URL`):

```bash
bun run --filter @mage-knight/shared build
MK_ASSETS_BASE_URL=https://mageknight-assets.eshaffer321.workers.dev/mageknight/v3/assets \
  bun run --filter @mage-knight/client build
```
