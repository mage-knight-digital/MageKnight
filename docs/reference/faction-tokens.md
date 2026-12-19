# Faction Tokens Reference (Shades of Tezla)

Source: Mage Knight: Shades of Tezla Expansion Rulebook & Reference Card 377/377.

## Core Lifecycle Rules

- **Activation gate**: Faction tokens are active only when `ExpansionId::ShadesOfTezla` is in `scenario_config.enabled_expansions` and `scenario_config.just_fame_variant` is `false` (`setup::are_faction_tokens_enabled`). Standard games leave `GameState::faction_tokens` (`FactionTokenPiles`) empty and draw zero tokens.
- **Just Fame Variant (`ScenarioConfig::just_fame_variant`, `#528`)**:
  - Optional Shades of Tezla variant that plays without faction tokens (`setup::is_just_fame_active` returns `enabled_expansions.contains(&ExpansionId::ShadesOfTezla) && config.just_fame_variant`).
  - No faction token draw/discard piles are created at setup (zero RNG perturbation vs. non-Shades of Tezla setup).
  - Defeating a non-summoned enemy with `EnemyDefinition.faction.is_some()` immediately grants `+1` extra Fame (`combat::enemy_defeat_fame`) instead of drawing a faction token. Summoned faction enemies grant `0` Fame and `0` bonus.
  - Emitted `GameEvent::EnemyDefeated.fame_gained` and `combat_search` oracle upper bounds include the `+1` Fame; no `GameEvent::FactionTokenDrawn` is emitted, no hidden-draw undo checkpoint is triggered, no faction token actions are enumerated, and end-game unused-token scoring adds `0` Fame.
  - If `ExpansionId::ShadesOfTezla` is not enabled, `just_fame_variant: true` has no effect (`+0` extra Fame).
- **Setup**: Two separate face-down draw piles (`elementalist_draw`, `dark_crusaders_draw`) are shuffled at setup (12 tokens per faction, 2 copies of each of the 6 tokens = 24 total).
- **Acquisition**: Defeating a non-summoned enemy with `EnemyDefinition.faction == Some(faction)` draws the top token from that faction's draw pile (reshuffling its discard pile if empty; returning `None` if both piles are empty) and places it face up in the defeating player's play area (`OwnedFactionToken { token_id, acquired_this_turn: true }`). Drawing a hidden token emits `GameEvent::FactionTokenDrawn` and creates an undo checkpoint.
- **Turn Drawn & Same-Name Restrictions**:
  - A token acquired during combat cannot be used or discarded for Fame/Influence on the same turn it is drawn (`acquired_this_turn == true`); it becomes usable after `reset_player_turn_inner()` (end of turn, extra turns, or Cooperative Assault Step 8 participant end-turn).
  - At most one token with the same `token_id` may be used or discarded per turn (`used_faction_tokens_this_turn`). Because `acquired_this_turn` is tracked per copy, owning an older copy (`acquired_this_turn: false`) and drawing a duplicate mid-turn leaves the older copy usable while keeping the new copy locked.
- **Interaction Discard**: Outside combat, while `IS_INTERACTING` and not resting (`!IS_RESTING && !HAS_RESTED_THIS_TURN`), a player may discard any usable faction token as a free action (`DiscardFactionTokenForBonus`) for `+1` Fame or `+3` Influence. This is reversible via `Undo` and does not satisfy the `EndTurn` minimum-turn requirement.
- **Knocked Out**: Like skill tokens, faction tokens remain usable and discardable while `KNOCKED_OUT` is set.
- **Final Scoring**: Each unused faction token remaining in a player's play area at game end is worth `+1` Fame in `calculate_base_scores` (`IndividualFame` and `LowestFame`) without mutating `player.fame`.

## Faction Token Registry & Reference Card 377/377 Abilities (12 Tokens / 24 Copies)

### Elementalist (6 tokens × 2 copies = 12)

| ID | Name | Symbol / Timing | Verbatim Card 377 Text & Key Rulings |
|----|------|-----------------|--------------------------------------|
| `healing_herbs` | Healing Herbs | Healing Hand (`NoCombat`) *(errata: misprinted as Influence Head on Card 377)* | *"Heal 1 or Throw away a Wound card from your discard pile."* Usable outside combat, NOT interaction-only. |
| `ice_shard` | Ice Shard | Combat (`CombatAction`) | *"Add the Ice element to an attack or block from a single action card."* Rejects sideways cards, Spells, Artifacts, `Concentration`, and `Maximal Effect`. Stacks with Fire Gem → `ColdFire`. |
| `fire_gem` | Fire Gem | Combat (`CombatAction`) | *"Add the Fire element to an attack or block from a single action card."* Same exclusions as Ice Shard; stacks with Ice Shard → `ColdFire`. |
| `mystical_map` | Mystical Map | Movement (`Movement`) | *"During your movement, reveal a new tile at a distance of up to 3 spaces. This costs no movement."* Standard adjacency/coastline rules apply; checkpoints undo on reveal. |
| `cloak_of_shielding` | Cloak of Shielding | Combat (`AnyCombatPhase`) | *"Once, when your Hero is about to be wounded, you may ignore one Wound and any additional effects from it."* Bypasses `ArcaneImmunity`; preserves Poison/Paralyze/Vampiric/KO for remaining wounds. |
| `tome_of_relearning` | Tome of Relearning | Special (`NoCombat`) | *"On your turn, when not in combat, you may swap one of your skills for another in the common skills area."* Removes old passive modifiers; guards center interactive skills & bound `Bonds of Loyalty`; swapped-in skill arrives unused/refreshed. |

### Dark Crusaders (6 tokens × 2 copies = 12)

| ID | Name | Symbol / Timing | Verbatim Card 377 Text & Key Rulings |
|----|------|-----------------|--------------------------------------|
| `vial_of_toxin` | Vial of Toxin | Combat (`CombatAttack`) | *"One source of physical attack gains +3 (+2 in ranged, +1 in siege). This bonus is lost if the attack is no longer physical."* Works on Action cards, Unit attacks, and sideways cards. |
| `vampiric_chalice` | Vampiric Chalice | Combat (`CombatOrPostCombat`) | *"After combat this turn, for each enemy you defeated you may discard a Wound (to a maximum of 4)."* Activatable in combat or post-combat on the same turn; discards strictly from `hand` into `discard` capped at `min(completed_combat.enemies_defeated, 4)`. Does NOT prevent knockout. |
| `ghostly_elixir` | Ghostly Elixir | Combat (`CombatAttack`) | *"One attack on a single action card becomes ranged attack."* Pre-play modifier enabling standalone melee Action cards in `RangedSiege`; rejects sideways cards, Spells, Artifacts, `Concentration`, `Maximal Effect`, and `Agility` Move→Attack. |
| `staff_of_concealment` | Staff of Concealment | Movement (`Movement`) | *"Move 2. Your movement does not provoke rampaging enemies or enemies with ambush this turn. Also, any enemies pursuing you are not moved and do not attack you this turn."* Implements `Move 2` + `IgnoreRampagingProvoke`; ambush/pursuit deferred until those systems exist. |
| `amulet_of_reawakening` | Amulet of Reawakening | Special (`AnyTurn`) | *"Pick a card at random from your discard pile and put it on the bottom of your Deed deck. Your hand limit is 1 higher the next time you draw cards."* Playable with empty discard; checkpoints undo when `discard.len() > 1`. |
| `orb_of_twilight` | Orb of Twilight | Special (`AnyTurn`) | *"You may change one black mana die in the Source to gold, or one gold mana die in the Source to black."* Updates day/night depletion status. |

## Enemy Faction Assignments (22 of 72 Enemies)

The remaining 50 base-game and Lost Legion enemies have `faction: None`.

### Elementalist Enemies (12)

- **Green (5)**: `centaur_outriders`, `elven_protectors`, `cloud_griffons`, `crystal_sprites`, `elemental_priests`
- **Brown (4)**: `air_elemental`, `fire_elemental`, `earth_elemental`, `water_elemental`
- **Red (3)**: `savage_dragon`, `lightning_dragon`, `storm_dragon`

### Dark Crusaders Enemies (10)

- **Green (5)**: `skeletal_warriors`, `shrouded_necromancers`, `corrupted_priests`, `gibbering_ghouls`, `zombie_horde`
- **Brown (3)**: `vampire`, `blood_demon`, `pain_wraith`
- **Red (2)**: `death_dragon`, `vampire_dragon`
