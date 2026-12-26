//! State encoder — produces StateFeatures (99 scalars + entity pools).
//!
//! Directly accesses Rust structs instead of crawling JSON dicts.

use mk_data::cards::{get_card_color, CardCategory, CARD_WOUND};
use mk_data::enemy_piles::enemy_id_from_token;
use mk_engine::legal_actions::active_player_id;
use mk_engine::movement::evaluate_move_step;
use mk_types::enums::{
    BasicManaColor, CombatPhase, Element, EnemyAbilityType, EnemyColor, ManaColor,
    ResistanceElement, TimeOfDay,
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

    // Wound-to-deck ratio: wounds across all zones / total cards
    let total_wounds = player
        .hand
        .iter()
        .chain(player.deck.iter())
        .chain(player.discard.iter())
        .filter(|c| c.as_str() == CARD_WOUND)
        .count() as f32;
    let total_cards = (player.hand.len() + player.deck.len() + player.discard.len()) as f32;
    let wound_ratio = if total_cards > 0.0 {
        scale(total_wounds / total_cards, 1.0)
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
        scale(player.fame as f32, 30.0),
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
fn compute_dummy_turn_bounds(dummy: &DummyPlayer) -> (u32, u32) {
    let remaining = dummy.deck.len();
    if remaining == 0 {
        return (0, 0);
    }

    // Count remaining cards by basic mana color
    let mut color_counts = [0u32; 4]; // red, blue, green, white
    let mut colorless_count = 0u32;
    for card_id in &dummy.deck {
        if let Some(color) = get_card_color(card_id.as_str()) {
            let idx = basic_color_index(color);
            color_counts[idx] += 1;
        } else {
            colorless_count += 1;
        }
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
    // A card is "safe" if it has no color or its color has 0 crystals.
    let safe_count: u32 = colorless_count
        + (0..4)
            .filter(|&i| crystal_counts[i] == 0)
            .map(|i| color_counts[i])
            .sum::<u32>();

    let max_turns = compute_max_turns(remaining as u32, safe_count);

    // --- MIN TURNS: maximize crystal bonus every turn ---
    let min_turns = compute_min_turns(remaining as u32, &crystal_counts);

    (min_turns, max_turns)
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

/// Min turns: greedily arrange for max crystal bonus each turn.
fn compute_min_turns(total_remaining: u32, crystal_counts: &[u32; 4]) -> u32 {
    let mut rem = total_remaining;
    let mut turns = 0;

    while rem > 0 {
        let base = rem.min(3);
        rem -= base;

        if base >= 3 {
            // Pick the crystal color with the highest count for max bonus
            let best_bonus = crystal_counts
                .iter()
                .copied()
                .map(|c| c.min(rem))
                .max()
                .unwrap_or(0);
            rem -= best_bonus;
        }

        turns += 1;
    }

    turns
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

    let mut total_armor = 0.0f32;
    let mut total_attack = 0.0f32;
    let mut enemy_ids = Vec::with_capacity(combat.enemies.len());
    let mut enemy_scalars = Vec::with_capacity(combat.enemies.len());

    let acc = &player.combat_accumulator;
    let total_eff_damage = compute_effective_damage(acc);
    let eff_block = compute_effective_block(acc);

    for enemy in &combat.enemies {
        let def = mk_engine::combat_resolution::enemy_definition(enemy);

        // Summon-only levels have an empty attack list and no element to encode.
        let (armor, attack_damage, attack_elem) = match def {
            Some(d) if matches!(d.attacks, Some([])) => (d.armor as f32, 0.0, None),
            Some(d) => {
                let (damage, element, _) = mk_engine::combat_resolution::get_enemy_attack_info(d, 0);
                (d.armor as f32, damage as f32, Some(element))
            }
            None => (0.0, 0.0, Some(Element::Physical)),
        };

        total_armor += armor;
        total_attack += attack_damage;

        enemy_ids.push(ENEMY_VOCAB.encode(enemy.enemy_id.as_str()));

        // Attack element one-hot (4)
        let elem_oh = match attack_elem {
            Some(Element::Physical) => [1.0, 0.0, 0.0, 0.0],
            Some(Element::Fire) => [0.0, 1.0, 0.0, 0.0],
            Some(Element::Ice) => [0.0, 0.0, 1.0, 0.0],
            Some(Element::ColdFire) => [0.0, 0.0, 0.0, 1.0],
            None => [0.0; 4],
        };

        // Resistances (slice of ResistanceElement)
        let (res_phys, res_fire, res_ice) = if let Some(d) = def {
            (
                if d.resistances.contains(&ResistanceElement::Physical) { 1.0 } else { 0.0 },
                if d.resistances.contains(&ResistanceElement::Fire) { 1.0 } else { 0.0 },
                if d.resistances.contains(&ResistanceElement::Ice) { 1.0 } else { 0.0 },
            )
        } else {
            (0.0, 0.0, 0.0)
        };

        // Abilities (slice of EnemyAbilityType)
        let (is_swift, is_brutal) = if let Some(d) = def {
            (
                if d.abilities.contains(&EnemyAbilityType::Swift) { 1.0 } else { 0.0 },
                if d.abilities.contains(&EnemyAbilityType::Brutal) { 1.0 } else { 0.0 },
            )
        } else {
            (0.0, 0.0)
        };

        let is_blocked = if enemy.is_blocked { 1.0 } else { 0.0 };
        let is_defeated = if enemy.is_defeated { 1.0 } else { 0.0 };

        // Attack progress: compare hoisted accumulated attack damage vs enemy armor
        let can_defeat = if armor > 0.0 && total_eff_damage >= armor { 1.0 } else { 0.0 };
        let damage_progress = if armor > 0.0 {
            (total_eff_damage / armor).min(1.0)
        } else {
            0.0
        };

        // Block progress: compare hoisted accumulated block vs enemy attack
        let req_block = attack_damage;
        let can_block = if eff_block >= req_block && req_block > 0.0 { 1.0 } else { 0.0 };
        let block_progress = if req_block > 0.0 {
            (eff_block / req_block).min(1.0)
        } else {
            0.0
        };

        let mut scalars = Vec::with_capacity(COMBAT_ENEMY_SCALAR_DIM);
        scalars.push(scale(armor, 20.0));
        scalars.push(scale(attack_damage, 10.0));
        scalars.extend_from_slice(&elem_oh);
        scalars.push(res_phys);
        scalars.push(res_fire);
        scalars.push(res_ice);
        scalars.push(is_blocked);
        scalars.push(is_defeated);
        scalars.push(is_swift);
        scalars.push(is_brutal);
        scalars.push(scale(total_eff_damage, 20.0));
        scalars.push(can_defeat);
        scalars.push(damage_progress);
        scalars.push(scale(eff_block, 20.0));
        scalars.push(can_block);
        scalars.push(scale(req_block, 20.0));
        scalars.push(block_progress);
        enemy_scalars.push(scalars);
    }

    let is_fortified = if combat.is_at_fortified_site || combat.is_wall_fortified {
        1.0
    } else {
        0.0
    };

    let combat_scalars = [
        1.0, // in_combat
        phase_one_hot[0],
        phase_one_hot[1],
        phase_one_hot[2],
        phase_one_hot[3],
        scale(combat.enemies.len() as f32, 5.0),
        scale(total_armor, 20.0),
        scale(total_attack, 20.0),
        is_fortified,
        scale(combat.wounds_this_combat as f32, 5.0),
    ];

    (combat_scalars, enemy_ids, enemy_scalars)
}

/// Compute effective damage dealt to an enemy from the combat accumulator.
/// Includes both physical and elemental assigned attack values.
fn compute_effective_damage(
    acc: &mk_types::state::CombatAccumulator,
) -> f32 {
    let phys = acc.assigned_attack.normal
        + acc.assigned_attack.ranged
        + acc.assigned_attack.siege;
    let elem = acc.assigned_attack.normal_elements.total()
        + acc.assigned_attack.ranged_elements.total()
        + acc.assigned_attack.siege_elements.total();
    (phys + elem) as f32
}

/// Compute total available block from the combat accumulator.
fn compute_effective_block(acc: &mk_types::state::CombatAccumulator) -> f32 {
    (acc.block
        + acc.assigned_block
        + acc.block_elements.total()
        + acc.assigned_block_elements.total()) as f32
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
        let has_site = if hex.site.is_some() { 1.0 } else { 0.0 };
        let has_enemies = if !hex.enemies.is_empty() || !hex.rampaging_enemies.is_empty() {
            1.0
        } else {
            0.0
        };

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
            let enemy_count = hex.enemies.len() as f32 + hex.rampaging_enemies.len() as f32;
            let is_conquered = if site.is_conquered { 1.0 } else { 0.0 };
            let is_rampaging = if !hex.rampaging_enemies.is_empty() {
                1.0
            } else {
                0.0
            };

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

        // Stationary enemies
        for enemy in &hex.enemies {
            let color_oh = enemy_color_one_hot(enemy.color);
            let is_revealed = if enemy.is_revealed { 1.0 } else { 0.0 };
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
            s.push(0.0); // is_rampaging
            enemy_scalars.push(s);
        }

        // Rampaging enemies (always visible)
        for _ramp in &hex.rampaging_enemies {
            // Rampaging enemies are RampagingEnemyType, not tokens with IDs
            // Encode as UNK since we don't have a token_id
            enemy_ids.push(0);
            let mut s = Vec::with_capacity(11);
            s.extend_from_slice(&[0.0; 6]); // no color one-hot for rampaging
            s.push(scale(dist, 15.0));
            s.push(scale(dq, 10.0));
            s.push(scale(dr, 10.0));
            s.push(1.0); // is_revealed
            s.push(1.0); // is_rampaging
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
    fn combat_encoding_hoisted_damage_and_block_match_per_enemy_thresholds() {
        use mk_types::ids::{CombatInstanceId, EnemyId};
        use mk_types::state::{CombatEnemy, CombatState};

        let mut state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut state);
        state.players[0].combat_accumulator.assigned_attack.normal = 4;
        state.players[0].combat_accumulator.block = 3;

        const ENEMY_INST_0: &str = "e0";
        const ENEMY_INST_1: &str = "e1";
        const ENEMY_INST_2: &str = "e2";
        state.combat = Some(Box::new(CombatState {
            phase: CombatPhase::Attack,
            enemies: vec![
                CombatEnemy {
                    instance_id: CombatInstanceId::from(ENEMY_INST_0),
                    enemy_id: EnemyId::from(ENEMY_DIGGERS),
                    is_blocked: false,
                    is_defeated: false,
                    damage_assigned: false,
                    is_required_for_conquest: true,
                    summoned_by_instance_id: None,
                    is_summoner_hidden: false,
                    attacks_blocked: vec![false],
                    attacks_damage_assigned: vec![false],
                    attacks_cancelled: vec![false],
                    origin: Default::default(),
                },
                CombatEnemy {
                    instance_id: CombatInstanceId::from(ENEMY_INST_1),
                    enemy_id: EnemyId::from(ENEMY_MINOTAUR),
                    is_blocked: false,
                    is_defeated: false,
                    damage_assigned: false,
                    is_required_for_conquest: true,
                    summoned_by_instance_id: None,
                    is_summoner_hidden: false,
                    attacks_blocked: vec![false],
                    attacks_damage_assigned: vec![false],
                    attacks_cancelled: vec![false],
                    origin: Default::default(),
                },
                CombatEnemy {
                    instance_id: CombatInstanceId::from(ENEMY_INST_2),
                    enemy_id: EnemyId::from(ENEMY_PROWLERS),
                    is_blocked: false,
                    is_defeated: false,
                    damage_assigned: false,
                    is_required_for_conquest: true,
                    summoned_by_instance_id: None,
                    is_summoner_hidden: false,
                    attacks_blocked: vec![false],
                    attacks_damage_assigned: vec![false],
                    attacks_cancelled: vec![false],
                    origin: Default::default(),
                },
            ],
            ..CombatState::default()
        }));

        let features = encode_state(&state, 0);
        assert_eq!(features.combat_enemy_scalars.len(), 3);
        // Diggers (armor 3, attack 3): eff_damage=4 >= 3 (can_defeat=1, prog=1), eff_block=3 >= 3 (can_block=1, prog=1)
        let diggers = &features.combat_enemy_scalars[0];
        assert_eq!(diggers[13], scale(4.0, 20.0));
        assert_eq!(diggers[14], 1.0);
        assert_eq!(diggers[15], 1.0);
        assert_eq!(diggers[16], scale(3.0, 20.0));
        assert_eq!(diggers[17], 1.0);
        assert_eq!(diggers[19], 1.0);
        // Minotaur (armor 5, attack 5): eff_damage=4 < 5 (can_defeat=0, prog=0.8), eff_block=3 < 5 (can_block=0, prog=0.6)
        let minotaur = &features.combat_enemy_scalars[1];
        assert_eq!(minotaur[13], scale(4.0, 20.0));
        assert_eq!(minotaur[14], 0.0);
        assert!((minotaur[15] - 0.8).abs() < 1e-6);
        assert_eq!(minotaur[16], scale(3.0, 20.0));
        assert_eq!(minotaur[17], 0.0);
        assert!((minotaur[19] - 0.6).abs() < 1e-6);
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
