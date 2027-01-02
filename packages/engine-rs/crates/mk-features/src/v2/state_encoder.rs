//! State encoder v2 — pre-unified flat entity sequence, global state features,
//! and O(1) `EntityIndexMap` for player-centric, hidden-info-safe observations.

use std::borrow::Cow;
use std::sync::LazyLock;

use mk_data::cards::CARD_WOUND;
use mk_data::enemies::{attack_count, get_enemy, ENEMY_PROWLERS};
use mk_data::enemy_piles::{enemy_id_from_token, format_enemy_token_id};
use mk_data::faction_tokens::{get_faction_token, FactionTokenCategory, FactionTokenTiming};
use mk_data::ruins_tokens::{all_ruins_token_ids, get_ruins_token, RuinsTokenDef};
use mk_data::scenarios::is_cooperative_scenario;
use mk_data::sites::reputation_influence_bonus;
use mk_data::tactics::tactic_turn_order;
use mk_data::tiles::is_city_tile;
use mk_engine::combat_resolution::{
    can_attack_player, effective_block_elements_for_enemy, effective_enemy_armor,
    effective_enemy_attack, effective_enemy_has_ability, enemy_definition, enemy_has_resistance,
    evaluate_attack, evaluate_attack_result, evaluate_block, is_unit_allowed_in_combat,
    player_faces_enemy, printed_hand_limit, unspent_attack,
};
use mk_engine::legal_actions::explore::open_frontier_tile_slots;
use mk_engine::legal_actions::{active_player_id, interactive_player_id};
use mk_engine::mana::source_dice_budget;
use mk_engine::modifiers::{modifier_applies_to_in_state, ModifierTarget};
use mk_engine::movement::{
    city_level_at, evaluate_move_step, get_effective_site_type, get_terrain_cost, has_wall_between,
};
use mk_engine::scoring::{conquered_city_count, count_player_cards_and_wounds};
use mk_types::enums::{
    BasicManaColor, CombatPhase, CombatType, Element, EnemyAbilityType, EnemyColor, Faction,
    ManaColor, ResistanceElement, ScenarioEndTrigger, TimeOfDay, UnitState,
};
use mk_types::hex::{HexCoord, HexDirection, TILE_HEX_OFFSETS};
use mk_types::ids::{EnemyId, EnemyTokenId, RuinsTokenId};
use mk_types::modifier::{
    CombatValueType, EnemyStat as ModEnemyStat, ModifierDuration, ModifierEffect, ModifierScope,
    ModifierSource, RuleOverride,
};
use mk_types::state::{
    CombatEnemyOrigin, GameState, InteractiveCombatRevealStatus, PlayerFlags, PlayerState,
};

use crate::mode_derivation::derive_mode;
use crate::state_encoder::compute_dummy_turn_bounds;
use crate::types::{scale, terrain_difficulty};
use crate::vocab::{
    encode_site_type, encode_terrain, CARD_VOCAB, ENEMY_VOCAB, SITE_VOCAB, SKILL_VOCAB, UNIT_VOCAB,
};

use super::static_stats::{
    write_card_compact_stats, write_card_zone_stats, write_element_one_hot,
    write_offer_card_static_stats, write_skill_static_stats, write_unit_static_stats,
};
use super::types::{
    encode_hero, BorrowedEntityIndexMap, EntityIndexMap, EntityTokenV2, EntityType, OfferKind,
    StateFeaturesV2, ENTITY_SCALAR_DIM_V2, NUM_POOLS_V2, STATE_SCALAR_DIM_V2,
};

const ALL_ENEMY_ABILITY_TYPES: [EnemyAbilityType; 19] = [
    EnemyAbilityType::Fortified,
    EnemyAbilityType::Unfortified,
    EnemyAbilityType::Swift,
    EnemyAbilityType::Brutal,
    EnemyAbilityType::Poison,
    EnemyAbilityType::Paralyze,
    EnemyAbilityType::Summon,
    EnemyAbilityType::SummonGreen,
    EnemyAbilityType::Cumbersome,
    EnemyAbilityType::Vampiric,
    EnemyAbilityType::ColdFireAttack,
    EnemyAbilityType::IceAttack,
    EnemyAbilityType::FireAttack,
    EnemyAbilityType::Elusive,
    EnemyAbilityType::ArcaneImmunity,
    EnemyAbilityType::Assassination,
    EnemyAbilityType::Defend,
    EnemyAbilityType::Ambush,
    EnemyAbilityType::Pursuit,
];

static PLACEHOLDER_ENEMY_TOKEN_ID: LazyLock<EnemyTokenId> =
    LazyLock::new(|| EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 0)));

static PLACEHOLDER_RUINS_TOKEN_ID: LazyLock<RuinsTokenId> = LazyLock::new(|| {
    all_ruins_token_ids()
        .into_iter()
        .next()
        .expect("ruins token registry is non-empty")
});

/// Redact hidden fields that `mk_engine` query helpers (like `evaluate_move_step`,
/// `evaluate_attack`, `plan_defend`, `effective_enemy_attack/armor`) may read internally
/// when invoked from a player-centric observation encoder.
pub(crate) fn redact_hidden_info_for_viewer(state: &GameState, player_idx: usize) -> Cow<'_, GameState> {
    let viewer_id = &state.players[player_idx].id;
    let needs_ic_redaction = state
        .combat
        .as_deref()
        .and_then(|c| c.interactive_combat.as_ref())
        .is_some_and(|ic| {
            ic.reveal_status != InteractiveCombatRevealStatus::Revealed
                && ic.overseer_id != *viewer_id
                && ic.selected_color.is_some()
        });
    let needs_summoner_redaction = state
        .combat
        .as_deref()
        .is_some_and(|c| c.enemies.iter().any(|e| e.is_summoner_hidden));
    // Only `find_provoked_rampaging_enemies` (invoked via `evaluate_move_step` and
    // Move action encoding) reads `hex.enemies[*].token_id` without checking
    // `is_revealed`, and only on hexes with active `rampaging_enemies`. All direct
    // state/action encoder reads of hex enemies and ruins tokens already gate on
    // `is_revealed`, so non-rampaging unrevealed tokens (Keeps, Towers, Ruins, etc.)
    // do not require cloning the entire `GameState`.
    let needs_hex_token_redaction = state.map.hexes.values().any(|h| {
        !h.rampaging_enemies.is_empty() && h.enemies.iter().any(|e| !e.is_revealed)
    });

    if !needs_ic_redaction && !needs_summoner_redaction && !needs_hex_token_redaction {
        return Cow::Borrowed(state);
    }

    let mut redacted = state.clone();
    if let Some(ref mut combat) = redacted.combat {
        if needs_summoner_redaction {
            for enemy in &mut combat.enemies {
                if enemy.is_summoner_hidden {
                    // Redact in-place rather than removing so `summoned_by_instance_id`
                    // lookups (e.g., `effective_city_colors_for_enemy`) preserve
                    // `summoner.is_required_for_conquest` for visible summoned enemies.
                    enemy.enemy_id = EnemyId::from(ENEMY_PROWLERS);
                    enemy.is_blocked = false;
                    enemy.is_defeated = false;
                    enemy.damage_assigned = false;
                    enemy.attacks_blocked.fill(false);
                    enemy.attacks_damage_assigned.fill(false);
                    enemy.attacks_cancelled.fill(false);
                    enemy.origin = CombatEnemyOrigin::EncounterOnly { token_id: None };
                }
            }
        }
        if needs_ic_redaction {
            if let Some(ref mut ic) = combat.interactive_combat {
                ic.selected_color = None;
            }
        }
    }
    if needs_hex_token_redaction {
        for hex in redacted.map.hexes.values_mut() {
            for enemy in &mut hex.enemies {
                if !enemy.is_revealed {
                    enemy.token_id = PLACEHOLDER_ENEMY_TOKEN_ID.clone();
                }
            }
            if let Some(ref mut rt) = hex.ruins_token {
                if !rt.is_revealed {
                    rt.token_id = PLACEHOLDER_RUINS_TOKEN_ID.clone();
                }
            }
        }
    }
    Cow::Owned(redacted)
}

/// Encode the full v2 state observation from `player_idx`'s perspective, along with
/// an `EntityIndexMap` mapping domain identifiers to flat `0..E` token indices.
pub fn encode_state_v2(raw_state: &GameState, player_idx: usize) -> (StateFeaturesV2, EntityIndexMap) {
    let view_cow = redact_hidden_info_for_viewer(raw_state, player_idx);
    let (state, index_map) = encode_state_v2_from_view(view_cow.as_ref(), player_idx);
    (state, index_map.into_owned())
}

pub(crate) fn encode_state_v2_from_view<'a>(
    state: &'a GameState,
    player_idx: usize,
) -> (StateFeaturesV2, BorrowedEntityIndexMap<'a>) {

    let player = &state.players[player_idx];
    let pos_opt = player.position;

    let mut entities = Vec::with_capacity(192);
    let mut index_map = BorrowedEntityIndexMap::default();
    let mut pool_offsets = [0u32; NUM_POOLS_V2 + 1];

    // 1. Hex (also computes exact 6-neighbor summary for dist == 1 in a single pass)
    pool_offsets[EntityType::Hex.index()] = entities.len() as u32;
    let neighbor_scalars =
        emit_hex_entities(state, player_idx, player, pos_opt, &mut entities, &mut index_map);

    // 2. Frontier
    pool_offsets[EntityType::Frontier.index()] = entities.len() as u32;
    emit_frontier_entities(state, pos_opt, &mut entities, &mut index_map);

    // 3. HandCard
    pool_offsets[EntityType::HandCard.index()] = entities.len() as u32;
    emit_hand_entities(player, &mut entities, &mut index_map);

    // 4. DeckCard (pool face-down Sparing Power stash with deck so stashed identities never leak)
    pool_offsets[EntityType::DeckCard.index()] = entities.len() as u32;
    emit_pile_entities(
        player
            .deck
            .iter()
            .chain(&player.tactic_state.sparing_power_stored),
        EntityType::DeckCard,
        &mut entities,
        &mut index_map.deck_by_card_id,
    );

    // 5. DiscardCard
    pool_offsets[EntityType::DiscardCard.index()] = entities.len() as u32;
    emit_pile_entities(
        &player.discard,
        EntityType::DiscardCard,
        &mut entities,
        &mut index_map.discard_by_card_id,
    );

    // 6. PlayAreaOrModifier
    pool_offsets[EntityType::PlayAreaOrModifier.index()] = entities.len() as u32;
    emit_play_area_and_modifiers(state, player, &mut entities, &mut index_map);

    // 7. Unit
    pool_offsets[EntityType::Unit.index()] = entities.len() as u32;
    emit_unit_entities(state, player, &mut entities, &mut index_map);

    // 8. Skill
    pool_offsets[EntityType::Skill.index()] = entities.len() as u32;
    emit_skill_entities(state, player, &mut entities, &mut index_map);

    // 9. Offer
    pool_offsets[EntityType::Offer.index()] = entities.len() as u32;
    emit_offer_entities(state, &mut entities, &mut index_map);

    // 10. CombatEnemy
    pool_offsets[EntityType::CombatEnemy.index()] = entities.len() as u32;
    emit_combat_enemy_entities(state, player, &mut entities, &mut index_map);

    // 11. OtherPlayer
    pool_offsets[EntityType::OtherPlayer.index()] = entities.len() as u32;
    emit_other_player_entities(state, player_idx, &mut entities, &mut index_map);

    pool_offsets[NUM_POOLS_V2] = entities.len() as u32;

    debug_assert!(
        index_map
            .hex_by_coord
            .windows(2)
            .all(|w| (w[0].0.q, w[0].0.r) < (w[1].0.q, w[1].0.r)),
        "BorrowedEntityIndexMap::hex_by_coord must be strictly sorted by (q, r) for binary search"
    );
    debug_assert!(
        index_map
            .frontier_by_coord
            .windows(2)
            .all(|w| (w[0].0.q, w[0].0.r) < (w[1].0.q, w[1].0.r)),
        "BorrowedEntityIndexMap::frontier_by_coord must be strictly sorted by (q, r) for binary search"
    );

    let ids = build_state_ids(state, player_idx, player, pos_opt);
    let scalars = build_state_scalars(state, player_idx, player, &neighbor_scalars);

    (
        StateFeaturesV2 {
            scalars,
            ids,
            entities,
            pool_offsets,
        },
        index_map,
    )
}

// =============================================================================
// Global State IDs & Scalars
// =============================================================================

fn build_state_ids(
    state: &GameState,
    player_idx: usize,
    player: &PlayerState,
    pos_opt: Option<HexCoord>,
) -> [u16; 5] {
    let mode_id = derive_mode(state, player_idx);
    let (current_terrain_id, current_site_type_id) = if let Some(pos) = pos_opt {
        let terrain_id = state
            .map
            .hexes
            .get(&pos.key())
            .map_or(0, |hex| encode_terrain(hex.terrain));
        let site_id = get_effective_site_type(state, pos).map_or(0, encode_site_type);
        (terrain_id, site_id)
    } else {
        (0, 0)
    };
    let hero_id = encode_hero(player.hero);
    let active_tactic_card_id = player
        .selected_tactic
        .as_ref()
        .map_or(0, |t| CARD_VOCAB.encode(t.as_str()));

    [
        mode_id,
        current_terrain_id,
        current_site_type_id,
        hero_id,
        active_tactic_card_id,
    ]
}

const SCENARIO_META_DIM: usize = 47;
const MANA_SOURCE_DIM: usize = 11;
const PLAYER_ECON_DIM: usize = 54;
const COMBAT_GLOBAL_DIM: usize = 46;
const NEIGHBOR_SUMMARY_DIM: usize = 30;

const _: () = {
    assert!(
        SCENARIO_META_DIM
            + MANA_SOURCE_DIM
            + PLAYER_ECON_DIM
            + COMBAT_GLOBAL_DIM
            + NEIGHBOR_SUMMARY_DIM
            == STATE_SCALAR_DIM_V2
    );
};

fn build_state_scalars(
    state: &GameState,
    player_idx: usize,
    player: &PlayerState,
    neighbor_scalars: &[f32; NEIGHBOR_SUMMARY_DIM],
) -> Vec<f32> {
    let mut scalars = Vec::with_capacity(STATE_SCALAR_DIM_V2);

    append_scenario_metadata(state, player, &mut scalars);
    debug_assert_eq!(scalars.len(), SCENARIO_META_DIM);

    append_mana_source_scalars(state, player_idx, player, &mut scalars);
    debug_assert_eq!(scalars.len(), SCENARIO_META_DIM + MANA_SOURCE_DIM);

    append_player_economy_scalars(state, player, &mut scalars);
    debug_assert_eq!(
        scalars.len(),
        SCENARIO_META_DIM + MANA_SOURCE_DIM + PLAYER_ECON_DIM
    );

    append_combat_global_scalars(state, player, &mut scalars);
    debug_assert_eq!(
        scalars.len(),
        SCENARIO_META_DIM + MANA_SOURCE_DIM + PLAYER_ECON_DIM + COMBAT_GLOBAL_DIM
    );

    scalars.extend_from_slice(neighbor_scalars);
    debug_assert_eq!(scalars.len(), STATE_SCALAR_DIM_V2);

    scalars
}

fn append_scenario_metadata(state: &GameState, player: &PlayerState, out: &mut Vec<f32>) {
    let cfg = &state.scenario_config;

    // Mode flags (4)
    out.push(f32::from(state.players.len() == 1));
    out.push(f32::from(is_cooperative_scenario(cfg)));
    out.push(f32::from(cfg.pvp_enabled));
    out.push(f32::from(cfg.teams_enabled));

    // End trigger one-hot (10)
    let trigger_idx = match cfg.end_trigger {
        ScenarioEndTrigger::CityRevealed => 0,
        ScenarioEndTrigger::CityConquered => 1,
        ScenarioEndTrigger::RoundLimit => 2,
        ScenarioEndTrigger::TilesRevealedAndMinesLiberated => 3,
        ScenarioEndTrigger::DruidNights => 4,
        ScenarioEndTrigger::PortalReturn => 5,
        ScenarioEndTrigger::AllDungeonsConqueredAndMapRevealed => 6,
        ScenarioEndTrigger::VolkareDefeated => 7,
        ScenarioEndTrigger::FactionLeadersDefeated => 8,
        ScenarioEndTrigger::GraveyardsSealedAndLeaderDefeated => 9,
    };
    for i in 0..10 {
        out.push(f32::from(i == trigger_idx));
    }

    // Rounds (3)
    out.push(scale(cfg.total_rounds as f32, 10.0));
    out.push(scale(state.round as f32, 10.0));
    out.push(scale(cfg.total_rounds.saturating_sub(state.round) as f32, 10.0));

    // Cities (5)
    let conquered_cities = conquered_city_count(state);
    let revealed_cities = state.cities.len() as u32
        + u32::from(cfg.uses_volkare_camp_city_replacement() && state.volkare_camp.is_some());
    let next_city_level = cfg
        .city_levels
        .get(revealed_cities as usize)
        .copied()
        .unwrap_or(cfg.default_city_level);
    out.push(scale(cfg.city_tile_count as f32, 4.0));
    out.push(scale(conquered_cities as f32, 4.0));
    out.push(scale(cfg.city_tile_count.saturating_sub(conquered_cities) as f32, 4.0));
    out.push(scale(revealed_cities as f32, 4.0));
    out.push(scale(next_city_level as f32, 15.0));

    // Time & endgame flags (5)
    out.push(f32::from(state.time_of_day == TimeOfDay::Day));
    out.push(f32::from(state.darkness_fallen));
    out.push(f32::from(state.scenario_end_triggered));
    out.push(f32::from(state.final_turns_remaining.is_some()));
    out.push(scale(state.final_turns_remaining.unwrap_or(0) as f32, 5.0));

    // Round end & game ended (3)
    out.push(f32::from(state.end_of_round_announced_by.is_some()));
    out.push(f32::from(
        state.end_of_round_announced_by.as_ref() == Some(&player.id),
    ));
    out.push(f32::from(state.game_ended));

    // Remaining tile deck counts ONLY (countryside, non-city core, city core) (3)
    let countryside_rem = state.map.tile_deck.countryside.len() as f32;
    let city_core_rem = state
        .map
        .tile_deck
        .core
        .iter()
        .filter(|&&t| is_city_tile(t))
        .count() as f32;
    let non_city_core_rem = state.map.tile_deck.core.len() as f32 - city_core_rem;
    out.push(scale(countryside_rem, 15.0));
    out.push(scale(non_city_core_rem, 10.0));
    out.push(scale(city_core_rem, 4.0));

    // Shared deck lengths ONLY (5)
    out.push(scale(state.decks.spell_deck.len() as f32, 30.0));
    out.push(scale(state.decks.advanced_action_deck.len() as f32, 40.0));
    out.push(scale(state.decks.artifact_deck.len() as f32, 20.0));
    out.push(scale(state.decks.unit_deck.len() as f32, 30.0));
    out.push(scale(state.decks.elite_unit_deck.len() as f32, 20.0));

    // Dummy turn bounds & counts (5)
    if let Some(ref dummy) = state.dummy_player {
        let (min_t, max_t) = compute_dummy_turn_bounds(dummy);
        out.push(1.0);
        out.push(scale(min_t as f32, 12.0));
        out.push(scale(max_t as f32, 12.0));
        out.push(scale(dummy.deck.len() as f32, 30.0));
        out.push(scale(dummy.discard.len() as f32, 30.0));
    } else {
        out.extend_from_slice(&[0.0; 5]);
    }

    // Volkare public summary (4)
    if let Some(ref volkare) = state.volkare {
        out.push(1.0);
        out.push(scale(volkare.deed_deck.len() as f32, 30.0));
        let (rem, unrev) = volkare
            .army
            .as_ref()
            .map_or((0, 0), |a| (a.remaining_count(), a.unrevealed_count()));
        out.push(scale(rem as f32, 20.0));
        out.push(scale(unrev as f32, 20.0));
    } else {
        out.extend_from_slice(&[0.0; 4]);
    }
}

fn append_mana_source_scalars(
    state: &GameState,
    player_idx: usize,
    player: &PlayerState,
    out: &mut Vec<f32>,
) {
    let mut counts = [0u32; 6];
    let mut total_avail = 0u32;
    for die in &state.source.dice {
        if !die.is_depleted && die.taken_by_player_id.is_none() {
            total_avail += 1;
            counts[mana_color_index(die.color)] += 1;
        }
    }
    for count in counts {
        out.push(scale(count as f32, 5.0));
    }
    out.push(scale(total_avail as f32, 10.0));
    out.push(scale(state.source.dice.len() as f32, 10.0));
    out.push(f32::from(
        player.flags.contains(PlayerFlags::USED_MANA_FROM_SOURCE),
    ));

    let budget = source_dice_budget(state, player_idx);
    out.push(scale(budget.total_remaining as f32, 5.0));
    out.push(scale(budget.normal_remaining as f32, 5.0));
}

fn append_player_economy_scalars(state: &GameState, player: &PlayerState, out: &mut Vec<f32>) {
    let effective_hand_limit = player.hand_limit + player.meditation_hand_limit_bonus;
    let rep_bonus = reputation_influence_bonus(player.reputation);

    out.push(scale(player.command_tokens as f32, 10.0));
    out.push(scale(player.hand_limit as f32, 10.0));
    out.push(scale(effective_hand_limit as f32, 10.0));
    out.push(scale(player.armor as f32, 10.0));

    out.push(scale(player.reputation as f32, 10.0));
    out.push(scale(rep_bonus as f32, 10.0));

    out.push(scale(player.fame as f32, 100.0));
    out.push(scale(player.level as f32, 10.0));
    out.push(scale(player.relic_pieces as f32, 5.0));

    out.push(scale(player.move_points as f32, 15.0));
    out.push(scale(player.influence_points as f32, 15.0));
    out.push(scale(player.healing_points as f32, 10.0));

    // Crystals (4)
    out.push(scale(player.crystals.red as f32, 3.0));
    out.push(scale(player.crystals.blue as f32, 3.0));
    out.push(scale(player.crystals.green as f32, 3.0));
    out.push(scale(player.crystals.white as f32, 3.0));

    // Pure mana + immediate-spend flag (7)
    let mut mana_counts = [0u32; 6];
    for tok in &player.pure_mana {
        mana_counts[mana_color_index(tok.color)] += 1;
    }
    for count in mana_counts {
        out.push(scale(count as f32, 5.0));
    }
    out.push(f32::from(player.has_immediate_spend_mana()));

    // Card zone counts & wound ratios (6)
    let wounds_in_hand = player
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count() as f32;
    let (total_cards, total_wounds) = count_player_cards_and_wounds(player);
    let wound_ratio = if total_cards > 0 {
        scale(total_wounds as f32 / total_cards as f32, 1.0)
    } else {
        0.0
    };
    let cards_played_ratio = if effective_hand_limit > 0 {
        scale(player.cards_played_this_turn as f32, effective_hand_limit as f32)
    } else {
        0.0
    };
    out.push(scale(player.hand.len() as f32, 20.0));
    out.push(scale(player.deck.len() as f32, 30.0));
    out.push(scale(player.discard.len() as f32, 30.0));
    out.push(cards_played_ratio);
    out.push(scale(wounds_in_hand, 10.0));
    out.push(wound_ratio);

    // Tactic state (7)
    let tactic_order = player
        .selected_tactic
        .as_ref()
        .and_then(|t| tactic_turn_order(t.as_str()))
        .unwrap_or(0);
    out.push(scale(tactic_order as f32, 6.0));
    out.push(f32::from(player.flags.contains(PlayerFlags::TACTIC_FLIPPED)));
    out.push(f32::from(player.tactic_state.stored_mana_die.is_some()));
    out.push(f32::from(player.tactic_state.mana_steal_used_this_turn));
    out.push(scale(player.tactic_state.sparing_power_stored.len() as f32, 10.0));
    out.push(f32::from(player.tactic_state.extra_turn_pending));
    out.push(f32::from(player.tactic_state.mana_search_used_this_turn));

    // Knockout proximity (4)
    let wounds_to_hand = state
        .combat
        .as_deref()
        .map(|c| c.wounds_to_hand_for_player(&player.id))
        .or_else(|| {
            state
                .pvp_combat
                .as_deref()
                .and_then(|pvp| pvp.wounds_to_hand_by_player.get(&player.id).copied())
        })
        .unwrap_or(0);
    let printed_limit = printed_hand_limit(player);
    out.push(scale(wounds_to_hand as f32, 10.0));
    out.push(if effective_hand_limit > 0 {
        scale(wounds_to_hand as f32, effective_hand_limit as f32)
    } else {
        0.0
    });
    out.push(if printed_limit > 0 {
        scale(wounds_to_hand as f32, printed_limit as f32)
    } else {
        0.0
    });
    out.push(f32::from(player.flags.contains(PlayerFlags::KNOCKED_OUT)));

    // Perspective flags (2)
    out.push(f32::from(interactive_player_id(state) == Some(&player.id)));
    out.push(f32::from(active_player_id(state) == Some(&player.id)));

    // Player turn flags (12)
    for flag in [
        PlayerFlags::HAS_MOVED_THIS_TURN,
        PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN,
        PlayerFlags::HAS_COMBATTED_THIS_TURN,
        PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN,
        PlayerFlags::IS_RESTING,
        PlayerFlags::HAS_RESTED_THIS_TURN,
        PlayerFlags::WOUND_IMMUNITY_ACTIVE,
        PlayerFlags::IS_INTERACTING,
        PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED,
        PlayerFlags::IS_OUT_OF_TURN_LIMITED_COMBAT,
        PlayerFlags::MOVEMENT_ENDED_THIS_TURN,
        PlayerFlags::ELIMINATED,
    ] {
        out.push(f32::from(player.flags.contains(flag)));
    }
}

fn append_combat_global_scalars(state: &GameState, player: &PlayerState, out: &mut Vec<f32>) {
    let start_len = out.len();

    let in_pve = state.combat.is_some();
    let in_pvp = state.pvp_combat.is_some();
    out.push(f32::from(in_pve || in_pvp));
    out.push(f32::from(in_pve));
    out.push(f32::from(in_pvp));

    // Phase one-hot (4)
    let phase = state
        .combat
        .as_deref()
        .map(|c| c.phase)
        .or_else(|| {
            state
                .pvp_combat
                .as_deref()
                .and_then(mk_engine::pvp::pvp_phase_as_combat_phase)
        });
    out.push(f32::from(phase == Some(CombatPhase::RangedSiege)));
    out.push(f32::from(phase == Some(CombatPhase::Block)));
    out.push(f32::from(phase == Some(CombatPhase::AssignDamage)));
    out.push(f32::from(phase == Some(CombatPhase::Attack)));

    if let Some(combat) = state.combat.as_deref() {
        out.push(f32::from(combat.units_allowed));
        out.push(f32::from(combat.night_mana_rules));
        out.push(f32::from(combat.is_at_fortified_site || combat.is_wall_fortified));
        out.push(scale(combat.wounds_this_combat as f32, 5.0));

        // Declared attack targets / type / armor (6)
        if let Some(ref targets) = combat.declared_attack_targets {
            out.push(1.0);
            out.push(scale(targets.len() as f32, 5.0));
            let atk_type = combat.declared_attack_type.unwrap_or(CombatType::Melee);
            out.push(f32::from(atk_type == CombatType::Melee));
            out.push(f32::from(atk_type == CombatType::Ranged));
            out.push(f32::from(atk_type == CombatType::Siege));
            let armor_needed = evaluate_attack(state, player, targets, atk_type)
                .map_or(0, |eval| eval.result.total_armor);
            out.push(scale(armor_needed as f32, 20.0));
        } else {
            out.extend_from_slice(&[0.0; 6]);
        }
    } else if let Some(pvp) = state.pvp_combat.as_deref() {
        let is_fortified = pvp.is_at_fortified_site
            && pvp.aggressor_id == player.id
            && pvp.phase == mk_types::enums::PvpCombatPhase::RangedSiege;
        out.push(1.0); // units_allowed
        out.push(f32::from(state.time_of_day == TimeOfDay::Night));
        out.push(f32::from(is_fortified));
        out.push(0.0);
        out.extend_from_slice(&[0.0; 6]);
    } else {
        out.extend_from_slice(&[0.0; 10]);
    }

    // Unspent attack & block (17)
    let acc = &player.combat_accumulator;
    let unspent = unspent_attack(acc);
    for vals in [
        &unspent.normal_elements,
        &unspent.ranged_elements,
        &unspent.siege_elements,
        &acc.block_elements,
    ] {
        out.push(scale(vals.physical as f32, 20.0));
        out.push(scale(vals.fire as f32, 20.0));
        out.push(scale(vals.ice as f32, 20.0));
        out.push(scale(vals.cold_fire as f32, 20.0));
    }
    out.push(scale(acc.block as f32, 20.0));

    // Interactive combat (12): strictly hidden-info safe for selected_color!
    if let Some(ic) = state
        .combat
        .as_deref()
        .and_then(|c| c.interactive_combat.as_ref())
    {
        let is_overseer = ic.overseer_id == player.id;
        let can_see_color =
            ic.reveal_status == InteractiveCombatRevealStatus::Revealed || is_overseer;
        out.push(1.0);
        out.push(f32::from(is_overseer));
        out.push(f32::from(
            ic.reveal_status == InteractiveCombatRevealStatus::AwaitingSelection,
        ));
        out.push(f32::from(
            ic.reveal_status == InteractiveCombatRevealStatus::RuledOutWhite,
        ));
        out.push(f32::from(
            ic.reveal_status == InteractiveCombatRevealStatus::RuledOutRed,
        ));
        out.push(f32::from(
            ic.reveal_status == InteractiveCombatRevealStatus::Revealed,
        ));
        let mut color_oh = [0.0f32; 6];
        if can_see_color {
            if let Some(c) = ic.selected_color {
                color_oh[mana_color_index(c)] = 1.0;
            }
        }
        out.extend_from_slice(&color_oh);
    } else {
        out.extend_from_slice(&[0.0; 12]);
    }

    debug_assert_eq!(out.len() - start_len, COMBAT_GLOBAL_DIM);
}

// =============================================================================
// Pool 1: Hex (dist == 1 ONLY evaluate_move_step, safe ambush, gated ruins)
// =============================================================================

fn emit_hex_entities<'a>(
    state: &'a GameState,
    player_idx: usize,
    player: &'a PlayerState,
    pos_opt: Option<HexCoord>,
    entities: &mut Vec<EntityTokenV2>,
    index_map: &mut BorrowedEntityIndexMap<'a>,
) -> [f32; NEIGHBOR_SUMMARY_DIM] {
    let mut neighbor_scalars = [0.0f32; NEIGHBOR_SUMMARY_DIM];
    let neighbor_coords = pos_opt.map(|pos| HexDirection::ALL.map(|dir| pos.neighbor(dir)));

    let mut hexes: Vec<&mk_types::state::HexState> = state.map.hexes.values().collect();
    hexes.sort_by_key(|h| (h.coord.q, h.coord.r));

    for hex in hexes {
        let key = hex.coord.key();
        let terrain_id = encode_terrain(hex.terrain);
        let eff_site_type = get_effective_site_type(state, hex.coord);
        let eff_site_type_id = eff_site_type.map_or(0, encode_site_type);

        let top_revealed_enemy_id = hex
            .enemies
            .iter()
            .find(|e| e.is_revealed)
            .map(|e| ENEMY_VOCAB.encode(&enemy_id_from_token(&e.token_id)))
            .or_else(|| {
                state
                    .pursuing_enemies
                    .iter()
                    .find(|p| p.coord == hex.coord && !p.is_flipped)
                    .map(|p| ENEMY_VOCAB.encode(p.enemy_id.as_str()))
            })
            .unwrap_or(0);

        let (dq, dr, dist_u32, has_pos) = match pos_opt {
            Some(pos) => (
                hex.coord.q - pos.q,
                hex.coord.r - pos.r,
                pos.distance(hex.coord),
                true,
            ),
            None => (0, 0, u32::MAX, false),
        };

        // CRITICAL (ADR 3): evaluate_move_step is ONLY called when dist == 1.
        let (move_cost_opt, is_impassable) = if has_pos && dist_u32 == 1 {
            let pos = pos_opt.unwrap();
            let res = evaluate_move_step(state, player_idx, pos, hex.coord);
            (res.cost, res.cost.is_none())
        } else {
            let base = get_terrain_cost(hex.terrain, state.time_of_day);
            (base, base.is_none())
        };

        if let (Some(n_coords), true) = (neighbor_coords, dist_u32 == 1) {
            if let Some(dir_idx) = n_coords.iter().position(|&c| c == hex.coord) {
                let pos = pos_opt.unwrap();
                let base = dir_idx * 5;
                neighbor_scalars[base] = 1.0; // hex exists
                neighbor_scalars[base + 1] =
                    move_cost_opt.map_or(0.0, |c| scale(c as f32, 10.0));
                neighbor_scalars[base + 2] = f32::from(is_impassable);
                neighbor_scalars[base + 3] =
                    f32::from(has_wall_between(&state.map, pos, hex.coord));
                neighbor_scalars[base + 4] = f32::from(!hex.enemies.is_empty());
            }
        }

        let mut s = [0.0f32; ENTITY_SCALAR_DIM_V2];
        s[0] = terrain_difficulty(hex.terrain);
        s[1] = scale(dq as f32, 15.0);
        s[2] = scale(dr as f32, 15.0);
        s[3] = if has_pos {
            scale(dist_u32 as f32, 20.0)
        } else {
            0.0
        };
        s[4] = f32::from(has_pos && dist_u32 == 0);
        s[5] = f32::from(has_pos && dist_u32 == 1);
        s[6] = move_cost_opt.map_or(0.0, |c| scale(c as f32, 10.0));
        s[7] = f32::from(is_impassable);
        s[8] = f32::from(eff_site_type.is_some());

        // Site metadata [9..24]
        let is_destroyed =
            eff_site_type.is_some_and(|st| state.scenario_config.is_destroyed_city(st));
        if let Some(ref site) = hex.site {
            if let Some(c) = site.city_color {
                s[9 + basic_color_index(c)] = 1.0;
            }
            if eff_site_type == Some(mk_types::enums::SiteType::City) && !is_destroyed {
                s[13] = scale(city_level_at(state, hex.coord) as f32, 15.0);
            }
            if let Some(mc) = site.mine_color {
                s[14 + basic_color_index(mc)] = 1.0;
            }
            if let Some(ref deep_colors) = site.deep_mine_colors {
                for &dc in deep_colors {
                    s[14 + basic_color_index(dc)] = 1.0;
                }
            }
            s[18] = f32::from(site.is_conquered);
            s[19] = f32::from(site.is_burned);
            s[20] = f32::from(site.is_secret);
            s[24] = f32::from(site.owner.as_ref() == Some(&player.id));
            s[25] = f32::from(site.owner.as_ref().is_some_and(|o| o != &player.id));
        }
        s[21] = f32::from(is_destroyed);
        let lib_site = state.map.liberation_sites.get(&key);
        s[22] = f32::from(lib_site.is_some_and(|l| !l.is_liberated));
        s[23] = f32::from(lib_site.is_some_and(|l| l.requires_sealing && l.sealed_by.is_some()));

        // Shields [26..28]
        let self_shields = hex
            .shield_tokens
            .iter()
            .filter(|id| *id == &player.id)
            .count();
        let other_shields = hex.shield_tokens.len() - self_shields;
        s[26] = scale(self_shields as f32, 4.0);
        s[27] = scale(other_shields as f32, 4.0);

        // Ruins token (strictly gated on is_revealed) [28..32]
        if let Some(ref rt) = hex.ruins_token {
            if !rt.is_revealed {
                s[28] = 1.0;
            } else {
                match get_ruins_token(rt.token_id.as_str()) {
                    Some(RuinsTokenDef::Altar(altar)) => {
                        s[29] = 1.0;
                        s[31] = scale(altar.fame as f32, 10.0);
                    }
                    Some(RuinsTokenDef::Enemy(_)) => {
                        s[30] = 1.0;
                    }
                    None => {}
                }
            }
        }

        // Enemy summary [32..45]
        let mut color_counts = [0u32; 6];
        let mut revealed_count = 0u32;
        let mut unrevealed_count = 0u32;
        let mut revealed_max_armor = 0u32;
        let mut revealed_total_attack = 0u32;
        for enemy in &hex.enemies {
            color_counts[enemy_color_index(enemy.color)] += 1;
            if enemy.is_revealed {
                revealed_count += 1;
                let eid = enemy_id_from_token(&enemy.token_id);
                if let Some(def) = get_enemy(&eid) {
                    revealed_max_armor = revealed_max_armor.max(def.armor);
                    let atk: u32 = if let Some(attacks) = def.attacks {
                        attacks.iter().map(|a| a.damage).sum()
                    } else {
                        def.attack
                    };
                    revealed_total_attack += atk;
                }
            } else {
                unrevealed_count += 1;
            }
        }
        for (i, &c) in color_counts.iter().enumerate() {
            s[32 + i] = scale(c as f32, 5.0);
        }
        s[38] = scale(revealed_count as f32, 5.0);
        s[39] = scale(unrevealed_count as f32, 5.0);
        s[40] = scale(revealed_max_armor as f32, 15.0);
        s[41] = scale(revealed_total_attack as f32, 20.0);
        s[42] = f32::from(!hex.rampaging_enemies.is_empty() && !hex.enemies.is_empty());

        // Safe ambush check: NEVER call hex_enemy_has_ambush when !enemy.is_revealed!
        let hex_ambush = !hex.rampaging_enemies.is_empty()
            && hex.enemies.iter().any(|e| {
                if e.is_revealed {
                    mk_engine::movement::hex_enemy_has_ambush(state, hex, e)
                } else {
                    state.scenario_config.ambush_variant
                        && !mk_data::tiles::is_starting_tile(hex.tile_id)
                }
            });
        let pursuer_here = state
            .pursuing_enemies
            .iter()
            .filter(|p| p.coord == hex.coord && !p.is_flipped)
            .collect::<Vec<_>>();
        let pursuer_ambush = pursuer_here.iter().any(|p| {
            p.rampaging_type.is_some()
                && (state.scenario_config.ambush_variant
                    || (state.scenario_config.ambush_non_setup_rampaging
                        && !p.from_setup_tile
                        && get_enemy(p.enemy_id.as_str())
                            .is_some_and(|d| d.faction == Some(Faction::Elementalist)))
                    || get_enemy(p.enemy_id.as_str()).is_some_and(|d| {
                        effective_enemy_has_ability(
                            d,
                            p.token_id.as_str(),
                            None,
                            EnemyAbilityType::Ambush,
                            &state.active_modifiers,
                        )
                    }))
        });
        s[43] = f32::from(hex_ambush || pursuer_ambush);
        s[44] = f32::from(!pursuer_here.is_empty());

        // 6-bit wall mask [45..51]
        for (i, dir) in HexDirection::ALL.into_iter().enumerate() {
            s[45 + i] = f32::from(has_wall_between(&state.map, hex.coord, hex.coord.neighbor(dir)));
        }

        // Presence bits [51..55]
        s[51] = f32::from(player.position == Some(hex.coord));
        s[52] = f32::from(
            state
                .players
                .iter()
                .any(|p| p.id != player.id && p.position == Some(hex.coord)),
        );
        s[53] = f32::from(
            state
                .volkare
                .as_ref()
                .is_some_and(|v| !v.is_defeated && v.position == Some(hex.coord)),
        );
        s[54] = f32::from(
            state
                .faction_leaders
                .values()
                .any(|l| !l.defeated && l.position == Some(hex.coord)),
        );

        let token_idx = entities.len();
        index_map.hex_by_coord.push((hex.coord, token_idx));
        entities.push(EntityTokenV2 {
            entity_type: EntityType::Hex,
            vocab_ids: [terrain_id, eff_site_type_id, top_revealed_enemy_id],
            scalars: s,
        });
    }

    // Fill `is_impassable` = 1.0 for any neighbor direction that has no revealed hex on the map.
    if let Some(n_coords) = neighbor_coords {
        for (dir_idx, coord) in n_coords.into_iter().enumerate() {
            if !state.map.hexes.contains_key(&coord.key()) {
                neighbor_scalars[dir_idx * 5 + 2] = 1.0;
            }
        }
    }

    neighbor_scalars
}

// =============================================================================
// Pool 2: Frontier
// =============================================================================

fn emit_frontier_entities<'a>(
    state: &'a GameState,
    pos_opt: Option<HexCoord>,
    entities: &mut Vec<EntityTokenV2>,
    index_map: &mut BorrowedEntityIndexMap<'a>,
) {
    let mut slots = open_frontier_tile_slots(state);
    slots.sort_by_key(|s| (s.coord.q, s.coord.r));

    for slot in slots {
        let mut s = [0.0f32; ENTITY_SCALAR_DIM_V2];
        if let Some(pos) = pos_opt {
            s[0] = scale((slot.coord.q - pos.q) as f32, 15.0);
            s[1] = scale((slot.coord.r - pos.r) as f32, 15.0);
            s[2] = scale(pos.distance(slot.coord) as f32, 20.0);
            let min_hex_dist = TILE_HEX_OFFSETS
                .iter()
                .map(|off| {
                    pos.distance(HexCoord::new(slot.coord.q + off.q, slot.coord.r + off.r))
                })
                .min()
                .unwrap_or(0);
            s[3] = scale(min_hex_dist as f32, 20.0);
        }
        s[4] = scale(slot.row as f32, 10.0);
        s[5] = scale(slot.column as f32, 10.0);
        s[6] = f32::from(slot.is_coastline);
        s[7] = f32::from(slot.can_place_next_tile);
        s[8] = f32::from(
            slot.slot_tier == Some(mk_types::enums::PredefinedTileTier::Countryside),
        );
        s[9] = f32::from(slot.slot_tier == Some(mk_types::enums::PredefinedTileTier::Core));

        let token_idx = entities.len();
        index_map.frontier_by_coord.push((slot.coord, token_idx));
        entities.push(EntityTokenV2 {
            entity_type: EntityType::Frontier,
            vocab_ids: [0, 0, 0],
            scalars: s,
        });
    }
}

// =============================================================================
// Pools 3, 4, 5: HandCard, DeckCard, DiscardCard
// =============================================================================

fn emit_hand_entities<'a>(
    player: &'a PlayerState,
    entities: &mut Vec<EntityTokenV2>,
    index_map: &mut BorrowedEntityIndexMap<'a>,
) {
    index_map.hand_by_index.reserve(player.hand.len());
    for (hand_idx, card_id) in player.hand.iter().enumerate() {
        let mut s = [0.0f32; ENTITY_SCALAR_DIM_V2];
        write_card_zone_stats(&mut s, card_id.as_str());
        s[59] = scale(hand_idx as f32, 20.0);

        let token_idx = entities.len();
        index_map.hand_by_index.push(token_idx);
        entities.push(EntityTokenV2 {
            entity_type: EntityType::HandCard,
            vocab_ids: [CARD_VOCAB.encode(card_id.as_str()), 0, 0],
            scalars: s,
        });
    }
}

/// Emit deduplicated multiset tokens for deck/discard in canonical `card_id` order
/// so pile ordering is never observable.
fn emit_pile_entities<'a>(
    pile: impl IntoIterator<Item = &'a mk_types::ids::CardId>,
    entity_type: EntityType,
    entities: &mut Vec<EntityTokenV2>,
    by_card_id: &mut Vec<(&'a str, usize)>,
) {
    let mut entries: Vec<(u16, &'a str)> = pile
        .into_iter()
        .map(|card_id| {
            let cid = card_id.as_str();
            (CARD_VOCAB.encode(cid), cid)
        })
        .collect();
    if entries.is_empty() {
        return;
    }
    entries.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)));

    let mut i = 0;
    while i < entries.len() {
        let (vocab_id, cid) = entries[i];
        let mut count = 1u32;
        i += 1;
        while i < entries.len() && entries[i].1 == cid {
            count += 1;
            i += 1;
        }
        let mut s = [0.0f32; ENTITY_SCALAR_DIM_V2];
        write_card_zone_stats(&mut s, cid);
        s[59] = scale(count as f32, 20.0);

        let token_idx = entities.len();
        by_card_id.push((cid, token_idx));
        entities.push(EntityTokenV2 {
            entity_type,
            vocab_ids: [vocab_id, 0, 0],
            scalars: s,
        });
    }
}

// =============================================================================
// Pool 6: PlayAreaOrModifier
// =============================================================================

fn emit_play_area_and_modifiers<'a>(
    state: &'a GameState,
    player: &'a PlayerState,
    entities: &mut Vec<EntityTokenV2>,
    index_map: &mut BorrowedEntityIndexMap<'a>,
) {
    // 6a. player.play_area cards
    index_map.play_area_by_index.reserve(player.play_area.len());
    for (idx, card_id) in player.play_area.iter().enumerate() {
        let mut s = [0.0f32; ENTITY_SCALAR_DIM_V2];
        s[0] = 1.0; // PlayAreaCard
        s[5] = scale(idx as f32, 20.0);
        write_card_compact_stats(&mut s[6..59], card_id.as_str());

        let token_idx = entities.len();
        index_map.play_area_by_index.push(token_idx);
        entities.push(EntityTokenV2 {
            entity_type: EntityType::PlayAreaOrModifier,
            vocab_ids: [CARD_VOCAB.encode(card_id.as_str()), 0, 0],
            scalars: s,
        });
    }

    // 6b. Visible state.active_modifiers (ScoutFameBonus strictly restricted to owner!)
    for m in &state.active_modifiers {
        if matches!(m.effect, ModifierEffect::ScoutFameBonus { .. })
            && m.created_by_player_id != player.id
        {
            continue;
        }
        let mut s = [0.0f32; ENTITY_SCALAR_DIM_V2];
        s[1] = 1.0; // ActiveModifier
        s[5] = f32::from(m.created_by_player_id == player.id);
        s[6] = f32::from(modifier_applies_to_in_state(
            state,
            m,
            ModifierTarget::Player(&player.id),
        ));
        s[7] = f32::from(matches!(m.scope, ModifierScope::OtherPlayers));
        s[8] = f32::from(matches!(m.scope, ModifierScope::AllPlayers));

        let dur_idx = match m.duration {
            ModifierDuration::Turn => 0,
            ModifierDuration::Combat => 1,
            ModifierDuration::Round => 2,
            ModifierDuration::UntilNextTurn => 3,
            ModifierDuration::Permanent => 4,
        };
        s[9 + dur_idx] = 1.0;

        let scope_idx = match m.scope {
            ModifierScope::SelfScope => 0,
            ModifierScope::OneEnemy { .. } => 1,
            ModifierScope::AllEnemies => 2,
            ModifierScope::OneUnit { .. } => 3,
            ModifierScope::AllUnits => 4,
            ModifierScope::OtherPlayers => 5,
            ModifierScope::AllPlayers => 6,
        };
        s[14 + scope_idx] = 1.0;

        encode_modifier_effect_scalars(&m.effect, &mut s[21..]);

        let source_vocab_id = match &m.source {
            ModifierSource::Card { card_id, .. } => CARD_VOCAB.encode(card_id.as_str()),
            ModifierSource::Skill { skill_id, .. } => SKILL_VOCAB.encode(skill_id.as_str()),
            ModifierSource::Tactic { tactic_id, .. } => CARD_VOCAB.encode(tactic_id.as_str()),
            ModifierSource::Site { site_type } => SITE_VOCAB.encode(site_type.as_str()),
            ModifierSource::Unit { .. } | ModifierSource::FactionToken { .. } => 0,
        };

        let token_idx = entities.len();
        index_map.modifier_by_id.push((m.id.as_str(), token_idx));
        entities.push(EntityTokenV2 {
            entity_type: EntityType::PlayAreaOrModifier,
            vocab_ids: [source_vocab_id, 0, 0],
            scalars: s,
        });
    }

    // 6c. Owned faction_tokens
    index_map
        .faction_token_by_index
        .reserve(player.faction_tokens.len());
    for (idx, ft) in player.faction_tokens.iter().enumerate() {
        let mut s = [0.0f32; ENTITY_SCALAR_DIM_V2];
        s[2] = 1.0; // FactionToken
        s[5] = scale(idx as f32, 10.0);
        s[6] = f32::from(ft.acquired_this_turn);
        s[7] = f32::from(player.used_faction_tokens_this_turn.contains(&ft.token_id));
        if let Some(def) = get_faction_token(ft.token_id.as_str()) {
            match def.faction {
                Faction::Elementalist => s[8] = 1.0,
                Faction::DarkCrusaders => s[9] = 1.0,
            }
            match def.category {
                FactionTokenCategory::Healing => s[10] = 1.0,
                FactionTokenCategory::Combat => s[11] = 1.0,
                FactionTokenCategory::Movement => s[12] = 1.0,
                FactionTokenCategory::Special => s[13] = 1.0,
            }
            let timing_idx = match def.timing {
                FactionTokenTiming::NoCombat => 0,
                FactionTokenTiming::Movement => 1,
                FactionTokenTiming::CombatAction => 2,
                FactionTokenTiming::CombatAttack => 3,
                FactionTokenTiming::AnyCombatPhase => 4,
                FactionTokenTiming::CombatOrPostCombat => 5,
                FactionTokenTiming::AnyTurn => 6,
            };
            s[14 + timing_idx] = 1.0;
        }

        let token_idx = entities.len();
        index_map.faction_token_by_index.push(token_idx);
        entities.push(EntityTokenV2 {
            entity_type: EntityType::PlayAreaOrModifier,
            vocab_ids: [0, 0, 0],
            scalars: s,
        });
    }

    // 6d. Kept enemy tokens (Puppet Master)
    index_map
        .kept_enemy_by_index
        .reserve(player.kept_enemy_tokens.len());
    for (idx, kept) in player.kept_enemy_tokens.iter().enumerate() {
        let mut s = [0.0f32; ENTITY_SCALAR_DIM_V2];
        s[3] = 1.0; // KeptEnemyToken
        s[5] = scale(idx as f32, 10.0);
        s[6] = scale(kept.attack as f32, 20.0);
        s[7] = scale(kept.armor as f32, 20.0);
        write_element_one_hot(&mut s[8..12], kept.attack_element);

        let token_idx = entities.len();
        index_map.kept_enemy_by_index.push(token_idx);
        entities.push(EntityTokenV2 {
            entity_type: EntityType::PlayAreaOrModifier,
            vocab_ids: [ENEMY_VOCAB.encode(kept.enemy_id.as_str()), 0, 0],
            scalars: s,
        });
    }

    // 6e. Interactive skill center placements
    for placement in &state.interactive_skill_center {
        let mut s = [0.0f32; ENTITY_SCALAR_DIM_V2];
        s[4] = 1.0; // InteractiveSkillCenter
        s[5] = f32::from(placement.owner_id == player.id);
        s[6] = scale(placement.placement_turn as f32, 20.0);
        s[7] = f32::from(placement.payload.is_manually_returnable());
        s[8] = f32::from(placement.payload.requires_combat_to_return());
        match placement.payload {
            mk_types::state::InteractiveSkillPayload::ManaOverload { marked_color } => {
                s[9 + mana_color_index(marked_color)] = 1.0;
            }
            mk_types::state::InteractiveSkillPayload::ManaEnhancement { marked_color } => {
                s[9 + basic_color_index(marked_color)] = 1.0;
            }
            _ => {}
        }

        entities.push(EntityTokenV2 {
            entity_type: EntityType::PlayAreaOrModifier,
            vocab_ids: [SKILL_VOCAB.encode(placement.skill_id.as_str()), 0, 0],
            scalars: s,
        });
    }
}

fn encode_modifier_effect_scalars(effect: &ModifierEffect, dst: &mut [f32]) {
    // dst has len 64 - 21 = 43 slots (0..43)
    debug_assert!(dst.len() >= 43);
    match effect {
        ModifierEffect::TerrainCost {
            amount,
            minimum,
            replace_cost,
            coordinate,
            ..
        } => {
            dst[0] = 1.0;
            dst[15] = scale(*amount as f32, 10.0);
            dst[16] = scale(*minimum as f32, 10.0);
            dst[17] = replace_cost.map_or(0.0, |c| scale(c as f32, 10.0));
            dst[18] = f32::from(coordinate.is_some());
        }
        ModifierEffect::CombatValue {
            value_type,
            amount,
            ..
        } => {
            dst[1] = 1.0;
            dst[15] = scale(*amount as f32, 10.0);
            let vt_idx = match value_type {
                CombatValueType::Attack => 0,
                CombatValueType::Block => 1,
                CombatValueType::Ranged => 2,
                CombatValueType::Siege => 3,
            };
            dst[16 + vt_idx] = 1.0;
        }
        ModifierEffect::EnemyStat {
            stat,
            amount,
            minimum,
            ..
        } => {
            dst[2] = 1.0;
            dst[15] = scale(*amount as f32, 10.0);
            dst[16] = scale(*minimum as f32, 10.0);
            match stat {
                ModEnemyStat::Armor => dst[17] = 1.0,
                ModEnemyStat::Attack => dst[18] = 1.0,
            }
        }
        ModifierEffect::RuleOverride { rule } => {
            dst[3] = 1.0;
            let rule_idx = match rule {
                RuleOverride::IgnoreFortification => 0,
                RuleOverride::IgnoreReputation => 1,
                RuleOverride::IgnoreRampagingProvoke => 2,
                RuleOverride::WoundsPlayableSideways => 3,
                RuleOverride::GoldAsBlack => 4,
                RuleOverride::BlackAsGold => 5,
                RuleOverride::BlackAsAnyColor => 6,
                RuleOverride::GoldAsAnyColor => 7,
                RuleOverride::TerrainDayNightSwap => 8,
                RuleOverride::SourceBlocked => 9,
                RuleOverride::ExtraSourceDie => 10,
                RuleOverride::MoveCardsInCombat => 11,
                RuleOverride::InfluenceCardsInCombat => 12,
                RuleOverride::ExtendedExplore => 13,
                RuleOverride::UnitsCannotAbsorbDamage => 14,
                RuleOverride::SpaceBendingAdjacency => 15,
                RuleOverride::TimeBendingActive => 16,
                RuleOverride::NoExploration => 17,
                RuleOverride::AllowGoldAtNight => 18,
                RuleOverride::AllowBlackAtDay => 19,
                RuleOverride::GarrisonRevealDistance2 => 20,
                RuleOverride::CannotRecruit => 21,
                RuleOverride::IgnoreWallCost => 22,
            };
            dst[20 + rule_idx] = 1.0; // 20 + 22 = 42 < 43
        }
        ModifierEffect::AbilityNullifier { .. } => dst[4] = 1.0,
        ModifierEffect::RemoveResistances
        | ModifierEffect::RemovePhysicalResistance
        | ModifierEffect::RemoveFireResistance
        | ModifierEffect::RemoveIceResistance
        | ModifierEffect::GrantResistances { .. } => dst[5] = 1.0,
        ModifierEffect::MovementCardBonus { amount, remaining } => {
            dst[6] = 1.0;
            dst[15] = scale(*amount as f32, 10.0);
            dst[16] = remaining.map_or(0.0, |r| scale(r as f32, 10.0));
        }
        ModifierEffect::ExploreCostReduction { amount } => {
            dst[7] = 1.0;
            dst[15] = scale(*amount as f32, 10.0);
        }
        ModifierEffect::ScoutFameBonus { fame, .. } => {
            dst[8] = 1.0;
            dst[15] = scale(*fame as f32, 10.0);
        }
        ModifierEffect::SidewaysValue { new_value, .. } => {
            dst[9] = 1.0;
            dst[15] = scale(*new_value as f32, 5.0);
        }
        ModifierEffect::UnitAttackBonus { amount, .. }
        | ModifierEffect::UnitArmorBonus { amount }
        | ModifierEffect::UnitBlockBonus { amount } => {
            dst[10] = 1.0;
            dst[15] = scale(*amount as f32, 10.0);
        }
        ModifierEffect::UnitCombatBonus {
            attack_bonus,
            block_bonus,
        } => {
            dst[10] = 1.0;
            dst[15] = scale(*attack_bonus as f32, 10.0);
            dst[16] = scale(*block_bonus as f32, 10.0);
        }
        ModifierEffect::LeadershipBonus { amount, .. } => {
            dst[11] = 1.0;
            dst[15] = scale(*amount as f32, 10.0);
        }
        ModifierEffect::HeroDamageReduction { amount, .. } => {
            dst[12] = 1.0;
            dst[15] = scale(*amount as f32, 10.0);
        }
        ModifierEffect::RecruitDiscount {
            discount,
            reputation_change,
        } => {
            dst[13] = 1.0;
            dst[15] = scale(*discount as f32, 10.0);
            dst[16] = scale(*reputation_change as f32, 5.0);
        }
        _ => dst[14] = 1.0,
    }
}

// =============================================================================
// Pool 7: Unit
// =============================================================================

fn emit_unit_entities<'a>(
    state: &'a GameState,
    player: &'a PlayerState,
    entities: &mut Vec<EntityTokenV2>,
    index_map: &mut BorrowedEntityIndexMap<'a>,
) {
    for unit in &player.units {
        let banner = player
            .attached_banners
            .iter()
            .find(|b| b.unit_instance_id == unit.instance_id);
        let banner_vocab_id = banner.map_or(0, |b| {
            CARD_VOCAB.encode(mk_engine::action_pipeline::effective_banner_id(player, b))
        });

        let mut s = [0.0f32; ENTITY_SCALAR_DIM_V2];
        write_unit_static_stats(&mut s[0..31], unit.unit_id.as_str());

        // Dynamic unit state [31..55]
        s[31] = f32::from(unit.state == UnitState::Ready);
        s[32] = f32::from(unit.wounded);
        s[33] = f32::from(unit.poisoned);
        s[34] = scale(unit.wound_count() as f32, 2.0);
        s[35] = scale(unit.level as f32, 4.0);

        if let Some(ref tok) = unit.mana_token {
            s[36] = 1.0;
            s[37 + mana_color_index(tok.color)] = 1.0;
        }
        if let Some(b) = banner {
            s[43] = 1.0;
            s[44] = f32::from(b.is_used_this_round);
        }
        s[45] = f32::from(
            player.bonds_of_loyalty_unit_instance_id.as_ref() == Some(&unit.instance_id),
        );
        s[46] = f32::from(unit.used_resistance_this_combat);
        s[47] = f32::from(
            state
                .combat
                .as_deref()
                .is_none_or(|c| is_unit_allowed_in_combat(c, player, unit.instance_id.as_str())),
        );
        s[48] = f32::from(
            state
                .combat
                .as_deref()
                .is_some_and(|c| c.has_paid_thugs_damage_influence(&player.id, &unit.instance_id)),
        );
        s[49] = f32::from(
            player
                .units_attacked_or_blocked_this_turn
                .contains(&unit.instance_id),
        );
        s[50] = f32::from(player.units_healed_this_turn.contains(&unit.instance_id));

        for &idx in &unit.used_ability_indices {
            if (idx as usize) < 4 {
                s[51 + idx as usize] = 1.0;
            }
        }

        let token_idx = entities.len();
        index_map
            .unit_by_instance_id
            .push((unit.instance_id.as_str(), token_idx));
        entities.push(EntityTokenV2 {
            entity_type: EntityType::Unit,
            vocab_ids: [UNIT_VOCAB.encode(unit.unit_id.as_str()), banner_vocab_id, 0],
            scalars: s,
        });
    }
}

// =============================================================================
// Pool 8: Skill (own skills + other players' skills in interactive_skill_center)
// =============================================================================

fn emit_skill_entities<'a>(
    state: &'a GameState,
    player: &'a PlayerState,
    entities: &mut Vec<EntityTokenV2>,
    index_map: &mut BorrowedEntityIndexMap<'a>,
) {
    for skill_id in &player.skills {
        let mut s = [0.0f32; ENTITY_SCALAR_DIM_V2];
        write_skill_static_stats(&mut s[0..27], skill_id.as_str());

        s[27] = 1.0; // is_own_skill
        s[28] = f32::from(player.skill_cooldowns.used_this_turn.contains(skill_id));
        s[29] = f32::from(player.skill_cooldowns.used_this_round.contains(skill_id));
        s[30] = f32::from(player.skill_cooldowns.used_this_combat.contains(skill_id));
        s[31] = f32::from(
            player
                .skill_cooldowns
                .active_until_next_turn
                .contains(skill_id),
        );
        s[32] = f32::from(player.skill_flip_state.flipped_skills.contains(skill_id));

        let center_entry = state
            .interactive_skill_center
            .iter()
            .find(|p| p.skill_id == *skill_id && p.owner_id == player.id);
        s[33] = f32::from(center_entry.is_some());
        if let Some(p) = center_entry {
            s[34] = scale(p.placement_turn as f32, 20.0);
            s[35] = f32::from(p.payload.is_manually_returnable());
            s[36] = f32::from(p.payload.requires_combat_to_return());
        }

        if skill_id.as_str() == mk_data::skills::SKILL_KRANG_MASTER_OF_CHAOS {
            s[37] = 1.0;
            if let Some(ref moc) = player.master_of_chaos_state {
                s[38 + mana_color_index(moc.position)] = 1.0;
                s[44] = f32::from(moc.free_rotate_available);
            }
        }

        let token_idx = entities.len();
        let sid_str = skill_id.as_str();
        index_map.own_skill_by_id.push((sid_str, token_idx));
        index_map.skill_by_id.push((sid_str, token_idx));
        if center_entry.is_some() {
            index_map
                .interactive_skill_by_owner_and_id
                .push(((player.id.as_str(), sid_str), token_idx));
        }

        entities.push(EntityTokenV2 {
            entity_type: EntityType::Skill,
            vocab_ids: [SKILL_VOCAB.encode(skill_id.as_str()), 0, 0],
            scalars: s,
        });
    }

    // Other players' skills sitting in interactive_skill_center
    for placement in &state.interactive_skill_center {
        if placement.owner_id == player.id {
            continue;
        }
        let mut s = [0.0f32; ENTITY_SCALAR_DIM_V2];
        write_skill_static_stats(&mut s[0..27], placement.skill_id.as_str());
        s[27] = 0.0; // not own skill
        s[33] = 1.0; // in_interactive_center
        s[34] = scale(placement.placement_turn as f32, 20.0);
        s[35] = f32::from(placement.payload.is_manually_returnable());
        s[36] = f32::from(placement.payload.requires_combat_to_return());

        let token_idx = entities.len();
        let sid_str = placement.skill_id.as_str();
        index_map
            .interactive_skill_by_owner_and_id
            .push(((placement.owner_id.as_str(), sid_str), token_idx));
        index_map.insert_skill_if_absent(sid_str, token_idx);

        entities.push(EntityTokenV2 {
            entity_type: EntityType::Skill,
            vocab_ids: [SKILL_VOCAB.encode(placement.skill_id.as_str()), 0, 0],
            scalars: s,
        });
    }
}

// =============================================================================
// Pool 9: Offer
// =============================================================================

fn write_offer_header(
    dst: &mut [f32],
    kind: OfferKind,
    offer_idx: usize,
    purchase_cost: f32,
    volkare_mark: Option<ManaColor>,
) {
    let kind_idx = match kind {
        OfferKind::Unit => 0,
        OfferKind::Spell => 1,
        OfferKind::AdvancedAction => 2,
        OfferKind::MonasteryAdvancedAction => 3,
        OfferKind::CommonSkill => 4,
        OfferKind::Artifact => 5,
    };
    dst[kind_idx] = 1.0;
    dst[6] = scale(offer_idx as f32, 10.0);
    dst[7] = scale(purchase_cost, 15.0);
    if let Some(c) = volkare_mark {
        dst[8] = 1.0;
        dst[9 + mana_color_index(c)] = 1.0;
    }
}

fn emit_offer_entities<'a>(
    state: &'a GameState,
    entities: &mut Vec<EntityTokenV2>,
    index_map: &mut BorrowedEntityIndexMap<'a>,
) {
    let offers = &state.offers;

    for (idx, unit_id) in offers.units.iter().enumerate() {
        let mut s = [0.0f32; ENTITY_SCALAR_DIM_V2];
        let cost = mk_data::units::get_unit(unit_id.as_str())
            .map_or(0.0, |u| u.influence_cost as f32);
        let mark = state
            .volkare
            .as_ref()
            .and_then(|v| v.indecisive_unit_marks.get(idx).copied().flatten());
        write_offer_header(&mut s, OfferKind::Unit, idx, cost, mark);
        write_unit_static_stats(&mut s[15..46], unit_id.as_str());

        let token_idx = entities.len();
        index_map
            .offer_by_kind_and_index
            .push(((OfferKind::Unit, idx), token_idx));
        entities.push(EntityTokenV2 {
            entity_type: EntityType::Offer,
            vocab_ids: [UNIT_VOCAB.encode(unit_id.as_str()), 0, 0],
            scalars: s,
        });
    }

    for (kind, cards, cost) in [
        (
            OfferKind::Spell,
            &offers.spells,
            mk_data::sites::SPELL_PURCHASE_COST as f32,
        ),
        (
            OfferKind::AdvancedAction,
            &offers.advanced_actions,
            mk_data::sites::CITY_AA_PURCHASE_COST as f32,
        ),
        (
            OfferKind::MonasteryAdvancedAction,
            &offers.monastery_advanced_actions,
            mk_data::sites::MONASTERY_AA_PURCHASE_COST as f32,
        ),
        (
            OfferKind::Artifact,
            &offers.artifacts,
            mk_data::sites::CITY_ARTIFACT_PURCHASE_COST as f32,
        ),
    ] {
        for (idx, card_id) in cards.iter().enumerate() {
            let mut s = [0.0f32; ENTITY_SCALAR_DIM_V2];
            write_offer_header(&mut s, kind, idx, cost, None);
            write_offer_card_static_stats(&mut s[15..62], card_id.as_str());

            let token_idx = entities.len();
            index_map
                .offer_by_kind_and_index
                .push(((kind, idx), token_idx));
            entities.push(EntityTokenV2 {
                entity_type: EntityType::Offer,
                vocab_ids: [CARD_VOCAB.encode(card_id.as_str()), 0, 0],
                scalars: s,
            });
        }
    }

    for (idx, skill_id) in offers.common_skills.iter().enumerate() {
        let mut s = [0.0f32; ENTITY_SCALAR_DIM_V2];
        write_offer_header(&mut s, OfferKind::CommonSkill, idx, 0.0, None);
        write_skill_static_stats(&mut s[15..42], skill_id.as_str());

        let token_idx = entities.len();
        index_map
            .offer_by_kind_and_index
            .push(((OfferKind::CommonSkill, idx), token_idx));
        entities.push(EntityTokenV2 {
            entity_type: EntityType::Offer,
            vocab_ids: [SKILL_VOCAB.encode(skill_id.as_str()), 0, 0],
            scalars: s,
        });
    }
}

// =============================================================================
// Pool 10: CombatEnemy (filters !e.is_summoner_hidden, keeps index map exact)
// =============================================================================

fn emit_combat_enemy_entities<'a>(
    state: &'a GameState,
    player: &'a PlayerState,
    entities: &mut Vec<EntityTokenV2>,
    index_map: &mut BorrowedEntityIndexMap<'a>,
) {
    let Some(combat) = state.combat.as_deref() else {
        return;
    };

    let acc = &player.combat_accumulator;
    let attack_type = combat.declared_attack_type.unwrap_or(
        if combat.phase == CombatPhase::RangedSiege {
            CombatType::Siege
        } else {
            CombatType::Melee
        },
    );

    index_map
        .combat_enemy_by_raw_idx
        .reserve(combat.enemies.len());

    for enemy in &combat.enemies {
        if enemy.is_summoner_hidden {
            index_map.combat_enemy_by_raw_idx.push(None);
            continue;
        }

        let def = enemy_definition(enemy);
        let base_armor = def.map_or(0, |d| d.armor);
        let eff_armor = def.map_or(0, |d| {
            effective_enemy_armor(combat, enemy, d, &state.active_modifiers, &player.id, 0)
        });
        let can_attack = can_attack_player(combat, enemy, &player.id, &state.active_modifiers);

        let mut s = [0.0f32; ENTITY_SCALAR_DIM_V2];
        s[0] = scale(base_armor as f32, 20.0);
        s[1] = scale(eff_armor as f32, 20.0);
        s[2] = scale(def.and_then(|d| d.armor_elusive).unwrap_or(0) as f32, 20.0);
        s[3] = scale(def.map_or(0, |d| d.fame) as f32, 15.0);

        let num_attacks = def.map_or(0, attack_count);
        s[4] = scale(num_attacks as f32, 4.0);

        // Multi-attack summary [5..15]
        let mut remaining_total = 0u32;
        let mut active_damage = 0u32;
        let mut active_elem: Option<Element> = None;
        let mut union_elems = [false; 4];

        if let Some(d) = def {
            for i in 0..num_attacks {
                let atk = effective_enemy_attack(
                    combat,
                    enemy,
                    d,
                    i,
                    &state.active_modifiers,
                    &player.id,
                );
                let elem_idx = element_index(atk.element);
                if can_attack {
                    match combat.phase {
                        CombatPhase::RangedSiege | CombatPhase::Block => {
                            if !enemy.attack_is_prevented(i) {
                                remaining_total += atk.damage;
                                union_elems[elem_idx] = true;
                                if active_elem.is_none() {
                                    active_damage = atk.damage;
                                    active_elem = Some(atk.element);
                                }
                            }
                        }
                        CombatPhase::AssignDamage => {
                            if enemy.attack_awaits_assignment(i) {
                                let rem = atk.remaining_damage();
                                if rem > 0 {
                                    remaining_total += rem;
                                    union_elems[elem_idx] = true;
                                    if active_elem.is_none() {
                                        active_damage = rem;
                                        active_elem = Some(atk.element);
                                    }
                                }
                            }
                        }
                        CombatPhase::Attack => {
                            union_elems[elem_idx] = true;
                        }
                    }
                } else {
                    union_elems[elem_idx] = true;
                }
            }
        }
        s[5] = scale(remaining_total as f32, 20.0);
        s[6] = scale(active_damage as f32, 10.0);
        if let Some(elem) = active_elem {
            write_element_one_hot(&mut s[7..11], elem);
        }
        for (i, &present) in union_elems.iter().enumerate() {
            s[11 + i] = f32::from(present);
        }

        // Effective resistances [15..18]
        s[15] = f32::from(enemy_has_resistance(
            &state.active_modifiers,
            enemy,
            ResistanceElement::Physical,
            Some(&player.id),
        ));
        s[16] = f32::from(enemy_has_resistance(
            &state.active_modifiers,
            enemy,
            ResistanceElement::Fire,
            Some(&player.id),
        ));
        s[17] = f32::from(enemy_has_resistance(
            &state.active_modifiers,
            enemy,
            ResistanceElement::Ice,
            Some(&player.id),
        ));

        // 19-bit EnemyAbilityType flags [18..37]
        if let Some(d) = def {
            for (i, ability) in ALL_ENEMY_ABILITY_TYPES.into_iter().enumerate() {
                let has_ab = if enemy.is_volkare() {
                    d.abilities.contains(&ability)
                } else {
                    effective_enemy_has_ability(
                        d,
                        enemy.instance_id.as_str(),
                        Some(&player.id),
                        ability,
                        &state.active_modifiers,
                    )
                };
                s[18 + i] = f32::from(has_ab);
            }
        }

        // Status flags [37..47]
        s[37] = f32::from(
            combat
                .declared_attack_targets
                .as_ref()
                .is_some_and(|t| t.contains(&enemy.instance_id)),
        );
        s[38] = f32::from(enemy.is_blocked);
        s[39] = f32::from(enemy.is_defeated);
        s[40] = f32::from(player_faces_enemy(combat, player.id.as_str(), enemy));
        s[41] = f32::from(can_attack);
        s[42] = f32::from(enemy.is_volkare());
        s[43] = f32::from(enemy.is_faction_leader());
        s[44] = match enemy.origin {
            mk_types::state::CombatEnemyOrigin::FactionLeader { level, .. } => {
                scale(level as f32, 12.0)
            }
            _ => 0.0,
        };
        s[45] = f32::from(enemy.is_summoned());
        s[46] = f32::from(enemy.is_required_for_conquest);

        // Combat progress via mk_engine::combat_resolution [47..55]
        if !enemy.is_defeated {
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
                s[47] = scale(eff_dmg, 20.0);
                s[48] = f32::from(res.success);
                s[49] = prog;
            }
        }
        if let Some(d) = def {
            if can_attack && matches!(combat.phase, CombatPhase::RangedSiege | CombatPhase::Block) {
                if let Some(idx) = (0..num_attacks).find(|&i| !enemy.attack_is_prevented(i)) {
                    let atk = effective_enemy_attack(
                        combat,
                        enemy,
                        d,
                        idx,
                        &state.active_modifiers,
                        &player.id,
                    );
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
                    let can_b = eff_block_elems.total() > 0
                        && (atk.damage > 0 || atk.reduced_to_zero)
                        && block_res.success;
                    let prog_b = if block_res.required > 0 {
                        (eff_b / req_b).min(1.0)
                    } else if atk.reduced_to_zero {
                        1.0
                    } else {
                        0.0
                    };
                    s[50] = scale(eff_b, 20.0);
                    s[51] = f32::from(can_b);
                    s[52] = scale(req_b, 20.0);
                    s[53] = prog_b;
                }
            }
        }
        s[54] = f32::from(
            !enemy.is_defeated
                && !enemy.is_volkare()
                && !combat.exhausted_leader_ids.contains(&enemy.instance_id),
        );

        let token_idx = entities.len();
        index_map.combat_enemy_by_raw_idx.push(Some(token_idx));
        index_map
            .combat_enemy_by_instance_id
            .push((enemy.instance_id.as_str(), token_idx));
        entities.push(EntityTokenV2 {
            entity_type: EntityType::CombatEnemy,
            vocab_ids: [ENEMY_VOCAB.encode(enemy.enemy_id.as_str()), 0, 0],
            scalars: s,
        });
    }
}

// =============================================================================
// Pool 11: OtherPlayer (cyclic order, public fields ONLY)
// =============================================================================

fn emit_other_player_entities<'a>(
    state: &'a GameState,
    player_idx: usize,
    entities: &mut Vec<EntityTokenV2>,
    index_map: &mut BorrowedEntityIndexMap<'a>,
) {
    let n = state.players.len();
    if n <= 1 {
        return;
    }
    let self_player = &state.players[player_idx];
    let interactive_id = interactive_player_id(state);
    let active_id = active_player_id(state);

    for offset in 1..n {
        let other = &state.players[(player_idx + offset) % n];
        let mut s = [0.0f32; ENTITY_SCALAR_DIM_V2];

        s[0] = scale(offset as f32, 4.0);
        s[1] = f32::from(self_player.team.is_some() && other.team == self_player.team);
        s[2] = f32::from(other.team.is_some());

        if let (Some(self_pos), Some(other_pos)) = (self_player.position, other.position) {
            s[3] = 1.0;
            s[4] = scale((other_pos.q - self_pos.q) as f32, 15.0);
            s[5] = scale((other_pos.r - self_pos.r) as f32, 15.0);
            s[6] = scale(self_pos.distance(other_pos) as f32, 20.0);
        }

        // Public economy & stats (matching to_client_player(..., is_self=false))
        s[7] = scale(other.fame as f32, 100.0);
        s[8] = scale(other.level as f32, 10.0);
        s[9] = scale(other.reputation as f32, 10.0);
        s[10] = scale(other.armor as f32, 10.0);
        s[11] = scale(other.hand_limit as f32, 10.0);
        s[12] = scale(other.command_tokens as f32, 10.0);
        s[13] = scale(other.relic_pieces as f32, 5.0);

        // Counts ONLY — NEVER read hand/deck/discard/drafted_aa_cards contents
        s[14] = scale(other.hand.len() as f32, 20.0);
        s[15] = scale(other.deck.len() as f32, 30.0);
        s[16] = scale(other.discard.len() as f32, 30.0);
        s[17] = scale(other.play_area.len() as f32, 10.0);
        s[18] = scale(other.drafted_aa_cards.len() as f32, 10.0);

        let ready_units = other
            .units
            .iter()
            .filter(|u| u.state == UnitState::Ready)
            .count();
        let wounded_units = other.units.iter().filter(|u| u.wounded).count();
        s[19] = scale(other.units.len() as f32, 6.0);
        s[20] = scale(ready_units as f32, 6.0);
        s[21] = scale(wounded_units as f32, 6.0);
        s[22] = scale(other.skills.len() as f32, 10.0);

        s[23] = scale(other.crystals.red as f32, 3.0);
        s[24] = scale(other.crystals.blue as f32, 3.0);
        s[25] = scale(other.crystals.green as f32, 3.0);
        s[26] = scale(other.crystals.white as f32, 3.0);

        let mut mana_counts = [0u32; 6];
        for tok in &other.pure_mana {
            mana_counts[mana_color_index(tok.color)] += 1;
        }
        for (i, &c) in mana_counts.iter().enumerate() {
            s[27 + i] = scale(c as f32, 5.0);
        }

        s[33] = scale(other.kept_enemy_tokens.len() as f32, 5.0);
        s[34] = scale(other.faction_tokens.len() as f32, 5.0);
        s[35] = scale(other.move_points as f32, 15.0);
        s[36] = scale(other.influence_points as f32, 15.0);
        s[37] = scale(other.healing_points as f32, 10.0);
        s[38] = scale(
            unspent_attack(&other.combat_accumulator).normal as f32,
            20.0,
        );
        s[39] = scale(other.combat_accumulator.block as f32, 20.0);

        let tactic_order = other
            .selected_tactic
            .as_ref()
            .and_then(|t| tactic_turn_order(t.as_str()))
            .unwrap_or(0);
        s[40] = scale(tactic_order as f32, 6.0);
        s[41] = f32::from(other.flags.contains(PlayerFlags::TACTIC_FLIPPED));
        s[42] = f32::from(other.tactic_state.stored_mana_die.is_some());
        s[43] = f32::from(other.tactic_state.mana_steal_used_this_turn);

        for (i, flag) in [
            PlayerFlags::HAS_MOVED_THIS_TURN,
            PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN,
            PlayerFlags::HAS_COMBATTED_THIS_TURN,
            PlayerFlags::USED_MANA_FROM_SOURCE,
            PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN,
            PlayerFlags::IS_RESTING,
            PlayerFlags::KNOCKED_OUT,
            PlayerFlags::IS_INTERACTING,
            PlayerFlags::REPUTATION_BONUS_APPLIED_THIS_TURN,
            PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED,
            PlayerFlags::ELIMINATED,
        ]
        .into_iter()
        .enumerate()
        {
            s[44 + i] = f32::from(other.flags.contains(flag));
        }

        // Only boolean presence for pending — NEVER inspect private pending contents
        s[55] = f32::from(other.pending.active.is_some());
        s[56] = f32::from(interactive_id == Some(&other.id));
        s[57] = f32::from(active_id == Some(&other.id));

        let tactic_vocab_id = other
            .selected_tactic
            .as_ref()
            .map_or(0, |t| CARD_VOCAB.encode(t.as_str()));

        let token_idx = entities.len();
        index_map
            .other_player_by_id
            .push((other.id.as_str(), token_idx));
        entities.push(EntityTokenV2 {
            entity_type: EntityType::OtherPlayer,
            vocab_ids: [encode_hero(other.hero), tactic_vocab_id, 0],
            scalars: s,
        });
    }
}

// =============================================================================
// Small index helpers
// =============================================================================

#[inline]
const fn basic_color_index(color: BasicManaColor) -> usize {
    match color {
        BasicManaColor::Red => 0,
        BasicManaColor::Blue => 1,
        BasicManaColor::Green => 2,
        BasicManaColor::White => 3,
    }
}

#[inline]
const fn mana_color_index(color: ManaColor) -> usize {
    match color {
        ManaColor::Red => 0,
        ManaColor::Blue => 1,
        ManaColor::Green => 2,
        ManaColor::White => 3,
        ManaColor::Gold => 4,
        ManaColor::Black => 5,
    }
}

#[inline]
const fn enemy_color_index(color: EnemyColor) -> usize {
    match color {
        EnemyColor::Green => 0,
        EnemyColor::Gray => 1,
        EnemyColor::Brown => 2,
        EnemyColor::Violet => 3,
        EnemyColor::Red => 4,
        EnemyColor::White => 5,
    }
}

#[inline]
const fn element_index(elem: Element) -> usize {
    match elem {
        Element::Physical => 0,
        Element::Fire => 1,
        Element::Ice => 2,
        Element::ColdFire => 3,
    }
}
