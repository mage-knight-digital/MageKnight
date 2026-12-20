# Rust Engine — Agent Context

This is the primary Mage Knight game engine, a ground-up Rust implementation. The original TypeScript engine (`packages/core`, `packages/shared`, `packages/server`) is deprecated.

## Quick Start

```bash
cd packages/engine-rs
cargo check    # Verify compilation
cargo test     # Run all tests (~2300 tests)
cargo clippy   # Lint
```

## Architecture: 8-Crate Workspace + 3 Tool Binaries

```
packages/engine-rs/
  Cargo.toml              # Workspace root
  crates/
    rl-core/              # Generic vectorized RL framework for turn-based games
    mk-types/             # Core types, zero deps beyond serde
    mk-data/              # Static card/enemy/unit/skill data
    mk-engine/            # Game logic (validate, execute, effects, legal actions)
    mk-features/          # RL feature extraction (state/action encoding)
    mk-adapter/           # Mage Knight adapter implementing rl-core traits
    mk-env/               # Vectorized environment (Rayon parallelism)
    mk-python/            # PyO3 bindings (#[pymodule])
  tools/
    mk-cli/               # CLI game runner (random/human play modes)
    mk-server/            # WebSocket server for client communication
    mk-combat-search/     # Exhaustive combat tree search benchmark (DFS vs MCTS)
```

### Crate Dependency Graph

```
mk-types → mk-data → mk-engine → mk-features → mk-env → mk-python
                                        └─→ mk-adapter ←─ rl-core
```

## Current Status

**2300+ tests** across all crates.

All core game systems are implemented:
- 120+ card definitions (basic actions, advanced actions, artifacts, spells)
- 31 unit definitions with 16 ability variants
- 72 enemy definitions
- 70 skill definitions (see Epic #1429 for remaining skill audit items)
- 25/25 artifact cards
- 4-phase combat system with city defender bonuses
- Site interactions (commerce, monastery, ruins, cities)
- Cooperative assaults (multiplayer)
- RL feature encoding with PyO3 bindings
- Solo mode with dummy player
- Combat oracle (exhaustive search for optimal combat resolution)

### mk-types Module Guide

| Module | What's in it |
|--------|-------------|
| `ids.rs` | 13 ID newtypes via `define_id!` macro (CardId, SkillId, UnitId, EnemyId, etc.) |
| `enums.rs` | All game enums (ManaColor, Element, Terrain + `ALL_TERRAINS`/`Terrain::as_str`, GamePhase, CombatPhase, Hero, EnemyColor + `ALL_ENEMY_COLORS`, SiteType + `ALL_SITE_TYPES`/`SiteType::as_str`, TileId, etc.) |
| `hex.rs` | HexCoord {q,r}, HexDirection, HexEdge (canonicalized wall/edge pair), `rotate_hex_offset()`, tile placement offsets |
| `legal_action.rs` | Executable `LegalAction` enum and payload types, including `ManaSourceInfo` and `LegalAction::ResolveVolkareAttack` |
| `state.rs` | GameState, PlayerState, CombatState, MapState (`walls`), VolkareState (`VOLKARE_ACTOR_ID`, `VolkareMovementMode`, `VolkareArmyState`, `deed_deck`/`deed_discard`), PlayerFlags bitfield (24 bools → u32, including `IS_OUT_OF_TURN_LIMITED_COMBAT` and `TOOK_TURN_IN_ADVANCE`) |
| `pending.rs` | ActivePending (29 variants including `ActivePending::VolkareAttack`, `ActivePending::ChallengeRampagingSelection`, `ActivePending::PursuitMoveChoice`, and `ActivePending::ControlOverOffers`) + DeferredPending (4 variants) + PendingQueue |
| `effect.rs` | EffectType enum (100+ discriminants), CardEffect enum, EffectCondition, ScalingFactor |
| `modifier.rs` | ModifierEffect union (50+ variants), ActiveModifier, ModifierDuration/Scope/Source, RuleOverride (21 variants) |
| `rng.rs` | RngState + Mulberry32 PRNG (parity-verified against TS), shuffle, random_int, random_index |

### mk-engine Module Guide

| Module | What's in it |
|--------|-------------|
| `effect_queue/` | EffectQueue (VecDeque-based), all atomic resolvers, Compound/Choice/Conditional/Scaling handlers, `resolve_pending_choice()`, is_resolvable filter |
| `setup.rs` | `create_solo_game()`, `create_mana_source()`, `create_player()`, `place_starting_tile()` |
| `card_play.rs` | `play_card(basic/powered)`, `play_card_sideways()`, `consume_mana_payment()` (token > gold > crystal priority) |
| `movement.rs` | `evaluate_move_entry()`, `evaluate_move_step()`, `has_wall_between()`, `execute_move()`, `execute_explore()`, `execute_explore_with_params()`, `roll_tile_rotation()`, terrain costs, provocation, tile placement |
| `mana.rs` | `reroll_die()`, `return_die_without_reroll()`, `return_player_dice()`, `gain_crystal()`, depletion rules |
| `end_turn.rs` | `end_turn()`, `process_card_flow()`, `reset_player_turn()`, `advance_turn()`, `EndTurnResult::VolkareInteraction` for interrupted turns, `cleanup_limited_combat_turn()`, `end_round()` / `end_round_with_offer_choices()` (solo Control Over the Offers + dummy AA double-pop fix), level-up processing, end-turn artifact steps |
| `legal_actions/` | `get_legal_actions()` top-level dispatch, card playability, move targets, combat actions, site interactions, rewards |
| `action_pipeline/` | `apply_legal_action()` dispatch (`mod.rs`), event synthesis & state-delta diffing (`event_synthesis.rs`), exhaustive error-safe undo classification (`undo_policy.rs`), and domain handlers (`choices`, `combat_actions`, `combat_end`, `conversions`, `sites`, `tactics`, `turn_flow`, `units`) |
| `combat/` | Combat resolution, city bonuses, elemental calculations, enemy abilities |
| `undo.rs` | `UndoStack` (snapshot-based): `save`, monotonic-epoch `restore_preserving_epoch` / `restore_next_epoch`, `peek_snapshot`, `set_checkpoint`, `clear` |
| `volkare.rs` | Volkare lifecycle (`spawn_volkare`, `set_volkare_position`, `remove_volkare_from_map`), mana die (`roll_volkare_mana_die`), `execute_volkare_move()`, Deed Deck & turn prelude (`VolkareDeckConfig`, `compose_volkare_deed_deck`, `init_volkare_deed_deck`, `classify_volkare_card`, `flip_volkare_card`, `reroll_volkare_matching_source_die`, `resolve_volkare_card_prelude`, `VolkareTurnDirective`), `execute_volkare_turn()`, `initiate_volkare_attack()`, `PendingVolkareAttack`, `on_volkare_attack_finished()` |
| `volkare_army.rs` | Volkare army creation (`create_volkare_army`), reinforcement (`add_volkare_army_token`), reveal (`reveal_all_volkare_tokens`, `reveal_volkare_token`), and client projection (`to_client_volkare_army`) |

### mk-data Module Guide

| Module | What's in it |
|--------|-------------|
| `cards.rs` | Basic actions (by color), advanced actions, artifact cards, spell definitions, `all_card_ids()` (feeding `mk-features::vocab`) |
| `heroes.rs` | Standard deck, per-hero replacements, `build_starting_deck()`, `select_unused_hero()`, starting stats |
| `tiles.rs` | Tile hex layouts (starting, countryside, core), portals, rampaging enemies |
| `enemies.rs` | 72 enemy definitions with abilities, resistances, attacks, `all_enemy_ids()` |
| `units.rs` | 31 unit definitions with recruitment costs, abilities, activation effects, `all_unit_ids()` |
| `skills.rs` | 70 skill definitions with passive modifiers, effects, interactive behavior, `all_skill_ids()` |
| `site_properties.rs` | Site types, combat contexts, reward mappings |
| `ruins_tokens.rs` | 15 ruins token definitions (altars + enemy encounters) |
| `levels.rs` | Fame thresholds, level stats (armor, hand limit, command slots) |
| `tactics.rs` | Day/night tactic IDs, `all_tactic_ids()`, and effects |
| `volkare_army.rs` | General Volkare Clix Base army counts (`4..=15`) and balanced scaling above `15` |

## Key Design Decisions

### 1. Deterministic Containers
- **BTreeMap** everywhere instead of HashMap (deterministic iteration order)
- ManaColor derives `PartialOrd + Ord` for use as BTreeMap key

### 2. Consolidated Pending State
The TS `Player` had 20+ separate `pending*` Option fields. In Rust these are consolidated into:
- `ActivePending` — single blocking resolution (one at a time)
- `DeferredPending` — entries that accumulate (rewards, level-ups, fame trackers)
- `PendingQueue` — owns both, with `has_active()`, `is_empty()` helpers

### 3. PlayerFlags Bitfield
24 boolean fields packed into `PlayerFlags(u32)` using `bitflags!`. Manual serde implementation (serialize as u32).

### 4. Boxed CombatState
`GameState.combat` is `Option<Box<CombatState>>` — boxed because CombatState is large and combat is the uncommon path.

### 5. ArrayVec for Bounded Collections
Units (max 8) and banners (max 8) use `ArrayVec` to avoid heap allocation for small, bounded collections. `PlayerState::kept_enemy_tokens` uses an unbounded `Vec`.

### 6. Queue-Based Effect System
```
EffectQueue { queue: VecDeque<QueuedEffect> }
  drain() loop: pop front, resolve, repeat
    Atomic effects → mutate GameState directly
    Compound → decompose into sub-effects, push to front of queue
    Conditional → evaluate condition, push chosen branch to front
    Scaling → evaluate factor, push scaled effect to front
    Choice → filter resolvable options:
      0 options → skip
      1 option → auto-resolve (push to front)
      N options → return NeedsChoice { options, continuation }
```
The queue is ephemeral (created per-action, not persisted). When resolution pauses, remaining entries are saved with their individual sources: choices and combat enemy selections own their continuations, while custom pending effects use `PendingQueue::continuation`. Resume only after the final phase, with nested effects ahead of the saved entries.

### 7. Mulberry32 RNG (seed-for-seed parity with TS)
RngState { seed: u32, counter: u32 } with `next_f64()`, `next_int()`, `shuffle()`. Counter starts at 0, increments by 1 each call. Input to mulberry32 is `seed.wrapping_add(counter)`.

### 8. Snapshot-Based Undo
Replaces TS closure-based undo. `save()` stores full GameState clone. `set_checkpoint()` clears stack for irreversible actions (tile reveals, RNG, conquest). `restore_preserving_epoch()` and `restore_next_epoch()` restore in place while keeping `action_epoch` monotonic; `peek_snapshot()` inspects the top snapshot read-only.

## Build Notes

- Workspace deps defined in root `Cargo.toml` under `[workspace.dependencies]`
- `serde` with `derive` feature, `arrayvec` with `serde` feature, `bitflags` with `serde` feature
- PyO3 crate (`mk-python`) is `cdylib` — won't produce tests binary, that's expected
- `proptest` available as dev-dependency for property-based testing
