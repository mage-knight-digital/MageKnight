# Rust Engine — AGENTS.md

Scoped invariants for the primary Mage Knight Rust engine workspace (`packages/engine-rs/`). Keep this file concise; put game/expansion rules in `docs/reference/` and rustdoc.

## Workspace Layout & Dependency Flow

8 crates + 3 binaries (`tools/mk-cli`, `tools/mk-server`, `tools/mk-combat-search`):

```text
mk-types → mk-data → mk-engine → mk-features → mk-env → mk-python
                                        └─→ mk-adapter ←─ rl-core
```

- **Build/test quirk:** `mk-python` is a PyO3 `cdylib` and won't build a standalone test binary without `.venv`/maturin — pass `--workspace --exclude mk-python` (or run root `bun run test:fast` / `bun run test`).
- **`mk-server` dev fixtures:** `dev_launch_fixture` and raw JSON `scenario` loading require `MK_DEV_DEBUG=1` plus a debug build or `--features dev-debug`.
- **Property testing:** `proptest` is available as a workspace dev-dependency.

## Core Invariants & Gotchas

- **Determinism:** Use `BTreeMap` everywhere instead of `HashMap` wherever iteration order can affect state, actions, or serialization. Thread all randomness explicitly through `RngState` (Mulberry32, `state.rng = new_rng`).
- **Action pipeline & untrusted input:** Untrusted external inputs (`mk-server`) must enter via `apply_checked_action()` (validates `action_epoch` and current legality) before delegating to `apply_legal_action()`. Maintain strict parity between `legal_actions/` enumeration and `action_pipeline/` execution, and validate transactions before mutating `GameState` or `UndoStack`.
- **Undo stack:** Call `save()` for reversible actions and `set_checkpoint()` for irreversible transitions (tile reveals, hidden draws, RNG, conquest). Restore via `restore_preserving_epoch()` / `restore_next_epoch()` so `action_epoch` stays strictly monotonic. Classify every action exhaustively in `action_pipeline/undo_policy.rs`.
- **Effect queue & continuations:** `EffectQueue` (`mk-engine/src/effect_queue/`) is `VecDeque`-based (non-recursive). When resolution pauses on a choice or pending prompt, remaining queue entries must be preserved as a source-attributed continuation (`PendingQueue` owns single blocking `ActivePending` + accumulating `DeferredPending`) so nested effects resolve before the saved continuation.
- **State representation:** `GameState.combat` is `Option<Box<CombatState>>` (large, uncommon path). Bounded collections (`units`, `banners`) use `ArrayVec`; unbounded collections (`kept_enemy_tokens`) use `Vec`. Entity IDs use branded newtypes (`define_id!`) and `mk_data` constants (No Magic Strings).
- **Non-player actors & multi-participant routing:** `DummyPlayer` (`DUMMY_PLAYER_ID`) and General Volkare (`VOLKARE_ACTOR_ID`) occupy `turn_order` without a `PlayerState` — never assume an actor ID maps to a `PlayerState`. Route active/interactive player resolution through `legal_actions::{turn_owner_player_id, active_player_id, interactive_player_id}` (required for Cooperative Assault and Volkare attack interruptions).
- **Free actions:** `apply_use_skill()` and `UseFactionToken` must not set `HAS_TAKEN_ACTION` or `PLAYED_CARD_FROM_HAND`.
- **Borrow-checker pattern:** For effects that both read and mutate `GameState`, split into three phases: collect read-only → process draws → apply mutations.

## References

- **Card effects guide:** `docs/design/adding-new-card-effects.md`
- **Rules & expansion specs:** `docs/reference/` (`volkare.md`, `faction-tokens.md`, `enemy-abilities.md`, `sites.md`, `skills.md`, `units.md`, `spells.md`, `artifacts.md`, `tactics.md`)
- **Review invariants:** `.coderabbit/instructions/mk-engine.md`, `.coderabbit/instructions/rust-idioms.md`
