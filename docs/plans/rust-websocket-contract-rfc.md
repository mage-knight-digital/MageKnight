# RFC: Rust WebSocket contract and legacy cutover

Status: **accepted**. Issue: [#1220](https://github.com/mage-knight-digital/MageKnight/issues/1220). Implementation follow-ups were filed after maintainer review; see [Implementation status](#implementation-status). There is no production deployment or user population today. Deployment compatibility is required before the first public release, not as part of type generation.

## Decisions

| Question | Decision |
| --- | --- |
| Wire authority | Rust serde defines `mk-server` envelopes and public `mk-types` payloads. Preserve today's casing, enum representations, and omission behavior. |
| Type generation | Use `ts-rs` 12.0.1 with `with_large_int("number")`, subject to the adoption gate below. Replace handwritten action and legacy shared state declarations with generated wire types. |
| Runtime validation | Keep the decoder shallow, validate the boundary and safety-critical fields, and fail closed on unknown mandatory actions. |
| Replay | Clean-slate `artifact_version: 2` envelope with structured externally-tagged wire `LegalAction` JSON across producers; reject unversioned and debug-string artifacts explicitly at load time. |
| CI and retirement | Require deterministic generation, a generated-output drift check, and Rust fixture coverage; inventory consumers before retiring the legacy schemas and version guard. |
| First public deployment | Ship exact-version compatibility and matched client/server deployment in the first client real users load; see the deferred policy below. |

Before #1341, the handwritten `packages/client/src/rust/types.ts` had drifted from Rust: `PayHeroesAssaultInfluence` is a Rust unit variant but was typed as an object, and `BeginPeacefulMomentHealing` and `ApplyBlockBoost` were missing. Wire types are now generated into `packages/client/src/rust/generated/`, and `types.ts` re-exports them. #1326 then replaced the legacy `@mage-knight/shared` `ClientGameState` and its nested types at all client consumers, removed the `unknown` cast in `packages/client/src/context/GameProvider.tsx`, and retired `packages/shared/src/types/clientState.ts`.

`ClientMessage` and `ServerMessage` in `packages/engine-rs/tools/mk-server/src/protocol.rs` and reachable `ClientGameState`, `GameEvent`, `LegalAction`, and nested types in `mk-types` define the live contract. Internal `GameState` is not automatically public. Continue generating per-viewer projections and preserving hidden-information boundaries.

## Current contract

The WebSocket envelope uses snake_case `type` values; lobby and session fields use camelCase, while state updates contain `legal_actions` and `epoch`. `LegalAction` uses serde's external tags: unit variants are strings and data variants are one-key objects. Event variant names are camelCase but fields such as `player_id` remain snake_case. Keep these representations, including nullable versus omitted fields. Replay and Python consumers are another reason not to rename payloads casually.

This is a **projection of a real seed-42 Rust socket fixture**, not a complete valid frame: it selects three state fields and one offered action, omitting the rest. It comes from `packages/engine-rs/tools/mk-server/src/tests/ws_contract_fixture.rs` and contains no generated credentials.

```json
{
  "type": "state_update",
  "epoch": 0,
  "events": [
    {"type": "gameStarted", "hero": "arythea", "seed": 42},
    {"type": "turnStarted", "player_id": "player_0", "round": 1, "time_of_day": "day"}
  ],
  "legal_actions": [{"SelectTactic": {"tactic_id": "rethink"}}],
  "state": {"round": 1, "roundPhase": "tactics_selection", "currentPlayerId": "player_0"}
}
```

The fixture also sends the selected action and the unit variant `"SubsetConfirm"`, records a later `pending: null`, errors, `pong`, and lobby frames, and normalizes generated room and session credentials. `decodeServerMessage.ts` checks discriminants, selected snapshot containers, opaque action token shapes, event type strings, lobby fields, and safe integer epochs, but not the entire snapshot. Invalid frames are reported and dropped. Unknown mandatory actions must not enable guessed actions. Server serde, epoch, acting-player, and legal-action checks remain authoritative. The retired legacy TypeScript protocol page (`docs/reference/websocket-protocol.md`) described a different protocol.

The retired legacy state (`packages/shared/src/types/clientState.ts`) declared fields Rust does not send: top-level `validActions`; player `pendingChoice`, `pendingRewards`, `pendingGladeWoundChoice`, `pendingDiscard`, `pendingDeepMineChoice`, `pendingUnitMaintenance`, `pendingLevelUpRewards`, and `pendingLevelUps`; and mana-token `source`. Compare against `packages/engine-rs/crates/mk-types/src/client_state.rs`. Other absent fields included unit `attachedBannerId`, `isBondsUnit`, and `manaToken`; kept-enemy `attacks` and `resistances`; offer `commonSkills`; deck-count `regularUnits` and `eliteUnits`; combat-enemy `damageAssigned`; and dummy-player `turnsRemainingMin` and `turnsRemainingMax`. Consumers were removed or adapted rather than inventing values; Rust supplies legal actions separately in the envelope.

## Generator evidence and adoption gate

Bounded local experiments compared `ts-rs` 12.0.1 with `Config::with_large_int("number")` against Schemars 1.2.2 serialization schemas and Ajv 8.17.1. On mirrored subsets, configured ts-rs accepted seven valid examples and rejected four malformed examples and two explicit-null cases. Schemars/Ajv accepted the seven valid examples, rejected the same malformed examples, and accepted two explicit-null fields serde omits on output. The schema-to-TypeScript pipeline, browser bundle size, and CSP cost were not measured. Prefer ts-rs for direct TypeScript generation, subject to full-graph validation; generated types alone do not validate JSON at runtime.

A second probe compared selected actual Rust serialization and deserialization with matching ts-rs-derived mirrors. Defaulted, skipped vectors, maps, and booleans generated as optional; `#[ts(optional)]` did not compile on a non-`Option` vector. Defaulted inbound options needed separate input handling to accept both omission and null. A transparent ID generated as a string, but ts-rs warned that it ignored serde `transparent`; maps, externally tagged variants, and tuple vectors matched the selected examples. TypeScript numbers do not enforce safe-integer bounds, and generated output types can over-approximate explicit null.

As implemented in #1341, the `mk-ts-gen` binary in `mk-server` generates the types. It is gated behind the non-default `ts-export` feature, which enables optional ts-rs derives in `mk-types` with `serde-compat`. CI checks that `mk-python`, `mk-env`, and default `mk-server` builds do not depend on ts-rs. The generator exports explicit roots (`ServerMessage`, `ClientMessage`, and the HTTP request and response types) with `Config::with_large_int("number")`. It does not use `#[ts(export)]` tests that write files as a side effect; [ts-rs supports both approaches](https://docs.rs/ts-rs/12.0.1/ts_rs/). The output is committed because the client image builds without Rust. Regenerate with `bun run generate:rust-types`; CI runs `mk-ts-gen --check` and fails on drift.

The adoption gate covered the skipped-field gap. Before #1341, 16 of the 22 `skip_serializing_if` fields in `packages/engine-rs/crates/mk-types/src/events.rs` lacked `serde(default)`. So did `dieId` in `mk-types/src/legal_action.rs` and `errorCode` in `mk-server/src/protocol.rs`. ts-rs generated these as required `T | null` although Rust omits them, so valid frames could fail typechecking (as `cardPlayed` did in the first spike). #1341 added `#[serde(default)]` and `#[ts(optional)]` to these `Option` fields; use the same pairing for any new skipped `Option` field. Skipped non-`Option` fields (vectors, maps, booleans) need only `#[serde(default)]`, which ts-rs already generates as optional; `#[ts(optional)]` does not compile on them.

#1341 generates the complete public graph from those roots. CI typechecks the client against the generated declarations and decodes actual Rust fixture frames. `define_id!` resolves the `serde(transparent)` warning without suppressing diagnostics: a hand-written `TS` implementation emits each ID as a named `string` alias. The temporary comparison crate was removed; the selected probes above do not by themselves establish full-contract parity.

## Replay, CI, and legacy retirement

Replay artifacts have a **separate envelope and lifecycle** (`artifact_version: 2`, versioned independently from socket `PROTOCOL_VERSION`), reusing live `ClientGameState`, `GameEvent`, and externally-tagged wire `LegalAction` payload shapes. The centralized builders in `packages/python-sdk/src/mage_knight_sdk/sim/reporting.py` (`REPLAY_ARTIFACT_VERSION = 2`, `build_state_update_frame`, `build_replay_artifact`) are reused by `native_runner.py` and `scripts/generate_replays.py --artifact`; Python viewer indexes in `viewer/ndjson_index.py` and `viewer/states_index.py` stream artifacts with `ijson(..., use_float=True)`, reject non-v2/debug-string artifacts explicitly, and summarize wire actions via `summarize_legal_action(action) -> {"type", "detail"?}`; `viewer/replay_converter.py` requires `artifact_version == 2` so `viewer/server.py` re-converts stale non-v2 `.viewer-cache/` entries.

`mk-cli --replay ... --to-artifact` emits `"artifact_version": 2` with serde-serialized `legal_actions: Option<Vec<LegalAction>>`, `chosen_action: Option<LegalAction>`, and `chosen_action_index: Option<usize>` (omitted on frame 0). Because there are no production users or required historical replay artifacts, #1345 supersedes the original dual-format display-only proposal: browser `ReplayProvider.validateReplayArtifact` preserves explicit rejection precedence for lightweight eval replays and legacy TypeScript-engine events, then rejects missing/non-2 `artifact_version` and Rust debug-string actions with `REPLAY_ERROR_UNSUPPORTED_VERSION` and validates v2 payloads via `isWireLegalAction` (moved to `packages/client/src/rust/types.ts`). In replay mode, `GameContext.legalActions` is always `[]` so recorded pre-action candidates never mount live gameplay overlays, while `ReplayContext` exposes read-only `currentLegalActions`, `currentChosenAction`, and `currentChosenActionIndex` for `DebugPanel`'s `ClientStateTab`.

The Rust CI job sets `MK_WS_CONTRACT_FIXTURE`, produces the fixture, and runs `RustGameConnection.test.ts`; the test fails if the specified file is missing. Ordinary client tests skip it when the variable is unset. #1341 widened the job's path filter to cover `packages/shared/**`, `ReplayProvider.tsx`, the client package and TypeScript configuration, and `bun.lock`, in addition to the engine, Python SDK, client wire code, and the workflow. It also added the client typecheck and the generated-output drift check.

`packages/shared` previously generated deep and network schemas during normal builds while `check:network-version` guarded the legacy TypeScript protocol rather than Rust messages. Following the #1216 and #1325 cutover, #1327 inventoried consumers and retired the shared deep/network schemas, `networkProtocol.ts`, `schemaTypes.ts`, `check:network-version`, and the legacy `docs/reference/websocket-protocol.md` page, leaving `@mage-knight/shared` building via `bunup` only. The deterministic generated-output drift check and required fixture are the remaining wire-contract checks; they are not a protocol-version guard.

## Before first public deployment

Tracked in #1329. A **matched client/server deployment is mandatory before real users load the first client**; already-open tabs cannot be retrofitted. Use one exact integer `PROTOCOL_VERSION` (`packages/engine-rs/tools/mk-server/src/protocol.rs`, exported to `packages/client/src/rust/generated/protocolVersion.ts` via `mk-ts-gen`):

- **HTTP bootstrap (`POST /games`, `POST /games/{game_id}/join`)**: The client sends `X-MK-Protocol-Version: <PROTOCOL_VERSION>`, `mk-server` enforces it via `ProtocolVersionCheck` before JSON body parsing or room mutation (returning HTTP `426` `protocol_mismatch` on missing/mismatched headers), and `RoomBootstrapResponse` echoes `protocolVersion` for client defense-in-depth verification. `GET /games/{game_id}`, `/health`, and `/metrics` stay unversioned.
- **WebSocket (`/ws`)**: The client appends `?protocolVersion=<PROTOCOL_VERSION>` via `appendWsQueryParams(...)`; `handle_socket` validates it before attaching to any room or local session (preventing a mismatched reconnect from evicting an active session) and rejects mismatches with `protocol_mismatch` (`ERR_PROTOCOL_MISMATCH` close reason on `Close(1008)` and `MSG_PROTOCOL_MISMATCH` error text). On valid connections, `mk-server` immediately sends `ServerMessage::Hello { protocolVersion }` as frame #1; `RustGameConnection` waits up to `5000` ms for matching `Hello` before emitting `"connected"`, starting heartbeat, or flushing queued outbound messages, and fails closed without auto-reconnect or clearing stored online room credentials if `Hello` is missing, mismatched, or preceded by a non-`Hello`/non-`Error` frame.
- **Matched deploys & caching**: `packages/client/Caddyfile` serves `/`, `/index.html`, and SPA `/game/<id>` routes with `Cache-Control: no-cache` after `try_files`. `.github/workflows/docker.yml` builds immutable `:${sha}` images with `org.opencontainers.image.revision=${sha}` and promotes `:latest` only in a gated `release` job (`mk-client:latest` first, `mk-server:latest` last), while `mage-knight-deploy.sh` pulls and verifies matching revision-labeled `:${rev}` images before updating `/opt/mage-knight/.env` and running Compose. Existing VMs migrate via `scripts/update-hetzner-deploy.sh <ssh-target>`.

After versioning is introduced, increment `PROTOCOL_VERSION` whenever a wire change prevents an old client from safely communicating with a new server, or a new client from safely communicating with an old server. This includes changes to message or action discriminants, field names, types, requiredness, omission or null behavior, encoding, or meaning when the other peer cannot handle them. Adding a variant or field also requires an increment if an existing receiver cannot safely handle it; compatible additions need no increment when both peer directions can handle them. Update the version used by both client and server in the same change. Shared replay payloads retain the separate compatibility requirements above.

Enforce this through PR review: the author identifies wire-visible changes and assesses compatibility in both directions against the base contract, and a reviewer verifies the assessment and requires an increment before approving an incompatible change. Review serializer, deserializer, and behavioral changes as well as generated types; the generated-output drift check does not enforce version increments. This review policy is required with the version handshake before the first public deployment.

Protocol version 2 requires `offers.monasteryAdvancedActions` in every snapshot (#1393). A version 1 server omits that field, so a version 2 client rejects the connection during the handshake. Replay snapshots produced before the field was introduced need to be regenerated.

Protocol version 3 requires `map.hexes[*].ruinsToken` (`ClientRuinsToken | null`) on every hex in every snapshot (#1392). A version 2 server omits that field, so a version 3 client rejects the connection during the handshake. Replay snapshots produced before the field was introduced need to be regenerated.

Protocol version 4 adds `ResolveVolkareAttack` (#489). Older clients cannot respond to the blocking defender prompt. Deploy the server and client together.

## Independently deliverable action flows

Existing exact legal tokens can be dispatched without waiting for type generation. #1242 shipped in #1263, which also changed the wire by adding owner-visible choice data and `viewerPlayerId`; #1254 can proceed where public tokens already carry the data. Do not make all of #1230 depend on this RFC.

Owner-visible choice data for Circlet of Proficiency and Tome of All Spells (#1328) followed the #1224 work and shipped in #1337, independently of type generation.

## Implementation status

| Slice | Issue | Status |
| --- | --- | --- |
| Generate and commit ts-rs wire types; fix skipped-field optionality; add the drift check and fixture coverage | #1325 | Merged in #1341 |
| Migrate client consumers off the legacy shared `ClientGameState` and remove the cast | #1326 | Implemented |
| Inventory consumers; retire the legacy shared deep/network schemas and `check:network-version` | #1327 | Open (implemented in #1354) |
| Per-viewer choice data for Circlet and Tome | #1328 | Merged in #1337 |
| Protocol version check and matched client/server deployment | #1329 | Implemented |
| Clean-slate replay `artifact_version: 2` contract with structured wire `LegalAction` JSON | #1345 | Implemented |
| RFC for saved sessions and save-format compatibility | #1330 | Open |

## Non-goals and future work

Games surviving a deploy are outside this RFC: sessions are in memory, so each server deploy ends games in progress. `GameState` already derives `Serialize` and `Deserialize`, making saved sessions feasible, but saved games would need to load across engine versions. That compatibility problem needs its own RFC (#1330) before there are players.
