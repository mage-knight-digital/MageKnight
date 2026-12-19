# Codebase Health Review & Refactoring Plan

> **Status:** Finalized v2 — decisions locked in, GitHub Epic (`#1208`) and 25 sub-issues (`#1209`–`#1233`) created and linked with sub-issue & `blocked by` dependencies on the `MageKnight Development` project board.
> **Parent Epic:** `#1208` — *Epic: Codebase Health & Architecture Refactoring*
> **Scope:** Full monorepo audit across `packages/engine-rs`, `packages/python-sdk`, `packages/shared`, `packages/client`, `packages/mage-dev`, and CI/tooling.
> **Audience:** Human maintainer + parallel coding agents executing independent workstreams in git worktrees.

---

## 1. Executive Summary & Locked-In Decisions

The Rust engine core is **fundamentally well-engineered** (65K prod LOC, 66K test LOC, only 5 prod `#[allow(...)]`, strong `LegalAction` architecture). The recent `#1131`–`#1192` refactoring wave left `effect_queue/` and card payment at a solid checkpoint — **while the highest-ROI health issues sit at the seams *between* subsystems**:

1. **~35K+ LOC of leftover TS→Rust migration debris** across `packages/shared`, `packages/client`, `packages/engine-rs`, `packages/python-sdk`, and `oxlint-plugin.js`.
2. **Unchecked cross-language boundaries** — CI never runs `tsc` on `packages/client`, `GameContext.ts` still has a legacy `any` union escape hatch, `mk-server` ↔ `client` wire types are hand-copied and drifted (while CI's `check:network-version` watches deleted TS-engine JSON schemas), and Rust↔Python RL vocabs/dims are manually duplicated.
3. **Confirmed silent bugs** caused directly by those seams across combat rules, deck orientation, site commerce, RL feature encoding (100% `<UNK>` map enemies + dropped PPO `target_enemy_ids`), and client UI (broken Pixi unit activation, offer clicks, turn toasts).

### Finalized Decisions
- **RL checkpoint compatibility:** Breaking old checkpoints to fix bugs is **approved**; also perform a **clean-slate purge** of the 43 unused legacy TS vocab rows (`ACTION_TYPE_VOCAB` / `SOURCE_VOCAB`) and `vocabulary_versions.py` (`#1215`).
- **Pure Rust RL direction & `rl-core` / `mk-env` convergence:** Commit to exploring **Pure Rust RL training** (`burn` / `tch-rs` / `candle`) and converging onto a **single `VecEnv`**, via a first-principles **RFC (`#1221`)** *before* deciding whether to evolve `rl-core` in place or redesign it natively around Rust tensors. Consequently, **skip Python trainer modularization (`policy_gradient.py` / `train_rl.py`)** and do **not** delete `rl-core`/`mk-adapter` yet.
- **Python HRL stack:** **Delete** the broken, untested HRL stack (`goal_tracker.py`, `hrl_policy.py`, `hrl_runner.py`, `_train_hrl` — 1.6K LOC) (`#1218`).
- **Wire protocol pipeline:** Run a first-principles **RFC (`#1220`)** designing the Rust-anchored protocol (type codegen, runtime `protocol_version` across independent Docker deploys, CI breaking-change guard, retiring obsolete TS schemas) — while **immediately** adding CI `tsc --noEmit` and narrowing `GameAction` strictly to `LegalAction` (`#1219`).
- **Write-only combat mechanics & Client Debug Panel:** Tracked as dedicated tickets — `#1213` for the 5 write-only combat mechanics, `#1214` for redesigning the Debug Panel on dev-gated Rust `mk-server` commands (deleting the broken TS debug tabs in `#1217`).
- **`packages/mage-dev`:** Deprioritized (candidate for future removal; untouched by this plan).

---

## 2. Evaluation of the Recent Refactor Wave (`#1131`–`#1192`)

| Part of Wave | Outcome | Remaining Seam |
|---|---|---|
| Scheduled end-turn effects (`#1131`, `#1133`, `#1135`) | **Clean & complete** for discard reclaim / deck placement | `BannerProtectionChoice` remains a separate `ActivePending` variant |
| Shared eligibility & choice helpers (`#1137`–`#1157`, `#1183`) | **Clean** (`card_queries.rs`, `unit_eligibility.rs`, `resolve_eligible_noop_choice`) | Model replicated for combat & commerce in `#1223`, `#1225` |
| Localized card workflows (`#1160`–`#1176`) | **Clean for 9 cards** (`peaceful_moment`, `magic_talent`, `blood_of_ancients`, `training`, `book_of_wisdom`, `tome_of_all_spells`, `spell_forge`, `mana_storm`, `call_to_arms`) | Remaining multi-step cards (`WingsOfNight`, `ReadyUnitsBudget`, `ManaClaim`, `Meditation`, `MaximalEffect`, `CircletOfProficiency`, `Decompose`, `DiscardForBonus`) addressed selectively in `#1227` |
| Continuation runtime (`#1177`–`#1185`) | **Clean** (`effect_queue/continuation.rs`) | `apply_resolve_maximal_effect` & redundant `utils::resume_continuation` cleaned up in `#1227` |
| Shared card payment (`#1187`) & source die ownership (`#1188`) | **Exemplary** single source of truth | Done — leave alone |
| Skill choice dispatch | **Untouched** | `effect_queue/choice_resolution.rs:176-375` calls back up into `action_pipeline::execute_*` for 20 skills — cycle broken in `#1227` |

---

## 3. Master Issue Tracker & Dependency Graph (Epic `#1208`)

### Immediately Unblocked Issues (Ready for Parallel Agents Right Now)
These **9 issues** have zero blockers and touch disjoint files (except coordinate `0A`/`G1` if editing `combat_resolution.rs` concurrently):

| Issue | Workstream | Priority | Area / Scope |
|---|---|---|---|
| `#1209` | `0A` | `P0-critical` | Rust combat & unit correctness bugs (`unit_def.armor`, `OneUnit` resistance, `enemy_has_resistance` ID, Curse `attack_index`, unit activation) |
| `#1210` | `0B` | `P0-critical` | Rust sites, end-turn, deck orientation, movement & hotseat server bugs (`BurnMonastery`, city commerce, `DeepMineChoice`, `Meditation`/`draw_one_card`, `SourceOpeningDieSelect`, `movement.rs`, `mk-server`) |
| `#1211` | `0C` | `P0-critical` | RL feature & PPO bugs (map enemies `<UNK>`, PPO `target_enemy_ids`, `Vocabulary::decode()`, `--no-undo`, `mk-python` `rl_mode`, double `episode/game_score`) |
| `#1212` | `0D` | `P0-critical` | Client live UI & narration bugs (Pixi unit activation, Offer View actions, turn notifications, `narrateRustEvent` snake_case, `CombatOverlay` literal escapes) |
| `#1218` | `1D` | `P1-high` | Delete broken Python HRL stack (1.6K LOC) & dead Python code, fix `pyproject.toml` & `.gitignore` |
| `#1213` | `G1` | `P1-high` | Standalone: Wire 5 write-only combat mechanics (`ConvertAttackElement`, non-Fortified `AbilityNullifier`, `UnitAttackBonus`, Taunt `damage_redirects`, Heroes/Thugs combat influence) |
| `#1220` | `2B` | `P1-high` | **RFC:** First-principles redesign of Rust `mk-server` ↔ client wire protocol pipeline |
| `#1221` | `2C` | `P1-high` | **RFC:** Pure Rust RL training architecture & single `VecEnv` convergence (`rl-core` vs `mk-env`) |
| `#1214` | `G2` | `P3-low` | Standalone (`needs-refinement`): Redesign Client Debug Panel on dev-gated Rust `mk-server` debug commands |

### Full Workstream & Dependency Table

| Phase | Issue | Key | Title | Blocked By |
|---|---|---|---|---|
| **0: Bugs** | `#1209` | `0A` | Rust combat & unit correctness bugs | — |
| | `#1210` | `0B` | Rust sites, end-turn, deck orientation & hotseat bugs | — |
| | `#1211` | `0C` | RL map-enemy `<UNK>`, PPO `target_enemy_ids` & vocab/runner bugs | — |
| | `#1212` | `0D` | Client Pixi unit activation, Offer View, turn toasts & JSX escapes | — |
| **Standalone** | `#1213` | `G1` | Wire 5 write-only combat mechanics | — |
| | `#1214` | `G2` | Redesign Client Debug Panel on Rust `mk-server` debug commands | — |
| **1: Purge** | `#1215` | `1A` | Remove dead `PlayerAction`, `valid_actions`, `parity_tests`, unused state variants & 43 legacy RL vocab rows | `#1211` |
| | `#1216` | `1B` | Remove ~14K LOC dead TS-engine events, `validActions` & legacy modules in `shared` | `#1212` |
| | `#1217` | `1C` | Remove ~3.9K LOC dead client components/debug tabs, dead `oxlint` rules, `pnpm-lock.yaml`, `docs/status.md` | `#1212` |
| | `#1218` | `1D` | Delete broken Python HRL stack (1.6K LOC) & dead Python code | — |
| **2: CI & RFCs** | `#1219` | `2A` | Add `tsc --noEmit` to CI & narrow `GameAction` strictly to `LegalAction` | `#1212`, `#1217` |
| | `#1220` | `2B` | **RFC:** First-principles Rust `mk-server` ↔ client wire protocol redesign | — |
| | `#1221` | `2C` | **RFC:** Pure Rust RL training & single `VecEnv` (`rl-core` vs `mk-env`) | — |
| | `#1222` | `2D` | Export `mk-features` scalar dims & sorted vocabs from `mk-python` + index-parity tests | `#1215` |
| **3: Engine Seams** | `#1223` | `3A` | Shared combat evaluators & centralized player-scoped `modifiers.rs` | `#1209`, `#1210` |
| | `#1224` | `3B` | Unified `ChoiceResolution` / pending option descriptor (`choice_descriptions.rs`) | `#1210` |
| | `#1225` | `3C` | Exhaustive `legal_actions/cards.rs` classification & shared commerce helpers | `#1210` |
| | `#1226` | `3D` | Deduplicate `mk-combat-search` against `mk-engine::combat_search` & fix `combat_state_hash` | `#1209` |
| **4: EQ/Skills** | `#1227` | `4A` | Break `effect_queue` ↔ `action_pipeline` skill cycle & finish continuation runtime adoption | `#1224`, `#1225` |
| | `#1228` | `4B` | Typed `InteractiveSkillCenter` & split `apply_legal_action` into dispatch + `event_synthesis.rs` | `#1223`, `#1224` |
| | `#1229` | `4C` | Centralize `WOUND_CARD_ID` & card/skill/unit/banner/tactic constants in `mk-data` | `#1215` |
| **5: Client** | `#1230` | `5A` | Wire the 19 unhandled Rust `LegalAction` variants in client UI | `#1219`, `#1220` |
| | `#1231` | `5B` | Unify `context/`+`contexts/`, consolidate Pixi pie menus, extract `usePixiOverlay`/carousel hooks | `#1217`, `#1219` |
| | `#1232` | `5C` | Split `SitePanel`/`legalActionUtils`/`useGameBoardRenderer`, CSS tokens & client integration tests *(done: site panels, selectors, healing recovery & shared site metadata; `#1258`/`#1246`/`#1248` landed separately)* | `#1216`, `#1217`, `#1219` |
| **6: Features** | `#1233` | `6A` | Named `const` slot indices & exhaustive `ChoiceResolution` encoding in `mk-features` | `#1211`, `#1215` |

```mermaid
flowchart TD
    subgraph P0["Phase 0: Confirmed Bug Fixes"]
        I0A["#1209 (0A: Combat/Unit Bugs)"]
        I0B["#1210 (0B: Sites/EndTurn/Deck/Server)"]
        I0C["#1211 (0C: RL/PPO Bugs)"]
        I0D["#1212 (0D: Client Live Bugs)"]
    end

    subgraph P1["Phase 1: Dead Code Purge"]
        I1A["#1215 (1A: Rust Legacy + Vocab Clean Slate)"]
        I1B["#1216 (1B: shared Legacy Purge)"]
        I1C["#1217 (1C: Client Dead Files + oxlint)"]
        I1D["#1218 (1D: Python HRL + Dead Code)"]
    end

    subgraph P2["Phase 2: CI Safety Nets & RFC Spikes"]
        I2A["#1219 (2A: CI tsc + LegalAction)"]
        I2B["#1220 (2B: RFC Wire Protocol)"]
        I2C["#1221 (2C: RFC Pure Rust RL & VecEnv)"]
        I2D["#1222 (2D: Rust->Python Vocab Parity)"]
    end

    subgraph P3["Phase 3: Rust Engine Seams"]
        I3A["#1223 (3A: Combat Eval + modifiers.rs)"]
        I3B["#1224 (3B: Canonical Choice Descriptors)"]
        I3C["#1225 (3C: Exhaustive Card Pruning + Commerce)"]
        I3D["#1226 (3D: Dedup mk-combat-search)"]
    end

    subgraph P4["Phase 4: Seal EQ, Skills & Pipeline"]
        I4A["#1227 (4A: Break EQ<->AP Cycle)"]
        I4B["#1228 (4B: InteractiveSkillCenter + Split Pipeline)"]
        I4C["#1229 (4C: mk-data ID Constants)"]
    end

    subgraph P5["Phase 5: Client Cleanup & Tests"]
        I5A["#1230 (5A: 19 Missing LegalActions)"]
        I5B["#1231 (5B: Contexts, Pie Menu & Pixi Hooks)"]
        I5C["#1232 (5C: Monoliths, CSS & Tests)"]
    end

    subgraph P6["Phase 6: Rust RL Features"]
        I6A["#1233 (6A: action_encoder Constants & Exhaustiveness)"]
    end

    I0C --> I1A --> I2D
    I0C --> I6A
    I1A --> I6A
    I1A --> I4C

    I0D --> I1B --> I5C
    I0D --> I1C --> I2A
    I0D --> I2A
    I1C --> I5B
    I1C --> I5C
    I2A --> I5A
    I2B --> I5A
    I2A --> I5B
    I2A --> I5C

    I0A --> I3A --> I4B
    I0B --> I3A
    I0B --> I3B --> I4A
    I3B --> I4B
    I0B --> I3C --> I4A
    I0A --> I3D
```

---

## 4. Clean Stopping Points

- **Stopping Point A (After Phase 0 + Phase 1: `#1209`–`#1212`, `#1215`–`#1218`):** All confirmed silent bugs fixed with red-green-refactor tests, and ~35K+ LOC of legacy TS-engine / HRL debris removed.
- **Stopping Point B (After Phase 2: `#1219`–`#1222`):** CI runs `tsc --noEmit`, `GameAction` is strictly `LegalAction`, Rust↔Python vocabs/dims are index-verified, and both big architectural RFCs (Wire Protocol & Pure Rust RL / Single `VecEnv`) have concrete approved designs ready for implementation.
- **Stopping Point C (After Phase 3 + Phase 4: `#1223`–`#1229`):** Core Rust engine is acyclic, single-source-of-truth across combat/sites/modifiers/choice descriptions, and free of raw ID magic strings.
- **Stopping Point D (After Phase 5 + Phase 6A: `#1230`–`#1233`):** Client has full `LegalAction` coverage, unified Pixi/context architecture, and real integration tests; `mk-features` is hardened for either Python or Pure Rust RL training.

---

## 5. Explicit Non-Goals (Leave Alone)

- `LegalAction` parameterized action model & epoch-gated pipeline.
- Clean, focused `mk-engine` modules: `mana.rs`, `card_payment.rs`, `unit_eligibility.rs`, `undo.rs`, `scoring.rs`, `cooperative_assault.rs`, `dummy_player.rs`, `mk-server/src/main.rs` (beyond `#1210` hotseat fixes and `#1220` protocol RFC).
- Large static data files in `mk-data/src/{cards,skills,enemies,units,tiles}.rs` (irreducible domain data; only consider `OnceLock` caching for `get_card()` if profiling shows RL allocation pressure).
- `packages/python-sdk` trainer refactoring (`policy_gradient.py` / `train_rl.py` / `vec_env_runner.py` modularization) — deliberately skipped pending Pure Rust RL RFC `#1221` (only Phase 0C bug fixes `#1211`, Phase 1D dead-code purge `#1218`, and Phase 2D parity check `#1222` touch Python).
- `packages/python-sdk`'s `evaluation/`, `cli/evaluate.py`, `sim/rl/mcts.py`, and `viewer/`.
- `crates/rl-core` & `crates/mk-adapter` — untouched until RFC `#1221` decides the exact single-`VecEnv` target architecture.
- Inline `#[cfg(test)]` blocks in `end_turn.rs` / `card_play.rs` / `movement.rs` (cosmetic only).
- `packages/mage-dev` (deprioritized; candidate for future removal).
