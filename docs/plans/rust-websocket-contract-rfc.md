# RFC: Rust WebSocket contract and compatibility cutover

Status: **proposed; maintainer review required**. Issue: [#1220](https://github.com/mage-knight-digital/MageKnight/issues/1220). The wire changes below are proposals, not current behavior. File implementation issues only after this design is approved.

## Recommended decisions

| Question | Recommendation |
| --- | --- |
| Wire authority and casing | Rust serde for `mk-server` envelopes and public `mk-types` payloads. Preserve today's mixed casing and enum representations; do not rename the wire as part of this work. |
| Compatibility | One integer Rust protocol version, initially `1`, matched exactly for HTTP admission and each WebSocket connection. This is distinct from the old TypeScript v1 schema. Increment it for incompatible changes, and require an explicit compatibility assessment even if generated types do not change. |
| Deployment | Support one current protocol, with no legacy codec, version ranges, multi-instance session routing, or automatic fallback. Deploy a matched image pair by commit SHA and test mixed old/new peers. A stale client gets a refresh message and cannot mutate a session. |
| Types and validation | Prefer `ts-rs` 12.0.1 with a number mapping for large integers and explicit optional-field annotations, subject to a full-public-contract test. Keep the existing runtime envelope checks and strengthen validation at fields the UI consumes; do not require whole-snapshot browser schema validation as the first slice. |
| Replays | Version the artifact envelope independently, while acknowledging that its state and event payloads currently share Rust wire types. Preserve accepted historical artifacts and both browser and Python consumers. |
| CI and retirement | Require Rust-produced fixture tests, generated type drift checks, and a version decision for contract changes before retiring the legacy shared schema guard. A generated-type diff alone cannot detect semantic changes. |

`ClientMessage` and `ServerMessage` in `packages/engine-rs/tools/mk-server/src/protocol.rs` and reachable `ClientGameState`, `GameEvent`, `LegalAction`, and nested types in `mk-types` define the live contract. `GameState` and other server-internal state are not automatically public DTOs. Continue generating per-viewer projections and preserve hidden-information boundaries. HTTP room creation and joining are also compatibility boundaries because they mutate room state before the socket connects.

## Current contract and deployment

The WebSocket envelope uses snake_case `type` values; lobby and session fields use camelCase, while state updates contain `legal_actions` and `epoch`. `LegalAction` uses serde's external tags: unit variants are strings and data variants are one-key objects. Event variant names are camelCase but fields such as `player_id` remain snake_case. **Keep these existing representations**, including nullable versus omitted fields, rather than normalizing them. The replay and Python consumers below are another reason to avoid changing payload casing casually.

The following is a **projection of a real seed-42 Rust socket fixture**, not a complete valid frame: it selects three state fields and one of the offered actions, omitting the rest. It comes from `packages/engine-rs/tools/mk-server/src/tests/ws_contract_fixture.rs` and contains no generated credential values.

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

The fixture also sends the selected action and the unit variant `"SubsetConfirm"`, records a later `pending: null`, errors, `pong`, and lobby frames. It normalizes generated room and session credentials. Separate Rust-serialized test cases demonstrate `PlayCardPowered.mana_color: null` and `cardPlayed` with omitted optional fields. `decodeServerMessage.ts` already checks message discriminants, selected snapshot containers, opaque action token shapes, event type strings, lobby fields, and safe integer epochs. It does not deeply validate the whole snapshot. Invalid frames are reported and dropped. The [legacy TypeScript protocol page](../reference/websocket-protocol.md) describes a different protocol.

The checked-in production configuration has one app VM and one `mk-server` container, with sessions held in memory and disconnected local sessions expiring after 15 minutes. A server restart or replacement loses those sessions; a deployment poll that leaves the container unchanged does not necessarily do so. Client and server images are built and pushed by separate jobs, and the deployment currently pulls their `latest` tags independently. A shared commit therefore does **not** ensure an atomic pair or prevent stale browser tabs. See `.github/workflows/docker.yml`, `terraform/modules/hetzner_app/templates/bootstrap.sh.tftpl`, and `local_sessions.rs`. The recommendation below addresses this actual topology rather than requiring distributed session storage.

## Generator comparison

The temporary, reproducible [`websocket-contract-spike/`](websocket-contract-spike/) compares a **mirrored subset**, not the full production graph. It round-trips real fixture action, event, and error examples, and checks selected nullable/omitted cases against the real `mk-types` serializers. The verification uses TypeScript and Ajv from the repository lockfile. Results are for these cases only:

| Candidate | Measured results and limits |
| --- | --- |
| `ts-rs` 12.0.1 with `Config::with_large_int("number")` and `#[ts(optional)]` on omitted fields | Generated declarations accepted seven valid examples and rejected four malformed examples and two explicit-null cases. The default configuration instead produced `bigint` for `u64` and required the omitted fields. The annotations are extra maintenance; audit the actual public fields, not all internal `mk-types` fields. TypeScript `number` is not a safe-integer guarantee. |
| `schemars` 1.2.2 `for_serialize()` plus Ajv 8.17.1 | Generated draft-07 schemas accepted seven valid examples and rejected the same four malformed examples, but accepted explicit null for the two omitted output fields. This is an output over-approximation for these cases; it is not evidence that all serde behavior is wrong. Format checks were disabled, and the schema-to-TypeScript step, runtime size, and CSP impact were not tested. |

The configured ts-rs path is the preferred **initial** choice because it produces the required TypeScript directly and matches this bounded corpus with explicit annotations. That is not proof of full parity or a selection of a browser validator. Before adopting it, generate from the actual public graph, cover nested variants, omit/null behavior, safe integer bounds, private views and both directions, and make annotation drift visible in CI. Use the existing decoder to validate the envelope and safety-critical fields before callbacks; generated types and fixtures cannot validate arbitrary runtime JSON. Expand field validation as consumers need it, rather than adding a deep validator for every state field by default. Unknown mandatory actions must not be guessed or enabled. Schemars remains an option if a broader test exposes unacceptable ts-rs gaps; assess the complete schema-to-TS pipeline and bundle size first. Ajv runtime compilation can require CSP `unsafe-eval`; evaluate standalone generated validators if a schema validator is adopted.

Reproduce from the repository root; generating the fixture requires local TCP access:

```sh
export MK_WS_CONTRACT_FIXTURE=/tmp/mk-ws-contract.json
export MK_SPIKE_DIR=/tmp/mk-ws-spike
cargo test --manifest-path packages/engine-rs/Cargo.toml -p mk-server websocket_contract_fixture
CARGO_TARGET_DIR=/tmp/mk-ws-spike-target cargo run --locked --manifest-path docs/plans/websocket-contract-spike/Cargo.toml
bun install --frozen-lockfile
bun docs/plans/websocket-contract-spike/verify.cjs
```

The spike is a short-lived RFC artifact outside the production workspace and its normal CI/Dependabot coverage. Retain its measured outputs and the commands in this RFC and the source in Git history, and delete the temporary crate when the maintainer accepts the generator decision and the implementation follow-up owns an equivalent maintained fixture check. Until then, rerun it when changing this comparison; it is not a production drift guard.

## Exact-version admission and rollout

Use a single `PROTOCOL_VERSION: u32 = 1` for the new Rust contract, with exact matching. HTTP uses an `X-MK-Protocol-Version` header, avoiding any change to request JSON; note that `JoinGameRequest` currently denies unknown JSON fields. Before `POST /games` or `/games/{id}/join`, a new client checks a read-only same-origin protocol endpoint and proceeds only if the response has its exact version. The versioned server independently validates the header **before** creating a room, reserving a slot, or issuing a token. Missing or mismatched versions get an existing-shape HTTP error with actionable refresh text and no mutation. An old server can ignore the header, so an absent or unrecognized preflight must fail closed, without attempting the POST.

The browser WebSocket API cannot set that custom header. Accept the socket and require a first `hello` frame with the exact version before `new_game`, resume, room attachment, or any gameplay command. New online clients supply their existing room credentials with or after this validated hello; do not log them or add them to new URLs. The current server attaches online sessions immediately from URL query parameters, so implementation must **move that attachment after admission**. An old online client can open a socket and send no first message; detect its legacy query-based attachment at connect time and send an old-envelope error followed by close code `1008` and a short `Refresh the page to update` close reason before attaching. For an old local client, reject its first unversioned message the same way. A handshake timeout covers idle sockets. Test that neither rejection allocates, attaches, supersedes another connection, or processes actions.

Lobby and game readiness are separate. After a versioned online attach and a validated authoritative lobby update, permit `select_hero`; do not wait for the game snapshot or startup deadlocks. After a game starts or resumes, keep gameplay actions and undo gated until a valid authoritative state update has been applied. On disconnect, renegotiate and reattach, then gate lobby or gameplay on the appropriate fresh update. A mismatch is terminal and must not trigger reconnect loops or silently start a new game. For updated clients, preserve resumable credentials on mismatch; the current old local client clears them on a policy close, so do not promise otherwise for stale tabs. Ensure the **close reason itself**, not only the error frame, gives the refresh instruction, and test old local, hotseat, lobby and online UI paths.

Deploy the version-aware server and matching client as a pair pinned to the same commit SHA **after both images are available**, with the server updated first. Old tabs receive the legacy-shaped refresh error; a new client reaching an old server fails its preflight rather than creating a room. Do not use separate `latest` pulls as proof that both images match. Test old client/new server, new client/old server, both matched, HTTP-before-WebSocket ordering, lobby reconnect, and a version mismatch during resume. The preflight and POST are separate requests: because an old server ignores the header, a rollback to an unversioned server between them cannot be made atomic by the client. Operationally prevent that rollback while a new client is served, or block mutation traffic during rollback; if this restriction cannot be enforced, a stronger server-side rollout mechanism must be designed before release. A restarted server loses its in-memory sessions; show the existing session-lost outcome and require a new game instead of promising state recovery.

A version bump is required for incompatible payload or semantic changes. Additive fields are safe only when the particular receiver is tested to ignore them; do not assume that for every request or every enum. A new mandatory action or a changed meaning is incompatible even when generated types do not change. Unknown required choices, malformed snapshots, invalid epochs, or unsupported semantic variants must not enable guessed actions. Server serde, epoch, acting-player and legal-action checks remain authoritative.

## Replay, CI, and retirement

Replay artifacts have a **separate envelope and lifecycle**, but reuse live `ClientGameState` and `GameEvent` payload shapes. The Python native runner constructs `state_update` entries from `engine.client_state_json()` and `events_json()` (`packages/python-sdk/src/mage_knight_sdk/sim/native_runner.py`); Python viewer indexes in `viewer/states_index.py` and `viewer/ndjson_index.py` consume artifacts, as does browser `packages/client/src/context/ReplayProvider.tsx`. Changes to shared payloads, a DTO split, or casing can therefore affect all three. Test old and new artifacts through the browser and Python consumers before changing shared payloads. The current artifact is unversioned: if a replay version is introduced, version it separately from the socket and provide adapters/fixtures for supported old formats. Preserve the existing explicit rejection of legacy TypeScript-engine and lightweight evaluation artifacts and the existing unknown-event behavior.

The Rust CI job produces `MK_WS_CONTRACT_FIXTURE` and `RustGameConnection.test.ts` consumes it, but the client test skips the cross-language fixture when the variable is unset. Make the dedicated CI check fail when the fixture is missing and widen path filters to every producer, consumer, and generator input. Generate public TS deterministically, typecheck consumers, check a clean generated diff, test actual Rust frames and action round trips, and cover old/new admission and replay compatibility. CI should require a protocol-version bump **or a reviewed, explicit no-wire-impact classification** when generated wire output changes; a manual compatibility review is still needed for semantic changes that do not alter generated output.

`packages/shared` still generates deep and network schemas during normal builds, and `check:network-version` guards the legacy TS protocol rather than Rust messages. #1216 is closed, but that does not complete this cutover. Inventory imports, builds, replay, and external consumers; replace the legacy guard only after the live-wire checks and supported replacements exist, then remove obsolete build steps, schemas, and documentation in a separate slice.

## Independently deliverable action flows and follow-ups

Existing exact legal tokens can be dispatched on the current wire without waiting for type generation; #1242 was delivered this way, and #1254 can proceed where public tokens already carry the data. Do not make all of #1230 depend on this RFC. Circlet's `selection_index` needs an owner-visible mapping to `available_skills`; coordinate with #1224 before adding one, and test filtering, ordering, and opponent redaction. Verify Tome of All Spells' phase and index mapping before exposing its corresponding owner-visible data. These are narrow current-wire changes, subject to compatibility review.

After maintainer approval, file separate slices for: (1) live Rust fixture and public type-generation coverage, including deciding whether ts-rs meets the full parity gate; (2) exact-version HTTP/socket admission, mismatch UX, and matched-image rollout; (3) missing choice data where needed; and (4) replay/build consumer migration and legacy guard retirement. Each slice should preserve working browser, replay and training paths independently.
