# Codebase Health Review & Refactoring Plan

> **Status:** Draft v1 — initial decisions incorporated; open scope/design items marked below for alignment before filing GitHub epics/issues.
> **Scope:** Full monorepo audit across `packages/engine-rs`, `packages/python-sdk`, `packages/shared`, `packages/client`, `packages/mage-dev`, and CI/tooling.
> **Audience:** Human maintainer + parallel coding agents executing independent workstreams in git worktrees.

---

## 1. Executive Summary & Health Verdict

The Rust engine core is **fundamentally well-engineered** (65K prod LOC, 66K test LOC, only 5 prod `#[allow(...)]`, strong `LegalAction` architecture). The recent `#1131`–`#1192` refactoring wave made real progress inside `effect_queue/` and card payment, leaving it at a safe checkpoint — **but the highest-ROI architectural problems actually live at the seams *between* subsystems**:

1. **~38,000 LOC of leftover TS→Rust migration & abandoned crate debris** across `packages/shared` (~75% of the package), `packages/engine-rs` (`rl-core`, `mk-adapter`, `PlayerAction`, `valid_actions`, `parity_tests`), `packages/client` (unreachable legacy components), `packages/python-sdk`, and `oxlint-plugin.js`.
2. **Unchecked cross-language boundaries:**
   - **Rust ↔ TypeScript:** `mk-server` serializes Rust `mk-types` structs while `packages/client/src/rust/types.ts` hand-copies them — meanwhile CI's `check:network-version` and `packages/shared/schemas/` guard the *deleted* TS-engine protocol, and CI **never runs `tsc`** on `packages/client`.
   - **Rust ↔ Python:** All 9 RL vocabularies and 7 scalar dimension constants are manually duplicated 3x–4x across Rust and Python.
3. **Verified silent correctness bugs** exposed directly by those seams — in combat rules, deck orientation, site commerce, RL feature encoding (100% `<UNK>` map enemies + dropped PPO multi-target IDs), and client UI (broken Pixi unit activation, offer clicks, and turn toasts).

### Decisions Already Made
- **RL checkpoint compatibility:** Breaking old checkpoints to fix correctness bugs is **approved** (fix bugs directly; no compatibility shims/flags for broken encodings).
- **`packages/mage-dev`:** Candidate for future removal, **deprioritized** (do not spend time fixing or removing unless convenient later).

### Open Decisions (To Finalize Before Filing Issues)
- [ ] **Target stopping point:** Execute Phases 0–2 first (bug fixes + dead-code purge + cross-language contracts/CI) or commit to Phases 3–6 as well?
- [ ] **Rust vs Python RL direction:** Confirm whether Python/PyTorch remains the training harness (backed by Rust `mk-env`/`mk-features`), or if there is any plan to move NN training itself to Rust — and whether `crates/rl-core` + `crates/mk-adapter` (multi-game `VecEnv` extraction) can be deleted.
- [ ] **HRL stack (`goal_tracker.py`, `hrl_policy.py`, `hrl_runner.py`, `_train_hrl`):** Delete, quarantine, or keep for redesign?
- [ ] **Legacy RL vocab rows (`ACTION_TYPE_VOCAB` / `SOURCE_VOCAB` / `vocabulary_versions.py`):** Since old checkpoints can break, also prune the 17 dead TS action-type entries + 26 dead source entries + `vocabulary_versions.py`, or leave them until the next clean training baseline?
- [ ] **Wire protocol pipeline:** Confirm replacing `packages/shared/schemas/network-protocol/v1/*` + `check:network-version` with `ts-rs`-generated bindings from Rust `mk-types` checked in CI.
- [ ] **Write-only combat mechanics (`ConvertAttackElement`, non-Fortified `AbilityNullifier`, `UnitAttackBonus`, `damage_redirects`, Heroes/Thugs combat influence):** Wire all 5 in Phase 0, or file separate gameplay tickets?
- [ ] **Client Debug Panel (`GameplayTab` / `SaveLoadTab`):** Delete dead stubs or re-implement via `mk-server` debug commands?

---

## 2. Clarifying Two Confusing Areas

### A. Rust RL vs Python RL (What Actually Exists Today)
- **What moved to Rust:** Game simulation (`mk-engine`), combat/commerce search oracles, feature encoding (`mk-features`), and Rayon-parallel vectorized stepping (`mk-env`), exposed to Python via PyO3 (`mk-python`). The old Python→TS WebSocket bridge was deleted (`a926cb21`).
- **What stayed in Python:** All neural network / PyTorch training, PPO, MCTS, and evaluation (`packages/python-sdk/src/mage_knight_sdk/{sim/rl,evaluation,cli}/`). There is no Rust ML framework (`burn`, `candle`, `tch`, `ort`) anywhere in `packages/engine-rs`.
- **What `rl-core` + `mk-adapter` were (`4d8f83ae`, April 2026):** An experiment to extract `mk-env`'s Rayon `VecEnv` into a game-agnostic Rust crate (e.g., for Dominion). It was never wired into `mk-python`, has **0 production consumers**, duplicates `training_scenario.rs` (898 LOC) and `batch_output.rs` (382 LOC) verbatim, and missed all later `mk-env` additions (search branching `#1122`, terminal bootstrap `#1124`, 10 eval signals).

### B. The Protocol Pipeline (Today vs Proposed)
- **Today (guarding the wrong contract):** Every `bun run build` runs `packages/shared/scripts/generateDeepSchemas.ts` + `generateNetworkProtocolSchemas.ts`, converting **legacy TS-engine types** (`PlayerAction`, `UPPER_CASE` `GameEvent`, old `ClientGameState`) into 12,682 lines of JSON schema under `packages/shared/schemas/network-protocol/v1/`. CI runs `check:network-version` on those schemas. **Nothing at runtime uses them** — `mk-server` serializes Rust `mk-types` structs directly (`LegalAction`, Rust `ClientGameState`, camelCase `GameEvent`), and `packages/client/src/rust/types.ts` copies those shapes by hand (with proven drift in all 3 layers).
- **Proposed (`ts-rs` from Rust → TS):** Derive `ts_rs::TS` on the real Rust wire types (`LegalAction`, `ClientGameState`, `GameEvent`, WebSocket envelope), export `.ts` files into `packages/shared/src/generated/` (or `client/src/rust/generated/`) via a Rust test, and verify in CI with `git diff --exit-code` + `tsc --noEmit`. Any Rust wire change then immediately surfaces as a TypeScript compile error in `packages/client`.

---

## 3. Evaluation of the Recent Refactor Wave (`#1131`–`#1192`)

| Part of Wave | Outcome | Remaining Seam |
|---|---|---|
| Scheduled end-turn effects (`#1131`, `#1133`, `#1135`) | **Clean & complete** for discard reclaim / deck placement | `BannerProtectionChoice` remains a separate `ActivePending` variant |
| Shared eligibility & choice helpers (`#1137`–`#1157`, `#1183`) | **Clean** (`card_queries.rs`, `unit_eligibility.rs`, `resolve_eligible_noop_choice`) | Good model to replicate for combat & sites |
| Localized card workflows (`#1160`–`#1176`) | **Clean for 9 cards** (`peaceful_moment`, `magic_talent`, `blood_of_ancients`, `training`, `book_of_wisdom`, `tome_of_all_spells`, `spell_forge`, `mana_storm`, `call_to_arms`) | Remaining multi-step cards (`WingsOfNight`, `ReadyUnitsBudget`, `ManaClaim`, `Meditation`, `MaximalEffect`, `CircletOfProficiency`, `Decompose`, `DiscardForBonus`) still split across `choice_resolution.rs` and `action_pipeline/choices.rs` |
| Continuation runtime (`#1177`–`#1185`) | **Clean** (`effect_queue/continuation.rs`) | `apply_resolve_maximal_effect` bypasses it; redundant `utils::resume_continuation` wrapper still called in `choice_resolution.rs` |
| Shared card payment (`#1187`) & source die ownership (`#1188`) | **Exemplary** single source of truth | None — great stopping point |
| Skill choice dispatch | **Untouched** | `effect_queue/choice_resolution.rs:176-375` still calls *back up* into `action_pipeline::execute_*` for 20 skills (circular dependency + raw skill-ID magic strings) |

**Verdict:** Continuing one-by-one card localization has lower ROI than fixing the confirmed bugs, purging ~38K LOC of legacy debris, locking down cross-language contracts, and unifying combat/site/modifier seams.

---

## 4. Confirmed Bugs Inventory (Phase 0 Inputs)

### 4A. Rust Engine Gameplay Bugs
1. **`BurnMonastery` unreachable in live play** — `legal_actions/sites.rs:159` requires `IS_INTERACTING`; `BeginInteraction` (`action_pipeline/mod.rs:331-334`) unconditionally sets `HAS_TAKEN_ACTION_THIS_TURN`; `legal_actions/sites.rs:252-254` blocks `BurnMonastery` when `HAS_TAKEN_ACTION_THIS_TURN` is set.
2. **Unit damage uses `unit.level` instead of `unit_def.armor` + ignores `OneUnit` resistance** — `action_pipeline/combat_actions.rs:1489-1522` binds unused `_unit_def`, passes `unit.level` (1–4) into `calculate_unit_damage` (`combat_resolution.rs:682`) instead of `unit_def.armor` (3–7), and ignores `ModifierScope::OneUnit` (breaking `Force of Nature` basic).
3. **Inverted deck top/bottom** — Engine convention is index `0` = top (`remove(0)`/`drain(..n)`/`insert(0)`), but `Meditation` (`action_pipeline/choices.rs:289-293`) pushes `on_top` to the back and inserts `!on_top` at `0`, and `effect_queue/utils.rs:204` (`draw_one_card`) calls `.pop()`.
4. **`DeepMineChoice` falls through `end_turn` Step 1** — `end_turn.rs:108-111` has an empty `if apply_deep_mine_choice(...) {}` block, letting Step 2 overwrite `pending.active` and advance turn end.
5. **City commerce reputation/shield drift → `ApplyError` crash** — `legal_actions/sites.rs:273` shadows `effective_influence` dropping reputation; `apply_buy_spell` (`action_pipeline/sites.rs:667`) applies negative reputation and errors; `apply_shield_influence_if_needed` (`sites.rs:1243-1295`) ignores reputation while setting `REPUTATION_BONUS_APPLIED_THIS_TURN`.
6. **Branded-ID erasure breaks `exclude_resistance` & Curse ignores `attack_index`** — `combat_resolution.rs:755-809` passes instance ID `"enemy_0"` to `mk_data::enemies::get_enemy()` (always `None`); `get_enemy_attack_modifier` ignores `attack_index`.
7. **Write-only combat mechanics** — `ModifierEffect::ConvertAttackElement` (Know Your Prey), `ModifierEffect::AbilityNullifier` (all abilities except `Fortified`), `ModifierEffect::UnitAttackBonus` (`CoordinatedFire`), `combat.damage_redirects` (Taunt), and Heroes/Thugs combat influence gates (`paid_heroes_assault_influence`, `paid_thugs_damage_influence`) are written but never read in combat.
8. **Combat enumerate-vs-execute drift** — `legal_actions/combat.rs:394-477` ignores per-element `Remove*Resistance` and `ArcaneImmunity` armor skip; block declaration (`:76-86`) ignores `cumbersome_reductions` and attack modifiers; `has_unassigned_damage` (`combat_actions.rs:1276-1314`) ignores modifiers and cooperative `enemy_assignments`.
9. **`SourceOpeningDieSelect` Skip label off-by-one** — `skills_interactive.rs:558-594` puts Skip last; `action_pipeline/mod.rs:1616-1625` and `client_state.rs:559-569` put Skip at index `0`, shifting every die label by +1.
10. **Multiplayer / hotseat / misc engine bugs:**
    - `movement.rs:150-286`: terrain/explore modifiers omit `modifier_applies_to_player` (leak across players).
    - `movement.rs:790-808`: dual-rampaging provocation drops 2nd hex.
    - `tools/mk-server/src/main.rs:245,304-346`: `new_hotseat` omits `place_initial_tiles`; `undo` bypasses `action_epoch`; `hotseat_active_player_id` ignores out-of-turn coop/interactive responses.
    - `action_pipeline/mod.rs:994-1115`: event synthesis hardcodes `CombatEnded.victory = true` (even on retreat) and diffs units by `UnitId` instead of `UnitInstanceId`.
    - `action_pipeline/choices.rs:552` (`finish_level_up`): drops `events` arg.
    - `action_pipeline/units.rs:124-133,308-682`: `consume_mana_for_unit` skips `spent_crystals_this_turn`; `UnitAbility::Heal` skips Golden Grail draw hook; 6 early returns skip `mark_dueling_unit_involvement`.
    - `effect_queue/blood_of_ancients.rs:78-101`: 1 mana option + multiple matching AAs spends mana and grants no AA.
    - `effect_queue/resolve.rs:348-361`: `has_cumbersome_enemy_in_combat` misses modifier-granted Cumbersome.

### 4B. RL / ML Bugs
1. **100% of revealed map enemies encode as `<UNK>` (`0`)** — `mk-features/src/state_encoder.rs:811-815` calls `ENEMY_VOCAB.encode(enemy.token_id.as_str())` (`"prowlers_1"`) instead of stripping the suffix via `mk_data::enemy_piles::enemy_id_from_token`.
2. **Rollout-vs-PPO-update mismatch on multi-target combat attacks** — `packages/python-sdk/src/mage_knight_sdk/sim/rl/vec_env_runner.py:48-195` omits `action_target_enemy_ids` from `VecTransition` and hardcodes `target_enemy_ids=[]` in `vec_transition_to_transition`.
3. **`Vocabulary::decode()` returns wrong string** — `mk-features/src/vocab.rs:34-59` encodes via sorted `entries` but decodes via unsorted `ordered`.
4. **SDK runner/wrapper bugs** — `sim/native_runner.py:124-129` (`--no-undo` is a no-op); `mk-python/src/lib.rs:448-692` (`auto_resolve_commerce` & `undo` miss `rl_mode` undo filtering / step count / events); `cli/train_rl.py:1203-1224` (double-logs `episode/game_score`); `policy_gradient.py:1236` (NaN debug looks up wrong key `"num_actions"` instead of `"action_counts"`).

### 4C. Client & Wire-Contract Bugs
1. **No CI typecheck on `packages/client`** — `Bun.build` strips types without checking (`CombatDragContext.tsx:131` calls unimported `useEffect`), and `GameContext.ts:8-28` leaves a legacy `{ type: string; [k: string]: any }` escape hatch.
2. **Broken Pixi unit activation** — `PlayerHand.tsx:191-204` fabricates `abilityIndex` via `as unknown as ActivatableUnit`; `UnitAbilityMenu.tsx:97-135` reads `.index` (`undefined`) and dispatches dead TS `ACTIVATE_UNIT_ACTION`.
3. **Broken Offer View actions** — `PixiOfferView.tsx:174-245` reads unsent `monasteryAdvancedActions` / `pendingRewards` and dispatches dead TS `BUY_SPELL_ACTION` / `LEARN_ADVANCED_ACTION_ACTION` / `SELECT_REWARD_ACTION`.
4. **Wire-format drift:** `client/src/rust/types.ts` misses `ApplyBlockBoost` and `BeginPeacefulMomentHealing`, mistypes unit variants `InitiateManaSearch` & `PayHeroesAssaultInfluence` as `{ ...: Record<string, never> }`, and types `PlayCardPowered.mana_color` as non-null; `shared/src/types/clientState.ts` drifts on `deckCounts`, `dummyPlayer`, `ClientManaToken`, `ClientCombatEnemy`, `ClientHexState`, and 8 dead `pending*` fields; `TurnNotificationContext.tsx:95` checks `"TURN_ENDED"` instead of `"turnEnded"`; `narrateRustEvent.ts:188-201` checks PascalCase `CombatPhase` instead of snake_case; `ruinsTokens.ts:163-187` reads unsent `hex.ruinsToken`.
5. **Literal `\u2192` / `\u26A0\uFE0F` in JSX** (`CombatOverlay.tsx:217-645`) and **19 of 80 `LegalAction` variants** have zero UI handling in `packages/client/src`.

---

## 5. Phased Refactoring Plan & Parallel Workstreams

Each phase ends at a **clean stopping point** and is broken into **independent workstreams** so multiple agents can work in parallel worktrees without file-overlap conflicts.

```mermaid
flowchart TD
    subgraph P0["Phase 0: Confirmed Bug Fixes (Parallelizable)"]
        W0A["0A: Rust Combat & Unit Bugs"]
        W0B["0B: Rust Sites, EndTurn, Deck & Hotseat Bugs"]
        W0C["0C: RL Feature & PPO Correctness Bugs"]
        W0D["0D: Client Live UI & Narration Bugs"]
    end

    subgraph P1["Phase 1: Dead Code Purge ~38K LOC (Parallelizable)"]
        W1A["1A: Rust Dead Crates & Legacy Types (~5.7K)"]
        W1B["1B: packages/shared Legacy Purge (~27.6K)"]
        W1C["1C: Client Dead Files & oxlint Rules (~3.7K)"]
        W1D["1D: Python Dead Code & HRL Decision (~2.1K)"]
    end

    subgraph P2["Phase 2: Cross-Language Contracts & CI (2 Tracks)"]
        W2A["2A: ts-rs Rust->TS Bindings + CI tsc"]
        W2B["2B: Rust->Python Vocab/Dim Single Source"]
    end

    subgraph P3["Phase 3: Rust Engine Single-Source Seams (Parallelizable)"]
        W3A["3A: Shared Combat Evaluators & modifiers.rs"]
        W3B["3B: Canonical Choice Descriptors (3->1)"]
        W3C["3C: legal_actions/cards.rs & Site/Unit Helpers"]
        W3D["3D: Deduplicate mk-combat-search & Hash Fix"]
    end

    subgraph P4["Phase 4: Seal effect_queue, Skills & Pipeline"]
        W4A["4A: Break EQ<->AP Cycle + Continuation Adoption"]
        W4B["4B: InteractiveSkillCenter & Split apply_legal_action"]
        W4C["4C: Centralize ID Constants in mk-data"]
    end

    subgraph P5["Phase 5: Client Cleanup & Tests (After 2A)"]
        W5A["5A: Wire 19 Missing LegalActions"]
        W5B["5B: Contexts, Pie Menu & Pixi Hooks"]
        W5C["5C: Monolith Splits, CSS Tokens & Client Tests"]
    end

    subgraph P6["Phase 6: RL / Python Perf & Modularization (After 2B)"]
        W6A["6A: Zero-Copy FFI in mk-python & Split mk-env"]
        W6B["6B: Split policy_gradient, train_rl & vec_env_runner"]
        W6C["6C: Harden action_encoder.rs Slot Constants"]
    end

    P0 --> P1 --> P2
    W2A --> P3 --> P4
    W2A --> P5
    W2B --> P6
```

### Phase 0 — Fix Confirmed Correctness Bugs (Red-Green-Refactor)
*All 4 workstreams touch disjoint files and can run in parallel.*

- **Workstream 0A — Rust Combat & Unit Bugs**
  - *Files:* `mk-engine/src/combat_resolution.rs`, `mk-engine/src/action_pipeline/combat_actions.rs`, `mk-engine/src/action_pipeline/units.rs`, `mk-engine/src/legal_actions/combat.rs`.
  - *Tasks:* Use `unit_def.armor` in `calculate_unit_damage` + match `ModifierScope::OneUnit`; fix `enemy_has_resistance` (`&EnemyId` vs `&CombatInstanceId`) and Curse `attack_index`; fix `consume_mana_for_unit` crystal tracking, `UnitAbility::Heal` Golden Grail hook, `mark_dueling_unit_involvement` early returns; wire or ticket the 5 write-only combat mechanics.
  - *Verify:* Failing unit test first per bug → minimal fix → `cargo test -p mk-engine && cargo clippy --workspace -- -D warnings`.

- **Workstream 0B — Rust Sites, End-Turn, Deck, Movement & Server Bugs**
  - *Files:* `mk-engine/src/legal_actions/sites.rs`, `mk-engine/src/action_pipeline/sites.rs`, `mk-engine/src/action_pipeline/choices.rs`, `mk-engine/src/effect_queue/{utils,blood_of_ancients,resolve}.rs`, `mk-engine/src/end_turn.rs`, `mk-engine/src/movement.rs`, `tools/mk-server/src/main.rs`.
  - *Tasks:* Fix `BurnMonastery` reachability & city commerce reputation/shield alignment; add `PlayerState::draw_top`/`put_on_deck_top`/`put_on_deck_bottom` fixing `Meditation` & `draw_one_card`; fix `DeepMineChoice` fallthrough in `end_turn.rs:108`; fix `SourceOpeningDieSelect` Skip index; fix `movement.rs` player modifier scoping & dual provocation; fix `mk-server` hotseat `place_initial_tiles`, `undo` epoch, and coop response routing; fix `finish_level_up` dropped events, `BloodOfAncients` single-mana multi-AA bug, and `resolve.rs` cumbersome modifier check.
  - *Verify:* Red-green tests per bug + `cargo test --workspace --exclude mk-python && cargo clippy --workspace -- -D warnings`.

- **Workstream 0C — RL Feature & PPO Correctness Bugs**
  - *Files:* `mk-features/src/state_encoder.rs`, `mk-features/src/vocab.rs`, `mk-python/src/lib.rs`, `packages/python-sdk/src/mage_knight_sdk/sim/{rl/vec_env_runner.py,native_runner.py}`, `packages/python-sdk/src/mage_knight_sdk/cli/train_rl.py`.
  - *Tasks:* Strip token suffix via `enemy_id_from_token` in `extract_map_enemies` (`state_encoder.rs:812`); store and pass `action_target_enemy_ids` through `VecTransition` → `vec_transition_to_transition`; fix `Vocabulary::decode()`; fix `--no-undo` in `native_runner.py`; fix `GameEngine::auto_resolve_commerce` & `undo` `rl_mode` filtering/step count; fix double `episode/game_score` logging in `_train_curriculum`.
  - *Verify:* Rust + pytest regression tests asserting non-zero `map_enemy_ids` on revealed enemies and preserved `target_enemy_ids` in PPO transitions.

- **Workstream 0D — Client Live UI & Narration Bugs**
  - *Files:* `packages/client/src/components/{Hand/PlayerHand.tsx,UnitAbilityMenu/UnitAbilityMenu.tsx,OfferView/PixiOfferView.tsx,Combat/CombatOverlay.tsx}`, `packages/client/src/contexts/TurnNotificationContext.tsx`, `packages/shared/src/events/narrateRustEvent.ts`.
  - *Tasks:* Fix `UnitAbilityMenu` + `PlayerHand` unit activation to dispatch `LegalAction::ActivateUnit`; fix `PixiOfferView` spell/monastery/reward clicks to dispatch Rust `LegalAction`s; fix `TurnNotificationContext` `"turnEnded"` matching; fix `narrateRustEvent::formatCombatPhase` snake_case; fix literal `\u2192` / `\u26A0\uFE0F` in `CombatOverlay.tsx`.
  - *Verify:* `bun run build && bun run lint && bun run --filter @mage-knight/client test`.

---

### Phase 1 — Dead Code & Legacy Migration Purge (~38K LOC)
*All 4 workstreams are largely independent (merge 1B before 1C if `shared` exports shrink).*

- **Workstream 1A — Rust Dead Crates & Legacy Types (~5.7K LOC)**
  - Delete `crates/rl-core/`, `crates/mk-adapter/` (update workspace `Cargo.toml`).
  - Strip dead `PlayerAction` & payload structs from `mk-types/src/action.rs` (relocate `ManaSourceInfo`).
  - Delete `mk-engine/src/valid_actions/`, `mk-engine/src/parity_tests.rs`, `LegalAction::ResolveDiscardForCrystal`, `ActivePending::Discard`, `ActivePending::DiscardForCrystal`, 6 dead `CombatState` fields, `CityState.leader_enemy_id`, and redundant `ordered` arrays in `mk-features/src/vocab.rs`.
- **Workstream 1B — `packages/shared` Legacy Purge (~27.6K LOC)**
  - Delete obsolete TS-engine protocol pipeline (`schemas/network-protocol/v1/*`, `scripts/*`, dead protocol tests, CI `check:network-version` — replaced in 2A).
  - Delete 51 legacy TS event files, dead portions of `validActions.ts` & `actions.ts` & `events/categories.ts`, `networkProtocol.ts`, `connection.ts`, `startingValues.ts`, `schemaTypes.ts`, and 9 transitive-only dead modules.
- **Workstream 1C — Client Dead Files, `oxlint-plugin.js` & Repo Hygiene (~3.7K LOC)**
  - Delete unreachable/unmounted client files (`PixiAttackPool`, `PixiBlockPool`, `PixiPowerLine`, `AmountPicker`, `HexContextMenu/`, `explorationCinematic.ts`, `PixiCardActionMenu`, `CombatDragContext`, `manaSelectConfig`, `manaSourceHelpers`, `rust/index.ts`).
  - Prune 12 dead/obsolete rules in `oxlint-plugin.js`; extend `no-double-cast` to `packages/client/src`.
  - Delete `pnpm-lock.yaml`, archive/remove stale `docs/status.md`, update `CLAUDE.md` to reflect actual architecture.
- **Workstream 1D — Python SDK Dead Code (~2.1K LOC)**
  - Delete `examples/`, dead `TensorizedTransition` + unused worker IPC in `policy_gradient.py`, root `eval_checkpoint.py`, stale `import_tensorboard.py`, commented curriculum phases, dead WS types in `reporting.py`; add `numpy` to `pyproject.toml` and `eval_replays/` to `.gitignore`.
  - *(Per open decision)* Delete or quarantine broken HRL stack (`goal_tracker.py`, `hrl_policy.py`, `hrl_runner.py`, `_train_hrl`).

> **Stopping Point A:** All verified bugs fixed + ~38K LOC of dead legacy code removed.

---

### Phase 2 — Cross-Language Contracts & CI Safety Nets
*Two completely parallel tracks.*

- **Workstream 2A — Rust → TypeScript Generated Wire Types + CI `tsc`**
  - Add `tsc --noEmit` to `.github/workflows/ci.yml` for `packages/shared`, `packages/client`, and `packages/mage-dev`.
  - Narrow `GameContext.ts` `GameAction` strictly to `LegalAction`; remove `_rustActions` monkey-patching in `PlayerHand.tsx`.
  - Derive `ts_rs::TS` on `mk-types` (`LegalAction`, `ClientGameState`, `GameEvent`) and `mk-server` WebSocket envelope; generate TS bindings into `packages/shared/src/generated/`; enforce freshness in CI (`cargo test -p mk-types export_bindings && git diff --exit-code`).
  - Delete hand-maintained drift wrappers (`client/src/rust/types.ts` patch types, drifted `shared/src/types/clientState.ts`); optionally serialize `hex.ruinsToken` in Rust `ClientHexState`.
- **Workstream 2B — Rust → Python RL Feature Contract**
  - Export all 7 `*_SCALAR_DIM` constants and all 9 sorted vocabulary lists from `mk-python`.
  - Enforce element-for-element index parity in `packages/python-sdk/tests/test_rl_features.py` (not just sizes); import `TERMINATION_CAUSE_*` from `mk_python` in `vec_env_runner.py` & `evaluation/runner.py`.
  - *(Per open decision)* Optionally prune unused legacy TS vocab entries & `vocabulary_versions.py` if resetting checkpoint lineage.

> **Stopping Point B:** Every cross-language boundary is compiler- and CI-verified. Strong stopping point if you want maximum ROI without deeper internal refactors.

---

### Phase 3 — Rust Engine Single-Source-of-Truth Seams
*Can run in parallel with Phase 5 and Phase 6 once Phase 2 merges.*

- **Workstream 3A — Shared Combat Evaluators & `modifiers.rs`:** Extract shared combat sufficiency/block/damage evaluators used by both `legal_actions/combat.rs` and `action_pipeline/combat_actions.rs`; deduplicate hero damage/knockout (`apply_auto_damage` vs `apply_assign_damage_to_hero`) and `end_combat` 3x victory checks; replace 37 `.unwrap()` calls in `combat_actions.rs` with `ok_or_else(...)`; create centralized `modifiers.rs` with mandatory player scoping, typed IDs, and `next_instance_counter`-based ID generation.
- **Workstream 3B — Canonical Choice & Pending Descriptors:** Extract one exhaustive `choice_descriptions.rs` returning structured option labels consumed by `action_pipeline`, `client_state.rs` (replacing 345-LOC `pending_options`), and `mk-cli`.
- **Workstream 3C — `legal_actions/cards.rs` & Commerce Helpers:** Collapse 7 recursive `CardEffect` AST walkers in `legal_actions/cards.rs` into one exhaustive classification (eliminating `_ => true` silent catch-alls); deduplicate `PoweredBy`/sideways loops; extract shared `effective_influence`, `can_afford_mana`, and `recruit_unit_from_offer`.
- **Workstream 3D — Search Oracle Deduplication:** Delete 500+ LOC copy-pasted DFS solver in `tools/mk-combat-search/src/main.rs` and import `mk_engine::combat_search`; fix `combat_state_hash` omissions and parameterize `player_idx`; optionally extract `combat_search.rs` + `commerce_search.rs` into `crates/mk-search`.

> **Stopping Point C:** Core Rust gameplay rules have zero enumerate-vs-execute or modifier-scoping drift.

---

### Phase 4 — Seal `effect_queue`, Skills & `action_pipeline`
- **Workstream 4A:** Break the `effect_queue` ↔ `action_pipeline` cycle by moving the 20 skill `ChoiceResolution` arms out of `effect_queue/choice_resolution.rs` into `action_pipeline/skill_choices.rs` (deleting the 15 `pub(crate)` re-exports in `action_pipeline/mod.rs`); migrate `apply_resolve_maximal_effect` to `continuation::run_effects`; delete `utils::resume_continuation`; localize remaining multi-step card workflows where it reduces cross-file scatter.
- **Workstream 4B:** Replace fake `TerrainCost(0)` interactive-skill center markers + 3 `Option<*Center>` fields with a typed `InteractiveSkillCenter` state; extract `PendingChoice::noop_options(...)`; split 1,075-LOC `apply_legal_action` in `action_pipeline/mod.rs` into dispatch + `event_synthesis.rs` (fixing `CombatEnded.victory` and `UnitInstanceId` diffing) + `undo_policy.rs`.
- **Workstream 4C:** Centralize `WOUND_CARD_ID` and card/skill/unit/banner ID constants in `mk-data`, and adopt existing `mk_data::tactics::TACTIC_*` constants across `mk-engine`.

> **Stopping Point D:** Clean, acyclic, well-factored Rust workspace.

---

### Phase 5 — Frontend (`packages/client`) Structural Cleanup & Tests
*(Depends on Workstream 2A for generated `LegalAction` / `ClientGameState` types.)*

- **Workstream 5A:** Implement UI flows for the 19 unhandled `LegalAction` variants (artifact/AA/spell pending overlays, banner actions, cooperative assault, `AltarTribute`, `ApplyBlockBoost`, `BeginPeacefulMomentHealing`, `ReturnInteractiveSkill`).
- **Workstream 5B:** Merge `src/context/` + `src/contexts/`, memoize `GameProvider`, trim the 11-deep provider stack; unify `PixiPieMenu` + `PieMenuRenderer`; extract shared `usePixiOverlay` + single resize listener + shared carousel helpers (removing 10 `eslint-disable` comments).
- **Workstream 5C:** Split `legalActionUtils.ts`, `SitePanel.tsx` (remove duplicate `computeSiteInfo()`), and `useGameBoardRenderer.ts`; add `--z-*` CSS scale, clean 39 unused CSS vars & missing `--particle-x/y`; add integration tests for `RustGameConnection`, `GameProvider`, and core overlays.

---

### Phase 6 — RL Pipeline & Python SDK Performance & Modularization
*(Depends on Workstream 2B.)*

- **Workstream 6A:** Replace `PyList → np.array → .astype` in `mk-python/src/lib.rs` with `rust-numpy` / `np.frombuffer`; merge `search_batch_to_python` & `PyVecEnv::encode_batch`; deduplicate oracle loops across `mk-env` and `mk-python`; split `mk-env/src/lib.rs` into `single_env.rs`, `search.rs`, `lib.rs` (and decouple `training_scenario.rs` from Rayon `VecEnv`).
- **Workstream 6B:** Split `policy_gradient.py` into `network.py` (single declarative 9-pool table removing 3x duplication), `policy.py`, `checkpoint.py`; refactor `EpisodeBuffers` 25 parallel lists into `EnvEpisodeBuffer` and feed numpy directly into `optimize_ppo`; split `cli/train_rl.py` (shared `_run_ppo_update()`, `logging.py`, dataclass-driven `RewardConfig` flags).
- **Workstream 6C:** Replace magic `scalars[0..33]` indices in `mk-features/src/action_encoder.rs` with named `const` slot indices (resolving 24–26 overlap); make `ChoiceResolution` encoding exhaustive; fix fixed `[false; 7]` `CardCategory` assumption & hoist redundant per-hex/per-enemy computations in `state_encoder.rs`.

---

## 6. Explicit Non-Goals (Leave Alone)

- `LegalAction` parameterized action model & epoch-gated pipeline.
- Clean, focused `mk-engine` modules: `mana.rs`, `card_payment.rs`, `unit_eligibility.rs`, `undo.rs`, `scoring.rs`, `cooperative_assault.rs`, `dummy_player.rs`, `mk-server/src/main.rs` (beyond Phase 0B hotseat fixes).
- Large static data files in `mk-data/src/{cards,skills,enemies,units,tiles}.rs` (irreducible game data; only consider `OnceLock` caching for `get_card()` if profiling shows RL allocation pressure).
- `packages/python-sdk`'s `evaluation/`, `cli/evaluate.py`, `sim/rl/mcts.py`, and `viewer/`.
- Inline `#[cfg(test)]` blocks in `end_turn.rs` / `card_play.rs` / `movement.rs` (cosmetic only).
- `packages/mage-dev` (deprioritized; candidate for future removal).
