# General Volkare Reference (The Lost Legion)

Source: Mage Knight: The Lost Legion Expansion Rulebook & General Volkare Clix Base.

## Clix Base Army Composition (Levels 4–15)

Volkare's army is configured by his Clix Base level (`VOLKARE_MIN_LEVEL = 4`, `VOLKARE_DIAL_MAX_LEVEL = 15`). Volkare is never lower than level `4`.

| Level | White (Lost Legion Elite) | Gray (Lost Legion Common) | Red (Draconum) | Green (Orc Khans) | Total |
|---:|---:|---:|---:|---:|---:|
| 4 | 0 | 1 | 1 | 2 | 4 |
| 5 | 1 | 0 | 1 | 2 | 4 |
| 6 | 1 | 0 | 1 | 3 | 5 |
| 7 | 1 | 0 | 2 | 2 | 5 |
| 8 | 1 | 1 | 2 | 2 | 6 |
| 9 | 1 | 1 | 2 | 3 | 7 |
| 10 | 1 | 1 | 2 | 5 | 9 |
| 11 | 2 | 0 | 2 | 5 | 9 |
| 12 | 2 | 0 | 2 | 6 | 10 |
| 13 | 2 | 0 | 2 | 7 | 11 |
| 14 | 2 | 0 | 3 | 6 | 11 |
| 15 | 2 | 1 | 3 | 6 | 12 |

## High-Level Scaling (`level > 15`)

For cooperative or higher-difficulty scenarios requiring a level above `15`, `mk_data::volkare_army::get_volkare_army_counts(level)` deterministically splits `level` into `k = ceil(level / 15)` balanced dial parts of sizes `base = level / k` and `base + 1`, summing `rem = level % k` copies of `dial(base + 1)` and `k - rem` copies of `dial(base)`.

- Every component lies in `8..=15` (never dropping below `VOLKARE_MIN_LEVEL = 4`, including odd levels such as `17 = 8 + 9`).
- Examples: Level `16 = 2 × dial(8) = (2W, 2G, 4R, 4Gr)`, Level `36 = 3 × dial(12) = (6W, 0G, 6R, 18Gr)`, Level `50 = 2 × dial(12) + 2 × dial(13) = (8W, 0G, 8R, 26Gr)`.

## Army Token Lifecycle

- **Draw order**: `mk_engine::volkare_army::create_volkare_army` draws tokens deterministically in canonical order `White → Gray → Red → Green` via `TokenPileStore::draw_token`. If a color's draw and discard piles are both empty, remaining draws for that color are skipped without panicking so subsequent colors still draw normally.
- **Visibility**: Tokens start face down (`is_revealed: false`) unless scenario rules specify `face_up: true`. `ClientVolkareArmy` redacts `token_id` to `None` while face down via `client_state::to_client_hex_enemy`.
- **Reinforcements & elimination**: `add_volkare_army_token` appends a drawn token; combat cleanup removes defeated tokens one-for-one by exact `EnemyTokenId` via `combat::remove_enemy_tokens` and discards them to their color discard pile unless held by Puppet Master.
- **Defeat condition**: `VolkareArmyState::is_defeated()` is `true` once `tokens` is empty (all troops protecting Volkare have been eliminated).

## Personal Attack Table (Mana Die Roll)

Before Volkare combat starts, Volkare's dedicated 6-sided mana die is rolled (or reused via `VolkareCombatOptions::pre_rolled_die` for sequential cooperative combat) to determine his single personal attack (`mk_data::volkare_attack::get_volkare_attack_def`). Every die face includes `Brutal`, `Assassination`, and `ArcaneImmunity`:

| Mana Die | Attack | Element | Abilities |
|---|---:|---|---|
| Red | 3 | Fire | Brutal, Assassination, Arcane Immunity |
| Blue | 3 | Ice | Brutal, Assassination, Arcane Immunity |
| Green | 4 | Physical | Brutal, Assassination, Arcane Immunity, Poison |
| White | 3 | Physical | Brutal, Assassination, Arcane Immunity, Swift |
| Black | 3 | Physical | Brutal, Assassination, Arcane Immunity, Paralyze |
| Gold | 3 | ColdFire | Brutal, Assassination, Arcane Immunity |

## Combat Core Rules (`CombatContext::Volkare`)

- **Combat structure & fortification**: Uses the standard 4-phase combat pipeline (`RangedSiege -> Block -> AssignDamage -> Attack`). Volkare's troops (`CombatEnemyOrigin::VolkareTroop`, `is_required_for_conquest == true`) are **not fortified by default**; fortification applies only when attacking Volkare at a fortified site (`is_at_fortified_site`) or across a map wall (`is_wall_fortified`), stacking with printed `Fortified` up to `Fortification::Triple` (ignored by `Unfortified` troops or `RuleOverride::IgnoreFortification`, and never applied to provoked rampaging enemies).
- **Untargetability & stronger Arcane Immunity**: General Volkare (`CombatEnemyOrigin::VolkarePersonal`, `VOLKARE_COMBAT_INSTANCE_ID = "volkare_0"`) cannot be targeted by attacks (`RangedSiege` or `Attack`) and is immune to **all** special effects that would destroy him, skip his attack, reduce/alter his stats or abilities, or redirect his damage — strictly stronger than base-game `ArcaneImmunity` (blocks `Disintegrate`, `Curse`, `Weaken`, `Chilling Stare`, `Taunt`, `Wings of Night`, `Possess`, `Forked Lightning`, `Know Your Prey`, `Dueling`, `Nature's Vengeance`, `Disease`, `Banner of Fear`, `Burning Shield` Destroy, and `Shield Bash`).
- **Blocking & damage**: Volkare's personal attack can be blocked in any order alongside surviving troops during `Block`. Unblocked personal attacks enforce `Assassination` (units cannot absorb damage; Hero must take it) and `Brutal` (2× damage; wounds go to hand).
- **Defeat & Ranged/Siege wipeout**: To defeat Volkare, all of his troops must be eliminated. If all `VolkareTroop`s in combat are defeated during `RangedSiege`, Volkare's personal attack is skipped immediately (ending combat right away with an irreversible undo checkpoint when no provoked rampagers survive, or cancelling Volkare's attack while proceeding to `Block` for surviving rampagers).
- **End-of-combat reconciliation**: Defeated `VolkareTroop` tokens are permanently removed from `VolkareState.army` and discarded to `state.enemy_tokens`, even on partial/failed combats. Fighting Volkare never conquers any site or places shields on `combat_hex_coord`; failed assaults with `assault_origin.is_some()` withdraw the player regardless of `is_at_fortified_site`; once `VolkareState.army` becomes empty, `remove_volkare_from_map` marks Volkare defeated. Exact results are exported via `CompletedCombat::volkare_outcome` (`VolkareCombatOutcome`).

## Player-Initiated Assault (`#490`) & Forced Withdrawal

- **Move-to-assault dispatch**: Moving onto an active Volkare's space (`volkare::is_volkare_at`) via `LegalAction::Move` (normal movement, `Underground Attack`, `Space Bending`, etc.) takes precedence over underlying site assault (`detect_assault`) and bypasses site-conflict blocks (rival-owned Keep PvP / empty garrison pile, city-entry restrictions, closed Portal PvP). Movement ends immediately (`move_points = 0`), incurs **0 Reputation loss**, and sets `assault_origin = Some(from)` (triggering `Heroes` 2-Influence assault gating). When unprovoked rampaging enemies are adjacent to Volkare's space, movement pauses in `ActivePending::ChallengeRampagingSelection` (`RampagingChallengeOrigin::VolkareAssault`) **before** Volkare's army tokens are revealed or his mana die is rolled (so prior reversible moves remain undoable unless another reveal occurred); confirming (or adding the final optional hex) reveals his army, rolls his mana die, enters combat, and sets an irreversible undo checkpoint.
- **Fortification & provoked/challenged rampagers**: `movement::is_volkare_hex_fortified` fortifies Volkare's troops on any `Keep`, `MageTower`, or intact `City` (conquered or unconquered) — never `VolkaresCamp` (`fortified: false`) or destroyed cities. Crossing an adjacent wall edge adds `is_wall_fortified = has_wall_between(..., from, target)` (automatically `false` for `Space Bending` jumps of distance `≥ 2`). Provoked and optionally challenged rampaging enemies join as separate non-required `CombatEnemyOrigin::MapToken` entries (not required to defeat Volkare); challenging an adjacent rampaging enemy across a wall from Volkare's hex fortifies only that challenged rampager via `wall_fortified_enemy_ids` without leaking wall fortification onto Volkare's troops or unwalled provoked rampagers.
- **Free withdrawal & Forced Withdrawal**: Failing a Volkare (or fortified-site) assault returns the Hero to `assault_origin` for free and pops the failed destination from `PlayerState::turn_move_history`. At `EndTurnStage::Start` (before Pursuit, site benefits, and `expire_modifiers_turn_end`), `movement::apply_forced_withdrawal` checks `movement::is_safe_space` (honoring `ModifierEffect::TerrainSafe`, rampaging/assault/Volkare occupancy, and co-located heroes outside open Portals / conquered Cities) and backtracks along `turn_move_history`, adding 1 Wound to hand per step backtracked (`wounds_received_this_turn.hand += 1`, not blocked by `WOUND_IMMUNITY_ACTIVE`).

## Cooperative Combat — Assault & Defense (`#491`)

- **State & module**: `mk_engine::volkare_coop` owns `GameState::pending_volkare_coop` (`PendingVolkareCoopState`) and exports `initiate_volkare_cooperative_defense`, `VolkareCoopDefenseOptions`, `split_volkare_army_by_group`, `generate_volkare_distributions`, `apply_propose_volkare_coop`, `apply_respond_volkare_coop`, `apply_cancel_volkare_coop`, `apply_decline_volkare_coop_defense`, and the scenario seam `on_volkare_coop_finished` (consumed by `#506` and `#508`).
- **Elite vs. Common split & bounded enumeration**: Volkare's army partitions into Elite (`White | Red`) and Common (`Gray | Green`). Proposals assign `(elite_count, common_count)` per participant (Assault requires `>= 1` token per participant; Defense allows `0`-token opt-outs and subgroup re-proposals). `generate_volkare_distributions` enumerates exact compositions up to `MAX_ENUMERATED_DISTRIBUTIONS = 128` and switches to deterministic representative splits above the cap while `apply_propose_volkare_coop` validates any mathematically valid split.
- **Agreement & sequential execution**: Once accepted (or immediately in Defense when the coordinator takes all tokens), each pool is shuffled independently via `state.rng.shuffle`, all army tokens are revealed, and Volkare's mana die is rolled once (`shared_die_color`). Participants execute sequentially in cyclic Round Order with Source dice retained (`used_die_ids`) until post-battle Step 8 / post-defense cleanup.
  - **Assault**: Invitees flip `ROUND_ORDER_TOKEN_FLIPPED` (proposer does not). Each participant enters a `PreMove` window paying normal `evaluate_move_step` cost from `assault_origin`, faces site fortification on fortified hexes plus per-edge wall fortification, and claims any provoked rampaging hexes so later participants never re-fight them (`claimed_provoked_hexes`). Defeated troops are permanently removed from `VolkareState.army`. If all participants defeat their shares (`volkare.army.is_defeated()`), Volkare is removed, the proposer stays on `volkare_coord`, and all others return to `assault_origin`; if any participant fails, all withdraw to `assault_origin` before Step 8.
  - **Defense**: Earliest defender in cyclic Round Order after Volkare is the coordinator (`Proposing`). Declining returns the proposal to `Proposing` (or `DeclineVolkareCoopDefense` reports `agreement_reached: false`). Participating defenders choose `FaceVolkareLimited` or `FaceVolkareFullTurn` (via `ResolveVolkareAttack`; Full Turn disallowed if `ROUND_ORDER_TOKEN_FLIPPED` or hand holds only Wounds). Fortifications are `false` for all legs. Limited defenders clean up via `cleanup_limited_combat_turn` after all legs finish; Full-Turn defenders run Step 8 (`CooperativeAssaultEndTurn::volkare_defense_outcome`) before resuming past Volkare's turn slot without double-decrementing final turns.

## Volkare's Return Scenario (`#506`)

Registered as `SCENARIO_VOLKARES_RETURN_1P..4P` (`"volkares_return_1p"..="volkares_return_4p"`). Runs 6 rounds (3 Day + 3 Night) on `MapShape::Open4` with `StartingB` at `(0, 0)`, `CoreVolkare` at `NE` `(1, -3)` (excluded from `has_core_tile_revealed` for Elite Unit dealing when `volkare_camp_tile == Excluded`), and 2 initial Countryside tiles at `E` `(3, -2)` and `SE` `(2, 1)`. Uses `extra_source_dice = 1`, `extra_unit_offer_slots = 1`, `remove_competitive_spells = true`, `remove_interactive_skills = false`, `TacticRemovalMode::AllUsed` in 1p (Volkare's tactic is never removed), and `TacticRemovalMode::None` in 2p–4p.

### Difficulty Matrix (`volkare_return_difficulty_params` / `apply_volkare_difficulty`)

| Combat Level | City Level (1p / 2p / 3p / 4p) | Volkare Army Level (1p / 2p / 3p / 4p) | Base Defeat Bonus |
|---|---|---|---|
| `Daring` | `4 / 6 / 8 / 10` | `5 / 10 / 15 / 20` | `+30` |
| `Heroic` (default) | `6 / 9 / 12 / 16` | `8 / 16 / 24 / 32` | `+40` |
| `Legendary` | `10 / 14 / 18 / 22` | `12 / 24 / 36 / 48` | `+50` |

| Race Level | Wounds in Deed Deck | Indecisive Units (1p / 2p / 3p / 4p) | Race Multiplier |
|---|---|---|---|
| `Fair` (default) | `18` | `1 / 2 / 3 / 4` | `×1.0` |
| `Tight` | `15` | `2 / 3 / 4 / 5` | `×1.5` |
| `Thrilling` | `12` | `3 / 4 / 5 / 6` | `×2.0` |

- City levels `> 11` use `mk_data::city_garrison::get_scaled_city_garrison(color, level)` (splitting into `ceil(level/2) + floor(level/2)`); `MAX_HEX_ENEMIES` is `16` (level 22 produces 10 tokens).
- `VOLKARE_RETURN_DIRECTIONS` = `{ white: NE, blue: E, green: SE }`.

### Indecisive Units & Turn Phases

- **Indecisive Units**: First `N` unit offer slots are marked with `[Red, Blue, Green, White, Gold, Black]` at setup and round-end refresh (`refresh_indecisive_unit_marks`). All unit offer mutations route through `volkare::remove_unit_offer_at` and `volkare::push_unit_offer` so marks remain index-locked and mid-round additions (`AddEliteToOffer`, rewards, free recruits, `Bonds of Loyalty`) stay unmarked (`None`).
- **Wound Card**: Rolls Volkare's mana die; if a unit slot bears that crystal color, removes that unit from the game; adds 1 face-down `Gray` token to Volkare's army.
- **Phase 1 (Exploring, no City revealed)**: `Green/Blue/White` move 1 step (Action) or 2 separate steps (Spell) in the card's scenario direction (falling back to closest angular valid `Open4` hex), revealing unexplored tiles without awarding Fame. `Red Action` attacks an adjacent Hero (highest Fame, then cyclic Round Order) without moving; `Red Spell` checks distance 1 then distance 2 and returns to origin without Hero withdrawal.
- **Phase 2 (Race for the City)**: Non-Wound cards (`Red` uses `Blue` tie-breaker) move strictly closer to the City across virtual/off-map hexes without revealing tiles.
- **Phase 3 (Battle for the City, distance 1 from City)**:
  - Unconquered City -> immediate loss.
  - Conquered, 0 defenders -> first time sets `is_burned = true` (disables City interaction, commerce, and hand-limit bonus while preserving `is_conquered = true`); second plunder -> immediate loss.
  - Conquered, `>= 1` defenders -> mandatory fight (`can_flee: false`). Defeating `< players.len()` troops (or declining defense) -> immediate loss; defeating `>= players.len()` troops fends Volkare off 1 step to distance `2` (a Spell's Step 2 moves him back adjacent).
- **Frenzy (empty Deed Deck)**: Executes 2 Blue Spell steps with no Source die reroll and no reshuffle.
- **End & Scoring**: Destroying Volkare's army triggers final turns (`players.len() + 1` on player turn / `players.len()` on Limited/Defense) and skips Volkare thereafter. Victory scoring uses `LowestFame` + `CoopBestOnly` (no titles) + `20` per conquered City + `round((base_bonus + 2 * deed_deck.len()) * race_multiplier)`. All losses clear `winning_player_id = None` and `is_tied = false`.

## Volkare's Return: Blitz Variant (`#507`)

Registered as `SCENARIO_VOLKARES_RETURN_BLITZ_1P..4P` (`"volkares_return_blitz_1p"..="volkares_return_blitz_4p"`). Reuses `#506`'s `VolkareReturnConfig` with `is_blitz: true`, `VOLKARE_RETURN_DIRECTIONS`, `retreat_wounds_by_round: [2, 3, 4]` (index `2` unreachable in 4 rounds), `allow_city_plunder_and_fend_off: true`, and all Volkare AI/Phase/Indecisive/scoring code via `volkare_return_difficulty_params_for_variant`.

| Aspect | Epic (`#506`) | Blitz (`#507`) |
|---|---|---|
| Rounds | `6` (3 Day, 3 Night) | `4` (2 Day, 2 Night) |
| Countryside tiles (1p / 2p / 3p / 4p) | `7 / 8 / 10 / 12` | `5 / 6 / 8 / 10` |
| Core non-city tiles (1p / 2p / 3p / 4p) | `1 / 2 / 3 / 4` | `1 / 1 / 2 / 3` |
| City tiles | `1` | `1` |
| Starting Fame / Reputation | `0 / 0` | `+1 / +2` |
| Level-up Fame Bonus | `0` | `+1` per level line crossed |
| Source Dice (`extra_source_dice`) | `players + 3` (`1`) | `players + 4` (`2`, 4p = `MAX_SOURCE_DICE = 8`) |
| Unit Offer Slots (`extra_unit_offer_slots`) | `players + 3` (`1`) | `players + 4` (`2`) |

### Blitz Difficulty Matrix (`volkare_return_blitz_difficulty_params`)

| Combat Level | City Level (1p / 2p / 3p / 4p) | Volkare Army Level (1p / 2p / 3p / 4p) | Base Defeat Bonus |
|---|---|---|---|
| `Daring` | `3 / 4 / 5 / 6` | `4 / 8 / 12 / 16` | `+30` |
| `Heroic` (default) | `4 / 6 / 8 / 10` | `6 / 12 / 18 / 26` | `+40` |
| `Legendary` | `5 / 8 / 11 / 14` | `8 / 16 / 24 / 32` | `+50` |

| Race Level | Wounds in Deed Deck | Indecisive Units (1p / 2p / 3p / 4p) | Race Multiplier |
|---|---|---|---|
| `Fair` (default) | `16` | `1 / 2 / 3 / 4` | `×1.0` |
| `Tight` | `13` | `2 / 3 / 4 / 5` | `×1.5` |
| `Thrilling` | `10` | `3 / 4 / 5 / 6` | `×2.0` |

## Variant: Volkare's Camp in Place of a City (`#499`)

- **Setup options (`VolkareCampTileMode`)**: Conquest scenarios with assaultable unconquered cities may replace one city tile in the Core deck with `TileId::CoreVolkare` via `CityReplacementGuaranteed` (guaranteed shuffled into city section), `CityReplacementFinalChallenge` (placed at bottom of Core deck), or `CityReplacementRandom` (shuffled with the 4 city tiles). `mk-server` validates via `apply_volkare_camp_variant` and merges `ExpansionId::LostLegion`.
- **Reveal & Blitz clamp**: Revealing `CoreVolkare` in a city-replacement scenario spawns a static General Volkare (`VolkareMovementMode::Static`) and a face-down Clix army (`create_volkare_army`) at `city_levels[cities.len() + usize::from(volkare_camp.is_some())]` (falling back to `default_city_level`), clamped to `VOLKARE_MIN_LEVEL = 4` (so Blitz Conquest's level 3 clamps to 4). City and Camp share the combined reveal index so Solo Conquest (`[5, 8]`) assigns 5 then 8 regardless of reveal order.
- **Entry cost & reveal**: Entering `SiteType::VolkaresCamp` costs `VOLKARE_CAMP_MOVE_COST = 2` Move Day and Night (plus `+1` non-discountable wall cost across `CoreVolkare` interior walls). Moving into reveal range (default distance 1; distance 2 with `GarrisonRevealDistance2`) reveals `volkare.army` tokens Day or Night.
- **Shields, leadership & conquest**: On `CombatContext::Volkare` at an unconquered Camp, `compute_camp_shields` awards `1` Shield per Red/White troop defeated and `1` per `2` Gray/Green troops (rounded down), appended chronologically onto `camp_hex.shield_tokens` per combat leg (preserving cooperative tie-break order). Once `volkare.army.is_defeated()`, `finalize_volkare_camp_conquest` sets `VolkareCampState::is_conquered = true`, resolves `site.owner` via `resolve_city_leader(&camp_hex.shield_tokens)`, removes Volkare, and checks `CityConquered` end trigger.
- **Conquered benefits (Camp and all 6 adjacent hexes)**:
  - **Hand Limit**: Players with `>= 1` Camp shield gain `+(owned conquered Keeps) + usize::from(is_camp_leader)`, without double-counting an adjacent owned Keep (uses `.max(max_city_bonus)` when also near a conquered City).
  - **Recruiting & Influence**: `BeginInteraction` works on the Camp, the `SE` Village (preserving Village healing), and empty adjacent hexes; each Camp shield adds `+1` Influence (blocked at X-space rep `-7`). Units recruitable at `Keep` or `Village` are recruitable (not `City`-only / `Monastery`-only). `AddRegularUnitToOffer` (`UndoPolicy::Checkpoint`) spends `VOLKARE_CAMP_REGULAR_UNIT_COST = 1` Influence during interaction to append the top unit from `unit_deck` without consuming the turn action.
  - **Hunting Stragglers (`PursueStragglers`)**: Turn action (unblocked at rep `-7`) entering unfortified `CombatContext::VolkarePursuit` against `Green`, `Red`, or `Both` freshly drawn tokens (0 Reputation gain, `Heroes` free). All pursuit tokens are discarded at combat end (respecting kept tokens). Defeating `>= 1` token records `VolkareCampState::pursued_hexes[coord.key()] = player_id` — separate from `camp_hex.shield_tokens` so pursuing on `camp_coord` never grants Camp Leadership, Influence, Hand Limit, or `CityConquest` points.
- **Scoring**: Conquered Camp counts toward `conquered_city_count`, `score_city_conquest` (`+7` leader / `+4` participant), and `objective_progress` (`OBJECTIVE_CITIES_CONQUERED`). Each entry in `pursued_hexes` adds `+1` (not `+2`) to `GreatestConqueror`.
## Volkare's Quest Scenario (`#508`)

Registered as `SCENARIO_VOLKARES_QUEST_1P..4P` (`"volkares_quest_1p"..="volkares_quest_4p"`). Runs 6 rounds (3 Day + 3 Night) on `MapShape::Predefined` (Chiral-A lattice) with `StartingB` at `(0, 0)`, 3 revealed Countryside tiles at `(1, -3)`, `(3, -2)`, `(2, 1)`, `CoreVolkare` at `VOLKARE_QUEST_CAMP_COORD` `(15, -10)` (excluded from `has_core_tile_revealed`), and remaining Countryside / shuffled Core+City slots starting face down. Uses `extra_source_dice = 1`, `extra_unit_offer_slots = 1`, `remove_competitive_spells = true`, `remove_interactive_skills = true`, `TacticRemovalMode::AllUsed` in 1p (Volkare's tactic is never removed), and `TacticRemovalMode::None` in 2p–4p.

### Difficulty Matrix (`volkare_quest_difficulty_params` / `apply_volkare_quest_difficulty`)

| Combat Level | City Level (1p / 2p / 3p / 4p) | Volkare Army Level (1p / 2p / 3p / 4p) | Base Defeat Bonus |
|---|---|---|---|
| `Daring` | `3 / 4 / 4 / 5` | `8 / 14 / 20 / 26` | `+30` |
| `Heroic` (default) | `4 / 4 / 5 / 5` | `10 / 18 / 26 / 34` | `+40` |
| `Legendary` | `4 / 5 / 5 / 6` | `14 / 26 / 38 / 50` | `+50` |

| Race Level | Wounds in Deed Deck | Fearful Unit Slots (1p / 2p / 3p / 4p) | Race Multiplier |
|---|---|---|---|
| `Fair` | `20` | `1 / 2 / 3 / 4` | `×1.0` |
| `Tight` (default) | `16` | `2 / 3 / 4 / 5` | `×1.5` |
| `Thrilling` | `12` | `3 / 4 / 5 / 6` | `×2.0` |

- `VOLKARE_QUEST_DIRECTIONS` = `{ green: W, blue: SW, white: SW }` (`5 * W + 10 * SW` maps `(15, -10)` to `(0, 0)`).
- **Predefined Layouts** (in addition to `StartingB` at `(0, 0)`, 3 revealed Countryside at `(1,-3)/(3,-2)/(2,1)`, and `CoreVolkare` at `(15,-10)`):
  - **1p** (16 tiles, cols `-1..=1`): 5 face-down Countryside + 6 CoreAny (`(9,-6)` is CoreAny; 4 non-city + 2 city shuffled together).
  - **2p** (16 tiles, cols `-1..=1`): 6 face-down Countryside + 5 CoreAny (`(9,-6)` is Countryside; 3 non-city + 2 city).
  - **3p** (20 tiles, cols `-1..=2`): 8 face-down Countryside + 7 CoreAny (adds `(4,2)/(7,0)` Countryside and `(10,-2)/(13,-4)` CoreAny; 4 non-city + 3 city).
  - **4p** (20 tiles, cols `-1..=2`): 9 face-down Countryside + 6 CoreAny (`(10,-2)` is Countryside; 3 non-city + 3 city).
- **Fearful Units**: Reuses `volkare.indecisive_unit_marks` (`[Red, Blue, Green, White, Gold, Black]` at setup and round-end refresh). On a `Wound` flip, if Volkare's rolled mana die matches a marked slot in `offers.units`, that unit is permanently removed via `remove_unit_offer_at` without adding any gray tokens to Volkare's army.
- **Portal Closing & Win**: Reaching distance `<= 3` from `(0, 0)` invokes `end_turn::close_portal_and_eliminate_occupants` (setting `state.portal_closed = true`, eliminating Heroes on `(0, 0)` via `PlayerFlags::ELIMINATED`, re-syncing `current_player_index` to the active actor, and enforcing the 1-player limit on the closed Portal). Eliminating all players loses immediately. Attempting a move step while already on `(0, 0)` sets `volkare_quest.volkare_won = true` and loses immediately (including in a single turn on a 2-step Spell or `Frenzy` starting adjacent to the Portal).
- **Slowdown & Defeat**: Non-defeat kills accumulate in `volkare.slowdown_kills` across player attacks (`volkare::record_volkare_combat_result`); reaching `2 * state.players.len()` flips `volkare.round_order_token_flipped = true` and resets `slowdown_kills = 0` (no surplus carryover). Unspent kills expire at the start of Volkare's next unflipped turn. Defeating Volkare's army triggers `ScenarioEndTrigger::VolkareDefeated` with `surviving + 1` final turns on Assault or `surviving` final turns on Defense (clearing `ROUND_ORDER_TOKEN_FLIPPED | TOOK_TURN_IN_ADVANCE` on surviving Full-Turn defenders so they still take their post-victory turn).
- **Scoring**: `LowestFame` + `CoopBestOnly` (0 Titles) + `5` per conquered City + `round((base_bonus + 2 * deed_deck.len()) * race_multiplier)` when `objective_completed == Some(true)`.
