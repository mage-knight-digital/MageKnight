# Faction Tokens Reference (Shades of Tezla)

Source: Mage Knight: Shades of Tezla Expansion Rulebook & Reference Card 377/377.

## Core Lifecycle Rules

- **Activation gate**: Faction tokens are active only when `ExpansionId::ShadesOfTezla` is in `scenario_config.enabled_expansions` (`setup::are_faction_tokens_enabled`). Standard games leave `GameState::faction_tokens` (`FactionTokenPiles`) empty and draw zero tokens.
- **Setup**: Two separate face-down draw piles (`elementalist_draw`, `dark_crusaders_draw`) are shuffled at setup (12 tokens per faction, 2 copies of each of the 6 tokens = 24 total).
- **Acquisition**: Defeating a non-summoned enemy with `EnemyDefinition.faction == Some(faction)` draws the top token from that faction's draw pile (reshuffling its discard pile if empty; returning `None` if both piles are empty) and places it face up in the defeating player's play area (`OwnedFactionToken { token_id, acquired_this_turn: true }`). Drawing a hidden token emits `GameEvent::FactionTokenDrawn` and creates an undo checkpoint.
- **Turn Drawn & Same-Name Restrictions**:
  - A token acquired during combat cannot be used or discarded for Fame/Influence on the same turn it is drawn (`acquired_this_turn == true`); it becomes usable after `reset_player_turn_inner()` (end of turn, extra turns, or Cooperative Assault Step 8 participant end-turn).
  - At most one token with the same `token_id` may be used or discarded per turn (`used_faction_tokens_this_turn`). Because `acquired_this_turn` is tracked per copy, owning an older copy (`acquired_this_turn: false`) and drawing a duplicate mid-turn leaves the older copy usable while keeping the new copy locked.
- **Interaction Discard**: Outside combat, while `IS_INTERACTING` and not resting (`!IS_RESTING && !HAS_RESTED_THIS_TURN`), a player may discard any usable faction token as a free action (`DiscardFactionTokenForBonus`) for `+1` Fame or `+3` Influence. This is reversible via `Undo` and does not satisfy the `EndTurn` minimum-turn requirement.
- **Knocked Out**: Like skill tokens, faction tokens remain usable and discardable while `KNOCKED_OUT` is set.
- **Final Scoring**: Each unused faction token remaining in a player's play area at game end is worth `+1` Fame in `calculate_base_scores` (`IndividualFame` and `LowestFame`) without mutating `player.fame`.

## Faction Token Registry (12 Tokens / 24 Copies)

> Note: Printed token abilities (`UseFactionToken`) are deferred to `#527`. `#526` keeps `UseFactionToken` plumbed in the protocol and rejects ability activation until `#527` implements individual abilities.

### Elementalist (6 tokens × 2 copies = 12)

| ID | Name | Category | Phase Restriction |
|----|------|----------|-------------------|
| `healing_herbs` | Healing Herbs | Healing | `NoCombat` |
| `ice_shard` | Ice Shard | Combat | `CombatOnly` |
| `fire_gem` | Fire Gem | Combat | `CombatOnly` |
| `mystical_map` | Mystical Map | Movement | `NoCombat` |
| `cloak_of_shielding` | Cloak of Shielding | Combat | `CombatOnly` |
| `tome_of_relearning` | Tome of Relearning | Special | `None` |

### Dark Crusaders (6 tokens × 2 copies = 12)

| ID | Name | Category | Phase Restriction |
|----|------|----------|-------------------|
| `vial_of_toxin` | Vial of Toxin | Combat | `CombatOnly` |
| `vampiric_chalice` | Vampiric Chalice | Combat | `None` |
| `ghostly_elixir` | Ghostly Elixir | Combat | `CombatOnly` |
| `staff_of_concealment` | Staff of Concealment | Movement | `NoCombat` |
| `amulet_of_reawakening` | Amulet of Reawakening | Special | `None` |
| `orb_of_twilight` | Orb of Twilight | Special | `None` |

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
