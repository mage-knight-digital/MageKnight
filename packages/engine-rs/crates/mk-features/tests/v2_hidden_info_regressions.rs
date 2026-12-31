//! Regression tests for v2 state encoder edge-case leaks & city-level indexing.

use std::collections::BTreeMap;

use mk_data::cards::{CARD_MARCH, CARD_RAGE, CARD_SWIFTNESS, CARD_WOUND};
use mk_data::enemies::{
    ENEMY_CENTAUR_OUTRIDERS, ENEMY_DIGGERS, ENEMY_ELVEN_PROTECTORS, ENEMY_FIRE_MAGES,
    ENEMY_PROWLERS,
};
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::scenarios::{
    get_scenario, SCENARIO_FIRST_RECONNAISSANCE, SCENARIO_FIRST_RECONNAISSANCE_2P,
    SCENARIO_FULL_COOPERATION_4P, SCENARIO_SOLO_CONQUEST,
};
use mk_engine::action_pipeline::apply_legal_action;
use mk_engine::combat::{execute_enter_combat_entries, CombatEnemyEntry, EnterCombatOptions};
use mk_engine::determinize::determinize_state;
use mk_engine::legal_actions::{enumerate_legal_actions, interactive_player_id};
use mk_engine::setup::{
    create_multiplayer_game, create_solo_game, create_solo_game_with_scenario, place_initial_tiles,
};
use mk_engine::undo::UndoStack;
use mk_features::v2::{encode_state_v2, encode_step_v2, EncodedStepV2, StateFeaturesV2};
use mk_types::enums::{
    BasicManaColor, CombatPhase, EnemyColor, Hero, ManaColor, RampagingEnemyType, RoundPhase,
    Terrain, TileId,
};
use mk_types::hex::HexCoord;
use mk_types::ids::{CardId, CombatInstanceId, EnemyId, EnemyTokenId};
use mk_types::rng::RngState;
use mk_types::state::{
    HexEnemy, HexState, InteractiveCombatRevealStatus, InteractiveCombatState, VolkareCampState,
};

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

fn assert_step_bit_exact_eq(a: &EncodedStepV2, b: &EncodedStepV2, ctx: &str) {
    assert_bit_exact_eq(&a.state, &b.state, ctx);
    assert_eq!(a.actions.action_ids, b.actions.action_ids, "{ctx}: action_ids mismatch");
    assert_eq!(
        a.actions.action_target_offsets, b.actions.action_target_offsets,
        "{ctx}: action_target_offsets mismatch"
    );
    assert_eq!(
        a.actions.action_target_ids, b.actions.action_target_ids,
        "{ctx}: action_target_ids mismatch"
    );
    assert_eq!(
        a.actions.target_entity_idx, b.actions.target_entity_idx,
        "{ctx}: target_entity_idx mismatch"
    );
    assert_eq!(
        a.actions.secondary_entity_idx, b.actions.secondary_entity_idx,
        "{ctx}: secondary_entity_idx mismatch"
    );
    assert_eq!(
        a.actions.target_entity_offsets, b.actions.target_entity_offsets,
        "{ctx}: target_entity_offsets mismatch"
    );
    assert_eq!(
        a.actions.target_entity_indices, b.actions.target_entity_indices,
        "{ctx}: target_entity_indices mismatch"
    );
    assert_eq!(
        a.actions.action_scalars.len(),
        b.actions.action_scalars.len(),
        "{ctx}: action_scalars len mismatch"
    );
    for (ai, (sa, sb)) in a
        .actions
        .action_scalars
        .iter()
        .zip(&b.actions.action_scalars)
        .enumerate()
    {
        for (si, (x, y)) in sa.iter().zip(sb.iter()).enumerate() {
            assert_eq!(
                x.to_bits(),
                y.to_bits(),
                "{ctx}: action[{ai}] scalar[{si}] mismatch: {x} vs {y}"
            );
        }
    }
}

#[test]
fn determinize_state_preserves_bit_exact_v2_state_and_step_encodings_solo_and_multiplayer() {
    // 1. Solo live playouts (First Reconnaissance & Solo Conquest).
    for &(scenario_id, seed) in &[
        (SCENARIO_FIRST_RECONNAISSANCE, 17u32),
        (SCENARIO_SOLO_CONQUEST, 29u32),
    ] {
        let mut state = create_solo_game_with_scenario(
            seed,
            Hero::Arythea,
            get_scenario(scenario_id).unwrap(),
            scenario_id,
        );
        place_initial_tiles(&mut state);
        let mut playout_rng = RngState::new(seed * 131);
        let mut undo = UndoStack::new();

        for step in 0..40 {
            if state.game_ended {
                break;
            }
            let legal = enumerate_legal_actions(&state, 0);
            let (orig_state_feat, _) = encode_state_v2(&state, 0);
            let orig_step_feat = encode_step_v2(&state, 0, &legal.actions);

            let mut det_rng = RngState::new(seed * 977 + step as u32 + 1);
            let det = determinize_state(&state, 0, &mut det_rng);
            let det_legal = enumerate_legal_actions(&det, 0);
            assert_eq!(det_legal.actions, legal.actions);

            let (det_state_feat, _) = encode_state_v2(&det, 0);
            let det_step_feat = encode_step_v2(&det, 0, &det_legal.actions);
            let ctx = format!("solo {scenario_id} seed={seed} step={step}");
            assert_bit_exact_eq(&orig_state_feat, &det_state_feat, &ctx);
            assert_step_bit_exact_eq(&orig_step_feat, &det_step_feat, &ctx);

            if legal.actions.is_empty() {
                break;
            }
            let chosen =
                legal.actions[playout_rng.random_index(legal.actions.len()).unwrap()].clone();
            apply_legal_action(&mut state, &mut undo, 0, &chosen, legal.epoch).unwrap();
        }
    }

    // 2. Multiplayer live playouts (2p & 4p) across every observer index.
    let mp_specs: [(&str, &[Hero], u32); 2] = [
        (SCENARIO_FIRST_RECONNAISSANCE_2P, &[Hero::Arythea, Hero::Tovak], 41),
        (
            SCENARIO_FULL_COOPERATION_4P,
            &[Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas],
            53,
        ),
    ];
    for &(scenario_id, heroes, seed) in &mp_specs {
        let mut state = create_multiplayer_game(
            seed,
            heroes,
            get_scenario(scenario_id).unwrap(),
            scenario_id,
        );
        place_initial_tiles(&mut state);
        let mut playout_rng = RngState::new(seed * 251);
        let mut undo = UndoStack::new();

        for step in 0..30 {
            if state.game_ended {
                break;
            }
            for obs_idx in 0..state.players.len() {
                let legal = enumerate_legal_actions(&state, obs_idx);
                let (orig_state_feat, _) = encode_state_v2(&state, obs_idx);
                let orig_step_feat = encode_step_v2(&state, obs_idx, &legal.actions);

                let mut det_rng = RngState::new(seed * 613 + step as u32 * 17 + obs_idx as u32 + 1);
                let det = determinize_state(&state, obs_idx, &mut det_rng);
                let det_legal = enumerate_legal_actions(&det, obs_idx);
                assert_eq!(det_legal.actions, legal.actions);

                let (det_state_feat, _) = encode_state_v2(&det, obs_idx);
                let det_step_feat = encode_step_v2(&det, obs_idx, &det_legal.actions);
                let ctx = format!("mp {scenario_id} seed={seed} step={step} obs={obs_idx}");
                assert_bit_exact_eq(&orig_state_feat, &det_state_feat, &ctx);
                assert_step_bit_exact_eq(&orig_step_feat, &det_step_feat, &ctx);
            }

            let Some(actor_id) = interactive_player_id(&state).cloned() else {
                break;
            };
            let Some(actor_idx) = state.players.iter().position(|p| p.id == actor_id) else {
                break;
            };
            let actor_legal = enumerate_legal_actions(&state, actor_idx);
            if actor_legal.actions.is_empty() {
                break;
            }
            let chosen = actor_legal.actions
                [playout_rng.random_index(actor_legal.actions.len()).unwrap()]
            .clone();
            apply_legal_action(&mut state, &mut undo, actor_idx, &chosen, actor_legal.epoch)
                .unwrap();
        }
    }

    // 3. Interactive Combat partial reveal (`RuledOutWhite` & `RuledOutRed`): non-overseer v2 encoding stays bit-exact.
    let mut ic_state = create_multiplayer_game(
        79,
        &[Hero::Arythea, Hero::Tovak],
        get_scenario(SCENARIO_FIRST_RECONNAISSANCE_2P).unwrap(),
        SCENARIO_FIRST_RECONNAISSANCE_2P,
    );
    place_initial_tiles(&mut ic_state);
    ic_state.round_phase = RoundPhase::PlayerTurns;
    let prowlers_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1));
    execute_enter_combat_entries(
        &mut ic_state,
        0,
        &[CombatEnemyEntry::encounter_only(prowlers_tok, false)],
        false,
        None,
        EnterCombatOptions::default(),
    )
    .unwrap();
    let enemy_inst = ic_state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    let p1_id = ic_state.players[1].id.clone();
    for (phase, reveal_status, color) in [
        (
            CombatPhase::RangedSiege,
            InteractiveCombatRevealStatus::RuledOutWhite,
            ManaColor::Red,
        ),
        (
            CombatPhase::Block,
            InteractiveCombatRevealStatus::RuledOutRed,
            ManaColor::Blue,
        ),
    ] {
        ic_state.combat.as_deref_mut().unwrap().phase = phase;
        ic_state.combat.as_deref_mut().unwrap().interactive_combat = Some(InteractiveCombatState {
            overseer_id: p1_id.clone(),
            target_enemy_instance_id: enemy_inst.clone(),
            selected_color: Some(color),
            reveal_status,
            bonus_fame_settled: false,
        });
        let legal = enumerate_legal_actions(&ic_state, 0);
        let orig_step = encode_step_v2(&ic_state, 0, &legal.actions);
        for seed in 1..=15u32 {
            let mut rng = RngState::new(seed * 431);
            let det = determinize_state(&ic_state, 0, &mut rng);
            let det_step = encode_step_v2(&det, 0, &legal.actions);
            assert_step_bit_exact_eq(&orig_step, &det_step, "interactive combat partial reveal");
        }
    }

    // 4. Night-round Sparing Power stash: swapping cards (including Wounds) between
    //    observer.deck and observer.tactic_state.sparing_power_stored must stay bit-exact.
    let mut sp_state = create_solo_game(91, Hero::Arythea);
    place_initial_tiles(&mut sp_state);
    sp_state.round_phase = RoundPhase::PlayerTurns;
    sp_state.players[0].deck = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_RAGE),
        CardId::from(CARD_WOUND),
    ];
    sp_state.players[0].tactic_state.sparing_power_stored =
        vec![CardId::from(CARD_SWIFTNESS), CardId::from(CARD_WOUND)];
    let sp_legal = enumerate_legal_actions(&sp_state, 0);
    let orig_sp_step = encode_step_v2(&sp_state, 0, &sp_legal.actions);
    let mut orig_stash_multiset = sp_state.players[0].tactic_state.sparing_power_stored.clone();
    orig_stash_multiset.sort();
    let orig_stash_wounds = orig_stash_multiset
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();
    let mut crossed_boundary_seen = false;
    let mut wound_count_changed_seen = false;
    for seed in 1..=25u32 {
        let mut rng = RngState::new(seed * 547);
        let det = determinize_state(&sp_state, 0, &mut rng);
        let mut det_stash_multiset = det.players[0].tactic_state.sparing_power_stored.clone();
        det_stash_multiset.sort();
        if det_stash_multiset != orig_stash_multiset {
            crossed_boundary_seen = true;
        }
        let det_stash_wounds = det_stash_multiset
            .iter()
            .filter(|c| c.as_str() == CARD_WOUND)
            .count();
        if det_stash_wounds != orig_stash_wounds {
            wound_count_changed_seen = true;
        }
        let det_sp_step = encode_step_v2(&det, 0, &sp_legal.actions);
        assert_step_bit_exact_eq(&orig_sp_step, &det_sp_step, "sparing power stash invariance");
    }
    assert!(
        crossed_boundary_seen,
        "Sparing Power stash multiset should exchange cards with deck across seeds"
    );
    assert!(
        wound_count_changed_seen,
        "Sparing Power stash Wound count should vary across seeds to exercise wound_ratio invariance"
    );
}

#[test]
fn wound_ratio_covers_all_seven_owned_card_zones_in_v2_and_v1() {
    use mk_data::cards::{CARD_BANNER_OF_COURAGE, CARD_MYSTERIOUS_BOX};
    use mk_features::state_encoder::encode_state;
    use mk_types::ids::UnitInstanceId;
    use mk_types::state::BannerAttachment;

    const V2_WOUNDS_IN_HAND_IDX: usize = 85;
    const V2_WOUND_RATIO_IDX: usize = 86;
    const FIXTURE_UNIT_BANNER: &str = "unit_0";
    const FIXTURE_UNIT_BOX: &str = "unit_box";

    let mut state = create_solo_game(42, Hero::Arythea);
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;

    // Controlled 4-card deck with 1 wound (ratio = 0.25) so every missing zone shifts wound_ratio.
    state.players[0].hand = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_RAGE),
        CardId::from(CARD_WOUND),
    ];
    state.players[0].deck = vec![CardId::from(CARD_SWIFTNESS)];
    state.players[0].discard.clear();
    state.players[0].play_area.clear();
    state.players[0].attached_banners.clear();
    state.players[0].tactic_state.sparing_power_stored.clear();
    state.players[0].time_bending_set_aside_cards.clear();

    let (base_v2, _) = encode_state_v2(&state, 0);
    let base_v1 = encode_state(&state, 0);
    let v1_wound_ratio_idx = base_v1.scalars.len() - 9;
    let base_ratio_v2 = base_v2.scalars[V2_WOUND_RATIO_IDX];
    let base_ratio_v1 = base_v1.scalars[v1_wound_ratio_idx];
    assert_eq!(base_ratio_v2.to_bits(), (0.25f32).to_bits());
    assert_eq!(base_ratio_v1.to_bits(), (0.25f32).to_bits());
    let base_wounds_in_hand = base_v2.scalars[V2_WOUNDS_IN_HAND_IDX];

    // 1. Move non-wound card from hand to play_area -> wound_ratio stays bit-identical.
    let mut s_non_wound = state.clone();
    let moved_non_wound = s_non_wound.players[0].hand.remove(0);
    s_non_wound.players[0].play_area.push(moved_non_wound);
    let (v2_nw, _) = encode_state_v2(&s_non_wound, 0);
    let v1_nw = encode_state(&s_non_wound, 0);
    assert_eq!(
        v2_nw.scalars[V2_WOUND_RATIO_IDX].to_bits(),
        base_ratio_v2.to_bits(),
        "v2 wound_ratio must not change when a non-wound card moves to play_area"
    );
    assert_eq!(
        v1_nw.scalars[v1_wound_ratio_idx].to_bits(),
        base_ratio_v1.to_bits(),
        "v1 wound_ratio must not change when a non-wound card moves to play_area"
    );

    // 2. Move CARD_WOUND from hand to play_area (e.g. Power of Pain sideways play):
    //    wound_ratio stays bit-identical while wounds_in_hand decrements by 1 (scaled by 1/10).
    let mut s_wound = state.clone();
    let moved_wound = s_wound.players[0].hand.remove(2);
    assert_eq!(moved_wound.as_str(), CARD_WOUND);
    s_wound.players[0].play_area.push(moved_wound);
    let (v2_w, _) = encode_state_v2(&s_wound, 0);
    let v1_w = encode_state(&s_wound, 0);
    assert_eq!(
        v2_w.scalars[V2_WOUND_RATIO_IDX].to_bits(),
        base_ratio_v2.to_bits(),
        "v2 wound_ratio must not change when a Wound moves to play_area"
    );
    assert_eq!(
        v1_w.scalars[v1_wound_ratio_idx].to_bits(),
        base_ratio_v1.to_bits(),
        "v1 wound_ratio must not change when a Wound moves to play_area"
    );
    assert!(
        (v2_w.scalars[V2_WOUNDS_IN_HAND_IDX] - (base_wounds_in_hand - 0.1)).abs() < 1e-6,
        "wounds_in_hand must decrement by 1 (scaled by 1/10)"
    );

    // 3. Move non-wound to attached_banners, add temporary CARD_MYSTERIOUS_BOX banner attachment
    //    alongside physical CARD_MYSTERIOUS_BOX in play_area, and move cards to time_bending and
    //    sparing_power_stored. Total owned stays 4 (plus 1 physical Mysterious Box = 5) with 1 wound.
    let mut s_all_zones = state.clone();
    s_all_zones.players[0].play_area.push(CardId::from(CARD_MYSTERIOUS_BOX));
    s_all_zones.players[0].attached_banners.push(BannerAttachment {
        unit_instance_id: UnitInstanceId::from(FIXTURE_UNIT_BOX),
        banner_id: CardId::from(CARD_MYSTERIOUS_BOX),
        is_used_this_round: false,
    });
    let expected_with_box = 1.0f32 / 5.0f32;
    let (v2_box, _) = encode_state_v2(&s_all_zones, 0);
    let v1_box = encode_state(&s_all_zones, 0);
    assert_eq!(
        v2_box.scalars[V2_WOUND_RATIO_IDX].to_bits(),
        expected_with_box.to_bits(),
        "v2 must not double-count temporary Mysterious Box attachment"
    );
    assert_eq!(
        v1_box.scalars[v1_wound_ratio_idx].to_bits(),
        expected_with_box.to_bits(),
        "v1 must not double-count temporary Mysterious Box attachment"
    );

    // Move remaining cards from hand across attached_banners, time_bending_set_aside_cards,
    // and sparing_power_stored.
    let mut s_spread = s_all_zones.clone();
    let c0 = s_spread.players[0].hand.remove(0);
    s_spread.players[0].attached_banners.push(BannerAttachment {
        unit_instance_id: UnitInstanceId::from(FIXTURE_UNIT_BANNER),
        banner_id: CardId::from(CARD_BANNER_OF_COURAGE),
        is_used_this_round: false,
    });
    let _ = c0; // replaced by real banner artifact in attached_banners
    let c1 = s_spread.players[0].hand.remove(0);
    s_spread.players[0].time_bending_set_aside_cards.push(c1);
    let w = s_spread.players[0].hand.remove(0);
    s_spread.players[0].tactic_state.sparing_power_stored.push(w);
    let (v2_spread, _) = encode_state_v2(&s_spread, 0);
    let v1_spread = encode_state(&s_spread, 0);
    assert_eq!(
        v2_spread.scalars[V2_WOUND_RATIO_IDX].to_bits(),
        expected_with_box.to_bits(),
        "v2 wound_ratio must be invariant across attached_banners, time_bending, and sparing_power_stored"
    );
    assert_eq!(
        v1_spread.scalars[v1_wound_ratio_idx].to_bits(),
        expected_with_box.to_bits(),
        "v1 wound_ratio must be invariant across attached_banners, time_bending, and sparing_power_stored"
    );
}
