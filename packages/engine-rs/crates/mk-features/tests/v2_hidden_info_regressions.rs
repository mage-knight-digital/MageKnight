//! Regression tests for v2 state encoder edge-case leaks & city-level indexing.

use std::collections::BTreeMap;

use mk_data::enemies::{
    ENEMY_CENTAUR_OUTRIDERS, ENEMY_DIGGERS, ENEMY_ELVEN_PROTECTORS, ENEMY_FIRE_MAGES,
    ENEMY_PROWLERS,
};
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::scenarios::{
    get_scenario, SCENARIO_FIRST_RECONNAISSANCE_2P, SCENARIO_FULL_COOPERATION_4P,
};
use mk_engine::combat::{execute_enter_combat_entries, CombatEnemyEntry, EnterCombatOptions};
use mk_engine::setup::{create_multiplayer_game, create_solo_game, place_initial_tiles};
use mk_features::v2::{encode_state_v2, StateFeaturesV2};
use mk_types::enums::{
    BasicManaColor, CombatPhase, EnemyColor, Hero, RampagingEnemyType, RoundPhase, Terrain, TileId,
};
use mk_types::hex::HexCoord;
use mk_types::ids::{CombatInstanceId, EnemyId, EnemyTokenId};
use mk_types::state::{HexEnemy, HexState, VolkareCampState};

fn assert_bit_exact_eq(a: &StateFeaturesV2, b: &StateFeaturesV2, ctx: &str) {
    assert_eq!(a.ids, b.ids, "{ctx}: state ids mismatch");
    assert_eq!(a.pool_offsets, b.pool_offsets, "{ctx}: pool_offsets mismatch");
    assert_eq!(a.scalars.len(), b.scalars.len(), "{ctx}: scalars len mismatch");
    for (i, (x, y)) in a.scalars.iter().zip(b.scalars.iter()).enumerate() {
        assert_eq!(
            x.to_bits(),
            y.to_bits(),
            "{ctx}: global scalar[{i}] mismatch: {x} vs {y}"
        );
    }
    assert_eq!(a.entities.len(), b.entities.len(), "{ctx}: entity count mismatch");
    for (i, (ea, eb)) in a.entities.iter().zip(b.entities.iter()).enumerate() {
        assert_eq!(ea.entity_type, eb.entity_type, "{ctx}: entity[{i}] type mismatch");
        assert_eq!(ea.vocab_ids, eb.vocab_ids, "{ctx}: entity[{i}] vocab_ids mismatch");
        for (si, (x, y)) in ea.scalars.iter().zip(eb.scalars.iter()).enumerate() {
            assert_eq!(
                x.to_bits(),
                y.to_bits(),
                "{ctx}: entity[{i}] ({:?}) scalar[{si}] mismatch: {x} vs {y}",
                ea.entity_type
            );
        }
    }
}

#[test]
fn unrevealed_hex_enemy_token_id_does_not_leak_via_adjacent_occupied_hex_move_step() {
    let mut state = create_multiplayer_game(
        101,
        &[Hero::Arythea, Hero::Tovak],
        get_scenario(SCENARIO_FIRST_RECONNAISSANCE_2P).unwrap(),
        SCENARIO_FIRST_RECONNAISSANCE_2P,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.scenario_config.ambush_non_setup_rampaging = true;
    state.players[0].position = Some(HexCoord::new(0, 0));
    state.players[1].position = Some(HexCoord::new(1, -1));

    let ramp_coord = HexCoord::new(2, -1);
    let mut hex = HexState {
        coord: ramp_coord,
        terrain: Terrain::Plains,
        tile_id: TileId::Countryside1,
        site: None,
        rampaging_enemies: Default::default(),
        enemies: Default::default(),
        ruins_token: None,
        shield_tokens: Vec::new(),
    };
    hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
    hex.enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
        color: EnemyColor::Green,
        is_revealed: false,
    });
    state.map.hexes.insert(ramp_coord.key(), hex);

    let (before, _) = encode_state_v2(&state, 0);

    state.map.hexes.get_mut(&ramp_coord.key()).unwrap().enemies[0].token_id =
        EnemyTokenId::from(format_enemy_token_id(ENEMY_CENTAUR_OUTRIDERS, 1));
    let (after, _) = encode_state_v2(&state, 0);

    assert_bit_exact_eq(
        &before,
        &after,
        "unrevealed hex enemy token_id must not leak through evaluate_move_step",
    );
}

#[test]
fn hidden_summoner_in_combat_does_not_leak_defend_bonus() {
    let mut state = create_solo_game(202, Hero::Arythea);
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].combat_accumulator.attack.normal = 3;
    state.players[0]
        .combat_accumulator
        .attack
        .normal_elements
        .physical = 3;

    let diggers_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1));
    execute_enter_combat_entries(
        &mut state,
        0,
        &[CombatEnemyEntry::encounter_only(diggers_tok, false)],
        false,
        None,
        EnterCombatOptions::default(),
    )
    .unwrap();

    let mut hidden = state.combat.as_ref().unwrap().enemies[0].clone();
    hidden.instance_id = CombatInstanceId::from("hidden_sum_1");
    hidden.enemy_id = EnemyId::from(ENEMY_FIRE_MAGES);
    hidden.is_summoner_hidden = true;
    state.combat.as_deref_mut().unwrap().enemies.push(hidden);
    state.combat.as_deref_mut().unwrap().phase = CombatPhase::Attack;

    let (before, _) = encode_state_v2(&state, 0);

    state.combat.as_deref_mut().unwrap().enemies[1].enemy_id =
        EnemyId::from(ENEMY_ELVEN_PROTECTORS);
    let (after, _) = encode_state_v2(&state, 0);

    assert_bit_exact_eq(
        &before,
        &after,
        "hidden summoner enemy_id must not leak Defend into evaluate_attack_result",
    );
}

#[test]
fn next_city_level_accounts_for_volkare_camp_city_replacement() {
    let mut state = create_multiplayer_game(
        505,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas],
        get_scenario(SCENARIO_FULL_COOPERATION_4P).unwrap(),
        SCENARIO_FULL_COOPERATION_4P,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.scenario_config.city_levels = vec![5, 8];
    state.volkare_camp = Some(VolkareCampState {
        coord: HexCoord::new(2, -2),
        level: 5,
        is_conquered: false,
        pursued_hexes: BTreeMap::new(),
    });

    let (obs, _) = encode_state_v2(&state, 0);
    let expected = 8.0f32 / 15.0;
    let actual = obs.scalars[21];
    assert!(
        (actual - expected).abs() < 1e-6,
        "next_city_level should index revealed_cities (8/15 = {expected}), got {actual}"
    );
}

#[test]
fn hidden_city_defender_summoner_preserves_city_bonus_on_visible_summoned_enemy() {
    let mut state = create_solo_game(303, Hero::Arythea);
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;

    let summoner_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_FIRE_MAGES, 1));
    let summoned_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1));
    execute_enter_combat_entries(
        &mut state,
        0,
        &[
            CombatEnemyEntry::encounter_only(summoner_tok, true),
            CombatEnemyEntry::encounter_only(summoned_tok, false),
        ],
        false,
        None,
        EnterCombatOptions::default(),
    )
    .unwrap();

    let summoner_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    {
        let combat = state.combat.as_deref_mut().unwrap();
        combat.city_color = Some(BasicManaColor::White);
        combat.phase = CombatPhase::Attack;
        combat.enemies[0].is_summoner_hidden = true;
        combat.enemies[0].is_required_for_conquest = true;
        combat.enemies[1].is_required_for_conquest = false;
        combat.enemies[1].summoned_by_instance_id = Some(summoner_id);
    }

    let (before, map_before) = encode_state_v2(&state, 0);
    assert_eq!(map_before.combat_enemy_by_raw_idx[0], None);
    let summoned_vis_idx = map_before.combat_enemy_by_raw_idx[1].expect("summoned enemy visible");
    // Prowlers base armor is 3; White city bonus adds +1 => effective_armor = 4 (4/20 = 0.2)
    let eff_armor = before.entities[summoned_vis_idx].scalars[1];
    assert!(
        (eff_armor - 4.0 / 20.0).abs() < 1e-6,
        "visible summoned enemy must inherit White city +1 armor from hidden city-defender summoner (expected 0.2, got {eff_armor})"
    );

    // Mutating the hidden summoner's enemy_id (to Defend-bearing Elven Protectors) must stay bit-exact
    state.combat.as_deref_mut().unwrap().enemies[0].enemy_id =
        EnemyId::from(ENEMY_ELVEN_PROTECTORS);
    let (after, _) = encode_state_v2(&state, 0);
    assert_bit_exact_eq(
        &before,
        &after,
        "hidden city-defender summoner enemy_id must not leak while preserving city bonus link",
    );
}
