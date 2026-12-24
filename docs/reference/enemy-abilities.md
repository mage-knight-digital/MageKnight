# Enemy Abilities Reference

Source: Mage Knight Ultimate Edition Rulebook

This document describes all enemy abilities that appear on enemy tokens.

## Offensive Abilities

| Ability | Effect |
|---------|--------|
| **Swift** | To block this enemy, you need twice as much Block as its Attack value. |
| **Brutal** | If unblocked, it deals twice as much damage as its Attack value. |
| **Poison** | If a Unit gets Wounded because of an attack from an enemy with Poison, it is given two Wound cards instead of one. For each Wound a Hero takes into their hand from a Poisonous attack, they also put one Wound into their discard pile. |
| **Paralyze** | If a Unit gets Wounded because of an attack from an enemy with Paralyze, it is immediately destroyed (removed from the game). If a Hero takes one or more Wounds into their hand from a Paralyzing attack, they must immediately discard any non-Wound cards from their hand. |
| **Summon** | At the start of the Block phase, draw a random Brown token for this enemy. The summoned enemy replaces the summoner in the Block and Assign Damage phases, then it is discarded. The summoner returns in the Attack phase. |
| **Assassination** | Damage from this attack cannot be assigned to Units; if unblocked, it has to be all assigned to the hero. |
| **Cumbersome** | In the Block phase, you may spend Move points; for each Move point spent, the attack is reduced by 1 for the rest of the turn. An attack reduced to 0 is considered successfully blocked. |
| **Vampiric** | An enemy with the Vampiric ability has its Armor value increased by 1, for the rest of the combat, for each unit its attacks wound and for each wound its attacks cause to be added to a player's hand. |
| **Ambush** | Enemies that Ambush may attack your Hero from up to 2 spaces away. Provoked when moving directly between two spaces within 2 spaces of the enemy, provided the destination is adjacent or has a revealed intervening space without Mountains, Lakes, or Oceans (and without crossing a wall in Lost Legion). Challenging remains adjacent-only, and non-provoking movement prevents Ambush. |
| **Pursuit** | Shades of Tezla chasing enemies tracked in `GameState::pursuing_enemies` with a Hero's shield. At the end of the pursued Hero's movement, each face-up non-adjacent pursuer steps one revealed non-Ocean space closer via BFS (mountains and lakes allowed; skips fortified sites and other Heroes), with ties chosen via `ActivePending::PursuitMoveChoice`. Already-adjacent pursuers attack instead of moving when the Hero is not at a safe location (fortified sites are safe unless assaulted this turn; inhabited sites are safe unless burned; burned monasteries and magical glades are attackable), joining fortified assaults and rampaging provocations with `is_required_for_conquest: false`. Undefeated pursuers remain in place flipped (`is_flipped = true`) and flip back on the next turn they would move or attack. |

### Pursuit Variant

When `ScenarioConfig::pursuit_variant` is enabled (Shades of Tezla optional variant), rampaging enemies on newly explored tiles (`TilePlacement::revealed_by = Some(player_id)`) are converted into `PursuingEnemy` entries with `rampaging_type: Some(...)` targeting the revealing player, and `hex.rampaging_enemies` is cleared on those hexes.

- **Starting / initial tile exemption:** Starting tiles (`StartingA` / `StartingB`) and initial setup countryside tiles placed by `place_initial_tiles` have `revealed_by: None` and keep stationary `HexEnemy` tokens.
- **Persistent rampaging status across all players:** While face-up (`!is_flipped`), pursuing rampaging enemies remain rampaging for every player — blocking hex entry (`MoveBlockReason::Rampaging`), making their hex unsafe (`is_safe_space`), provoking when skirted (deduplicated by `pursuer_id` when also attacking as a pursuer), appearing in `ChallengeRampaging`, and granting `+1` Reputation (Orc Marauder) or `+2` Reputation (Draconum) when defeated. Once flipped after surviving combat, they stop acting as rampaging obstacles until flipped back face-up.
- **Scenario independence:** Usable across all scenarios and local/online setup flows without requiring `ExpansionId::ShadesOfTezla`.

## Defensive Abilities

| Ability | Effect |
|---------|--------|
| **Fortified** | Only Siege Attacks can be used against this enemy in the Ranged and Siege Attacks phase. If also defending a fortified site, no attacks at all in that phase. In Lost Legion, walls add a third fortification layer (`Fortified` ability + fortified site + wall = triple fortified). |
| **Physical Resistance** | All physical Attacks (including cards played sideways) are inefficient (halved, rounded down). |
| **Fire Resistance** | All Fire Attacks are inefficient (halved). The enemy ignores any non-Attack effects of red cards or Unit abilities powered by red mana. |
| **Ice Resistance** | All Ice Attacks are inefficient (halved). The enemy ignores any non-Attack effects of blue cards or Unit abilities powered by blue mana. |
| **Elusive** | An elusive enemy has two Armor values. The lower value is used only in the Attack phase, and only if all of the enemy's attacks are successfully Blocked. |
| **Unfortified** | All site fortifications are ignored for this enemy. Summoned enemies have this ability. |
| **Arcane Immunity** | The enemy is not affected by any non-Attack/Block effects. Effects that directly affect enemy attacks still apply. |

## Attack Element Types

| Element | Blocking |
|---------|----------|
| **Physical Attack** | Any Block type is efficient. |
| **Fire Attack** | Only Ice and Cold Fire Blocks are efficient (others are halved). |
| **Ice Attack** | Only Fire and Cold Fire Blocks are efficient (others are halved). |
| **Cold Fire Attack** | Only Cold Fire Blocks are efficient (all others are halved). |

## Special Enemy Types

### Rampaging Enemies

Rampaging enemies (Orc Marauders and Draconum) roam the map and have special rules:

- **Movement blocked**: You cannot enter a space occupied by a rampaging enemy until defeated.
- **Provocation**: Moving from one space adjacent to a rampaging enemy to another space adjacent to the same enemy provokes an attack - your movement ends immediately and combat begins.
- **Challenge**: If standing adjacent to a rampaging enemy, you can challenge it to combat.
- **Reward**: Defeating rampaging Orcs grants +1 Reputation. Defeating rampaging Draconum grants +2 Reputation.
- **Ambush Variant (Shades of Tezla)**: When the optional Ambush Variant is enabled, all rampaging enemies except those on starting tiles (`starting_a`, `starting_b`) gain the **Ambush** ability (including enemies on newly explored tiles). Non-rampaging site defenders are unaffected, and `Challenge` remains distance-1 only.

### Summoned Enemies

When an enemy with Summon attacks:

1. At the start of the Block phase, draw a random Brown enemy token
2. The summoned enemy replaces the summoner for Block and Assign Damage phases
3. Block the summoned enemy's attack (using its abilities, not the summoner's)
4. Assign damage from the summoned enemy (using its abilities)
5. If blocked successfully, discard the summoned enemy (no Fame gained)
6. The summoner returns in the Attack phase and can be attacked normally

## Multiple Attacks

Some enemies have multiple attacks (shown as multiple attack values on their token):

- Each attack must be handled separately (blocked or damage assigned)
- Effects that prevent an enemy from attacking prevent all their attacks
- An enemy is considered "successfully blocked" only if ALL its attacks are blocked

---

## Currently Implemented Abilities

The Rust engine implements the following enemy abilities.

- Swift
- Brutal
- Poison
- Paralyze
- Summon
- Cumbersome
- Fortified
- Unfortified
- Ambush
- Pursuit (from Shades of Tezla)
- Assassination
- Vampiric
- Elusive
- Arcane Immunity
- Defend (from Lost Legion)

### Faction Leaders (Shades of Tezla)

The [dial tables in #529](https://github.com/mage-knight-digital/MageKnight/issues/529) cover levels 1–12 for the Elementalist (`elementalist_leader`) and Dark Crusader (`dark_crusader_leader`). The scenario starts each dial at a specified level. Its outer rim gives the accompanying green, brown and red token counts. A draw uses matching faction tokens first, including discards, then regular enemies of the same color. A substitute keeps its scenario allegiance but awards no faction token.

Combat uses the level at entry. A leader counts as one enemy for `PerEnemy` and, once blocked, for `PerEnemyBlocked` for the player facing it. Normal Arcane Immunity protects its Armor and resistances while allowing attack reductions. The Elementalist has Armor 3 with Elusive Armor 6 at levels 1, 5 and 9. The Dark Crusader has two summons instead of personal attacks at levels 4 (green), 7 (brown) and 10 (red).

Leaders never enter enemy discard piles or award faction tokens. At the start of Block, each summon-only level draws one faction enemy per listed color entry (two each at levels 4, 7 and 10) through `resolve_summons` ([#1559](https://github.com/mage-knight-digital/MageKnight/issues/1559)); the leader is hidden during Block/Assign Damage like other summoners and returns for Attack. Summoned tokens award no Fame and are discarded.

**Cooperative assault ([#531](https://github.com/mage-knight-digital/MageKnight/issues/531)).** In a cooperative Faction Leader assault each participant's combat enters the leader at the level it had when the assault began, so every participant draws their own summons at their own Block. `settle_faction_leader` moves the level marker only after the last participant's combat (or exhaustion skip) ends; a participant who enters after every level is marked still faces the leader, but it is in `CombatState::exhausted_leader_ids` and cannot be targeted.

**Attacking a leader.** One attack beats the leader's Armor to mark its current level with your Shield token; every further multiple of that Armor marks the next unmarked level down. The Armor is the level the leader had when combat began. Fortification and resistances of other enemies in the same attack are handled normally, and their Armor is paid once, not per level. You may target only one leader per attack, and each player gets one attack on a given leader per combat phase (Ranged/Siege, then Attack). Each marked level pays the printed 3 Fame as soon as the attack resolves.

**Blocking a leader.** The leader keeps attacking at its starting level until level 1 is marked, at which point it is defeated and no longer attacks.

**After combat.** The level marker moves to the highest level without a Shield, or is removed if level 1 has one. Shields stay on the dial for later combats and end-of-game scoring.
