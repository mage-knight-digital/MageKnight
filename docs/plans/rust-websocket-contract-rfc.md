# RFC: Rust WebSocket contract and legacy cutover

Status: **proposed; maintainer review required**. Issue: [#1220](https://github.com/mage-knight-digital/MageKnight/issues/1220). File implementation issues after the design is approved. There is no production deployment or user population today; deployment compatibility is a prerequisite for the first public release, not part of the immediate type-generation work.

## Recommended decisions

| Question | Recommendation |
| --- | --- |
| Wire authority | Rust serde defines `mk-server` envelopes and public `mk-types` payloads. Preserve today's casing, enum representations, and omission behavior. |
| Type generation | Use `ts-rs` 12.0.1 with `with_large_int("number")`, subject to the adoption gate below. Replace the handwritten client declarations with generated types. |
| Runtime validation | Keep the decoder shallow, validate the boundary and safety-critical fields, and fail closed on unknown mandatory actions. |
| Replay | Keep its separate envelope and shared state/event payloads; preserve browser and Python consumers and supported historical artifacts. |
| CI and retirement | Require deterministic generation, a generated-output drift check, and Rust fixture coverage; inventory consumers before retiring the legacy schemas and version guard. |
| First public deployment | Ship exact-version compatibility and matched client/server deployment in the first client real users load; see the deferred policy below. |

The handwritten `packages/client/src/rust/types.ts` has already drifted: `PayHeroesAssaultInfluence` is a Rust unit variant but is typed as an object, while `BeginPeacefulMomentHealing` and `ApplyBlockBoost` are missing. Generated types should remove this duplication and cover all actual action variants.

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

The fixture also sends the selected action and the unit variant `"SubsetConfirm"`, records a later `pending: null`, errors, `pong`, and lobby frames, and normalizes generated room and session credentials. `decodeServerMessage.ts` checks discriminants, selected snapshot containers, opaque action token shapes, event type strings, lobby fields, and safe integer epochs, but not the entire snapshot. Invalid frames are reported and dropped. Unknown mandatory actions must not enable guessed actions. Server serde, epoch, acting-player, and legal-action checks remain authoritative. The [legacy TypeScript protocol page](../reference/websocket-protocol.md) describes a different protocol.

## Generator evidence and adoption gate

Bounded local experiments compared `ts-rs` 12.0.1 with `Config::with_large_int("number")` against Schemars 1.2.2 serialization schemas and Ajv 8.17.1. On mirrored subsets, configured ts-rs accepted seven valid examples and rejected four malformed examples and two explicit-null cases. Schemars/Ajv accepted the seven valid examples, rejected the same malformed examples, and accepted two explicit-null fields serde omits on output. The schema-to-TypeScript pipeline, browser bundle size, and CSP cost were not measured. Prefer ts-rs for direct TypeScript generation, subject to full-graph validation; generated types alone do not validate JSON at runtime.

A second probe compared selected actual Rust serialization and deserialization with matching ts-rs-derived mirrors. Defaulted, skipped vectors, maps, and booleans generated as optional; `#[ts(optional)]` did not compile on a non-`Option` vector. Defaulted inbound options needed separate input handling to accept both omission and null. A transparent ID generated as a string, but ts-rs warned that it ignored serde `transparent`; maps, externally tagged variants, and tuple vectors matched the selected examples. TypeScript numbers do not enforce safe-integer bounds, and generated output types can over-approximate explicit null.

The adoption gate must cover the skipped-field gap. In `packages/engine-rs/crates/mk-types/src/events.rs`, 16 of 22 fields with `skip_serializing_if` lack `serde(default)`; `dieId` in `packages/engine-rs/crates/mk-types/src/legal_action.rs:22` has the same pattern. In the tested ts-rs behavior these fields generate as required `T | null`, although Rust omits them, so valid frames can fail typechecking (as with `cardPlayed` in the first spike). Evaluate adding `#[serde(default)]`, which preserves serialization, or an appropriate `#[ts(optional)]` on `Option` fields, and check generated declarations against actual fixture frames.

Before adoption, generate the complete public graph and test nested variants, omission and null in each direction, redacted views, and all action variants against actual Rust serialization. Resolve the `serde(transparent)` ID warning without suppressing diagnostics, using a supported mapping or public DTO/trait implementation verified against serialization. Keep maintained deterministic generation and tests in the workspace and CI; the temporary comparison crate was removed, and these selected probes do not establish full-contract parity.

## Replay, CI, and legacy retirement

Replay artifacts have a **separate envelope and lifecycle**, but reuse live `ClientGameState` and `GameEvent` payload shapes. The Python native runner constructs `state_update` entries from `engine.client_state_json()` and `events_json()` (`packages/python-sdk/src/mage_knight_sdk/sim/native_runner.py`); Python viewer indexes in `viewer/states_index.py` and `viewer/ndjson_index.py` consume artifacts, as does browser `packages/client/src/context/ReplayProvider.tsx`. Changes to shared payloads, a DTO split, or casing can affect all three. Test old and new artifacts through browser and Python consumers before changing shared payloads. If an artifact version is introduced, version it independently from the socket and provide adapters/fixtures for supported old formats. Preserve current explicit rejection of legacy TypeScript-engine and lightweight evaluation artifacts and existing unknown-event behavior.

The Rust CI job produces `MK_WS_CONTRACT_FIXTURE` and `RustGameConnection.test.ts` consumes it, but normal client tests skip the fixture test when the variable is unset. Add `MK_REQUIRE_WS_CONTRACT_FIXTURE=1` to the dedicated Rust/TypeScript contract job and fail that job when the fixture is missing; ordinary local and `build-and-lint` client tests remain runnable without it. Widen the path filter to cover every producer, consumer and generator input, including `packages/client/src/context/ReplayProvider.tsx`, generated types, their generator configuration, and the workflow itself. Generate public TypeScript deterministically, check for drift, typecheck consumers, and test actual Rust frames and action round trips.

`packages/shared` still generates deep and network schemas during normal builds, and `check:network-version` protects the legacy TypeScript protocol rather than Rust messages. #1216 is closed, but that does not complete this cutover. Inventory imports, builds, replay, and external consumers; migrate supported consumers, then remove the shared deep/network schemas and `check:network-version`. The deterministic generated-output drift check and required fixture replace that legacy guard; they are not a protocol-version guard.

## Before first public deployment

Ship this policy in the **first client real users load**: already-open tabs cannot be retrofitted, so implementing it first avoids legacy-protocol handling. Use one exact integer `PROTOCOL_VERSION`; the server rejects mismatches with refresh text in the WebSocket 1008 close reason, since the client does not always display an earlier error frame. The client fails closed without a matching acknowledgment and does not automatically reconnect. Deploy client and server as a matched pair, and serve `index.html` with `Cache-Control: no-cache` so a refresh loads the new build. Today separate build jobs publish `:latest` images that the VM polls independently. The Hetzner module ignores changes to `user_data`, and its bootstrap Compose file renders fixed `:latest` images; an implementation must account for both on existing VMs.

## Independently deliverable action flows

Existing exact legal tokens can be dispatched on the current wire without waiting for type generation; #1242 was delivered this way, and #1254 can proceed where public tokens already carry the data. Do not make all of #1230 depend on this RFC.

Circlet's `selection_index` needs an owner-visible mapping to `available_skills`; coordinate with #1224 before adding one, and test filtering, ordering, and opponent redaction. Verify Tome of All Spells' phase and index mapping before exposing its corresponding owner-visible data. These can ship as narrow current-wire changes.

## Follow-up slices

After maintainer approval, file separate issues for:

1. ts-rs generation replacing `types.ts`, the skipped-field/default fix, deterministic drift checking, and the required fixture test.
2. Consumer inventory and retirement of the legacy shared deep/network schemas and `check:network-version`.
3. Missing per-viewer choice data for Circlet and Tome, coordinated with #1224.
4. Deferred deployment compatibility, due before the first public deployment.
5. A future RFC for saved sessions and save-format compatibility.

## Non-goals and future work

Games surviving a deploy are outside this RFC: sessions are in memory, so each server deploy ends games in progress. `GameState` already derives `Serialize` and `Deserialize`, making saved sessions feasible, but saved games would need to load across engine versions. That compatibility problem needs its own RFC before there are players.
