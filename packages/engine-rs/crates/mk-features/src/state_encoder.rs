//! State encoder — produces StateFeatures (99 scalars + entity pools).
//!
//! Directly accesses Rust structs instead of crawling JSON dicts.

use mk_data::cards::{action_card_colors, CardCategory, CARD_WOUND};
use mk_data::enemies::attack_count;
use mk_data::enemy_piles::enemy_id_from_token;
use mk_engine::combat_resolution::{
    can_attack_player, effective_block_elements_for_enemy, effective_enemy_armor,
    effective_enemy_attack, enemy_definition, enemy_has_resistance, evaluate_attack_result,
    evaluate_block,
};
use mk_engine::legal_actions::active_player_id;
use mk_engine::movement::evaluate_move_step;
use mk_engine::scoring::count_player_cards_and_wounds;
use mk_types::enums::{
    BasicManaColor, CombatPhase, CombatType, Element, EnemyColor, ManaColor, ResistanceElement,
    TimeOfDay,
};
use mk_types::hex::{HexCoord, HexDirection};
use mk_types::state::{DummyPlayer, GameState, PlayerFlags, PlayerState};

use crate::mode_derivation::derive_mode;
use crate::types::{scale, terrain_difficulty, StateFeatures, COMBAT_ENEMY_SCALAR_DIM};
use crate::vocab::{
    encode_site_type, encode_terrain, CARD_VOCAB, ENEMY_VOCAB, SKILL_VOCAB, UNIT_VOCAB,
};

/// Encode the full state observation for the given player.
pub fn encode_state(state: &GameState, player_idx: usize) -> StateFeatures {
    let player = &state.players[player_idx];
    let pos = player.position.unwrap_or(HexCoord::new(0, 0));

    // Build scalar groups
    let player_core = extract_player_core(state, player); // 10
    let resources = extract_resources(player); // 13
    let tempo = extract_tempo(state, player); // 12
    let (combat_scalars, combat_enemy_ids, combat_enemy_scalars) =
        extract_combat(state, player); // 10
    let (hex_scalars, current_terrain_id, current_site_type_id) =
        extract_current_hex(state, pos); // 3
    let map_hex_features = extract_map_hex_features(state, player_idx, pos);
    let mana_source = extract_mana_source(state); // 7

    // Wound-to-deck ratio: wounds across all owned zones / total owned cards
    let (total_cards, total_wounds) = count_player_cards_and_wounds(player);
    let wound_ratio = if total_cards > 0 {
        scale(total_wounds as f32 / total_cards as f32, 1.0)
    } else {
        0.0
    };

    // Dummy turn bounds (observable clock)
    let (min_dummy_turns, max_dummy_turns) = if let Some(ref dummy) = state.dummy_player {
        compute_dummy_turn_bounds(dummy)
    } else {
        (0, 0)
    };

    // Cards played this turn, normalized by effective hand limit (includes meditation bonus)
    let effective_hand_limit = player.hand_limit + player.meditation_hand_limit_bonus;
    let cards_played_ratio = if effective_hand_limit > 0 {
        scale(player.cards_played_this_turn as f32, effective_hand_limit as f32)
    } else {
        0.0
    };

    // Hand potential: weighted sum of card categories in hand
    // Weights: BasicAction=1, AdvancedAction=2, Spell=3, Artifact=4
    let hand_potential = compute_hand_potential(player);

    let mut scalars = Vec::with_capacity(100);
    scalars.extend_from_slice(&player_core);
    scalars.extend_from_slice(&resources);
    scalars.extend_from_slice(&tempo);
    scalars.extend_from_slice(&combat_scalars);
    scalars.extend_from_slice(&hex_scalars);
    scalars.extend_from_slice(&map_hex_features.neighbor_scalars);
    scalars.extend_from_slice(&map_hex_features.global_spatial);
    scalars.extend_from_slice(&mana_source);
    scalars.push(wound_ratio);
    scalars.push(scale(min_dummy_turns as f32, 12.0));
    scalars.push(scale(max_dummy_turns as f32, 12.0));
    scalars.push(cards_played_ratio);
    scalars.push(scale(hand_potential.movement, 20.0));
    scalars.push(scale(hand_potential.combat, 20.0));
    scalars.push(scale(hand_potential.influence, 20.0));
    scalars.push(scale(hand_potential.healing, 20.0));
    scalars.push(scale(hand_potential.special, 20.0));

    let mode_id = derive_mode(state, player_idx);
    let hand_card_ids = extract_hand_card_ids(player);
    let deck_card_ids = extract_deck_card_ids(player);
    let discard_card_ids = extract_discard_card_ids(player);
    let (unit_ids, unit_scalars) = extract_units(player);
    let skill_ids = extract_skill_ids(player);
    let (map_enemy_ids, map_enemy_scalars) = extract_map_enemies(state, pos);

    StateFeatures {
        scalars,
        mode_id,
        hand_card_ids,
        deck_card_ids,
        discard_card_ids,
        unit_ids,
        unit_scalars,
        current_terrain_id,
        current_site_type_id,
        combat_enemy_ids,
        combat_enemy_scalars,
        skill_ids,
        visible_site_ids: map_hex_features.visible_site_ids,
        visible_site_scalars: map_hex_features.visible_site_scalars,
        map_enemy_ids,
        map_enemy_scalars,
        revealed_hex_terrain_ids: map_hex_features.revealed_hex_terrain_ids,
        revealed_hex_scalars: map_hex_features.revealed_hex_scalars,
    }
}

// =============================================================================
// Player Core (10 scalars)
// =============================================================================

fn extract_player_core(state: &GameState, player: &PlayerState) -> [f32; 10] {
    let is_current = f32::from(active_player_id(state) == Some(&player.id));
    let wounds_in_hand = player
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count() as f32;
    let ready_units = player
        .units
        .iter()
        .filter(|u| u.state == mk_types::enums::UnitState::Ready)
        .count() as f32;

    [
        scale(player.fame as f32, 100.0),
        scale(player.level as f32, 10.0),
        scale(player.reputation as f32, 10.0),
        scale(player.hand.len() as f32, 20.0),
        scale(player.deck.len() as f32, 30.0),
        scale(player.discard.len() as f32, 30.0),
        scale(wounds_in_hand, 10.0),
        scale(ready_units, 6.0),
        is_current,
        scale(player.armor as f32, 10.0),
    ]
}

// =============================================================================
// Resources (13 scalars)
// =============================================================================

fn extract_resources(player: &PlayerState) -> [f32; 13] {
    // Count mana tokens by color
    let mut token_counts = [0u32; 6]; // red, blue, green, white, gold, black
    for token in &player.pure_mana {
        let idx = mana_color_index(token.color);
        token_counts[idx] += 1;
    }

    [
        scale(player.move_points as f32, 10.0),
        scale(player.influence_points as f32, 10.0),
        scale(player.healing_points as f32, 10.0),
        // Mana per-color (6)
        scale(token_counts[0] as f32, 5.0), // red
        scale(token_counts[1] as f32, 5.0), // blue
        scale(token_counts[2] as f32, 5.0), // green
        scale(token_counts[3] as f32, 5.0), // white
        scale(token_counts[4] as f32, 5.0), // gold
        scale(token_counts[5] as f32, 5.0), // black
        // Crystals per-color (4)
        scale(player.crystals.red as f32, 3.0),
        scale(player.crystals.blue as f32, 3.0),
        scale(player.crystals.green as f32, 3.0),
        scale(player.crystals.white as f32, 3.0),
    ]
}

// =============================================================================
// Dummy turn bounds (observable clock for turn economy)
// =============================================================================

/// Compute the min and max possible remaining dummy turns from observable info.
///
/// An experienced player can estimate this from:
/// - The dummy hero's known starting deck composition
/// - How many cards the dummy has flipped so far (discard pile is visible)
/// - The dummy's crystal colors and counts (known from hero)
///
/// Min turns = worst case for player: arrange remaining cards so position 3
///   always hits a crystal match, maximizing bonus flips (fewest turns).
/// Max turns = best case for player: arrange remaining cards so position 3
///   never hits a crystal match (most turns, exactly ceil(remaining/3)).
pub(crate) fn compute_dummy_turn_bounds(dummy: &DummyPlayer) -> (u32, u32) {
    let remaining = dummy.deck.len();
    if remaining == 0 {
        return (0, 0);
    }

    // Crystal counts by basic color
    let crystal_counts = [
        *dummy.crystals.get(&BasicManaColor::Red).unwrap_or(&0),
        *dummy.crystals.get(&BasicManaColor::Blue).unwrap_or(&0),
        *dummy.crystals.get(&BasicManaColor::Green).unwrap_or(&0),
        *dummy.crystals.get(&BasicManaColor::White).unwrap_or(&0),
    ];

    // --- MAX TURNS: avoid crystal matches at position 3 ---
    // If we can always place a non-matching card at position 3, each turn
    // flips exactly 3 cards with no bonus.
    // A card is "safe" if it has no color or ALL of its colors have 0 crystals.
    let safe_count = count_safe_dummy_cards(dummy, &crystal_counts);

    let max_turns = compute_max_turns(remaining as u32, safe_count);

    // --- MIN TURNS: maximize crystal bonus each turn (summing both colors on dual-color cards) ---
    let mut card_bonuses_desc: Vec<u32> = dummy
        .deck
        .iter()
        .map(|card_id| {
            action_card_colors(card_id.as_str())
                .into_iter()
                .map(|color| crystal_counts[basic_color_index(color)])
                .sum()
        })
        .collect();
    card_bonuses_desc.sort_unstable_by(|a, b| b.cmp(a));
    let min_turns = compute_min_turns(remaining as u32, &card_bonuses_desc);

    (min_turns, max_turns)
}

/// Count cards in Dummy's deck that cannot trigger a crystal match: colorless cards
/// or action cards where ALL printed colors have 0 crystals.
pub(crate) fn count_safe_dummy_cards(dummy: &DummyPlayer, crystal_counts: &[u32; 4]) -> u32 {
    dummy
        .deck
        .iter()
        .filter(|card_id| {
            action_card_colors(card_id.as_str())
                .into_iter()
                .all(|color| crystal_counts[basic_color_index(color)] == 0)
        })
        .count() as u32
}

/// Max turns: greedily place safe (non-matching) cards at position 3.
fn compute_max_turns(total_remaining: u32, total_safe: u32) -> u32 {
    let mut rem = total_remaining;
    let mut safe_rem = total_safe;
    let mut turns = 0;

    while rem > 0 {
        let base = rem.min(3);
        if base == 3 && safe_rem > 0 {
            // Place a safe card at position 3 → no bonus
            safe_rem -= 1;
        }
        // Even if no safe cards left, we still don't get bonus in max case
        // because we pick the color with smallest crystal count.
        // But actually if ALL remaining are matching, we ARE forced to match.
        // For simplicity and correctness: if base == 3 and safe_rem == 0,
        // there WILL be a bonus. But computing the exact bonus requires
        // knowing which colors remain. For an upper bound, we just assume
        // no bonus (ceil(rem/3)), which is a slight overestimate when
        // forced to match. This is acceptable — it's a bound, not exact.
        rem -= base;
        turns += 1;
    }

    turns
}

/// Min turns: greedily arrange for max per-card crystal bonus each turn.
/// `card_bonuses_desc` holds each remaining card's combined matching crystal count, sorted descending;
/// taking the top bonus once per turn guarantees `min_turns <= actual_turns`.
fn compute_min_turns(total_remaining: u32, card_bonuses_desc: &[u32]) -> u32 {
    let mut rem = total_remaining;
    let mut turns = 0usize;

    while rem > 0 {
        let base = rem.min(3);
        rem -= base;

        if base >= 3 {
            let best_bonus = card_bonuses_desc
                .get(turns)
                .copied()
                .unwrap_or(0)
                .min(rem);
            rem -= best_bonus;
        }

        turns += 1;
    }

    turns as u32
}

fn basic_color_index(color: BasicManaColor) -> usize {
    match color {
        BasicManaColor::Red => 0,
        BasicManaColor::Blue => 1,
        BasicManaColor::Green => 2,
        BasicManaColor::White => 3,
    }
}

// =============================================================================
// Hand potential (5 scalars)
// =============================================================================

/// Weighted category potential of cards in hand.
struct HandPotential {
    movement: f32,
    combat: f32,
    influence: f32,
    healing: f32,
    special: f32,
}

/// Exhaustive bitmask tracking seen `CardCategory` variants without discriminant indexing.
///
/// Adding a new `CardCategory` variant causes a compile error here instead of a
/// runtime out-of-bounds panic.
#[derive(Default)]
struct SeenCardCategories(u16);

impl SeenCardCategories {
    fn bit(cat: CardCategory) -> u16 {
        match cat {
            CardCategory::Movement => 1 << 0,
            CardCategory::Combat => 1 << 1,
            CardCategory::Influence => 1 << 2,
            CardCategory::Healing => 1 << 3,
            CardCategory::Special => 1 << 4,
            CardCategory::Action => 1 << 5,
            CardCategory::Banner => 1 << 6,
        }
    }

    /// Marks `cat` as seen and returns `true` if it was not previously seen.
    fn insert(&mut self, cat: CardCategory) -> bool {
        let mask = Self::bit(cat);
        if self.0 & mask != 0 {
            false
        } else {
            self.0 |= mask;
            true
        }
    }
}

/// Compute hand potential: for each card in hand, look up its categories and
/// add a weight based on card type (BasicAction=1, AA=2, Spell=3, Artifact=4).
fn compute_hand_potential(player: &PlayerState) -> HandPotential {
    use mk_types::enums::DeedCardType;

    let mut pot = HandPotential {
        movement: 0.0,
        combat: 0.0,
        influence: 0.0,
        healing: 0.0,
        special: 0.0,
    };

    for card_id in &player.hand {
        let card_str = card_id.as_str();
        if card_str == CARD_WOUND {
            continue;
        }
        if let Some(def) = mk_data::cards::get_card(card_str) {
            let weight = match def.card_type {
                DeedCardType::BasicAction => 1.0,
                DeedCardType::AdvancedAction => 2.0,
                DeedCardType::Spell => 3.0,
                DeedCardType::Artifact => 4.0,
                _ => 1.0,
            };
            // Use union of basic + powered categories (card can be used either way)
            let mut seen = SeenCardCategories::default();
            for &cat in def.basic_categories.iter().chain(def.powered_categories.iter()) {
                if seen.insert(cat) {
                    match cat {
                        CardCategory::Movement => pot.movement += weight,
                        CardCategory::Combat => pot.combat += weight,
                        CardCategory::Influence => pot.influence += weight,
                        CardCategory::Healing => pot.healing += weight,
                        CardCategory::Special | CardCategory::Action | CardCategory::Banner => {
                            pot.special += weight;
                        }
                    }
                }
            }
        }
    }

    pot
}

// =============================================================================
// Tempo (12 scalars)
// =============================================================================

fn extract_tempo(state: &GameState, player: &PlayerState) -> [f32; 12] {
    let flag = |f: PlayerFlags| -> f32 {
        if player.flags.contains(f) { 1.0 } else { 0.0 }
    };

    let is_day = if state.time_of_day == TimeOfDay::Day {
        1.0
    } else {
        0.0
    };
    let end_of_round = if state.end_of_round_announced_by.is_some() {
        1.0
    } else {
        0.0
    };

    [
        scale(state.round as f32, 6.0),
        is_day,
        flag(PlayerFlags::HAS_MOVED_THIS_TURN),
        flag(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN),
        end_of_round,
        // 5 additional critical flags
        flag(PlayerFlags::IS_RESTING),
        flag(PlayerFlags::HAS_RESTED_THIS_TURN),
        flag(PlayerFlags::TACTIC_FLIPPED),
        flag(PlayerFlags::WOUND_IMMUNITY_ACTIVE),
        flag(PlayerFlags::HAS_COMBATTED_THIS_TURN),
        flag(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN),
        flag(PlayerFlags::IS_INTERACTING),
    ]
}

// =============================================================================
// Combat (10 scalars + enemy IDs + per-enemy scalars)
// =============================================================================

fn extract_combat(
    state: &GameState,
    player: &PlayerState,
) -> ([f32; 10], Vec<u16>, Vec<Vec<f32>>) {
    let combat = match &state.combat {
        Some(c) => c,
        None => {
            if let Some(pvp) = state.pvp_combat.as_deref() {
                if let Some(phase) = mk_engine::pvp::pvp_phase_as_combat_phase(pvp) {
                    let phase_one_hot = match phase {
                        CombatPhase::RangedSiege => [1.0, 0.0, 0.0, 0.0],
                        CombatPhase::Block => [0.0, 1.0, 0.0, 0.0],
                        CombatPhase::AssignDamage => [0.0, 0.0, 1.0, 0.0],
                        CombatPhase::Attack => [0.0, 0.0, 0.0, 1.0],
                    };
                    let total_attack = pvp
                        .pending_attack
                        .as_ref()
                        .map_or(0.0, |pa| pa.remaining_damage as f32);
                    let is_fortified = if pvp.is_at_fortified_site
                        && pvp.aggressor_id == player.id
                        && pvp.phase == mk_types::enums::PvpCombatPhase::RangedSiege
                    {
                        1.0
                    } else {
                        0.0
                    };
                    return (
                        [
                            1.0,
                            phase_one_hot[0],
                            phase_one_hot[1],
                            phase_one_hot[2],
                            phase_one_hot[3],
                            0.0,
                            0.0,
                            scale(total_attack, 20.0),
                            is_fortified,
                            0.0,
                        ],
                        vec![],
                        vec![],
                    );
                }
            }
            return ([0.0; 10], vec![], vec![]);
        }
    };

    let phase_one_hot = match combat.phase {
        CombatPhase::RangedSiege => [1.0, 0.0, 0.0, 0.0],
        CombatPhase::Block => [0.0, 1.0, 0.0, 0.0],
        CombatPhase::AssignDamage => [0.0, 0.0, 1.0, 0.0],
        CombatPhase::Attack => [0.0, 0.0, 0.0, 1.0],
    };

    let mut active_enemy_count = 0u32;
    let mut total_armor = 0u32;
    let mut total_attack = 0u32;
    let mut enemy_ids = Vec::with_capacity(combat.enemies.len());
    let mut enemy_scalars = Vec::with_capacity(combat.enemies.len());

    // WHY: Delegate combat attack/block evaluation directly to mk_engine::combat_resolution
    // instead of summing CombatAccumulator fields locally so phase pools, AddSiegeToAttacks
    // mirroring, fortification, resistances, Swift 2x, Cold Toughness, Cumbersome, and city
    // modifiers cannot drift from engine resolution rules. PvE block resolution reads only
    // `block_elements` (`swift_block_elements` is PvP-only).
    let acc = &player.combat_accumulator;
    let attack_type = combat.declared_attack_type.unwrap_or(
        if combat.phase == CombatPhase::RangedSiege {
            CombatType::Siege
        } else {
            CombatType::Melee
        },
    );

    for enemy in &combat.enemies {
        let def = enemy_definition(enemy);
        let armor = def.map_or(0, |d| {
            effective_enemy_armor(combat, enemy, d, &state.active_modifiers, &player.id, 0)
        });
        let can_attack = can_attack_player(combat, enemy, &player.id, &state.active_modifiers);

        let element_one_hot = |element: Element| match element {
            Element::Physical => [1.0, 0.0, 0.0, 0.0],
            Element::Fire => [0.0, 1.0, 0.0, 0.0],
            Element::Ice => [0.0, 0.0, 1.0, 0.0],
            Element::ColdFire => [0.0, 0.0, 0.0, 1.0],
        };

        let (
            attack_damage,
            elem_oh,
            is_swift,
            is_brutal,
            eff_block,
            can_block,
            req_block,
            block_progress,
        ) = match def {
            Some(d) if can_attack => {
                let num_attacks = attack_count(d);
                match combat.phase {
                    CombatPhase::RangedSiege | CombatPhase::Block => {
                        if let Some(idx) =
                            (0..num_attacks).find(|&i| !enemy.attack_is_prevented(i))
                        {
                            let atk = effective_enemy_attack(
                                combat,
                                enemy,
                                d,
                                idx,
                                &state.active_modifiers,
                                &player.id,
                            );
                            let elem_oh = element_one_hot(atk.element);
                            let eff_block_elems = effective_block_elements_for_enemy(
                                &acc.block_elements,
                                d,
                                &state.active_modifiers,
                                &player.id,
                            );
                            let block_res = evaluate_block(
                                &eff_block_elems,
                                atk.damage,
                                atk.element,
                                atk.is_swift,
                            );
                            let eff_b = block_res.effective_block as f32;
                            let req_b = block_res.required as f32;
                            // Match `mk_engine::legal_actions::combat::enumerate_block_declarations`:
                            // `can_attack` is verified above, and blocking requires >0 effective block elements.
                            let can_b = f32::from(
                                eff_block_elems.total() > 0
                                    && (atk.damage > 0 || atk.reduced_to_zero)
                                    && block_res.success,
                            );
                            let prog_b = if block_res.required > 0 {
                                (eff_b / req_b).min(1.0)
                            } else if atk.reduced_to_zero {
                                1.0
                            } else {
                                0.0
                            };
                            (
                                atk.damage as f32,
                                elem_oh,
                                f32::from(atk.is_swift),
                                f32::from(atk.is_brutal),
                                eff_b,
                                can_b,
                                req_b,
                                prog_b,
                            )
                        } else {
                            // Summon-only enemy or every attack already blocked/cancelled.
                            (0.0, [0.0; 4], 0.0, 0.0, 0.0, 0.0, 0.0, 0.0)
                        }
                    }
                    CombatPhase::AssignDamage => {
                        if let Some(atk) = (0..num_attacks)
                            .filter(|&i| enemy.attack_awaits_assignment(i))
                            .map(|i| {
                                effective_enemy_attack(
                                    combat,
                                    enemy,
                                    d,
                                    i,
                                    &state.active_modifiers,
                                    &player.id,
                                )
                            })
                            .find(|atk| atk.remaining_damage() > 0)
                        {
                            (
                                atk.remaining_damage() as f32,
                                element_one_hot(atk.element),
                                f32::from(atk.is_swift),
                                f32::from(atk.is_brutal),
                                0.0,
                                0.0,
                                0.0,
                                0.0,
                            )
                        } else {
                            (0.0, [0.0; 4], 0.0, 0.0, 0.0, 0.0, 0.0, 0.0)
                        }
                    }
                    CombatPhase::Attack => (0.0, [0.0; 4], 0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
                }
            }
            _ => (0.0, [0.0; 4], 0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
        };

        if !enemy.is_defeated && !enemy.is_summoner_hidden {
            active_enemy_count += 1;
            total_armor += armor;
            if let Some(d) = def {
                if can_attack {
                    match combat.phase {
                        CombatPhase::RangedSiege | CombatPhase::Block => {
                            for i in 0..attack_count(d) {
                                if !enemy.attack_is_prevented(i) {
                                    total_attack += effective_enemy_attack(
                                        combat,
                                        enemy,
                                        d,
                                        i,
                                        &state.active_modifiers,
                                        &player.id,
                                    )
                                    .damage;
                                }
                            }
                        }
                        CombatPhase::AssignDamage => {
                            for i in 0..attack_count(d) {
                                if enemy.attack_awaits_assignment(i) {
                                    total_attack += effective_enemy_attack(
                                        combat,
                                        enemy,
                                        d,
                                        i,
                                        &state.active_modifiers,
                                        &player.id,
                                    )
                                    .remaining_damage();
                                }
                            }
                        }
                        CombatPhase::Attack => {}
                    }
                }
            }
        }

        enemy_ids.push(ENEMY_VOCAB.encode(enemy.enemy_id.as_str()));

        let res_phys = f32::from(enemy_has_resistance(
            &state.active_modifiers,
            enemy,
            ResistanceElement::Physical,
            Some(&player.id),
        ));
        let res_fire = f32::from(enemy_has_resistance(
            &state.active_modifiers,
            enemy,
            ResistanceElement::Fire,
            Some(&player.id),
        ));
        let res_ice = f32::from(enemy_has_resistance(
            &state.active_modifiers,
            enemy,
            ResistanceElement::Ice,
            Some(&player.id),
        ));

        let is_blocked = f32::from(enemy.is_blocked);
        let is_defeated = f32::from(enemy.is_defeated);

        let (eff_damage, can_defeat, damage_progress) =
            if !enemy.is_defeated && !enemy.is_summoner_hidden {
                if let Some(res) = evaluate_attack_result(
                    state,
                    player,
                    std::slice::from_ref(&enemy.instance_id),
                    attack_type,
                ) {
                    let eff_dmg = res.effective_attack as f32;
                    let prog = if res.total_armor > 0 {
                        (eff_dmg / res.total_armor as f32).min(1.0)
                    } else {
                        0.0
                    };
                    (eff_dmg, f32::from(res.success), prog)
                } else {
                    (0.0, 0.0, 0.0)
                }
            } else {
                (0.0, 0.0, 0.0)
            };

        let mut scalars = Vec::with_capacity(COMBAT_ENEMY_SCALAR_DIM);
        scalars.push(scale(armor as f32, 20.0));
        scalars.push(scale(attack_damage, 10.0));
        scalars.extend_from_slice(&elem_oh);
        scalars.push(res_phys);
        scalars.push(res_fire);
        scalars.push(res_ice);
        scalars.push(is_blocked);
        scalars.push(is_defeated);
        scalars.push(is_swift);
        scalars.push(is_brutal);
        scalars.push(scale(eff_damage, 20.0));
        scalars.push(can_defeat);
        scalars.push(damage_progress);
        scalars.push(scale(eff_block, 20.0));
        scalars.push(can_block);
        scalars.push(scale(req_block, 20.0));
        scalars.push(block_progress);
        enemy_scalars.push(scalars);
    }

    let is_fortified = f32::from(combat.is_at_fortified_site || combat.is_wall_fortified);

    let combat_scalars = [
        1.0, // in_combat
        phase_one_hot[0],
        phase_one_hot[1],
        phase_one_hot[2],
        phase_one_hot[3],
        scale(active_enemy_count as f32, 5.0),
        scale(total_armor as f32, 20.0),
        scale(total_attack as f32, 20.0),
        is_fortified,
        scale(combat.wounds_this_combat as f32, 5.0),
    ];

    (combat_scalars, enemy_ids, enemy_scalars)
}

// =============================================================================
// Current Hex (3 scalars + terrain_id + site_type_id)
// =============================================================================

fn extract_current_hex(state: &GameState, pos: HexCoord) -> ([f32; 3], u16, u16) {
    let key = pos.key();
    match state.map.hexes.get(&key) {
        Some(hex) => {
            let td = terrain_difficulty(hex.terrain);
            let terrain_id = encode_terrain(hex.terrain);
            let (has_site, site_conquered, site_type_id) = if let Some(ref site) = hex.site {
                (1.0, if site.is_conquered { 1.0 } else { 0.0 }, encode_site_type(site.site_type))
            } else {
                (0.0, 0.0, 0)
            };
            ([td, has_site, site_conquered], terrain_id, site_type_id)
        }
        None => ([0.0, 0.0, 0.0], 0, 0),
    }
}

// =============================================================================
// Map hex features (single pass: neighbors + global spatial + sites + hexes)
// =============================================================================

struct MapHexFeatures {
    /// 30 scalars: 6 directions (E, NE, NW, W, SW, SE) × 5.
    neighbor_scalars: [f32; 30],
    /// 5 scalars: nearest unconquered site distance/dq/dr, unconquered count, hex count.
    global_spatial: [f32; 5],
    visible_site_ids: Vec<u16>,
    visible_site_scalars: Vec<Vec<f32>>,
    revealed_hex_terrain_ids: Vec<u16>,
    revealed_hex_scalars: Vec<Vec<f32>>,
}

/// Extract neighbor, global spatial, visible site, and revealed hex features in a
/// single pass over `state.map.hexes` so `evaluate_move_step` runs once per hex.
fn extract_map_hex_features(
    state: &GameState,
    player_idx: usize,
    pos: HexCoord,
) -> MapHexFeatures {
    let neighbor_coords = [
        pos.neighbor(HexDirection::E),
        pos.neighbor(HexDirection::NE),
        pos.neighbor(HexDirection::NW),
        pos.neighbor(HexDirection::W),
        pos.neighbor(HexDirection::SW),
        pos.neighbor(HexDirection::SE),
    ];
    let mut neighbor_scalars = [0.0f32; 30];
    let mut nearest_dist: Option<u32> = None;
    let mut nearest_dq = 0i32;
    let mut nearest_dr = 0i32;
    let mut unconquered = 0u32;

    let hex_len = state.map.hexes.len();
    let mut visible_site_ids = Vec::new();
    let mut visible_site_scalars = Vec::new();
    let mut revealed_hex_terrain_ids = Vec::with_capacity(hex_len);
    let mut revealed_hex_scalars = Vec::with_capacity(hex_len);

    for hex in state.map.hexes.values() {
        let dist_u32 = pos.distance(hex.coord);
        let dist = dist_u32 as f32;
        let dq_i32 = hex.coord.q - pos.q;
        let dr_i32 = hex.coord.r - pos.r;
        let dq = dq_i32 as f32;
        let dr = dr_i32 as f32;

        let move_result = evaluate_move_step(state, player_idx, pos, hex.coord);
        let (move_cost, is_impassable) = if let Some(c) = move_result.cost {
            (c as f32, 0.0)
        } else {
            (0.0, 1.0)
        };
        let has_site = f32::from(hex.site.is_some());
        let has_enemies = f32::from(!hex.enemies.is_empty());

        if dist_u32 == 1 {
            if let Some(dir_idx) = neighbor_coords.iter().position(|&c| c == hex.coord) {
                let base = dir_idx * 5;
                neighbor_scalars[base] = scale(move_cost, 10.0); // actual_cost / 10
                neighbor_scalars[base + 1] = has_site;
                neighbor_scalars[base + 2] = has_enemies;
                neighbor_scalars[base + 3] = 1.0; // hex exists
                neighbor_scalars[base + 4] = is_impassable;
            }
        }

        if let Some(ref site) = hex.site {
            if !site.is_conquered {
                unconquered += 1;
                if nearest_dist.is_none_or(|best| dist_u32 < best) {
                    nearest_dist = Some(dist_u32);
                    nearest_dq = dq_i32;
                    nearest_dr = dr_i32;
                }
            }
            let enemy_count = hex.enemies.len() as f32;
            let is_conquered = f32::from(site.is_conquered);
            let is_rampaging =
                f32::from(!hex.rampaging_enemies.is_empty() && !hex.enemies.is_empty());

            visible_site_ids.push(encode_site_type(site.site_type));
            visible_site_scalars.push(vec![
                scale(dist, 15.0),
                scale(dq, 10.0),
                scale(dr, 10.0),
                scale(enemy_count, 5.0),
                is_conquered,
                is_rampaging,
                scale(move_cost, 10.0),
                is_impassable,
            ]);
        }

        revealed_hex_terrain_ids.push(encode_terrain(hex.terrain));
        revealed_hex_scalars.push(vec![
            scale(dist, 15.0),
            scale(dq, 10.0),
            scale(dr, 10.0),
            scale(move_cost, 10.0),
            has_site,
            has_enemies,
            is_impassable,
        ]);
    }

    let global_spatial = [
        scale(nearest_dist.unwrap_or(0) as f32, 15.0),
        scale(nearest_dq as f32, 10.0),
        scale(nearest_dr as f32, 10.0),
        scale(unconquered as f32, 20.0),
        scale(hex_len as f32, 100.0),
    ];

    MapHexFeatures {
        neighbor_scalars,
        global_spatial,
        visible_site_ids,
        visible_site_scalars,
        revealed_hex_terrain_ids,
        revealed_hex_scalars,
    }
}

// =============================================================================
// Mana Source (6 scalars)
// =============================================================================

fn extract_mana_source(state: &GameState) -> [f32; 7] {
    let mut available_count = 0u32;
    let mut has_red = false;
    let mut has_blue = false;
    let mut has_green = false;
    let mut has_white = false;
    let mut has_gold = false;
    let mut has_black = false;

    for die in &state.source.dice {
        if !die.is_depleted && die.taken_by_player_id.is_none() {
            available_count += 1;
            match die.color {
                ManaColor::Red => has_red = true,
                ManaColor::Blue => has_blue = true,
                ManaColor::Green => has_green = true,
                ManaColor::White => has_white = true,
                ManaColor::Gold => has_gold = true,
                ManaColor::Black => has_black = true,
            }
        }
    }

    [
        scale(available_count as f32, 10.0),
        if has_red { 1.0 } else { 0.0 },
        if has_blue { 1.0 } else { 0.0 },
        if has_green { 1.0 } else { 0.0 },
        if has_white { 1.0 } else { 0.0 },
        if has_gold { 1.0 } else { 0.0 },
        if has_black { 1.0 } else { 0.0 },
    ]
}

// =============================================================================
// Entity ID extraction
// =============================================================================

fn extract_hand_card_ids(player: &PlayerState) -> Vec<u16> {
    player.hand.iter().map(|c| CARD_VOCAB.encode(c.as_str())).collect()
}

fn extract_deck_card_ids(player: &PlayerState) -> Vec<u16> {
    player.deck.iter().map(|c| CARD_VOCAB.encode(c.as_str())).collect()
}

fn extract_discard_card_ids(player: &PlayerState) -> Vec<u16> {
    player.discard.iter().map(|c| CARD_VOCAB.encode(c.as_str())).collect()
}

fn extract_units(player: &PlayerState) -> (Vec<u16>, Vec<Vec<f32>>) {
    let mut ids = Vec::with_capacity(player.units.len());
    let mut scalars = Vec::with_capacity(player.units.len());
    for u in &player.units {
        ids.push(UNIT_VOCAB.encode(u.unit_id.as_str()));
        let is_ready = if u.state == mk_types::enums::UnitState::Ready { 1.0 } else { 0.0 };
        let is_wounded = if u.wounded { 1.0 } else { 0.0 };
        scalars.push(vec![is_ready, is_wounded]);
    }
    (ids, scalars)
}

fn extract_skill_ids(player: &PlayerState) -> Vec<u16> {
    player.skills.iter().map(|s| SKILL_VOCAB.encode(s.as_str())).collect()
}

// =============================================================================
// Map pools (map enemies)
// =============================================================================

fn extract_map_enemies(
    state: &GameState,
    pos: HexCoord,
) -> (Vec<u16>, Vec<Vec<f32>>) {
    let mut enemy_ids = Vec::new();
    let mut enemy_scalars = Vec::new();

    for hex in state.map.hexes.values() {
        let dist = pos.distance(hex.coord) as f32;
        let dq = (hex.coord.q - pos.q) as f32;
        let dr = (hex.coord.r - pos.r) as f32;

        // WHY: `hex.rampaging_enemies` is metadata for `hex.enemies` (matching
        // `mk_engine::movement::hex_has_active_rampaging`); emitting it as a second loop
        // created <UNK> phantom duplicates and cleared `is_rampaging` on the real token.
        let is_rampaging = f32::from(!hex.rampaging_enemies.is_empty());
        for enemy in &hex.enemies {
            let color_oh = enemy_color_one_hot(enemy.color);
            let is_revealed = f32::from(enemy.is_revealed);
            let eid = if enemy.is_revealed {
                let enemy_id = enemy_id_from_token(&enemy.token_id);
                ENEMY_VOCAB.encode(&enemy_id)
            } else {
                0
            };

            enemy_ids.push(eid);
            let mut s = Vec::with_capacity(11);
            s.extend_from_slice(&color_oh);
            s.push(scale(dist, 15.0));
            s.push(scale(dq, 10.0));
            s.push(scale(dr, 10.0));
            s.push(is_revealed);
            s.push(is_rampaging);
            enemy_scalars.push(s);
        }
    }

    // Pursuing enemies (always visible; `!is_flipped` in the is_revealed slot)
    for pursuer in &state.pursuing_enemies {
        let dist = pos.distance(pursuer.coord) as f32;
        let dq = (pursuer.coord.q - pos.q) as f32;
        let dr = (pursuer.coord.r - pos.r) as f32;
        let color_oh = enemy_color_one_hot(pursuer.color);
        let eid = ENEMY_VOCAB.encode(pursuer.enemy_id.as_str());
        enemy_ids.push(eid);
        let mut s = Vec::with_capacity(11);
        s.extend_from_slice(&color_oh);
        s.push(scale(dist, 15.0));
        s.push(scale(dq, 10.0));
        s.push(scale(dr, 10.0));
        s.push(if pursuer.is_flipped { 0.0 } else { 1.0 });
        s.push(if pursuer.rampaging_type.is_some() {
            1.0
        } else {
            0.0
        }); // is_rampaging
        enemy_scalars.push(s);
    }

    (enemy_ids, enemy_scalars)
}

// =============================================================================
// Helpers
// =============================================================================

fn mana_color_index(color: ManaColor) -> usize {
    match color {
        ManaColor::Red => 0,
        ManaColor::Blue => 1,
        ManaColor::Green => 2,
        ManaColor::White => 3,
        ManaColor::Gold => 4,
        ManaColor::Black => 5,
    }
}

fn enemy_color_one_hot(color: EnemyColor) -> [f32; 6] {
    // green, gray, brown, violet, red, white
    match color {
        EnemyColor::Green => [1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        EnemyColor::Gray => [0.0, 1.0, 0.0, 0.0, 0.0, 0.0],
        EnemyColor::Brown => [0.0, 0.0, 1.0, 0.0, 0.0, 0.0],
        EnemyColor::Violet => [0.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        EnemyColor::Red => [0.0, 0.0, 0.0, 0.0, 1.0, 0.0],
        EnemyColor::White => [0.0, 0.0, 0.0, 0.0, 0.0, 1.0],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mk_data::enemies::{ENEMY_DIGGERS, ENEMY_MINOTAUR, ENEMY_PROWLERS};
    use mk_data::enemy_piles::format_enemy_token_id;
    use mk_data::skills::SKILL_ARYTHEA_DARK_PATHS;
    use mk_engine::setup::{create_solo_game, place_initial_tiles};
    use mk_types::enums::{Hero, SiteType, Terrain};

    #[test]
    fn encode_state_produces_99_scalars() {
        let mut state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut state);
        let features = encode_state(&state, 0);
        assert_eq!(features.scalars.len(), 99);
    }

    #[test]
    fn encode_state_no_nan() {
        let mut state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut state);
        let features = encode_state(&state, 0);
        for (i, &s) in features.scalars.iter().enumerate() {
            assert!(!s.is_nan(), "Scalar {} is NaN", i);
        }
    }

    #[test]
    fn encode_state_has_hand_cards() {
        let mut state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut state);
        let features = encode_state(&state, 0);
        assert!(!features.hand_card_ids.is_empty(), "Hand should have cards");
    }

    #[test]
    fn encode_state_mode_is_valid() {
        let mut state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut state);
        let features = encode_state(&state, 0);
        // Should be tactics_selection or normal_turn for a fresh game
        assert!(features.mode_id > 0, "Mode should be a known value");
    }

    #[test]
    fn encode_terrain_and_site_type_match_vocab() {
        use crate::vocab::{SITE_VOCAB, TERRAIN_VOCAB};
        assert_eq!(encode_terrain(Terrain::Plains), TERRAIN_VOCAB.encode(Terrain::Plains.as_str()));
        assert_eq!(
            encode_terrain(Terrain::Mountain),
            TERRAIN_VOCAB.encode(Terrain::Mountain.as_str())
        );
        assert_eq!(encode_site_type(SiteType::Village), SITE_VOCAB.encode(SiteType::Village.as_str()));
        assert_eq!(encode_site_type(SiteType::City), SITE_VOCAB.encode(SiteType::City.as_str()));
    }

    #[test]
    fn extract_map_enemies_encodes_revealed_enemy_token_id_non_unk() {
        use mk_types::ids::EnemyTokenId;
        use mk_types::state::HexEnemy;

        let mut state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut state);

        // Clear any existing enemies and place one revealed and one unrevealed enemy
        for hex in state.map.hexes.values_mut() {
            hex.enemies.clear();
            hex.rampaging_enemies.clear();
        }
        let target_coord = HexCoord::new(0, 0);
        let hex = state.map.hexes.get_mut(&target_coord.key()).unwrap();
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
            color: EnemyColor::Green,
            is_revealed: true,
        });
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 2)),
            color: EnemyColor::Green,
            is_revealed: false,
        });

        let features = encode_state(&state, 0);
        assert_eq!(features.map_enemy_ids.len(), 2);
        let expected_prowlers = ENEMY_VOCAB.encode(ENEMY_PROWLERS);
        assert!(expected_prowlers > 0);
        assert_eq!(
            features.map_enemy_ids[0], expected_prowlers,
            "Revealed enemy token 'prowlers_1' should encode to ENEMY_VOCAB('prowlers'), not UNK (0)"
        );
        assert_eq!(
            features.map_enemy_ids[1], 0,
            "Unrevealed enemy should still encode as UNK (0)"
        );
    }

    #[test]
    fn seen_card_categories_tracks_all_variants_idempotently() {
        let mut seen = SeenCardCategories::default();
        for cat in [
            CardCategory::Movement,
            CardCategory::Combat,
            CardCategory::Influence,
            CardCategory::Healing,
            CardCategory::Special,
            CardCategory::Action,
            CardCategory::Banner,
        ] {
            assert!(seen.insert(cat), "first insert of {cat:?} should succeed");
            assert!(!seen.insert(cat), "second insert of {cat:?} should be deduplicated");
        }
    }

    #[test]
    fn live_card_play_combat_accumulator_tracks_unspent_attack_resistances_and_add_siege() {
        use mk_data::cards::{CARD_FIREBALL, CARD_RAGE};
        use mk_data::enemies::{ENEMY_DIGGERS, ENEMY_FIRE_MAGES, ENEMY_ORC_STONETHROWERS};
        use mk_data::enemy_piles::format_enemy_token_id;
        use mk_engine::action_pipeline::apply_legal_action;
        use mk_engine::combat::{execute_enter_combat_entries, CombatEnemyEntry, EnterCombatOptions};
        use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
        use mk_engine::undo::UndoStack;
        use mk_types::enums::{BasicManaColor, CombatPhase, ManaColor, RoundPhase};
        use mk_types::ids::{CardId, EnemyTokenId, ModifierId};
        use mk_types::legal_action::LegalAction;
        use mk_types::modifier::{
            ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
        };
        use mk_types::state::ManaToken;

        // 1. Live Attack phase: play Rage powered (Attack 4 Physical) against Diggers (armor 3) + Minotaur (armor 5).
        let mut state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut state);
        state.round_phase = RoundPhase::PlayerTurns;
        state.source.dice.clear();
        state.players[0].hand = vec![CardId::from(CARD_RAGE)];
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Red,
            source: mk_types::state::ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        let diggers_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1));
        let minotaur_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_MINOTAUR, 1));
        execute_enter_combat_entries(
            &mut state,
            0,
            &[
                CombatEnemyEntry::encounter_only(diggers_tok, false),
                CombatEnemyEntry::encounter_only(minotaur_tok, false),
            ],
            false,
            None,
            EnterCombatOptions::default(),
        )
        .unwrap();
        state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

        let mut undo = UndoStack::new();
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let play_rage = legal
            .actions
            .iter()
            .find(|a| {
                matches!(
                    a,
                    LegalAction::PlayCardPowered { card_id, mana_color: Some(BasicManaColor::Red), .. }
                    if card_id.as_str() == CARD_RAGE
                )
            })
            .cloned()
            .expect("Rage powered should be legal in Attack phase");
        apply_legal_action(&mut state, &mut undo, 0, &play_rage, legal.epoch).unwrap();

        // Before ResolveAttack: unspent attack is 4 Physical.
        let before_resolve = encode_state(&state, 0);
        let diggers = &before_resolve.combat_enemy_scalars[0];
        assert_eq!(diggers[13], scale(4.0, 20.0), "Diggers eff_damage before ResolveAttack");
        assert_eq!(diggers[14], 1.0, "Diggers can_defeat before ResolveAttack");
        assert_eq!(diggers[15], 1.0, "Diggers damage_progress before ResolveAttack");
        let minotaur = &before_resolve.combat_enemy_scalars[1];
        assert_eq!(minotaur[13], scale(4.0, 20.0), "Minotaur eff_damage before ResolveAttack");
        assert_eq!(minotaur[14], 0.0, "Minotaur can_defeat before ResolveAttack");
        assert!((minotaur[15] - 0.8).abs() < 1e-6, "Minotaur damage_progress 4/5");

        // Declare Diggers target (index 0) + confirm + ResolveAttack.
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::SubsetSelect { index: 0 }, legal.epoch).unwrap();
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::SubsetConfirm, legal.epoch).unwrap();
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack, legal.epoch).unwrap();

        // After ResolveAttack: unspent attack drops to 0 for remaining Minotaur, and Diggers is defeated.
        let after_resolve = encode_state(&state, 0);
        assert_eq!(after_resolve.combat_enemy_scalars[0][10], 1.0, "Diggers is_defeated");
        assert_eq!(after_resolve.combat_enemy_scalars[0][13], 0.0, "defeated enemy eff_damage");
        assert_eq!(after_resolve.combat_enemy_scalars[1][13], 0.0, "unspent attack drops to 0 after ResolveAttack");
        assert_eq!(after_resolve.combat_enemy_scalars[1][14], 0.0, "can_defeat drops to 0 after ResolveAttack");
        assert_eq!(after_resolve.combat_enemy_scalars[1][15], 0.0, "damage_progress drops to 0 after ResolveAttack");

        // 2. Fire attack vs Fire-resistant enemy halves damage (Fireball basic = Fire Ranged 5 vs Fire Mages armor 5 -> 2).
        let mut fire_state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut fire_state);
        fire_state.round_phase = RoundPhase::PlayerTurns;
        fire_state.source.dice.clear();
        fire_state.players[0].hand = vec![CardId::from(CARD_FIREBALL)];
        fire_state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Red,
            source: mk_types::state::ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        let fire_mages_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_FIRE_MAGES, 1));
        execute_enter_combat_entries(
            &mut fire_state,
            0,
            &[CombatEnemyEntry::encounter_only(fire_mages_tok, false)],
            false,
            None,
            EnterCombatOptions::default(),
        )
        .unwrap();
        let mut fire_undo = UndoStack::new();
        let legal = enumerate_legal_actions_with_undo(&fire_state, 0, &fire_undo);
        let play_fireball = legal
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_FIREBALL))
            .cloned()
            .expect("Fireball basic should be legal in RangedSiege");
        apply_legal_action(&mut fire_state, &mut fire_undo, 0, &play_fireball, legal.epoch).unwrap();

        let fire_features = encode_state(&fire_state, 0);
        let fm = &fire_features.combat_enemy_scalars[0];
        assert_eq!(fm[7], 1.0, "Fire Mages has Fire resistance");
        assert_eq!(fm[13], scale(2.0, 20.0), "Fire Ranged 5 vs Fire-resistant halves to 2");
        assert_eq!(fm[14], 0.0, "2 < 5 cannot defeat Fire Mages");
        assert!((fm[15] - 0.4).abs() < 1e-6, "damage_progress = 2/5");

        // 3. AddSiegeToAttacks mirroring melee into siege must NOT double-count.
        let mut siege_state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut siege_state);
        siege_state.round_phase = RoundPhase::PlayerTurns;
        siege_state.source.dice.clear();
        siege_state.players[0].hand = vec![CardId::from(CARD_RAGE)];
        siege_state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Red,
            source: mk_types::state::ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        let pid = siege_state.players[0].id.clone();
        const MOD_ADD_SIEGE: &str = "test_add_siege";
        siege_state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(MOD_ADD_SIEGE),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_RAGE),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::AddSiegeToAttacks,
            created_at_round: 1,
            created_by_player_id: pid,
        });
        let stonethrowers_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_ORC_STONETHROWERS, 1));
        execute_enter_combat_entries(
            &mut siege_state,
            0,
            &[CombatEnemyEntry::encounter_only(stonethrowers_tok, false)],
            false,
            None,
            EnterCombatOptions::default(),
        )
        .unwrap();
        let mut siege_undo = UndoStack::new();
        let legal = enumerate_legal_actions_with_undo(&siege_state, 0, &siege_undo);
        let play_rage_siege = legal
            .actions
            .iter()
            .find(|a| {
                matches!(
                    a,
                    LegalAction::PlayCardPowered { card_id, mana_color: Some(BasicManaColor::Red), .. }
                    if card_id.as_str() == CARD_RAGE
                )
            })
            .cloned()
            .expect("Rage powered should be legal in RangedSiege with AddSiegeToAttacks");
        apply_legal_action(&mut siege_state, &mut siege_undo, 0, &play_rage_siege, legal.epoch).unwrap();

        // Orc Stonethrowers: Fortified, Physical resistant, armor 2.
        // Rage powered = 4 Physical routed directly to Siege (4 siege).
        // Must NOT double-count (8 -> 4); effective siege vs Physical resistance = 4 / 2 = 2.
        let siege_features = encode_state(&siege_state, 0);
        let st = &siege_features.combat_enemy_scalars[0];
        assert_eq!(st[13], scale(2.0, 20.0), "AddSiegeToAttacks must not double-count (4 / 2 = 2)");
        assert_eq!(st[14], 1.0, "2 >= 2 defeats Orc Stonethrowers");

        // 4. RangedSiege with AddSiegeToAttacks + Ranged 3 vs unfortified Cursed Hags (armor 5)
        // must report 3 (not 6) and cannot defeat.
        use mk_data::cards::CARD_SWIFTNESS;
        use mk_data::enemies::{ENEMY_CURSED_HAGS, ENEMY_PROWLERS};
        let mut unfort_state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut unfort_state);
        unfort_state.round_phase = RoundPhase::PlayerTurns;
        unfort_state.source.dice.clear();
        unfort_state.players[0].hand = vec![CardId::from(CARD_SWIFTNESS)];
        unfort_state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::White,
            source: mk_types::state::ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        let pid = unfort_state.players[0].id.clone();
        unfort_state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(MOD_ADD_SIEGE),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_SWIFTNESS),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::AddSiegeToAttacks,
            created_at_round: 1,
            created_by_player_id: pid,
        });
        let hags_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_CURSED_HAGS, 1));
        execute_enter_combat_entries(
            &mut unfort_state,
            0,
            &[CombatEnemyEntry::encounter_only(hags_tok, false)],
            false,
            None,
            EnterCombatOptions::default(),
        )
        .unwrap();
        let mut unfort_undo = UndoStack::new();
        let legal = enumerate_legal_actions_with_undo(&unfort_state, 0, &unfort_undo);
        let play_swift = legal
            .actions
            .iter()
            .find(|a| {
                matches!(
                    a,
                    LegalAction::PlayCardPowered { card_id, mana_color: Some(BasicManaColor::White), .. }
                    if card_id.as_str() == CARD_SWIFTNESS
                )
            })
            .cloned()
            .unwrap();
        apply_legal_action(&mut unfort_state, &mut unfort_undo, 0, &play_swift, legal.epoch).unwrap();
        let unfort_features = encode_state(&unfort_state, 0);
        let hags = &unfort_features.combat_enemy_scalars[0];
        assert_eq!(hags[13], scale(3.0, 20.0), "Ranged 3 + AddSiegeToAttacks vs unfortified must be 3, not 6");
        assert_eq!(hags[14], 0.0, "3 < 5 cannot defeat Cursed Hags");
        assert!((hags[15] - 0.6).abs() < 1e-6, "damage_progress = 3/5");

        // 5. Attack phase with Ranged 3 (Swiftness powered) reports 3 vs Prowlers (armor 3, defeated)
        // and Minotaur (armor 5, 3/5).
        let mut atk_rs = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut atk_rs);
        atk_rs.round_phase = RoundPhase::PlayerTurns;
        atk_rs.source.dice.clear();
        atk_rs.players[0].hand = vec![CardId::from(CARD_SWIFTNESS)];
        atk_rs.players[0].pure_mana.push(ManaToken {
            color: ManaColor::White,
            source: mk_types::state::ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        let prowlers_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1));
        let minotaur_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_MINOTAUR, 1));
        execute_enter_combat_entries(
            &mut atk_rs,
            0,
            &[
                CombatEnemyEntry::encounter_only(prowlers_tok, false),
                CombatEnemyEntry::encounter_only(minotaur_tok, false),
            ],
            false,
            None,
            EnterCombatOptions::default(),
        )
        .unwrap();
        atk_rs.combat.as_mut().unwrap().phase = CombatPhase::Attack;
        let mut atk_undo = UndoStack::new();
        let legal = enumerate_legal_actions_with_undo(&atk_rs, 0, &atk_undo);
        let play_swift = legal
            .actions
            .iter()
            .find(|a| {
                matches!(
                    a,
                    LegalAction::PlayCardPowered { card_id, mana_color: Some(BasicManaColor::White), .. }
                    if card_id.as_str() == CARD_SWIFTNESS
                )
            })
            .cloned()
            .unwrap();
        apply_legal_action(&mut atk_rs, &mut atk_undo, 0, &play_swift, legal.epoch).unwrap();
        let atk_features = encode_state(&atk_rs, 0);
        assert_eq!(atk_features.combat_enemy_scalars[0][13], scale(3.0, 20.0));
        assert_eq!(atk_features.combat_enemy_scalars[0][14], 1.0);
        assert_eq!(atk_features.combat_enemy_scalars[0][15], 1.0);
        assert_eq!(atk_features.combat_enemy_scalars[1][13], scale(3.0, 20.0));
        assert_eq!(atk_features.combat_enemy_scalars[1][14], 0.0);
        assert!((atk_features.combat_enemy_scalars[1][15] - 0.6).abs() < 1e-6);
    }

    #[test]
    fn state_encoder_block_parity_swift_elemental_cold_toughness_cumbersome_and_cities() {
        use mk_data::cards::CARD_DETERMINATION;
        use mk_data::enemies::{ENEMY_FREEZERS, ENEMY_ORC_STONETHROWERS};
        use mk_data::enemy_piles::format_enemy_token_id;
        use mk_engine::action_pipeline::apply_legal_action;
        use mk_engine::combat::{execute_enter_combat_entries, CombatEnemyEntry, EnterCombatOptions};
        use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
        use mk_engine::undo::UndoStack;
        use mk_types::enums::{BasicManaColor, CombatPhase, ManaColor, RoundPhase};
        use mk_types::ids::{CardId, EnemyTokenId, ModifierId};
        use mk_types::legal_action::LegalAction;
        use mk_types::modifier::{
            ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
        };
        use mk_types::state::ManaToken;

        // 1. Swift (2x) + inefficient Physical block against Ice attack (Freezers: 3 Ice, Swift -> req 6).
        let mut state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut state);
        state.round_phase = RoundPhase::PlayerTurns;
        state.source.dice.clear();
        state.players[0].hand = vec![CardId::from(CARD_DETERMINATION)];
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Blue,
            source: mk_types::state::ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        let freezers_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_FREEZERS, 1));
        execute_enter_combat_entries(
            &mut state,
            0,
            &[CombatEnemyEntry::encounter_only(freezers_tok.clone(), true)],
            false,
            None,
            EnterCombatOptions::default(),
        )
        .unwrap();
        state.combat.as_mut().unwrap().phase = CombatPhase::Block;

        let mut undo = UndoStack::new();
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let play_det = legal
            .actions
            .iter()
            .find(|a| {
                matches!(
                    a,
                    LegalAction::PlayCardPowered { card_id, mana_color: Some(BasicManaColor::Blue), .. }
                    if card_id.as_str() == CARD_DETERMINATION
                )
            })
            .cloned()
            .expect("Determination powered should be legal in Block phase");
        apply_legal_action(&mut state, &mut undo, 0, &play_det, legal.epoch).unwrap();

        // Determination powered = Block 5 Physical. Against Ice attack (3, Swift -> req 6):
        // effective block = floor(5 / 2) = 2 (NOT 10 from block + block_elements!).
        let f1 = encode_state(&state, 0);
        let frz = &f1.combat_enemy_scalars[0];
        assert_eq!(frz[16], scale(2.0, 20.0), "inefficient Physical 5 vs Ice = floor(5/2) = 2");
        assert_eq!(frz[17], 0.0, "2 < 6 cannot block Swift Freezers");
        assert_eq!(frz[18], scale(6.0, 20.0), "Swift 2x req_block = 6");
        assert!((frz[19] - (2.0 / 6.0)).abs() < 1e-6, "block_progress = 2/6");

        // 2. ColdToughnessBlock bonus adds printed ability/resistance/element count to Ice block.
        // Freezers has Paralyze + Swift (2 abilities) + Fire resist (1) + Ice attack (1) = +4 Ice block.
        // Ice block is inefficient vs Ice attack: total inefficient = 5 (phys) + 4 (ice) = 9 -> floor(9/2) = 4.
        let pid = state.players[0].id.clone();
        const MOD_COLD_TOUGH: &str = "test_cold_toughness";
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(MOD_COLD_TOUGH),
            source: ModifierSource::Card {
                card_id: CardId::from(mk_data::cards::CARD_TOVAK_COLD_TOUGHNESS),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::ColdToughnessBlock {
                element: Element::Ice,
            },
            created_at_round: 1,
            created_by_player_id: pid.clone(),
        });
        // Add Fire block_elements = 2 (efficient vs Ice -> +2, total = 4 + 2 = 6 >= 6!)
        // and verify exact parity with live `DeclareBlock` legality.
        state.players[0].combat_accumulator.block_elements.fire = 2;
        let f2 = encode_state(&state, 0);
        let frz2 = &f2.combat_enemy_scalars[0];
        assert_eq!(frz2[16], scale(6.0, 20.0), "ColdToughness +4 Ice (ineff) + 2 Fire block = 6");
        assert_eq!(frz2[17], 1.0, "6 >= 6 can_block");
        assert_eq!(frz2[19], 1.0, "block_progress = 1.0");
        let legal_blk = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(
            legal_blk.actions.iter().any(|a| matches!(a, LegalAction::DeclareBlock { .. })),
            "can_block == 1.0 must agree with DeclareBlock legality"
        );

        // EnemySkipAttack modifier prevents blocking even when block is sufficient.
        let frz_iid = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
        const MOD_SKIP_ATK: &str = "test_skip_attack";
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(MOD_SKIP_ATK),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_DETERMINATION),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::OneEnemy {
                enemy_id: frz_iid.as_str().to_string(),
            },
            effect: ModifierEffect::EnemySkipAttack,
            created_at_round: 1,
            created_by_player_id: pid.clone(),
        });
        let f_skip = encode_state(&state, 0);
        let skip_e = &f_skip.combat_enemy_scalars[0];
        assert_eq!(skip_e[1], 0.0, "EnemySkipAttack clears attack_damage");
        assert_eq!(skip_e[2..6], [0.0; 4], "EnemySkipAttack clears attack element one-hot");
        assert_eq!(skip_e[11], 0.0, "EnemySkipAttack clears is_swift");
        assert_eq!(skip_e[16], 0.0, "EnemySkipAttack clears eff_block");
        assert_eq!(skip_e[17], 0.0, "EnemySkipAttack clears can_block");
        assert_eq!(skip_e[18], 0.0, "EnemySkipAttack clears req_block");
        assert_eq!(skip_e[19], 0.0, "EnemySkipAttack clears block_progress");
        let legal_skip = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(
            !legal_skip.actions.iter().any(|a| matches!(a, LegalAction::DeclareBlock { .. })),
            "EnemySkipAttack must also suppress DeclareBlock"
        );
        state.active_modifiers.pop();

        // 3. Blue City adds +2 to Ice attack (3 -> 5, Swift req_block = 10); Red City grants Brutal to Physical attacker.
        state.combat.as_mut().unwrap().city_color = Some(BasicManaColor::Blue);
        let f_blue = encode_state(&state, 0);
        let frz_blue = &f_blue.combat_enemy_scalars[0];
        assert_eq!(frz_blue[1], scale(5.0, 10.0), "Blue city Ice attack +2 -> 5");
        assert_eq!(frz_blue[18], scale(10.0, 20.0), "Blue city Swift req_block = 10");
        assert_eq!(frz_blue[17], 0.0, "6 < 10 cannot block in Blue city");

        // 4. Cumbersome reduction + Red City Brutal on Orc Stonethrowers (7 Physical).
        let mut cumb_state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut cumb_state);
        cumb_state.round_phase = RoundPhase::PlayerTurns;
        let st_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_ORC_STONETHROWERS, 1));
        execute_enter_combat_entries(
            &mut cumb_state,
            0,
            &[CombatEnemyEntry::encounter_only(st_tok, true)],
            false,
            None,
            EnterCombatOptions {
                city_color: Some(BasicManaColor::Red),
                ..EnterCombatOptions::default()
            },
        )
        .unwrap();
        let combat = cumb_state.combat.as_mut().unwrap();
        combat.phase = CombatPhase::Block;
        let st_iid = combat.enemies[0].instance_id.as_str().to_string();
        combat
            .cumbersome_attack_reductions
            .entry(st_iid.clone())
            .or_default()
            .insert(0, 3);
        let f_cumb = encode_state(&cumb_state, 0);
        let st = &f_cumb.combat_enemy_scalars[0];
        assert_eq!(st[1], scale(4.0, 10.0), "Cumbersome -3 reduces 7 -> 4");
        assert_eq!(st[12], 1.0, "Red city grants Brutal to Physical attacker");
        assert_eq!(st[18], scale(4.0, 20.0), "req_block = 4 after Cumbersome -3");

        // Cumbersome reduced all the way to 0:
        // - With 0 block elements: block_progress=1.0 (neutralized), can_block=0.0 (matching DeclareBlock).
        // - With >0 block elements: can_block=1.0 (matching DeclareBlock).
        cumb_state
            .combat
            .as_mut()
            .unwrap()
            .cumbersome_attack_reductions
            .entry(st_iid)
            .or_default()
            .insert(0, 7);
        let cumb_undo = UndoStack::new();
        let f_zero_no_blk = encode_state(&cumb_state, 0);
        let st0 = &f_zero_no_blk.combat_enemy_scalars[0];
        assert_eq!(st0[1], 0.0, "Cumbersome -7 reduces attack to 0");
        assert_eq!(st0[17], 0.0, "0 block elements -> no DeclareBlock offered");
        assert_eq!(st0[19], 1.0, "reduced_to_zero block_progress = 1.0");
        assert!(
            !enumerate_legal_actions_with_undo(&cumb_state, 0, &cumb_undo)
                .actions
                .iter()
                .any(|a| matches!(a, LegalAction::DeclareBlock { .. }))
        );

        cumb_state.players[0].combat_accumulator.block_elements.physical = 1;
        let f_zero_with_blk = encode_state(&cumb_state, 0);
        assert_eq!(f_zero_with_blk.combat_enemy_scalars[0][17], 1.0, ">0 block elements -> DeclareBlock legal");
        assert!(
            enumerate_legal_actions_with_undo(&cumb_state, 0, &cumb_undo)
                .actions
                .iter()
                .any(|a| matches!(a, LegalAction::DeclareBlock { .. }))
        );
    }

    #[test]
    fn state_encoder_excludes_defeated_and_hidden_enemies_and_advances_multi_attack_readout() {
        use mk_data::enemy_piles::format_enemy_token_id;
        use mk_engine::action_pipeline::apply_legal_action;
        use mk_engine::combat::{execute_enter_combat_entries, CombatEnemyEntry, EnterCombatOptions};
        use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
        use mk_engine::undo::UndoStack;
        use mk_types::enums::{CombatPhase, Faction, RoundPhase};
        use mk_types::ids::EnemyTokenId;
        use mk_types::legal_action::LegalAction;

        // 1. Defeated and hidden-summoner enemies excluded from combat_scalars[5..=7] (indices 40..=42).
        let mut state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut state);
        state.round_phase = RoundPhase::PlayerTurns;
        let diggers_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1));
        let minotaur_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_MINOTAUR, 1));
        let prowlers_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1));
        execute_enter_combat_entries(
            &mut state,
            0,
            &[
                CombatEnemyEntry::encounter_only(diggers_tok, false),
                CombatEnemyEntry::encounter_only(minotaur_tok, false),
                CombatEnemyEntry::encounter_only(prowlers_tok, false),
            ],
            false,
            None,
            EnterCombatOptions::default(),
        )
        .unwrap();
        {
            let combat = state.combat.as_mut().unwrap();
            combat.enemies[0].is_defeated = true;
            combat.enemies[2].is_summoner_hidden = true;
        }
        let features = encode_state(&state, 0);
        // combat_scalars starts at 35 -> [5]=40 (count), [6]=41 (total_armor), [7]=42 (total_attack).
        // Only Minotaur (armor 5, attack 5) is active.
        assert_eq!(features.scalars[40], scale(1.0, 5.0), "active_enemy_count excludes defeated & hidden");
        assert_eq!(features.scalars[41], scale(5.0, 20.0), "total_armor excludes defeated & hidden");
        assert_eq!(features.scalars[42], scale(5.0, 20.0), "total_attack excludes defeated & hidden");

        // 2. Multi-attack progression: Elementalist Leader level 1 has [Ice 2, Fire 2, ColdFire 2].
        let mut multi_state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut multi_state);
        multi_state.round_phase = RoundPhase::PlayerTurns;
        let leader_entry = CombatEnemyEntry::faction_leader(Faction::Elementalist, 1, None, true);
        execute_enter_combat_entries(
            &mut multi_state,
            0,
            &[leader_entry],
            false,
            None,
            EnterCombatOptions::default(),
        )
        .unwrap();
        multi_state.combat.as_mut().unwrap().phase = CombatPhase::Block;
        multi_state.players[0].combat_accumulator.block_elements.cold_fire = 2;

        let before = encode_state(&multi_state, 0);
        // Attack 0 = Ice 2; total unprevented attack = 2 + 2 + 2 = 6.
        assert_eq!(before.combat_enemy_scalars[0][2..6], [0.0, 0.0, 1.0, 0.0], "attack 0 is Ice");
        assert_eq!(before.scalars[42], scale(6.0, 20.0), "total_attack sums all 3 attacks = 6");

        let mut undo = UndoStack::new();
        let legal = enumerate_legal_actions_with_undo(&multi_state, 0, &undo);
        let block_atk0 = legal
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::DeclareBlock { attack_index: 0, .. }))
            .cloned()
            .expect("DeclareBlock attack 0 should be legal");
        apply_legal_action(&mut multi_state, &mut undo, 0, &block_atk0, legal.epoch).unwrap();

        let after = encode_state(&multi_state, 0);
        // Attack 0 is now prevented -> representative attack advances to attack 1 (Fire 2); total_attack = 4.
        assert_eq!(after.combat_enemy_scalars[0][2..6], [0.0, 1.0, 0.0, 0.0], "representative attack advances to attack 1 (Fire)");
        assert_eq!(after.scalars[42], scale(4.0, 20.0), "total_attack sums remaining unprevented attacks = 4");
    }

    #[test]
    fn state_encoder_zeros_prevented_attacks_and_tracks_pending_assign_damage() {
        use mk_data::enemy_piles::format_enemy_token_id;
        use mk_engine::combat::{execute_enter_combat_entries, CombatEnemyEntry, EnterCombatOptions};
        use mk_types::enums::{CombatPhase, Faction, RoundPhase};
        use mk_types::ids::EnemyTokenId;

        // 1. When all attacks on an enemy are blocked/cancelled, attack & block readout fields must be 0.
        let mut blk_state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut blk_state);
        blk_state.round_phase = RoundPhase::PlayerTurns;
        let leader_entry = CombatEnemyEntry::faction_leader(Faction::Elementalist, 1, None, true);
        execute_enter_combat_entries(
            &mut blk_state,
            0,
            &[leader_entry],
            false,
            None,
            EnterCombatOptions::default(),
        )
        .unwrap();
        {
            let combat = blk_state.combat.as_mut().unwrap();
            combat.phase = CombatPhase::Block;
            combat.enemies[0].attacks_blocked = vec![true, false, true];
            combat.enemies[0].attacks_cancelled = vec![false, true, false];
            combat.enemies[0].is_blocked = true;
        }
        blk_state.players[0].combat_accumulator.block_elements.cold_fire = 6;

        let f_all_prevented = encode_state(&blk_state, 0);
        let e_prev = &f_all_prevented.combat_enemy_scalars[0];
        assert_eq!(e_prev[1], 0.0, "fully prevented enemy must report 0 attack_damage");
        assert_eq!(e_prev[2..6], [0.0; 4], "fully prevented enemy must report zero element one-hot");
        assert_eq!(e_prev[11], 0.0, "fully prevented enemy must report 0 is_swift");
        assert_eq!(e_prev[12], 0.0, "fully prevented enemy must report 0 is_brutal");
        assert_eq!(e_prev[16], 0.0, "fully prevented enemy must report 0 eff_block");
        assert_eq!(e_prev[17], 0.0, "fully prevented enemy must report 0 can_block");
        assert_eq!(e_prev[18], 0.0, "fully prevented enemy must report 0 req_block");
        assert_eq!(e_prev[19], 0.0, "fully prevented enemy must report 0 block_progress");
        assert_eq!(f_all_prevented.scalars[42], 0.0, "fully prevented enemy contributes 0 total_attack");

        // 2. AssignDamage tracks remaining_damage() (including Brutal 2x and partial absorption) and
        // excludes attacks whose damage has already been assigned.
        let mut dmg_state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut dmg_state);
        dmg_state.round_phase = RoundPhase::PlayerTurns;
        let minotaur_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_MINOTAUR, 1));
        execute_enter_combat_entries(
            &mut dmg_state,
            0,
            &[
                CombatEnemyEntry::encounter_only(minotaur_tok, false),
                CombatEnemyEntry::faction_leader(Faction::Elementalist, 1, None, true),
            ],
            false,
            None,
            EnterCombatOptions::default(),
        )
        .unwrap();
        let minotaur_iid = dmg_state.combat.as_ref().unwrap().enemies[0]
            .instance_id
            .clone();
        {
            let combat = dmg_state.combat.as_mut().unwrap();
            combat.phase = CombatPhase::AssignDamage;
            // Minotaur: base attack 5, Brutal => 10 damage_to_target; 4 absorbed => 6 remaining.
            combat
                .attack_damage_absorbed
                .entry(minotaur_iid.as_str().to_string())
                .or_default()
                .insert(0, 4);
            // Elementalist Leader [Ice 2, Fire 2, ColdFire 2]: attack 0 blocked, attack 1 already assigned,
            // attack 2 (ColdFire 2) still awaits assignment.
            combat.enemies[1].attacks_blocked = vec![true, false, false];
            combat.enemies[1].attacks_damage_assigned = vec![false, true, false];
        }

        let f_assign = encode_state(&dmg_state, 0);
        // Minotaur pending damage = 6, Elementalist pending damage = 2 => total_attack = 8.
        assert_eq!(
            f_assign.combat_enemy_scalars[0][1],
            scale(6.0, 10.0),
            "AssignDamage encodes Brutal remaining_damage (10 - 4 = 6)"
        );
        assert_eq!(
            f_assign.combat_enemy_scalars[1][1],
            scale(2.0, 10.0),
            "AssignDamage advances to attack 2 (2)"
        );
        assert_eq!(
            f_assign.combat_enemy_scalars[1][2..6],
            [0.0, 0.0, 0.0, 1.0],
            "AssignDamage advances representative element to attack 2 (ColdFire)"
        );
        assert_eq!(
            f_assign.scalars[42],
            scale(8.0, 20.0),
            "AssignDamage total_attack sums remaining_damage of attacks awaiting assignment (6 + 2 = 8)"
        );

        // Once Minotaur's attack is assigned, only Elementalist's attack 2 (2) remains.
        dmg_state.combat.as_mut().unwrap().enemies[0].attacks_damage_assigned[0] = true;
        let f_after_minotaur = encode_state(&dmg_state, 0);
        assert_eq!(f_after_minotaur.combat_enemy_scalars[0][1], 0.0);
        assert_eq!(f_after_minotaur.combat_enemy_scalars[0][2..6], [0.0; 4]);
        assert_eq!(
            f_after_minotaur.scalars[42],
            scale(2.0, 20.0),
            "completed Minotaur attack excluded from AssignDamage total_attack"
        );

        // 3. In Attack phase, enemy attacks are over so total_attack and attack/block readout are 0.
        dmg_state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
        let f_attack_phase = encode_state(&dmg_state, 0);
        assert_eq!(f_attack_phase.scalars[42], 0.0, "Attack phase has 0 pending enemy total_attack");
        assert_eq!(f_attack_phase.combat_enemy_scalars[1][1], 0.0);
        assert_eq!(f_attack_phase.combat_enemy_scalars[1][2..6], [0.0; 4]);
    }

    #[test]
    fn rampaging_enemy_deduplication_emits_single_map_enemy_and_site_count() {
        use mk_types::enums::RampagingEnemyType;
        use mk_types::ids::EnemyTokenId;
        use mk_types::state::{HexEnemy, Site};

        let mut state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut state);
        for hex in state.map.hexes.values_mut() {
            hex.enemies.clear();
            hex.rampaging_enemies.clear();
            hex.site = None;
        }

        // Active rampaging hex with 1 Orc Marauder enemy token and a site.
        let active_coord = HexCoord::new(1, 0);
        let active_hex = state.map.hexes.get_mut(&active_coord.key()).unwrap();
        active_hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
        active_hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
            color: EnemyColor::Green,
            is_revealed: true,
        });
        active_hex.site = Some(Site {
            site_type: SiteType::AncientRuins,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });

        // Cleared rampaging hex (metadata retained, hex.enemies empty): must emit 0 enemies and has_enemies = 0.
        let cleared_coord = HexCoord::new(1, -1);
        let cleared_hex = state
            .map
            .hexes
            .get_mut(&cleared_coord.key())
            .expect("starting tile should contain (1, -1)");
        cleared_hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
        cleared_hex.site = Some(Site {
            site_type: SiteType::Village,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });

        let features = encode_state(&state, 0);
        assert_eq!(features.map_enemy_ids.len(), 1, "must emit exactly 1 map enemy (no <UNK> duplicate)");
        let expected_prowlers = ENEMY_VOCAB.encode(ENEMY_PROWLERS);
        assert!(expected_prowlers > 0);
        assert_eq!(features.map_enemy_ids[0], expected_prowlers);
        assert_eq!(features.map_enemy_scalars[0][0..6], [1.0, 0.0, 0.0, 0.0, 0.0, 0.0], "Green color one-hot");
        assert_eq!(features.map_enemy_scalars[0][9], 1.0, "is_revealed");
        assert_eq!(features.map_enemy_scalars[0][10], 1.0, "is_rampaging");

        // Verify visible_site_scalars does not double-count enemy_count and clears is_rampaging when enemies empty.
        let active_site_idx = state
            .map
            .hexes
            .values()
            .filter(|h| h.site.is_some())
            .position(|h| h.coord == active_coord)
            .unwrap();
        assert_eq!(
            features.visible_site_scalars[active_site_idx][3],
            scale(1.0, 5.0),
            "visible_site_scalars enemy_count must not double-count rampaging_enemies"
        );
        assert_eq!(features.visible_site_scalars[active_site_idx][5], 1.0, "active rampaging site flag");

        let cleared_site_idx = state
            .map
            .hexes
            .values()
            .filter(|h| h.site.is_some())
            .position(|h| h.coord == cleared_coord)
            .expect("cleared rampaging hex site should be present");
        assert_eq!(features.visible_site_scalars[cleared_site_idx][3], 0.0);
        assert_eq!(
            features.visible_site_scalars[cleared_site_idx][5],
            0.0,
            "cleared rampaging hex has is_rampaging=0"
        );
    }

    #[test]
    fn high_fame_does_not_clamp_at_150() {
        let mut state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut state);
        state.players[0].fame = 150;
        let f150 = encode_state(&state, 0).scalars[0];
        state.players[0].fame = 250;
        let f250 = encode_state(&state, 0).scalars[0];
        assert!((f150 - 1.5).abs() < 1e-6, "fame=150 should encode as 1.5, got {f150}");
        assert!((f250 - 2.5).abs() < 1e-6, "fame=250 should encode as 2.5, got {f250}");
        assert_ne!(f150, f250);
    }

    #[test]
    fn single_pass_map_features_match_independent_movement_queries() {
        use mk_types::ids::{ModifierId, SkillId};
        use mk_types::modifier::{
            ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
            TerrainOrAll,
        };

        let mut state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut state);
        let pid = state.players[0].id.clone();
        const TEST_FOREST_MOD_ID: &str = "test_forest_mod";
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(TEST_FOREST_MOD_ID),
            source: ModifierSource::Skill {
                skill_id: SkillId::from(SKILL_ARYTHEA_DARK_PATHS),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::TerrainCost {
                terrain: TerrainOrAll::Specific(Terrain::Forest),
                amount: -1,
                minimum: 1,
                replace_cost: None,
                coordinate: None,
            },
            created_at_round: 1,
            created_by_player_id: pid,
        });

        let pos = state.players[0].position.unwrap_or(HexCoord::new(0, 0));
        let features = encode_state(&state, 0);

        // Neighbors occupy scalars[48..78] (10 player_core + 13 resources + 12 tempo + 10 combat + 3 hex = 48)
        let neighbor_slice = &features.scalars[48..78];
        let directions = [
            HexDirection::E,
            HexDirection::NE,
            HexDirection::NW,
            HexDirection::W,
            HexDirection::SW,
            HexDirection::SE,
        ];
        for (i, dir) in directions.iter().enumerate() {
            let neighbor = pos.neighbor(*dir);
            let base = i * 5;
            if let Some(hex) = state.map.hexes.get(&neighbor.key()) {
                let expected = evaluate_move_step(&state, 0, pos, neighbor);
                let (exp_cost, exp_imp) = expected
                    .cost
                    .map_or((0.0, 1.0), |c| (scale(c as f32, 10.0), 0.0));
                assert_eq!(neighbor_slice[base], exp_cost);
                assert_eq!(neighbor_slice[base + 1], if hex.site.is_some() { 1.0 } else { 0.0 });
                assert_eq!(neighbor_slice[base + 3], 1.0);
                assert_eq!(neighbor_slice[base + 4], exp_imp);
            } else {
                assert_eq!(&neighbor_slice[base..base + 5], &[0.0; 5]);
            }
        }

        // Every revealed hex and visible site matches independent evaluate_move_step
        let mut site_idx = 0;
        for (hex_idx, hex) in state.map.hexes.values().enumerate() {
            let expected = evaluate_move_step(&state, 0, pos, hex.coord);
            let (exp_cost, exp_imp) = expected
                .cost
                .map_or((0.0, 1.0), |c| (scale(c as f32, 10.0), 0.0));
            assert_eq!(features.revealed_hex_scalars[hex_idx][3], exp_cost);
            assert_eq!(features.revealed_hex_scalars[hex_idx][6], exp_imp);
            if hex.site.is_some() {
                assert_eq!(features.visible_site_scalars[site_idx][6], exp_cost);
                assert_eq!(features.visible_site_scalars[site_idx][7], exp_imp);
                site_idx += 1;
            }
        }
        assert_eq!(site_idx, features.visible_site_scalars.len());
    }

    #[test]
    fn state_encoder_reflects_wall_move_cost() {
        use mk_engine::setup::{create_solo_game, place_initial_tiles};
        use mk_types::hex::HexEdge;

        let mut state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut state);
        let pos = state.players[0].position.expect("player should have starting position");
        let east_neighbor = pos.neighbor(HexDirection::E);
        assert!(
            state.map.hexes.contains_key(&east_neighbor.key()),
            "starting tile should contain the East neighbor"
        );

        let before = encode_state(&state, 0);
        // Neighbors start at scalars[48], with HexDirection::E at dir_idx = 0.
        let base_cost_scalar = before.scalars[48];

        state.map.walls.insert(HexEdge::new(pos, east_neighbor));
        let after = encode_state(&state, 0);
        let walled_cost_scalar = after.scalars[48];

        assert!(
            (walled_cost_scalar - base_cost_scalar - 0.1).abs() < 1e-6,
            "Expected +0.1 (+1 / 10.0) move-cost scalar for walled neighbor: before={base_cost_scalar}, after={walled_cost_scalar}"
        );
    }

    #[test]
    fn state_encoder_reflects_wall_fortified_combat_without_changing_shape() {
        use mk_data::enemies::ENEMY_PROWLERS;
        use mk_data::enemy_piles::format_enemy_token_id;
        use mk_engine::combat::{execute_enter_combat_entries, CombatEnemyEntry, EnterCombatOptions};
        use mk_engine::setup::create_solo_game;
        use mk_types::ids::EnemyTokenId;

        let mut open_state = create_solo_game(42, Hero::Arythea);
        let tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1));
        execute_enter_combat_entries(
            &mut open_state,
            0,
            &[CombatEnemyEntry::encounter_only(tok.clone(), false)],
            false,
            None,
            EnterCombatOptions::default(),
        )
        .unwrap();

        let mut walled_state = create_solo_game(42, Hero::Arythea);
        execute_enter_combat_entries(
            &mut walled_state,
            0,
            &[CombatEnemyEntry::encounter_only(tok, false)],
            false,
            None,
            EnterCombatOptions {
                is_wall_fortified: true,
                ..EnterCombatOptions::default()
            },
        )
        .unwrap();

        let open_features = encode_state(&open_state, 0);
        let walled_features = encode_state(&walled_state, 0);
        assert_eq!(open_features.scalars.len(), crate::types::STATE_SCALAR_DIM);
        assert_eq!(walled_features.scalars.len(), crate::types::STATE_SCALAR_DIM);
        // combat_scalars starts at index 35 (10 + 13 + 12); is_fortified is offset 8 => index 43.
        assert_eq!(open_features.scalars[43], 0.0);
        assert_eq!(walled_features.scalars[43], 1.0);
    }

    #[test]
    fn state_encoder_hydrates_volkare_personal_attack_from_enemy_definition() {
        use mk_data::enemies::ENEMY_PROWLERS;
        use mk_data::enemy_piles::format_enemy_token_id;
        use mk_engine::combat::{execute_enter_volkare_combat, VolkareCombatOptions};
        use mk_engine::setup::create_solo_game;
        use mk_engine::volkare::spawn_volkare;
        use mk_types::enums::{EnemyColor, Hero, ManaColor};
        use mk_types::ids::EnemyTokenId;
        use mk_types::state::{HexEnemy, VolkareArmyState, VolkareMovementMode};

        let mut state = create_solo_game(7, Hero::Arythea);
        spawn_volkare(&mut state, None, VolkareMovementMode::Moving);
        let tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1));
        state.volkare.as_mut().unwrap().army = Some(VolkareArmyState {
            level: 4,
            tokens: vec![HexEnemy {
                token_id: tok.clone(),
                color: EnemyColor::Green,
                is_revealed: true,
            }],
        });
        // White die = 3 Physical + Brutal + Swift
        execute_enter_volkare_combat(
            &mut state,
            0,
            VolkareCombatOptions {
                troop_token_ids: vec![tok],
                pre_rolled_die: Some(ManaColor::White),
                units_allowed: true,
                ..VolkareCombatOptions::default()
            },
        )
        .unwrap();

        let features = encode_state(&state, 0);
        // VolkarePersonal is the second combat enemy (index 1).
        let volkare_scalars = &features.combat_enemy_scalars[1];
        assert_eq!(volkare_scalars[0], 0.0, "Volkare armor is 0");
        assert!(
            (volkare_scalars[1] - scale(3.0, 10.0)).abs() < 1e-6,
            "Volkare White die attack must be 3/10"
        );
        assert_eq!(volkare_scalars[2], 1.0, "White die element is Physical");
        assert_eq!(volkare_scalars[11], 1.0, "White die has Swift");
        assert_eq!(volkare_scalars[12], 1.0, "Volkare always has Brutal");
    }

    #[test]
    fn encode_pursuing_enemy_is_rampaging_flag() {
        let mut state = create_solo_game(42, Hero::Arythea);
        let pos = state.players[0].position.unwrap();
        let p0_id = state.players[0].id.clone();

        state.pursuing_enemies.push(mk_types::state::PursuingEnemy {
            id: 100,
            token_id: mk_types::ids::EnemyTokenId::from("prowlers_1"),
            enemy_id: mk_types::ids::EnemyId::from("prowlers"),
            color: EnemyColor::Green,
            target_player_id: p0_id.clone(),
            coord: pos,
            is_flipped: false,
            rampaging_type: None,
            from_setup_tile: false,
        });
        state.pursuing_enemies.push(mk_types::state::PursuingEnemy {
            id: 101,
            token_id: mk_types::ids::EnemyTokenId::from("diggers_1"),
            enemy_id: mk_types::ids::EnemyId::from("diggers"),
            color: EnemyColor::Green,
            target_player_id: p0_id,
            coord: pos,
            is_flipped: false,
            rampaging_type: Some(mk_types::enums::RampagingEnemyType::OrcMarauder),
            from_setup_tile: false,
        });

        let features = encode_state(&state, 0);
        let n = features.map_enemy_scalars.len();
        assert!(n >= 2);
        assert_eq!(features.map_enemy_scalars[n - 2][10], 0.0);
        assert_eq!(features.map_enemy_scalars[n - 1][10], 1.0);
    }

    #[test]
    fn encode_pvp_combat_mode_source_and_scalars() {
        let mut state = mk_engine::setup::create_multiplayer_game(
            7,
            &[Hero::Arythea, Hero::Tovak],
            mk_data::scenarios::full_conquest_2p(),
            mk_data::scenarios::SCENARIO_FULL_CONQUEST_2P,
        );
        mk_engine::setup::place_initial_tiles(&mut state);
        state.round_phase = mk_types::enums::RoundPhase::PlayerTurns;
        state.pvp_combat = Some(Box::new(mk_types::state::PvpCombatState {
            aggressor_id: state.players[0].id.clone(),
            aggressor_idx: 0,
            defender_id: state.players[1].id.clone(),
            defender_idx: 1,
            combat_hex_coord: mk_types::hex::HexCoord::new(1, 0),
            aggressor_origin: Some(mk_types::hex::HexCoord::new(0, 0)),
            is_at_fortified_site: true,
            phase: mk_types::enums::PvpCombatPhase::RangedSiege,
            sub_phase: mk_types::enums::PvpSubPhase::Block,
            current_attacker_id: Some(state.players[1].id.clone()),
            defender_attendance: Some(mk_types::enums::PvpDefenderAttendance::Partial),
            consecutive_passes: 0,
            pre_attendance_plunder_checked: true,
            pending_attack: Some(mk_types::state::PvpPendingAttack {
                elements: mk_types::state::ElementalValues {
                    fire: 4,
                    ..Default::default()
                },
                total_attack: 4,
                remaining_damage: 4,
                block_applied: 0,
                is_melee: false,
                attacking_unit_ids: vec![],
                contributions: vec![],
                hero_contributed: false,
                taunt_redirect_unit_id: None,
                mana_spent: 0,
            }),
            swiftness_removed: false,
            current_attack_unit_ids: vec![],
            current_attack_unit_pools: Default::default(),
            current_block_unit_ids: vec![],
            current_attack_mana_spent: 0,
            last_block_reduced_to_zero_by: None,
            blocked_units_by_player: Default::default(),
            blocked_enemy_counts_by_player: Default::default(),
            possessed_attacks: Default::default(),
            deferred_melee_attacks: Default::default(),
            wounds_to_hand_by_player: Default::default(),
            non_enemy_wounds_to_hand_pre_attack: Default::default(),
        }));

        assert_eq!(crate::mode_derivation::derive_mode_str(&state, 0), "combat");
        assert_eq!(
            crate::source_derivation::derive_source_str(
                &mk_types::legal_action::LegalAction::PlayCardBasic {
                    hand_index: 0,
                    card_id: mk_types::ids::CardId::from(mk_data::cards::CARD_MARCH),
                },
                &state,
                0,
            ),
            "combat.play_card.basic"
        );
        let (combat_scalars, enemy_ids, _) = extract_combat(&state, &state.players[0]);
        assert_eq!(combat_scalars[0], 1.0, "in_combat");
        assert_eq!(combat_scalars[2], 1.0, "Block phase one-hot");
        assert!((combat_scalars[7] - scale(4.0, 20.0)).abs() < 1e-6);
        assert_eq!(combat_scalars[8], 1.0, "is_fortified for aggressor in RangedSiege");
        let (defender_scalars, _, _) = extract_combat(&state, &state.players[1]);
        assert_eq!(defender_scalars[8], 0.0, "is_fortified must be 0.0 for defender");
        assert!(enemy_ids.is_empty());

        let features = encode_state(&state, 0);
        assert_eq!(
            crate::vocab::MODE_VOCAB.decode(features.mode_id),
            Some("combat")
        );
        assert!(features.combat_enemy_ids.is_empty());

        state.pvp_combat.as_mut().unwrap().phase = mk_types::enums::PvpCombatPhase::Melee;
        state.pvp_combat.as_mut().unwrap().sub_phase = mk_types::enums::PvpSubPhase::Attack;
        let (melee_scalars, _, _) = extract_combat(&state, &state.players[0]);
        assert_eq!(melee_scalars[0], 1.0, "in_combat");
        assert_eq!(melee_scalars[4], 1.0, "Attack phase one-hot");
        assert_eq!(melee_scalars[8], 0.0, "is_fortified must be 0.0 in Melee");

        // Verify partial-block AssignDamage encodes remaining_damage (not total_attack).
        let pvp = state.pvp_combat.as_mut().unwrap();
        pvp.sub_phase = mk_types::enums::PvpSubPhase::AssignDamage;
        pvp.pending_attack = Some(mk_types::state::PvpPendingAttack {
            elements: mk_types::state::ElementalValues {
                fire: 4,
                ..Default::default()
            },
            total_attack: 4,
            remaining_damage: 2,
            block_applied: 2,
            is_melee: true,
            attacking_unit_ids: vec![],
            contributions: vec![],
            hero_contributed: false,
            taunt_redirect_unit_id: None,
            mana_spent: 0,
        });
        let assign_features = encode_state(&state, 0);
        assert!(
            (assign_features.scalars[42] - scale(2.0, 20.0)).abs() < 1e-6,
            "scalars[42] must encode remaining_damage=2, got {}",
            assign_features.scalars[42]
        );
    }
}
