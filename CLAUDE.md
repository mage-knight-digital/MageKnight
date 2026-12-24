# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

**PRs should always target the `main` branch.**

## Git Worktrees

When working in a git worktree:
- Commit to the worktree branch
- When asked to "commit to main" or "merge to main", commit on worktree branch first, then merge into `main` from the main repo
- The worktree branch is temporary — `main` is the source of truth

The `packages/client/public/` folder is gitignored (contains large binary assets). A post-checkout hook in `.githooks/` automatically symlinks it from the main repo when you create a worktree.

If the symlink wasn't created automatically, run from the worktree:
```bash
MAIN_REPO="$(git worktree list --porcelain | head -1 | sed 's/worktree //')"
ln -s "$MAIN_REPO/packages/client/public" packages/client/public
```

## GitHub Project Management

Issues are tracked in [GitHub Projects](https://github.com/users/eshaffer321/projects/1). Use the skills below to manage work.

### Skills

| Skill | Purpose | Example |
|-------|---------|---------|
| `/ticket` | Create new issue from investigation | `/ticket wounds don't shuffle properly` |
| `/link` | Link issues as sub-issues or blockers | `/link #45 to #103` or `/link #45 blocked by #108` |
| `/work` | Start working on an issue | `/work #32` or `/work` (picks next) |
| `/done` | Complete work, create PR | `/done` |
| `/board` | View project board status | `/board` |
| `/next` | Get recommendation for next issue | `/next` or `/next quick` |

### Labels

**Priority:** `P0-critical`, `P1-high`, `P2-medium`, `P3-low`
**Type:** `bug`, `feature`, `edge-case`, `tech-debt`, `docs`
**Area:** `area:combat`, `area:cards`, `area:mana`, `area:turn`, `area:rest`, `area:movement`, `area:units`, `area:sites`, `area:ui`
**Complexity:** `complexity:low`, `complexity:medium`, `complexity:high`
**Status:** `needs-refinement` (stub tickets needing details)
**Scope:** `epic` (parent issue tracking a large feature via sub-issues)

### Workflow

1. **Find work**: `/next` recommends highest priority, or `/board` for overview
2. **Start work**: `/work #XX` moves issue to In Progress, gathers context
3. **Implement**: Follow issue acceptance criteria, update todos
4. **Complete**: `/done` creates PR with `Closes #XX`, moves to In Review

### Commit Messages

Reference issues in commits: `feat: implement mandatory card play (#32)`

PRs auto-close issues when merged via `Closes #XX` in PR body.

---

## Build & Test Commands

### Rust Engine (primary)

```bash
cd packages/engine-rs
cargo check              # Verify compilation
cargo test               # Run all tests
cargo clippy             # Lint
cargo test -p mk-engine  # Test specific crate
```

### Client + Server

```bash
bun run dev              # Rust WebSocket server + React client
bun run cli              # CLI game runner (release mode)
```

### Playwright E2E (Root `e2e/`, Node 22.x LTS)

```bash
bun e2e/src/assets.ts verify packages/client/public/assets
bun run --filter @mage-knight/shared build
MK_CLIENT_OUT_DIR=dist-e2e MK_E2E_BRIDGE=1 MK_ASSETS_BASE_URL=/assets MK_RUST_SERVER_URL=ws://invalid.invalid/ws bun run --filter @mage-knight/client build
cargo build --release --locked -p mk-server --bin mk-server --manifest-path packages/engine-rs/Cargo.toml
bun run typecheck:e2e
node e2e/tests/harness-checks.mjs
node ./node_modules/.bin/playwright install chromium
bun run test:e2e
# Headed / debug / 20-repeat Linux soak:
node ./node_modules/.bin/playwright test -c e2e/playwright.config.ts --headed
node ./node_modules/.bin/playwright test -c e2e/playwright.config.ts --debug
node ./node_modules/.bin/playwright test -c e2e/playwright.config.ts --repeat-each=20 --retries=0 --fail-on-flaky-tests
# Two-player lobby & startup spec (S4):
node ./node_modules/.bin/playwright test -c e2e/playwright.config.ts e2e/tests/multiplayer-lobby-startup.spec.ts
```

- **Two-player E2E fixture & token redaction:** `e2e/src/fixtures.ts` provides `twoPlayerSession` (two isolated Chromium contexts sharing one `mk-server` and `staticServer`, per-context tracing/video/screenshots, and dual `diagnostics-client-{a,b}.json` on failure; closes `contextB` then `contextA` before server teardown via `finalizeTwoPlayerSession`). `e2e/src/networkObserver.ts` exports `attachNetworkObserver`, `redactUrl`, and `redactSensitiveText` to scrub `sessionToken`/`sessionId`/`abandonSessionToken`/`abandonSessionId` case-insensitively from WS/HTTP URLs, error/warning strings, and JSON or raw WS frame payloads — never print raw tokens or return them across Playwright IPC.
- **Compile-time `__MK_E2E__` gate:** `packages/client/build.ts` accepts `MK_CLIENT_OUT_DIR` (default `dist`) and `MK_E2E_BRIDGE` (default `false`, defining `__MK_E2E__`). Ordinary `dist` must contain zero `__MK_E2E__`/`__mkE2E__`/`mk-e2e-bridge` references (enforced by `scripts/check-client-production-bundle.sh`). On Ubuntu 26.04 runners, Playwright `1.58.2` requires `PLAYWRIGHT_HOST_PLATFORM_OVERRIDE=ubuntu24.04-x64`.
- **Playwright suites (`e2e/tests/`):** S1 (`solo-actions-undo.spec.ts`), S2 (`solo-startup-rethink.spec.ts`), S3 (`solo-socket-resume.spec.ts`, using `e2e/src/wsDisconnectController.ts` to drop both sides of the routed `mk-server` WebSocket, hold reconnect/snapshots, verify credentialed `resume_local_game` via SHA-256 prefixes only, and assert clean recovery against the same `mk-server` PID), and S4 (`multiplayer-lobby-startup.spec.ts`, using `twoPlayerSession`). Shared solo helpers live in `e2e/src/soloHelpers.ts`.

### RL Training

```bash
cd packages/python-sdk && source .venv/bin/activate
bun run train-rl         # Start training
bun run tensorboard      # View metrics
```

---

## Architecture

The game engine is a Rust workspace at `packages/engine-rs/` with 8 crates and 3 tool binaries.

### Crate Dependency Graph

```
mk-types → mk-data → mk-engine → mk-features → mk-env → mk-python
                                        └─→ mk-adapter ←─ rl-core
                                                    tools: mk-cli, mk-server, mk-combat-search
```

### Crates

- **rl-core**: Generic vectorized RL environment framework for turn-based games

- **mk-types**: Core types — 13 branded ID newtypes (`CardId`, `SkillId`, `UnitId`, `EnemyId`, etc.), all game enums (`ManaColor`, `Element`, `Terrain`, `GamePhase`, `CombatPhase`, `Hero`, etc.), hex coordinates, `LegalAction` enum, `GameState`/`PlayerState`/`CombatState`/`MapState`, `PlayerFlags` bitfield (u32, 25 flags), `ActivePending` (28 variants, including `ChallengeRampagingSelection` for multi-hex rampaging challenges and `PursuitMoveChoice` for Pursuit tie-breaks) + `DeferredPending` (4 variants), `EffectType` (100+ discriminants), `CardEffect` enum, `ModifierEffect` (50+ variants), `ActiveModifier`, Mulberry32 RNG (seed-parity with TS)

- **mk-data**: Static game data — 120+ card definitions (basic actions, advanced actions, artifacts, spells), 31 unit definitions with 16 ability variants, 72 enemy definitions, 70 skill definitions with passive modifiers, 25 artifact cards, tile layouts (starting tiles + countryside + core), site properties, ruins tokens, hero decks, fame/level thresholds, tactic IDs

- **mk-engine**: Game logic — action pipeline (`apply_action()` → validate → execute → compute legal actions), effect queue (VecDeque-based, replaces TS recursive resolution), combat system (4-phase: Ranged/Siege → Block → Assign Damage → Attack), movement (terrain costs, provocation, tile exploration), mana operations (die pool, tokens, crystals), card play (basic/powered/sideways with mana payment), end turn/round, valid actions enumeration, card playability evaluation, site interactions (commerce, monastery, ruins), cooperative assaults, modifier system, reward system, undo (snapshot-based)

- **mk-features**: RL integration — state encoder (85 scalars + entity pools), action encoder (6 IDs + 34 scalars per action), 9 vocab tables, mode/source derivation, PyO3 `GameEngine` class with `encode_step()`

- **mk-adapter**: Mage Knight adapter implementing `rl-core` traits (`MkAdapter`, batch packing, step signals)

- **mk-env**: Vectorized RL environment for parallel training via Rayon

- **mk-python**: PyO3 module (`#[pymodule]`) exposing engine to Python

### Tool Binaries

- **mk-cli** (`tools/mk-cli/`): CLI game runner with random and human play modes
- **mk-server** (`tools/mk-server/`): WebSocket server bridging Rust engine to React client (dev playtest fixtures via `dev_launch_fixture` / raw JSON `scenario` require `MK_DEV_DEBUG=1` plus debug build or `--features dev-debug`; early two-sided concession uses out-of-band `ClientMessage::Concede` without `LegalAction` or a wire `epoch` field (still increments `state.action_epoch`) via `RoomRegistry::concede` / `LocalSessionRegistry::concede`, gated by `ScenarioConfig::allows_concede` and `mk_engine::end_turn::resolve_concede_winner` seam for `#445` teams)
- **mk-combat-search** (`tools/mk-combat-search/`): Exhaustive combat tree search benchmark (DFS vs MCTS)

### Other Packages

- **client** (`packages/client/`): React UI with hex map, card display, action menus
- **python-sdk** (`packages/python-sdk/`): RL training (PPO, REINFORCE), game viewer, tensorboard integration
- **mage-dev** (`packages/mage-dev/`): Dev tooling for trace generation and debugging
- **shared** (`packages/shared/`): Static game data catalogs, hex/terrain utilities, Rust event narration, UI-facing types, and runtime constants consumed by `packages/client`

---

## Core Systems (Rust Engine)

### Combat Oracle (`mk-engine/src/combat_search.rs`)

Exhaustive DFS oracle that finds the optimal combat action sequence. Used in RL training to auto-resolve combat (skipping the ~50-action combat decision tree).

- `CombatSearchConfig { node_limit, seed_rollouts }` — configurable search depth
- `combat_oracle_action()` exposed via PyO3 on `GameEngine`
- `combat_oracle: bool` flag on `VecEnv` / `SingleEnv` — when true, combat is auto-resolved on entry
- `mk-combat-search` tool binary benchmarks DFS vs MCTS performance

### Effect Queue (`mk-engine/src/effect_queue/`)

Queue-based (VecDeque), not recursive. Replaces the TS recursive resolution pattern.

```
EffectQueue::drain() loop:
  Atomic effects → mutate GameState directly
  Compound → decompose, push sub-effects to front
  Conditional → evaluate condition, push chosen branch to front
  Scaling → evaluate factor, push scaled effect to front
  Choice → filter resolvable options:
    0 → skip, 1 → auto-resolve, N → return NeedsChoice
```

When resolution pauses, remaining queue entries become a source-attributed continuation stored in player pending state. Choices and combat enemy selections own their continuations; custom pending effects retain theirs in `PendingQueue` until their final resolution. Nested effects resolve before the saved continuation.

**ChoiceResolution variants** (68 total): Standard, BorrowedSkill, CrystallizeConsume, DiscardThenContinue, ManaDrawDieSelect, ManaDrawTakeDie, BoostTarget, ReadyUnitTarget, HealUnitTarget, PureMagicConsume, UniversalPowerMana, SecretWaysLake, FlightDestination, RegenerateMana, DuelingTarget, InvocationDiscard, PolarizationConvert, CurseTarget, CurseMode, EnemyAttackIndex, ForkedLightningTarget, KnowYourPreyTarget, KnowYourPreyOption, PuppetMasterSelectToken, PuppetMasterUseMode, ShapeshiftCardSelect, ShapeshiftTypeSelect, RitualOfPainDiscard, NaturesVengeanceTarget, WolfsHowlArmorTarget, WolfsHowlAttackTarget, ManaOverloadColorSelect, SourceOpeningDieSelect, MasterOfChaosGoldChoice, DiscardForCrystalSelect, EnergyFlowTarget, ManaBoltTokenSelect, SacrificePairSelect, ManaClaimDieSelect, ManaClaimModeSelect, ManaSourceSelect, SongOfWindLake, SelectUnitModifier, PowerOfCrystalsGainColor, CrystalMasteryGainColor, ManaStormDieSelect, SpellForgeCrystal, PeacefulMomentConversion, BloodBasicManaSelect, BloodBasicAaSelect, BloodPoweredWoundSelect, BloodPoweredAaSelect, MagicTalentDiscardSelect, MagicTalentSpellSelect, MagicTalentGainSelect, ManaMeltdownColorSelect, MindReadColorSelect, CallToArmsUnitSelect, CallToArmsAbilitySelect, FreeRecruitTarget, WingsOfNightTarget, PossessEnemyTarget, ReadyUnitsBudgetSelect, MysteriousBoxUse, OrbOfTwilightColor, MysticalMapSlot, TomeOfRelearningGiveSkill, TomeOfRelearningTakeSkill

### Combat System

4-phase combat: **Ranged/Siege → Block → Assign Damage → Attack**

- `CombatState` (boxed — large, uncommon) tracks enemies, phase, damage, `attack_damage_absorbed` (per-attack unit damage carryover), fortification, city_color, `enemy_assignments`, `cooperative_participants`, `active_cooperative_participant_idx` (sequential cooperative assault)
- Unit damage assignment: non-resistant units take a Wound on any assigned damage > 0 and carry over excess above effective Armor; resistant units (`UnitDefinition.resistances` ∪ `GrantResistances`) subtract Armor without wounding first, then wound and subtract Armor again (`2×Armor` total); any non-wounding absorption (resistance or Banner of Fortitude) sets `PlayerUnit.used_resistance_this_combat` to lock the unit out for the rest of combat
- City defender bonuses by color: White (+1 Armor), Blue (+2 Attack Ice/Fire), Red (Brutal on Physical), Green (Poison on Physical)
- Dungeons/Tombs: units cannot participate, night mana rules apply
- Enemy abilities: Fortified, Unfortified, Swift, Brutal, Poison, Paralyze, Summon, SummonGreen, Cumbersome, Vampiric, ColdFireAttack, IceAttack, FireAttack, Elusive, ArcaneImmunity, Assassination, Defend, Resistance
- Instance IDs: `"enemy_0"`, `"enemy_1"` (not token-based); General Volkare's personal attack uses `VOLKARE_COMBAT_INSTANCE_ID` (`"volkare_0"`) with `CombatEnemyOrigin::VolkarePersonal { die_color }`
- Volkare combat (`CombatContext::Volkare`): entered via `combat::execute_enter_volkare_combat()` with `VolkareCombatOptions`, using `combat_resolution::enemy_definition()` (backed by 6 compile-time profiles in `mk_data::volkare_attack`), stronger Arcane Immunity (untargetable by attacks and immune to all special effects including `Disintegrate`/`Curse`/`Weaken`/`Chilling Stare`/`Taunt`), site/wall fortification up to `Triple` on `VolkareTroop`s only, Ranged/Siege troop-wipeout short-circuit, and `CompletedCombat::volkare_outcome` (`VolkareCombatOutcome`) retained until the next combat entry
- Early combat exit (`#35`): `EndCombatPhase` collapses directly to `combat_end::end_combat()` (irreversible checkpoint, no intermediate `CombatPhaseChanged`) whenever `CombatState::is_won()` holds (`RangedSiege`, `Block` after `DefeatIfBlocked`/zeroed attacks, or `AssignDamage` after Paralyze discard), keeping combat open beforehand for optional non-healing plays and `Undo`

### Action Pipeline

Every action flows through: validate → execute → compute valid actions.

Untrusted external inputs (`mk-server`) enter through `apply_checked_action()`, which validates `action_epoch` and current legality via `enumerate_legal_actions_with_undo()` before delegating to `apply_legal_action()`.

`LegalActionSet` is computed after each action and sent to the client. The client uses it to enable/disable UI elements.

### Mana System

Three mana sources:
1. **Die Pool**: Shared dice (players + 2). Day: gold available, black depleted. Night: reversed.
2. **Tokens**: Temporary mana from card effects. Returned at end of turn.
3. **Crystals**: Permanent storage (max 3 per color). Can convert to/from tokens.

Payment priority (automatic non-card costs — unit abilities, BuySpell, Altar tribute, lake movement, and the extra mana for Pure Magic, Mana Bolt, Crystallize, and Universal Power): matching-color token → gold token (wild, day/override) → matching-color Source die (shared pool before Mana Steal) → gold Source die (wild, day/override) → matching-color crystal.

### Modifier System

Tracks active effects with duration (`Turn`, `Combat`, `Round`, `Permanent`) and scope.

Query functions: `get_effective_terrain_cost()`, `get_effective_sideways_value()`, `is_rule_active()`

Modifiers expire automatically at phase boundaries.

### Undo System

Snapshot-based (replaces TS closure-based undo):
- `save()` = reversible checkpoint (most card plays, movement)
- `set_checkpoint()` = irreversible (tile reveals, RNG, conquest) — clears stack
- `restore_preserving_epoch(&mut state)` / `restore_next_epoch(&mut state)` restore in place while keeping `action_epoch` monotonic (used by `action_pipeline` and `mk-python`); `peek_snapshot()` inspects the top snapshot read-only

### Pending State

Consolidated from 20+ TS fields into:
- `ActivePending` — single blocking resolution (one at a time)
- `DeferredPending` — entries that accumulate (rewards, level-ups, fame trackers)
- `PendingQueue` — owns both, with `has_active()`, `is_empty()` helpers
- Cooperative Assault Sequential Execution (`GameState::cooperative_assault: Option<CooperativeAssaultState>`, `#471`) — orders participants in cyclic Round Order starting with the proposer (S15), flips Round Order tokens on invitees only (S17), draws face-down city defenders when an explored city has none, gives each participant a Pre-Move window (`state.combat == None`) for cards/healing/skills/voluntary adjacent rampaging challenges (S14), enters the city for fixed `2` Move and `-1` Rep (S10/S18) revealing only their assigned tokens plus provoked/challenged rampagers and pursuers (S12), scopes all enemy-targeting effects/summons/skills via `combat_resolution::player_faces_enemy()`, stacks city shields chronologically (`#474`), and defers conquest/all-participant withdrawal/Step 8 until the final participant finishes (or skips unaffordable `< 2` Move entry). Active-player routing flows through `legal_actions::{turn_owner_player_id, active_player_id, interactive_player_id}` backed by `cooperative_assault::active_cooperative_participant_id()`.
- Cooperative Faction Leader Assault (`#531`) — `CooperativeAssaultTarget { City, FactionLeader { faction } }` on `CooperativeAssaultProposal`/`CooperativeAssaultState` (`#[serde(default)]` = City), resolved by `cooperative_assault::resolve_cooperative_target` (unconquered city, else `active_faction_leader_at`; Graveyards and adventure sites never qualify, and closed cities remain blocked). Participant `entered` (formerly `entered_city`) records stepping onto the target hex. `entry_move_cost` is the fixed `2` for cities and `movement::evaluate_move_step` (terrain, overlay, and wall surcharges) for leaders; `-1` Rep only on fortified sites. Every participant's combat enters the leader (`liberation::leaders_at`) at its frozen level; `CombatState::exhausted_leader_ids` hides a fully-marked leader from later participants' targets. `combat_end::settle_faction_leader` is deferred while `active_participant_idx + 1 < participants.len()` and also runs in `finalize_cooperative_assault`, where the initiator stays if the leader fell (others withdraw) and a guarded Necropolis is liberated via `liberation::complete_liberation` once no tokens, pending spawns, or active leaders remain.
- Cooperative Assault Step 8 (`GameState::pending_cooperative_assault_end_turn`) — sequences post-assault Healing/Special Effects and `EndTurn` across participants in cyclic Round Order while keeping `current_player_index` on the proposer; turn/client/hotseat active-player routing flows through `legal_actions::{turn_owner_player_id, active_player_id, interactive_player_id}` (backed by `cooperative_assault::cooperative_end_turn_participant()`) and defers `check_round_end`/`advance_turn` until the final participant finishes.

### Reward System

Site conquest queues rewards to `player.pending`. Player must select before ending turn.

- Choice rewards (spell, artifact, AA): one FIFO `DeferredPending::Rewards` queue per player keeps all outstanding choices, including compound site rewards.
- Immediate rewards (fame, crystals): granted instantly
- Selected cards go to **top of deed deck** (drawn next round)

---

## Key Patterns & Gotchas

### RNG Threading
All randomness must thread through `RngState`:
```rust
let (result, new_rng) = shuffle_with_rng(cards, state.rng);
state.rng = new_rng;
```
Mulberry32 PRNG with seed-for-seed parity with the TS engine.

### Branded ID Types
`CardId`, `UnitId`, `EnemyId` are newtype wrappers around `Box<str>`. Use the `define_id!` macro.

### Deterministic Containers
**BTreeMap** everywhere instead of HashMap for deterministic iteration order. `ManaColor` derives `PartialOrd + Ord` for use as BTreeMap key.

### PlayerFlags Bitfield
25 boolean fields packed into `PlayerFlags(u32)` using `bitflags!`. Manual serde (serialize as u32). Includes `PURSUIT_RESOLVED_THIS_TURN = 1 << 24` for Shades of Tezla Pursuit movement-end gating.

### Pursuit (Shades of Tezla)
Tracked in `GameState::pursuing_enemies: Vec<PursuingEnemy>` (projected to `ClientGameState::pursuing_enemies`) rather than `HexState::enemies`, with combat provenance `CombatEnemyOrigin::Pursuer { pursuer_id, token_id, color }` (`is_required_for_conquest: false`) and standalone `CombatContext::Pursuit`. Core helpers live in `mk-engine::pursuit` (`assign_pursuer`, `has_pursuit_ability`, `has_pursuers_for_player`, `is_pursuit_attackable_location`, BFS `compute_pursuit_best_moves`, `snapshot_pursuit_turn`, `advance_pursuit_movers`, `resolve_pursuit_end_of_movement`, `apply_resolve_pursuit_move`). `LegalAction::EndMovement` is emitted only when pursued and `!PURSUIT_RESOLVED_THIS_TURN`.

### Boxed CombatState
`GameState.combat` is `Option<Box<CombatState>>` — boxed because CombatState is large and combat is uncommon.

### ArrayVec for Bounded Collections
Units (max 8) and banners (max 8) use `ArrayVec` to avoid heap allocation; `PlayerState::kept_enemy_tokens` uses `Vec`.

### PoweredBy Enum
- `PoweredBy::None` (wounds), `PoweredBy::Single(color)` (most cards), `PoweredBy::AnyBasic` (Crystal Joy)
- `.primary_color()` → `Option<BasicManaColor>` (Single→Some, else None)
- AnyBasic cards emit up to 4 PlayCardPowered legal actions (one per affordable basic color)
- `play_card()` accepts `override_mana_color: Option<BasicManaColor>` for AnyBasic powered plays

### Skills
- `apply_use_skill()` does NOT set `HAS_TAKEN_ACTION` or `PLAYED_CARD_FROM_HAND`
- Custom handlers return early (sideways skills, etc.), generic path uses EffectQueue
- `push_passive_skill_modifiers()` called when skill acquired (Permanent duration)
- Interactive skills: explicit `GameState::interactive_skill_center` (`InteractiveSkillPlacement { skill_id, owner_id, placement_turn, payload }`) and `GameState::pending_source_opening_returns` (`ReturnedSourceOpening`), with zero `OtherPlayers` mechanical modifiers; `ReturnInteractiveSkill` and `ManaOverload` share uniform Cooperative Skills eligibility (other player in multiplayer; owner on `turn == placement_turn + 1` in solo) and expiration (multiplayer: owner's next turn start; solo: turn start opens the next-turn window and expires placements once `turn > placement_turn + 1`; plus skipped turns, consecutive extra turns from `The Right Moment`/`Time Bending`, and `end_round`)
- Motivation cross-player cooldown: scan all players' `used_this_round`
- SIDEWAYS_SKILLS mutual exclusivity: check `active_modifiers` for conflicting sources

### Sites
- Dungeon/Tomb: `units_allowed=false`, `night_mana_rules=true`, re-enterable
- Plunder (village): draw 2, rep −1 (village stays usable; “burned” is monastery-only)
- Commerce: BuySpell (7 influence), LearnAA (6 influence), BurnMonastery (-3 rep, violet enemy, artifact reward)
- Conquest rewards: `queue_site_reward` → auto-grant or defer → `promote_site_reward`
- City-color commerce: Blue (spells), Green (AA from offer or deck), Red (artifact blind draw), White (elite unit + all types)
- Scenario rule flags (`ScenarioConfig`): `mines_require_liberation` (Mine guardians, Night+Units `EnterSite` liberation, +1/+2 Rep, Day/Night remote crystal grants, `Core1` exclusion), `cities_friendly_no_leader` (cities start conquered with no owner, 1 shield per player, +1 hand limit instead of +2 leader bonus), `fixed_city_tiles` (ordered city tiles instead of random shuffle), `random_cities` (shuffled 4-color `TileDeck::city_colors` pool popped via `movement::resolve_revealed_city_color()`, zero RNG calls when disabled), and `ScenarioEndTrigger::TilesRevealedAndMinesLiberated` (`N + 1` final turns once tile decks are empty and all mines conquered)
- Day/Night scheduling (`ScenarioConfig::day_night_sequence: DayNightSequence`): `setup.rs` resolves Round 1 via `day_night_sequence.time_of_day_for_round(1)` (driving initial tactics, mana source depletion, and `place_initial_tiles` ruins reveal) and `create_mana_source(..., day_night_sequence.rerolls_initial_special_mana(), ...)` so `DayNightSequence::NightArrival { reroll_initial_mana: true }` enforces all-basic starting Source dice on Round 1 while `end_round()` keeps standard `ceil(dice_count / 2)` rules via `create_mana_source(..., false, ...)`; `end_turn::resolve_next_round_time_of_day(state)` is the canonical round-transition extension point for Day/Night variants (#480/#481/#482), `DayNightSequence::DarknessIsComing` rolls two mana dice via `mana::roll_die_color` before `create_mana_source` at the end of each non-final Day round (setting `GameState::darkness_fallen = true` for permanent Night once either die is Black, omitting `ClientGameState::round_schedule`, and emitting `GameEvent::DarknessCheck` between `RoundEnded` and `TurnStarted`), and `end_round()` recycles exhausted same-time tactics under `TacticRemovalMode::AllUsed` when 4+ Day or 4+ Night rounds occur.
- Location overlay tiles (`MapState::overlay_tiles`, `OverlayTileType`, `ScenarioConfig::initial_overlays`): static definitions live in `mk_data::sites` (`OverlayMoveCost`, `OverlayProperties`, `get_overlay_properties`); `movement::place_overlay_tile()` replaces `hex.site` and clears `ruins_token`, `rampaging_enemies`, `enemies`, and `shield_tokens`; `movement::get_effective_hex_move_cost()` overrides base terrain cost and skips `TerrainOrAll::Specific` modifiers and `TerrainProhibition` for `OverlayMoveCost::Fixed(_)` (`HiddenValley`, `Necropolis`) while delegating `OverlayMoveCost::InheritTerrain` (`Graveyard`) to `hex.terrain`; `setup::apply_scenario_initial_overlays()` runs at the end of `place_initial_tiles()`.

- Liberate Location (Shades of Tezla, #534) — `ScenarioConfig::liberation_rules` applies after initial overlays and on exploration. Use `liberation::mark_location_for_liberation` for dynamic placement. An empty spawn list reserves a locked site for scenario-supplied guards or a leader. Supply those opponents before players need to enter. `MapState::liberation_sites` tracks guards still to draw, reward overrides and liberation status. `EnterSite` starts `CombatContext::LiberateLocation`. Surviving guards persist, and final victory updates the site, owner and optional shield. Guard beneficial effects with `player_location_unliberated` while keeping dark-site Night mana rules active.

### Faction Leaders (Shades of Tezla)

- Solo and multiplayer setup validate `ScenarioConfig::initial_faction_leader_levels` against the dials in `mk_data::faction_leaders`. Use the `try_create_*` entry points for fallible setup. The initial level determines accompanying counts. `GameState::faction_leaders` stores current markers and player-attributed shields.
- Use `CombatEnemyEntry::faction_leader` to freeze the level at entry and `combat_resolution::enemy_definition` for live lookups. A leader has normal Arcane Immunity and no pile token. Summon-only rows have `attacks = Some(&[])` with the replacement colors in `FactionLeaderLevelStats::summons`. `combat_actions::resolve_summons` draws one summoned enemy per `summons` entry for leaders (#1559).
- Leader combat (#530): `evaluate_attack` returns `leader_outcomes` — a successful attack marks `floor((attack - other_armor) / leader_armor)` levels (at least 1, capped at the unmarked levels) using the armor frozen at combat entry; an attack may target at most one leader, and each player gets one attack per leader per phase (`CombatState::faction_leader_attacked_in_phase`, cleared entering Block and Attack, filtered in `eligible_attack_targets`). `apply_resolve_attack` writes the attacker's Shield into `FactionLeaderState::marked_levels` and pays the printed Fame per marked level immediately; the leader only counts as defeated (`CombatEnemy::is_defeated`, no Block/AssignDamage attacks) once level 1 is marked. `combat_end::settle_faction_leaders_combat_end` then moves `current_level` to the highest unmarked level, or removes the marker (`defeated`, `current_level = 0`, `position = None`) when level 1 is marked; `marked_levels` are never cleared. Entering combat requires the entry level to equal the dial's live `current_level`. The combat oracle keys on `faction_leaders` marks and counts one Fame item per unmarked level.
- `draw_faction_enemy_or_substitute` draws one token with separate scenario and printed factions. Existing faction summons use this fallback to avoid drawing the opposing faction. RL vocabulary v14 adds both leader IDs, with the same ID across all levels.

### Faction Tokens (Shades of Tezla)
- Gated by `setup::are_faction_tokens_enabled(&scenario_config)` (`enabled_expansions.contains(&ExpansionId::ShadesOfTezla) && !just_fame_variant`) and `setup::is_just_fame_active(&scenario_config)` (`enabled_expansions.contains(&ExpansionId::ShadesOfTezla) && just_fame_variant`): non-Shades of Tezla and Just Fame games leave `GameState::faction_tokens` (`FactionTokenPiles`) empty with zero setup RNG perturbation and award no tokens even if faction-tagged enemies are defeated; when Just Fame is active, `combat::enemy_defeat_fame()` adds `+1` Fame on non-summoned faction enemy defeats (reused by `event_synthesis.rs` and `combat_search.rs`).
- Ownership uses `PlayerState::faction_tokens: Vec<OwnedFactionToken>` (`{ token_id, acquired_this_turn }`) + `used_faction_tokens_this_turn: Vec<FactionTokenId>`; `acquired_this_turn` is tracked per copy so acquiring a duplicate mid-turn leaves an older copy usable while locking the newly drawn copy until `reset_player_turn_inner()` clears both `acquired_this_turn` and `used_faction_tokens_this_turn`.
- Defeating a non-summoned faction enemy in `combat::settle_defeated_enemies()` draws 1 token, pushes `GameEvent::FactionTokenDrawn`, and triggers `undo_stack.set_checkpoint()` in callers (`faction_tokens_drawn > 0`); `DiscardFactionTokenForBonus` stays reversible via `Undo` and does not satisfy `EndTurn` minimum-turn flags.
- Abilities (`#527`, `mk-engine::faction_tokens`, `mk-data::faction_tokens::FactionToken{Category,Timing}`): `UseFactionToken` is a free action (usable while `KNOCKED_OUT`, never sets `HAS_TAKEN_ACTION_THIS_TURN` or `PLAYED_CARD_FROM_HAND_THIS_TURN`). Single-source combat tokens push `ModifierSource::FactionToken` one-shot modifiers (`SingleCardElement`, `SingleCardRanged`, `PhysicalAttackSourceBonus`, `IgnoreNextWound`, `VampiricChalicePending`); *Cloak of Shielding* uses a dedicated 1-wound negation hook in `evaluate_hero_damage()` and `apply_take_wound()` rather than `WOUND_IMMUNITY_ACTIVE`; *Mystical Map* reuses `legal_actions::explore::eligible_explore_slots()` and `movement::execute_explore_with_params()`; *Tome of Relearning* uses `skills::activation::remove_passive_skill_modifiers()` and `action_pipeline::on_skill_acquired()`.

### Dummy Player (Solo Mode)
In turn_order but NOT in `state.players`. Auto-executes turns.

### Borrow Checker Patterns
When processing effects that read and mutate state: collect from read-only → process draws → apply mutations (3 phases).

### Volkare/Entity Support (Lost Legion)
The Lost Legion expansion adds Volkare, a non-player antagonist entity stored in `GameState::volkare: Option<VolkareState>` (with constant actor ID `VOLKARE_ACTOR_ID` in `turn_order` when `VolkareMovementMode::Moving`) and map hex-edge walls in `MapState::walls: BTreeSet<HexEdge>`:
- Lifecycle, mana die, movement, Deed Deck AI prelude, and turn dispatch live in `mk-engine::volkare` (`spawn_volkare`, `set_volkare_position`, `remove_volkare_from_map`, `roll_volkare_mana_die`, `execute_volkare_move`, `VolkareDeckConfig`, `compose_volkare_deed_deck`, `init_volkare_deed_deck`, `classify_volkare_card`, `flip_volkare_card`, `reroll_volkare_matching_source_die`, `resolve_volkare_card_prelude`, `VolkareTurnDirective`, `execute_volkare_turn(state: &mut GameState)`)
- Deed Deck persistence (`VolkareState::{deed_deck, deed_discard}`, projected as `ClientVolkareState::{deed_deck_count, deed_discard}` with face-down cards hidden): index `0` is top of `deed_deck`, `deed_discard.last()` is top of discard; `end_round` never reshuffles Volkare's deck, depleting `deed_deck` triggers `VolkareTurnDirective::Frenzy` without announcing End of Round, and slowed turns (`round_order_token_flipped`) flip the token face up without flipping a Deed card; non-playing hero selection is shared with `dummy_player` via `mk_data::heroes::select_unused_hero`
- Army Clix Base composition (`4..=15` + deterministic balanced scaling above `15`) lives in `mk-data::volkare_army` (`get_volkare_dial_counts`, `get_volkare_army_counts`, `VolkareArmyCounts`); army state (`VolkareState::army: Option<VolkareArmyState>`, projected as `ClientVolkareState::army: Option<ClientVolkareArmy>`) and token lifecycle (`create_volkare_army`, `add_volkare_army_token`, `reveal_all_volkare_tokens`, `reveal_volkare_token`, `to_client_volkare_army`) live in `mk-engine::volkare_army` (elimination reuses `mk-engine::combat::remove_enemy_tokens`)
- `advance_past_non_player_turns` (`end_turn.rs`) and `apply_select_tactic` (`action_pipeline/tactics.rs`) handle both `DUMMY_PLAYER_ID` and `VOLKARE_ACTOR_ID`
- Scenarios call `volkare::initiate_volkare_attack` with the defender, troops and flee rules. `PendingVolkareAttack` routes play to the defender while Volkare retains his turn slot. `VolkareAttackDecision` allows fleeing when permitted, a Full Turn with turn-start mana grants, normal end-turn effects and a flipped token that skips the next regular turn (`TOOK_TURN_IN_ADVANCE` prevents a second expiration of new interactive skills), or Limited Combat without the free Source die, once-per-turn skills, extra turns or end-turn rewards and draw. A flipped token rules out a Full Turn. Both combat exits preserve the outcome for `on_volkare_attack_finished`. Combat search reads damage from `CompletedCombat` after Limited Combat clears the defender’s turn counters.
- Avoid hardcoding player index where a generic actor ID could work, keep combat state extensible (initiator/defender tracking), and don't assume a `PlayerState` exists without checking for `DummyPlayer` or `VolkareState`

---

## Red-Green-Refactor for Bug Fixes

**Always use red-green-refactor when fixing bugs:**

1. **RED**: Write a single failing test that reproduces the bug. Run it, confirm it fails.
2. **GREEN**: Implement the minimal fix. Run the test, confirm it passes.
3. **REFACTOR**: Clean up if needed. Add additional regression tests for related edge cases.

Do not mix failing and already-passing tests in the RED phase. Tests that confirm existing behavior are regression tests — add them after the fix, not before.

---

## No Magic Strings Policy

All identifiers use exported constants or const strings. Use constants in comparisons, match arms, struct literals. Never raw strings. Shared Rust entity IDs live in `mk-data` under `mk_data::{cards::CARD_*, enemies::ENEMY_*, scenarios::SCENARIO_*, skills::SKILL_*, tactics::TACTIC_*, units::UNIT_*}` (and collection constants `*_IDS`).

---

## Pre-Push Verification

**Always run before pushing:**
```bash
cd packages/engine-rs && cargo test && cargo clippy
```

For changes touching the client or shared types:
```bash
bun run build && bun run lint
```

## Pre-PR CodeRabbit Review

Before opening a PR (or pushing fixes to one), commit your changes and run CodeRabbit locally from the repo root. `--committed` reviews only commits, so uncommitted work is skipped; pass `.coderabbit.yaml` alongside existing `.coderabbit/instructions/*.md` files via `-c` (passing `-c` overrides `.coderabbit.yaml` auto-discovery, and skipping `.coderabbit/pre-merge-checks/*.md` avoids running PR-wide gates locally):

```bash
coderabbit review --agent --deep --committed --base origin/main -c .coderabbit.yaml .coderabbit/instructions/*.md
```

- Fix bugs and missing/weak tests now. Commit each fix (`--committed` and `git push` only see commits), rerun the Pre-Push Verification commands, then rerun CodeRabbit once with `--deep --committed --fresh` (`coderabbit review --agent --deep --committed --fresh --base origin/main -c .coderabbit.yaml .coderabbit/instructions/*.md`) to confirm (without `--fresh`, the rerun reuses the previous run's checkpoint and doesn't review again).
- Ticket structural/tech-debt findings (`/ticket`) and link them in the PR instead of chasing them.
- Stop after that second run: the review samples the diff, so each run can surface new nits.
- Write the PR description before pushing: the initial body for `gh pr create`, or edits to an existing PR's body. Editing it while CodeRabbit runs makes the checks inconclusive.

---

## Lint Error Policy

**Always fix the root cause of lint errors — never bypass them.**

- Do not use `#[allow(...)]`, `// eslint-disable`, `@ts-ignore`, `@ts-expect-error`, or similar suppression comments
- Do not modify linter config to weaken rules
- If a lint error seems incorrect, investigate the underlying issue first

**Bypass is only acceptable with strong justification:**
1. Perform a web search to confirm the bypass aligns with established best practices
2. Document the justification in a comment explaining why the bypass is necessary
3. The justification must be a genuine edge case (e.g., library type definitions are wrong, rule conflicts with framework requirements)

When in doubt, fix the code to satisfy the linter rather than silencing the warning.

---

## File Reference (Rust Engine)

| What | Where |
|------|-------|
| Core types (IDs, enums, state) | `packages/engine-rs/crates/mk-types/src/` |
| Card definitions (basic, AA, artifacts, spells) | `packages/engine-rs/crates/mk-data/src/cards.rs` |
| Skill definitions | `packages/engine-rs/crates/mk-data/src/skills.rs` |
| Enemy definitions | `packages/engine-rs/crates/mk-data/src/enemies.rs` |
| Volkare Clix Base army tables | `packages/engine-rs/crates/mk-data/src/volkare_army.rs` |
| Leader dials (`ENEMY_ELEMENTALIST_LEADER`, `ENEMY_DARK_CRUSADER_LEADER`) | `packages/engine-rs/crates/mk-data/src/faction_leaders.rs` |
| Volkare personal attack profiles | `packages/engine-rs/crates/mk-data/src/volkare_attack.rs` |
| Faction token definitions & piles | `packages/engine-rs/crates/mk-data/src/faction_tokens.rs` |
| Unit definitions | `packages/engine-rs/crates/mk-data/src/units.rs` |
| Site properties | `packages/engine-rs/crates/mk-data/src/sites.rs` |
| Tile layouts | `packages/engine-rs/crates/mk-data/src/tiles.rs` |
| Ruins tokens | `packages/engine-rs/crates/mk-data/src/ruins_tokens.rs` |
| Effect queue / resolvers | `packages/engine-rs/crates/mk-engine/src/effect_queue/` |
| Action pipeline | `packages/engine-rs/crates/mk-engine/src/action_pipeline/` |
| Combat logic | `packages/engine-rs/crates/mk-engine/src/combat.rs`, `packages/engine-rs/crates/mk-engine/src/combat_resolution.rs` |
| Guarded locations and liberation | `packages/engine-rs/crates/mk-engine/src/liberation.rs` |
| Movement | `packages/engine-rs/crates/mk-engine/src/movement.rs` |
| Valid actions / legal actions | `packages/engine-rs/crates/mk-engine/src/legal_actions/` |
| Card playability | `packages/engine-rs/crates/mk-engine/src/legal_actions/cards.rs` |
| End turn / round | `packages/engine-rs/crates/mk-engine/src/end_turn.rs` |
| Mana operations | `packages/engine-rs/crates/mk-engine/src/mana.rs` |
| Undo system | `packages/engine-rs/crates/mk-engine/src/undo.rs` |
| Volkare entity & army lifecycle | `packages/engine-rs/crates/mk-engine/src/volkare.rs`, `packages/engine-rs/crates/mk-engine/src/volkare_army.rs` |
| RL feature encoding | `packages/engine-rs/crates/mk-features/src/` |
| CLI game runner | `packages/engine-rs/tools/mk-cli/` |
| WebSocket server | `packages/engine-rs/tools/mk-server/` |
| Claude Code skills | `.claude/skills/` |



Always use Context7 MCP when I need library/API documentation, code generation, setup or configuration steps without me having to explicitly ask.
