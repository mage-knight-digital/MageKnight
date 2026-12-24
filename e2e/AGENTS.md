# Playwright E2E — AGENTS.md

Scoped commands and invariants for the Playwright end-to-end test suite (`e2e/`, Node 22.x LTS).

## Build Prerequisites & Run Commands

```bash
bun e2e/src/assets.ts verify packages/client/public/assets
bun run --filter @mage-knight/shared build
MK_CLIENT_OUT_DIR=dist-e2e MK_E2E_BRIDGE=1 MK_ASSETS_BASE_URL=/assets MK_RUST_SERVER_URL=ws://invalid.invalid/ws bun run --filter @mage-knight/client build
cargo build --release --locked -p mk-server --bin mk-server --manifest-path packages/engine-rs/Cargo.toml
bun run typecheck:e2e
node e2e/tests/harness-checks.mjs
node ./node_modules/.bin/playwright install chromium
bun run test:e2e

# Targeted / debug / 20-repeat flake soak
node ./node_modules/.bin/playwright test -c e2e/playwright.config.ts e2e/tests/multiplayer-lobby-startup.spec.ts
node ./node_modules/.bin/playwright test -c e2e/playwright.config.ts --headed
node ./node_modules/.bin/playwright test -c e2e/playwright.config.ts --debug
node ./node_modules/.bin/playwright test -c e2e/playwright.config.ts --repeat-each=20 --retries=0 --fail-on-flaky-tests
```

## Critical Invariants & Gotchas

- **Production bundle isolation (`__MK_E2E__` gate):** `packages/client/build.ts` gates the E2E bridge behind `MK_E2E_BRIDGE=1` (defining `__MK_E2E__`) into `MK_CLIENT_OUT_DIR=dist-e2e`. Ordinary `dist` builds must contain **zero** `__MK_E2E__`, `__mkE2E__`, or `mk-e2e-bridge` references (enforced by `scripts/check-client-production-bundle.sh`).
- **Token redaction:** Never log raw `sessionToken`, `sessionId`, `abandonSessionToken`, or `abandonSessionId`, and never return them across Playwright IPC. Scrub URLs, errors, and WS frames via `e2e/src/networkObserver.ts` (`attachNetworkObserver`, `redactUrl`, `redactSensitiveText`), and assert credential identity using SHA-256 prefixes only.
- **Two-player teardown order:** `twoPlayerSession` (`e2e/src/fixtures.ts`) shares one `mk-server` and `staticServer` across two isolated Chromium contexts; always close `contextB` then `contextA` before server teardown via `finalizeTwoPlayerSession`.
- **Ubuntu 26.04 runners:** Playwright `1.58.2` requires `PLAYWRIGHT_HOST_PLATFORM_OVERRIDE=ubuntu24.04-x64`.
