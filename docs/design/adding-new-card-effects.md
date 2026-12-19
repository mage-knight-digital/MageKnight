# Design: Adding New Card Effects

**Status:** Reference Documentation (Rust engine)
**Updated:** December 2026
**Purpose:** Checklist and architecture guide for adding new card effect variants to `packages/engine-rs/`

## Overview

All Mage Knight game logic lives in the Rust workspace under `packages/engine-rs/`. The legacy TypeScript engine (`packages/core`, `packages/server`) was deleted in commit `8523a94d`.

This guide covers every integration point required when adding a new `CardEffect` variant: type definitions, legal-action playability, resolvability checks, queue-based resolution and continuations, snapshot undo and dynamic checkpoints, choice descriptions and broadcast privacy, RL feature encoding, card data, and tests.

## System Architecture Overview

```text
External / UI action (mk-server, CLI, RL)
  → apply_checked_action() / apply_legal_action()   [mk-engine/src/action_pipeline/mod.rs]
  → UndoPolicy::classify()                          [mk-engine/src/action_pipeline/undo_policy.rs]
      Save → UndoStack::save() (speculative; rolled back on Err)
      Checkpoint → UndoStack::set_checkpoint() (deferred until Ok)
  → play_card_with_undo()                           [mk-engine/src/card_play.rs]
  → EffectQueue::drain_with_undo()                  [mk-engine/src/effect_queue/mod.rs]
      → resolve::resolve_one()                      [mk-engine/src/effect_queue/resolve.rs]
          • Applied / AppliedWithManaSpent / Skipped → continue draining
          • Decomposed(sub_effects)                  → push to front of VecDeque
          • NeedsChoice / NeedsChoiceWith            → save continuation in ActivePending::Choice
          • NeedsSelectCombatEnemy                   → save continuation in ActivePending::SelectCombatEnemy
          • PendingSet                               → park continuation in PendingQueue::continuation
  → enumerate_legal_actions_with_undo()             [mk-engine/src/legal_actions/mod.rs]
      → enumerate_normal_cards() / enumerate_combat_cards()  [mk-engine/src/legal_actions/cards.rs]
          • Gate 1: classify_effect() (EffectLeafClass)
          • Gate 2: is_resolvable_excluding_hand_index()     [mk-engine/src/effect_queue/conditions.rs]
      → (when paused) pending legal-action enumeration       [mk-engine/src/legal_actions/pending.rs]
  → (second external action: ResolveChoice or custom pending LegalAction)
      → resolve_pending_choice_with_undo()          [mk-engine/src/effect_queue/choice_resolution.rs]
      → or custom handler + resume_custom_pending() [mk-engine/src/action_pipeline/mod.rs, effect_queue/continuation.rs]
      (pushes chosen option + saved continuation into a fresh EffectQueue and drains)
  → Choice labels & public event narration
      • describe_choice_option() / describe_choice_resolution_semantics()  [mk-engine/src/choice_description.rs]
      • public_effect_description()                                        [mk-engine/src/public_choice_event.rs]
```

## The Two-Gate Playability System

For a card to be enumerated as playable in `packages/engine-rs/crates/mk-engine/src/legal_actions/cards.rs`, its effect must pass two checks:

### Gate 1: Exhaustive Classification (`classify_effect()`)

**Location:** `packages/engine-rs/crates/mk-engine/src/legal_actions/cards.rs`

`classify_effect()` decomposes every `CardEffect` into either structural children (`Compound`, `Choice`, `Conditional`, `Scaling`, `DiscardCost`, `DiscardForBonus`, `DiscardForAttack`) or an `EffectLeafClass` variant. It intentionally has **no wildcard arm**, so adding a new `CardEffect` variant will not compile until you classify it.

Key leaf classes in `EffectLeafClass`:
- `Move`, `Influence`, `InfluenceWithUtility`, `Healing`, `Disease`
- `Attack(CombatType)`, `RangedOrMeleeSpellAttack`, `Block`, `SkipEnemyAttack`
- `SelectCombatEnemy { defeat_only }`, `StripFortificationOrResistance`
- `ResourceFlow` (always-useful card/resource flow such as `GainMana`, `DrawCards`, `CardBoost`)
- `NeutralCombatUseful` (neutral outside combat, useful in all combat phases — e.g., `GainCrystal`, `ConvertManaToCrystal`, `ApplyModifier`)
- `Neutral` (neutral outside combat, not useful on its own in combat — e.g., `GainFame`, `ChangeReputation`, `TakeWound`, `Noop`, `Cure`)
- `SpecialAlwaysPlayable` (never pure-move or pure-influence; conservatively kept playable across all combat phases)

`NormalPlayabilityContext` and `CombatPlayabilityContext` use these classifications via `is_influence_only()`, `is_move_only()`, `is_effect_combat_only()`, `contains_healing_effect()`, and `EffectLeafClass::is_useful_in_combat_phase()` to prune dominated options (for example, pure Move while resting/interacting, pure Influence outside site interaction, Healing during combat, or Attack during Block).

### Gate 2: State-Dependent Resolvability (`is_resolvable_excluding_hand_index()`)

**Location:** `packages/engine-rs/crates/mk-engine/src/effect_queue/conditions.rs`

Checks whether the effect can actually do something in the current `GameState`:
- `CardEffect::DrawCards` requires `!player.deck.is_empty()`
- `CardEffect::GainHealing` requires `state.combat.is_none()` and a wound in hand or wounded unit
- `CardEffect::ManaDrawPowered` requires `!mana_draw_takeable_dice(state).is_empty()`
- `CardEffect::ConvertManaToCrystal` delegates to `super::multi_step::can_crystallize()`
- `CardEffect::PureMagic` and `CardEffect::ManaBolt` check that at least one payable basic color exists

When enumerating legal actions before a card leaves `player.hand`, `enumerate_hand_cards()` calls `is_effect_playable_with_ctx()` which passes `Some(source_hand_index)` into `is_resolvable_excluding_hand_index()` so a card cannot satisfy its own discard or target requirement. (`CardEffect::CardBoost` is special-cased in `is_effect_playable_with_ctx()` via `has_playable_card_boost_target()`.)

When filtering options inside `resolve_choice()` (`mk-engine/src/effect_queue/resolve.rs`), the card has already left hand, so it calls `is_resolvable()` (which passes `excluded_hand_index = None`) along with `is_useful_in_current_combat_phase()`.

## Step-by-Step Guide

### Step 1: Define the Effect Variant

**File:** `packages/engine-rs/crates/mk-types/src/effect.rs`

Add a variant to `CardEffect` (and a matching discriminant to `EffectType` if needed). `CardEffect` derives `Serialize`/`Deserialize` with `#[serde(tag = "type", rename_all = "snake_case")]`.

```rust
pub enum CardEffect {
    // ...
    MyNewEffect {
        amount: u32,
    },
}
```

### Step 2: Add Pending / Choice State (if multi-step)

**File:** `packages/engine-rs/crates/mk-types/src/pending.rs`

If the effect needs player choices beyond picking a `CardEffect` directly (`ChoiceResolution::Standard`), add a variant to `ChoiceResolution` — or to `ActivePending` for a custom multi-step UI/action flow.

### Step 3: Classify for Playability (Gate 1)

**File:** `packages/engine-rs/crates/mk-engine/src/legal_actions/cards.rs`

Add an arm in `classify_effect()`. Choose the narrowest accurate `EffectLeafClass`, or return a structural `ClassifiedEffect` variant if your effect wraps nested `CardEffect`s so recursive checks (`is_influence_only`, `is_move_only`, `is_effect_combat_only`, `contains_healing_effect`, `has_combat_useful_leaf`) see the inner effects.

### Step 4: Add Resolvability Check (Gate 2)

**File:** `packages/engine-rs/crates/mk-engine/src/effect_queue/conditions.rs`

Add an arm to `is_resolvable_excluding_hand_index()`:
- If the effect inspects `player.hand` (e.g., discard costs or targets), exclude `excluded_hand_index`.
- If the effect wraps child effects, recurse with `is_resolvable_excluding_hand_index(..., excluded_hand_index)`.
- If the effect is always resolvable, add it to the `true` arm.

### Step 5: Implement Resolution

**Files:**
- Dispatch: `packages/engine-rs/crates/mk-engine/src/effect_queue/resolve.rs` (`resolve_one()`)
- Handlers: the appropriate submodule under `packages/engine-rs/crates/mk-engine/src/effect_queue/` (e.g., `atomic.rs`, `multi_step.rs`, `advanced_actions.rs`, `spells.rs`, `artifacts.rs`, `decompose.rs`, `discard_for_bonus.rs`, etc.)

Add an arm in `resolve_one()` returning a `ResolveResult`:
- `ResolveResult::Applied` — state updated directly; keep draining.
- `ResolveResult::AppliedWithManaSpent(color)` — like `Applied`, plus triggers (or defers) Mana Enhancement for `color`.
- `ResolveResult::Decomposed(sub_effects)` — pushed onto the front of the `VecDeque` in order so they resolve before the rest of the queue.
- `ResolveResult::NeedsChoice(options)` — pauses with `ChoiceResolution::Standard` and saves remaining queue entries as the choice continuation.
- `ResolveResult::NeedsChoiceWith(options, resolution)` — pauses with a specific `ChoiceResolution` and saves the continuation.
- `ResolveResult::Skipped` — no-op / unresolvable; keep draining.
- `ResolveResult::PendingSet` — handler installed a custom `ActivePending` on `state.players[player_idx].pending.active`; `EffectQueue::drain_with_undo_internal()` calls `continuation::park_continuation()` to retain the remaining queue in `PendingQueue::continuation` until final resolution.
- `ResolveResult::NeedsSelectCombatEnemy { eligible_enemy_ids, template }` — installs `ActivePending::SelectCombatEnemy` with the remaining queue stored directly in its `continuation` field.

If your handler touches shared card/hand/choice logic, reuse helpers in `effect_queue/utils.rs` (`resolve_choice_options`, `resolve_eligible_noop_choice`, `gain_crystal_color`, `replenish_aa_offer`, `replenish_spell_offer`) and `effect_queue/card_queries.rs` (`eligible_hand_card_indices`, `eligible_action_hand_indices`, `hand_card_effect_choices`, `is_action_card`).

### Step 6: Handle Choice Resolution and Continuations (if multi-step)

**Files:**
- `packages/engine-rs/crates/mk-engine/src/effect_queue/choice_resolution.rs` (`resolve_pending_choice_with_undo()`)
- `packages/engine-rs/crates/mk-engine/src/effect_queue/continuation.rs` (`park_continuation()`, `resume_custom_pending()`, `PendingChoiceAttribution`, `ContinuationOutcome`)
- `packages/engine-rs/crates/mk-engine/src/action_pipeline/mod.rs` (`is_custom_pending_action()`)

If you added a `ChoiceResolution` variant in Step 2, handle it in `resolve_pending_choice_with_undo()`.

For custom `ActivePending` variants, `PendingQueue::continuation` is **not** resumed automatically unless wired into the pipeline:
- `apply_legal_action()` in `mk-engine/src/action_pipeline/mod.rs` calls `continuation::resume_custom_pending(state, player_idx, Some(undo_stack))` only when `is_custom_pending_action(action)` matches (or when a handler calls it directly, as in `mk-engine/src/action_pipeline/units.rs` for Call to Arms unit abilities).
- Add any new custom pending `LegalAction` variant to `is_custom_pending_action()` (or call `resume_custom_pending()` at the end of its completion handler). If `pending.has_active()` is still true (multi-phase or nested pending), `resume_custom_pending()` re-parks the continuation via `park_continuation()`; otherwise it runs the remaining queue via `run_continuation()`.

Note that `ActivePending::Choice` and `ActivePending::SelectCombatEnemy` own their continuations directly instead of using `PendingQueue::continuation`.

### Step 7: Handle Snapshot Undo and Dynamic Checkpoints

Unlike the deleted TS engine, there is **no `reverseEffect()` function** and no per-effect undo implementation. Undo is snapshot-based via `UndoStack` in `packages/engine-rs/crates/mk-engine/src/undo.rs`:

- `UndoPolicy::classify()` in `packages/engine-rs/crates/mk-engine/src/action_pipeline/undo_policy.rs` classifies every `LegalAction` exhaustively. `PlayCardBasic`, `PlayCardPowered`, `PlayCardSideways`, and `ResolveChoice` use `UndoPolicy::Save`, which takes a speculative `GameState::clone()` snapshot before execution.
- Reversible effects automatically support undo — no extra code is needed.
- **Irreversible effects** (revealing hidden information such as drawing from a deck, consuming RNG, or mutating another player's state) **must** call `stack.set_checkpoint()` at the operation that performs the irreversible change — including inside choice-resolution and custom pending completion handlers, not only in `resolve_one()`. Because `ResolveChoice` itself enters under `UndoPolicy::Save` and pushes a fresh snapshot, a checkpoint taken before the pause does not prevent undoing a reveal that happens during choice resolution. Thread `undo: &mut Option<&mut UndoStack>` down to the mutation site (see `apply_draw_cards()` in `packages/engine-rs/crates/mk-engine/src/effect_queue/atomic.rs`).

### Step 8: Descriptions, Client Projection, and Broadcast Privacy

Update the presentation/projection layers as needed:
- **Owner-facing choice labels:** `packages/engine-rs/crates/mk-engine/src/choice_description.rs` (`describe_choice_option()`, `describe_choice_resolution_semantics()`)
- **Public broadcast events:** `packages/engine-rs/crates/mk-engine/src/public_choice_event.rs` (`public_effect_description()`, `public_card_source()`, `public_skill_source()`). Do not fall back to owner-facing labels or debug formatting — new choice resolutions must be explicitly classified so hidden hand/deck info is never leaked.
- **Client state projection:** `packages/engine-rs/crates/mk-engine/src/client_state.rs` (if new `ChoiceResolution` or `ActivePending` fields must be serialized to clients)
- **Pending legal actions:** `packages/engine-rs/crates/mk-engine/src/legal_actions/pending.rs` (if a new `ChoiceResolution` or `ActivePending` changes legal-action enumeration)
- **Client overlays (custom `ActivePending` only):** `packages/client/` matches custom pending states by `player.pending.kind` rather than using a single generic renderer (see overlays under `packages/client/src/components/Overlays/` such as `MeditationDecision.tsx`, `TerrainCostReductionOverlay.tsx`, and `IndexedCardChoiceOverlay.tsx`, mounted in `packages/client/src/components/GameView.tsx`). Add or update an overlay if you introduce a new `ActivePending` kind.

### Step 9: Check RL Feature Encoding (`mk-features`)

If your change affects action heuristics, choice modes, or source attribution for RL agents, inspect:
- `packages/engine-rs/crates/mk-features/src/action_encoder.rs`
- `packages/engine-rs/crates/mk-features/src/mode_derivation.rs`
- `packages/engine-rs/crates/mk-features/src/source_derivation.rs`

### Step 10: Use the Effect in Card Definitions

**File:** `packages/engine-rs/crates/mk-data/src/cards.rs`

Always reference exported `CARD_*` constants (defined via `define_card_group!`) rather than raw strings.

### Step 11: Write Tests

Cover all relevant layers:
- Unit tests in `packages/engine-rs/crates/mk-engine/src/effect_queue/tests.rs` (resolution, auto-resolution, skip behavior, continuation order)
- Playability tests in `packages/engine-rs/crates/mk-engine/src/legal_actions/tests/cards.rs` (playable when resolvable, excluded when unresolvable or dominated, `excluded_hand_index` edge cases)
- Integration tests under `packages/engine-rs/crates/mk-engine/tests/` (for examples, see `mana_draw_powered.rs`, `choice_description_agreement.rs`, and `public_choice_safe_default.rs`)
- Undo tests confirming reversible effects roll back cleanly and irreversible effects clear the undo stack via `set_checkpoint()`

### Step 12: Verify Build, Lint, and Tests

```bash
cd packages/engine-rs
cargo check
cargo test -p mk-engine
cargo clippy
```

Run `cargo test` across the full workspace if you modified `mk-types`, `mk-data`, or `mk-features`.

## Complete Integration Point Checklist

```text
[ ] 1. mk-types/src/effect.rs                     - Add CardEffect variant (and EffectType if needed)
[ ] 2. mk-types/src/pending.rs                    - Add ChoiceResolution / ActivePending variant (if multi-step)
[ ] 3. mk-engine/src/legal_actions/cards.rs       - Classify in classify_effect() (Gate 1)
[ ] 4. mk-engine/src/effect_queue/conditions.rs   - Handle in is_resolvable_excluding_hand_index() (Gate 2)
[ ] 5. mk-engine/src/effect_queue/resolve.rs      - Dispatch in resolve_one() (+ handler submodule)
[ ] 6. mk-engine/src/effect_queue/choice_resolution.rs - Handle new ChoiceResolution (or add custom pending action to is_custom_pending_action() / call resume_custom_pending())
[ ] 7. mk-engine/src/undo.rs / dynamic checkpoint - Call stack.set_checkpoint() if hidden info / RNG
[ ] 8. mk-engine/src/choice_description.rs        - Add owner-facing descriptions (if new choice)
[ ] 9. mk-engine/src/public_choice_event.rs       - Classify public broadcast narration (no leaks)
[ ] 10. mk-engine/src/client_state.rs, legal_actions/pending.rs, packages/client/src/components/Overlays/ - If new pending/choice shape
[ ] 11. mk-features/src/{action_encoder,mode_derivation,source_derivation}.rs - If RL-relevant
[ ] 12. mk-data/src/cards.rs                      - Wire into card definition using CARD_* constant
[ ] 13. Tests                                     - Effect queue, legal actions, undo, choice/privacy
[ ] 14. Verify                                    - cargo check && cargo test -p mk-engine && cargo clippy
```

## Multi-Step Effects in the Rust Engine

Instead of chaining internal TS effect types and tracking `resolvedEffect` for `reverseEffect()`, Rust uses queue decomposition, `ChoiceResolution`, and `utils::resolve_choice_options()` / `utils::resolve_eligible_noop_choice()`:

- **Crystallize (`CardEffect::ConvertManaToCrystal`):** `apply_convert_mana_to_crystal()` in `packages/engine-rs/crates/mk-engine/src/effect_queue/multi_step.rs` builds aligned `available_colors` and `GainCrystal` options and calls `resolve_choice_options()`. With 0 colors it returns `ResolveResult::Skipped`; with 1 color it auto-consumes the source and grants the crystal immediately; with multiple colors it returns `ResolveResult::NeedsChoiceWith(options, ChoiceResolution::CrystallizeConsume)` and `resolve_pending_choice_with_undo()` finishes the consumption when the player chooses.
- **Mana Draw Powered (`CardEffect::ManaDrawPowered`):** `apply_mana_draw_powered()` in `packages/engine-rs/crates/mk-engine/src/effect_queue/multi_step.rs` decomposes `dice_count > 1` into repeated `dice_count: 1` queue entries, then calls `resolve_eligible_noop_choice()` over `mana_draw_takeable_dice(state)`. That produces `ChoiceResolution::ManaDrawDieSelect`, which transitions to `ChoiceResolution::ManaDrawTakeDie` for choosing the new color. Because each step runs sequentially from the queue, later dice see earlier dice already taken and skip cleanly if none remain.

## Common Pitfalls

1. **Forgetting `stack.set_checkpoint()` at the irreversible operation:** Because undo is snapshot-based (and `ResolveChoice` pushes a fresh snapshot), a handler that draws cards, rolls dice, or touches hidden state stays undoable unless you thread `undo` all the way to the mutation site (including inside choice-resolution and custom pending handlers) and call `set_checkpoint()` there.
2. **Ignoring `excluded_hand_index` in Gate 2:** During legal-action enumeration the played card is still in `player.hand`. Forgetting to skip `excluded_hand_index` can make a card appear playable by discarding or targeting itself.
3. **Wrong `EffectLeafClass` in `classify_effect()`:** Putting a combat-only effect in `Neutral` or a pure-move effect in `SpecialAlwaysPlayable` causes bogus legal actions or hides genuinely playable cards.
4. **Hiding nested effects inside a leaf classification:** Wrapper variants should return structural `ClassifiedEffect` variants so recursive playability and combat-phase filters inspect inner effects.
5. **Leaking private data in `public_choice_event.rs`:** Never forward owner-facing choice text or `Debug` output into broadcast `GameEvent::ChoiceResolved` descriptions.
6. **Skipping `mk-features` checks:** Adding a new high-value `CardEffect` or `ChoiceResolution` may leave `action_encoder.rs`, `mode_derivation.rs`, or `source_derivation.rs` treating the action as generic/unknown unless updated.
7. **Raw card ID strings:** Follow the repository's no-magic-strings policy by using `mk_data::cards::CARD_*` constants.

## File Reference

| File | Purpose |
|------|---------|
| `packages/engine-rs/crates/mk-types/src/effect.rs` | `EffectType`, `CardEffect`, `EffectCondition`, `ScalingFactor` |
| `packages/engine-rs/crates/mk-types/src/pending.rs` | `ChoiceResolution`, `ActivePending`, `PendingQueue`, `DeferredPending` |
| `packages/engine-rs/crates/mk-engine/src/action_pipeline/mod.rs` | `apply_checked_action()`, `apply_legal_action()`, `is_custom_pending_action()` |
| `packages/engine-rs/crates/mk-engine/src/action_pipeline/undo_policy.rs` | Exhaustive `UndoPolicy::classify()` (`Save`, `Checkpoint`, `NoOp`, `Restore`) |
| `packages/engine-rs/crates/mk-engine/src/undo.rs` | Snapshot-based `UndoStack` (`save`, `set_checkpoint`, `restore_preserving_epoch`) |
| `packages/engine-rs/crates/mk-engine/src/card_play.rs` | `play_card_with_undo()`, `play_card_sideways_with_value()` |
| `packages/engine-rs/crates/mk-engine/src/card_payment.rs` | Mana payment validation and helpers |
| `packages/engine-rs/crates/mk-engine/src/legal_actions/mod.rs` | `enumerate_legal_actions()`, `enumerate_legal_actions_with_undo()` |
| `packages/engine-rs/crates/mk-engine/src/legal_actions/cards.rs` | Gate 1: `classify_effect()`, `EffectLeafClass`, normal/combat playability pruning |
| `packages/engine-rs/crates/mk-engine/src/legal_actions/pending.rs` | Legal-action enumeration for active pending choices |
| `packages/engine-rs/crates/mk-engine/src/effect_queue/mod.rs` | `EffectQueue`, `QueuedEffect`, `DrainResult`, `ResolveResult` |
| `packages/engine-rs/crates/mk-engine/src/effect_queue/resolve.rs` | `resolve_one()`, `resolve_choice()`, combat usefulness filtering |
| `packages/engine-rs/crates/mk-engine/src/effect_queue/conditions.rs` | Gate 2: `is_resolvable()`, `is_resolvable_excluding_hand_index()` |
| `packages/engine-rs/crates/mk-engine/src/effect_queue/choice_resolution.rs` | `resolve_pending_choice()`, `resolve_pending_choice_with_undo()` |
| `packages/engine-rs/crates/mk-engine/src/effect_queue/continuation.rs` | `park_continuation()`, `resume_custom_pending()`, `PendingChoiceAttribution`, `ContinuationOutcome` |
| `packages/engine-rs/crates/mk-engine/src/effect_queue/atomic.rs` | Atomic effect handlers (including `apply_draw_cards()` checkpoint example) |
| `packages/engine-rs/crates/mk-engine/src/effect_queue/multi_step.rs` | Multi-step handlers (`apply_convert_mana_to_crystal()`, `apply_mana_draw_powered()`) |
| `packages/engine-rs/crates/mk-engine/src/effect_queue/utils.rs` | `resolve_choice_options()`, `resolve_eligible_noop_choice()`, crystal/offer helpers |
| `packages/engine-rs/crates/mk-engine/src/effect_queue/card_queries.rs` | Shared hand/offer/action-card eligibility queries |
| `packages/engine-rs/crates/mk-engine/src/choice_description.rs` | `describe_choice_option()`, `describe_choice_resolution_semantics()` |
| `packages/engine-rs/crates/mk-engine/src/public_choice_event.rs` | Public-only narration (`public_effect_description()`, source visibility checks) |
| `packages/engine-rs/crates/mk-engine/src/client_state.rs` | Client state projection |
| `packages/client/src/components/GameView.tsx` | Mounts custom pending overlays |
| `packages/client/src/components/Overlays/` | Per-`pending.kind` UI overlays (e.g., `MeditationDecision.tsx`, `TerrainCostReductionOverlay.tsx`, `IndexedCardChoiceOverlay.tsx`) |
| `packages/engine-rs/crates/mk-data/src/cards.rs` | Card definitions and `CARD_*` constants (`define_card_group!`) |
| `packages/engine-rs/crates/mk-features/src/action_encoder.rs` | RL action encoding and effect heuristics |
| `packages/engine-rs/crates/mk-features/src/mode_derivation.rs` | RL choice/mode derivation |
| `packages/engine-rs/crates/mk-features/src/source_derivation.rs` | RL source derivation |

## Related Documents

- `docs/README.md` — Documentation index (notes which older design specs are historical TS-era)
- `CLAUDE.md` / `AGENTS.md` — Project conventions, crate layout, and build/test commands
- `docs/design/mana-draw-powered-effect.md` — Historical TS-era design notes for Mana Draw powered (rules intent only; implementation paths are obsolete)
