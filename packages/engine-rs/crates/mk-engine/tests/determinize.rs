//! Integration, property, non-triviality, and edge-case tests for `determinize_state()`.

use std::collections::{BTreeMap, BTreeSet};

use mk_data::cards::{CARD_MARCH, CARD_RAGE, CARD_SWIFTNESS};
use mk_data::enemies::{
    get_enemy, ENEMY_CENTAUR_OUTRIDERS, ENEMY_DIGGERS, ENEMY_PROWLERS, ENEMY_SKELETAL_WARRIORS,
};
use mk_data::enemy_piles::{
    enemy_id_from_token, format_enemy_token_id, get_draw_pile, SUBSTITUTE_BROWN_TOKEN_ID,
};
use mk_data::faction_tokens::{
    AMULET_OF_REAWAKENING, CLOAK_OF_SHIELDING, FIRE_GEM, GHOSTLY_ELIXIR, HEALING_HERBS, ICE_SHARD,
};
use mk_data::ruins_tokens::all_ruins_token_ids;
use mk_data::scenarios::{
    get_scenario, SCENARIO_CONQUER_AND_HOLD_2P, SCENARIO_FIRST_RECONNAISSANCE,
    SCENARIO_LIFE_AND_DEATH_SOLO, SCENARIO_LOST_RELIC_COOP_4P, SCENARIO_MINE_LIBERATION_2P,
    SCENARIO_SOLO_CONQUEST, SCENARIO_VOLKARES_QUEST_1P, SCENARIO_VOLKARES_RETURN_1P,
};
use mk_data::tiles::is_city_tile;
use mk_data::units::UNIT_SCOUTS;
use mk_engine::action_pipeline::apply_legal_action;
use mk_engine::client_state::to_client_state;
use mk_engine::determinize::determinize_state;
use mk_engine::dummy_player::execute_dummy_turn;
use mk_engine::legal_actions::{enumerate_legal_actions, interactive_player_id};
use mk_engine::setup::{
    create_multiplayer_game, create_solo_game, create_solo_game_with_scenario, place_initial_tiles,
};
use mk_engine::undo::UndoStack;
use mk_types::enums::{
    BasicManaColor, EnemyColor, Faction, Hero, RoundPhase, SiteType, Terrain, TileId, UnitState,
    VolkareCampTileMode, ALL_ENEMY_COLORS,
};
use mk_types::hex::HexCoord;
use mk_types::ids::{CardId, EnemyTokenId, ModifierId, PlayerId, UnitId, UnitInstanceId};
use mk_types::legal_action::LegalAction;
use mk_types::modifier::{
    ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
};
use mk_types::rng::RngState;
use mk_types::state::{
    FactionEnemyPiles, GameState, GhostlyAttacksState, HexEnemy, HexState, PlayerUnit, RuinsToken,
    Site,
};

fn sorted_multiset<T: Ord + Clone>(items: impl IntoIterator<Item = T>) -> Vec<T> {
    let mut v: Vec<T> = items.into_iter().collect();
    v.sort();
    v
}

fn color_index(color: EnemyColor) -> u8 {
    match color {
        EnemyColor::Green => 0,
        EnemyColor::Red => 1,
        EnemyColor::Brown => 2,
        EnemyColor::Violet => 3,
        EnemyColor::Gray => 4,
        EnemyColor::White => 5,
    }
}

fn faction_draw_slice(fp: &FactionEnemyPiles, color: EnemyColor) -> &[EnemyTokenId] {
    match color {
        EnemyColor::Green => &fp.green_draw,
        EnemyColor::Brown => &fp.brown_draw,
        EnemyColor::Red => &fp.red_draw,
        EnemyColor::Gray | EnemyColor::Violet | EnemyColor::White => &[],
    }
}

fn faction_discard_slice(fp: &FactionEnemyPiles, color: EnemyColor) -> &[EnemyTokenId] {
    match color {
        EnemyColor::Green => &fp.green_discard,
        EnemyColor::Brown => &fp.brown_discard,
        EnemyColor::Red => &fp.red_discard,
        EnemyColor::Gray | EnemyColor::Violet | EnemyColor::White => &[],
    }
}

fn token_faction(tid: &EnemyTokenId) -> Option<Faction> {
    get_enemy(&enemy_id_from_token(tid)).and_then(|d| d.faction)
}

/// Collect multiset of all hidden enemy tokens + draw piles keyed by `(color, optional faction)`.
fn collect_hidden_enemy_buckets(state: &GameState) -> BTreeMap<(u8, Option<Faction>), Vec<EnemyTokenId>> {
    let sorted = state.enemy_tokens.is_faction_sorted();
    let mut buckets: BTreeMap<(u8, Option<Faction>), Vec<EnemyTokenId>> = BTreeMap::new();

    for color in ALL_ENEMY_COLORS {
        buckets
            .entry((color_index(color), None))
            .or_default()
            .extend(get_draw_pile(&state.enemy_tokens, color).iter().cloned());
    }
    if sorted {
        for (&faction, fp) in &state.enemy_tokens.faction_piles {
            for color in [EnemyColor::Green, EnemyColor::Brown, EnemyColor::Red] {
                buckets
                    .entry((color_index(color), Some(faction)))
                    .or_default()
                    .extend(faction_draw_slice(fp, color).iter().cloned());
            }
        }
    }

    let bucket_key = |color: EnemyColor, tid: &EnemyTokenId| {
        let f = sorted.then(|| token_faction(tid)).flatten();
        (color_index(color), f)
    };

    for hex in state.map.hexes.values() {
        for enemy in &hex.enemies {
            if !enemy.is_revealed && enemy.token_id.as_str() != SUBSTITUTE_BROWN_TOKEN_ID {
                buckets
                    .entry(bucket_key(enemy.color, &enemy.token_id))
                    .or_default()
                    .push(enemy.token_id.clone());
            }
        }
    }
    if let Some(army) = state.volkare.as_ref().and_then(|v| v.army.as_ref()) {
        for enemy in &army.tokens {
            if !enemy.is_revealed {
                buckets
                    .entry(bucket_key(enemy.color, &enemy.token_id))
                    .or_default()
                    .push(enemy.token_id.clone());
            }
        }
    }
    if let Some(ref ga) = state.ghostly_attacks {
        if let Some(ref tid) = ga.brown_token {
            buckets
                .entry(bucket_key(EnemyColor::Brown, tid))
                .or_default()
                .push(tid.clone());
        }
        if let Some(ref tid) = ga.red_token {
            buckets
                .entry(bucket_key(EnemyColor::Red, tid))
                .or_default()
                .push(tid.clone());
        }
    }

    for v in buckets.values_mut() {
        v.sort();
    }
    buckets
}

fn assert_faction_pile_purity(state: &GameState, ctx: &str) {
    if !state.enemy_tokens.is_faction_sorted() {
        return;
    }
    for color in ALL_ENEMY_COLORS {
        for tid in get_draw_pile(&state.enemy_tokens, color) {
            assert_eq!(
                token_faction(tid),
                None,
                "{ctx}: standard {color:?} draw pile contaminated with faction token {tid}"
            );
        }
    }
    for (&faction, fp) in &state.enemy_tokens.faction_piles {
        for color in [EnemyColor::Green, EnemyColor::Brown, EnemyColor::Red] {
            for tid in faction_draw_slice(fp, color) {
                assert_eq!(
                    token_faction(tid),
                    Some(faction),
                    "{ctx}: {faction:?} {color:?} draw pile contaminated with {tid}"
                );
            }
        }
    }
}

fn assert_component_conservation(orig: &GameState, det: &GameState, observer_idx: usize, ctx: &str) {
    // Observer zones
    let o_orig = &orig.players[observer_idx];
    let o_det = &det.players[observer_idx];
    assert_eq!(o_det.hand, o_orig.hand, "{ctx}: observer hand mutated");
    assert_eq!(o_det.discard, o_orig.discard, "{ctx}: observer discard mutated");
    assert_eq!(o_det.play_area, o_orig.play_area, "{ctx}: observer play_area mutated");
    assert_eq!(
        o_det.removed_cards, o_orig.removed_cards,
        "{ctx}: observer removed_cards mutated"
    );
    assert_eq!(
        o_det.drafted_aa_cards, o_orig.drafted_aa_cards,
        "{ctx}: observer drafted_aa_cards mutated"
    );
    assert_eq!(
        o_det.time_bending_set_aside_cards, o_orig.time_bending_set_aside_cards,
        "{ctx}: observer time_bending_set_aside_cards mutated"
    );
    assert_eq!(
        o_det.mysterious_box_state, o_orig.mysterious_box_state,
        "{ctx}: observer mysterious_box_state mutated"
    );
    assert_eq!(o_det.deck.len(), o_orig.deck.len(), "{ctx}: observer deck len changed");
    assert_eq!(
        o_det.tactic_state.sparing_power_stored.len(),
        o_orig.tactic_state.sparing_power_stored.len(),
        "{ctx}: observer sparing_power_stored len changed"
    );
    assert_eq!(
        sorted_multiset(
            o_det
                .deck
                .iter()
                .chain(&o_det.tactic_state.sparing_power_stored)
                .cloned()
        ),
        sorted_multiset(
            o_orig
                .deck
                .iter()
                .chain(&o_orig.tactic_state.sparing_power_stored)
                .cloned()
        ),
        "{ctx}: observer deck + sparing_power multiset changed"
    );
    assert_eq!(
        sorted_multiset(o_det.remaining_hero_skills.iter().cloned()),
        sorted_multiset(o_orig.remaining_hero_skills.iter().cloned()),
        "{ctx}: observer remaining_hero_skills multiset changed"
    );

    // Shared decks & faction tokens
    assert_eq!(
        sorted_multiset(det.decks.spell_deck.iter().cloned()),
        sorted_multiset(orig.decks.spell_deck.iter().cloned()),
        "{ctx}: spell_deck multiset changed"
    );
    assert_eq!(
        sorted_multiset(det.decks.unit_deck.iter().cloned()),
        sorted_multiset(orig.decks.unit_deck.iter().cloned()),
        "{ctx}: unit_deck multiset changed"
    );
    assert_eq!(
        sorted_multiset(det.decks.elite_unit_deck.iter().cloned()),
        sorted_multiset(orig.decks.elite_unit_deck.iter().cloned()),
        "{ctx}: elite_unit_deck multiset changed"
    );
    assert_eq!(
        sorted_multiset(det.decks.artifact_deck.iter().cloned()),
        sorted_multiset(orig.decks.artifact_deck.iter().cloned()),
        "{ctx}: artifact_deck multiset changed"
    );
    assert_eq!(
        sorted_multiset(det.decks.advanced_action_deck.iter().cloned()),
        sorted_multiset(orig.decks.advanced_action_deck.iter().cloned()),
        "{ctx}: advanced_action_deck multiset changed"
    );
    assert_eq!(
        sorted_multiset(det.faction_tokens.elementalist_draw.iter().cloned()),
        sorted_multiset(orig.faction_tokens.elementalist_draw.iter().cloned()),
        "{ctx}: elementalist_draw multiset changed"
    );
    assert_eq!(
        sorted_multiset(det.faction_tokens.dark_crusaders_draw.iter().cloned()),
        sorted_multiset(orig.faction_tokens.dark_crusaders_draw.iter().cloned()),
        "{ctx}: dark_crusaders_draw multiset changed"
    );
    assert_eq!(
        det.faction_tokens.elementalist_discard, orig.faction_tokens.elementalist_discard,
        "{ctx}: elementalist_discard mutated"
    );
    assert_eq!(
        det.faction_tokens.dark_crusaders_discard, orig.faction_tokens.dark_crusaders_discard,
        "{ctx}: dark_crusaders_discard mutated"
    );

    // Tile deck
    assert_eq!(
        sorted_multiset(det.map.tile_deck.countryside.iter().copied()),
        sorted_multiset(orig.map.tile_deck.countryside.iter().copied()),
        "{ctx}: tile_deck.countryside multiset changed"
    );
    assert_eq!(
        sorted_multiset(det.map.tile_deck.core.iter().copied()),
        sorted_multiset(orig.map.tile_deck.core.iter().copied()),
        "{ctx}: tile_deck.core multiset changed"
    );
    assert_eq!(
        sorted_multiset(det.map.tile_deck.city_colors.iter().copied()),
        sorted_multiset(orig.map.tile_deck.city_colors.iter().copied()),
        "{ctx}: tile_deck.city_colors multiset changed"
    );

    // Enemy tokens conservation + discard invariance + faction purity
    assert_eq!(
        collect_hidden_enemy_buckets(det),
        collect_hidden_enemy_buckets(orig),
        "{ctx}: hidden enemy token buckets changed"
    );
    assert_eq!(det.enemy_tokens.green_discard, orig.enemy_tokens.green_discard);
    assert_eq!(det.enemy_tokens.red_discard, orig.enemy_tokens.red_discard);
    assert_eq!(det.enemy_tokens.brown_discard, orig.enemy_tokens.brown_discard);
    assert_eq!(det.enemy_tokens.violet_discard, orig.enemy_tokens.violet_discard);
    assert_eq!(det.enemy_tokens.gray_discard, orig.enemy_tokens.gray_discard);
    assert_eq!(det.enemy_tokens.white_discard, orig.enemy_tokens.white_discard);
    for (faction, fp_orig) in &orig.enemy_tokens.faction_piles {
        let fp_det = &det.enemy_tokens.faction_piles[faction];
        for color in [EnemyColor::Green, EnemyColor::Brown, EnemyColor::Red] {
            assert_eq!(
                faction_discard_slice(fp_det, color),
                faction_discard_slice(fp_orig, color),
                "{ctx}: faction discard mutated"
            );
        }
    }
    assert_faction_pile_purity(det, ctx);

    // Ruins tokens conservation + discard invariance
    let collect_ruins = |s: &GameState| {
        let hidden = s.map.hexes.values().filter_map(|h| {
            h.ruins_token
                .as_ref()
                .filter(|rt| !rt.is_revealed)
                .map(|rt| rt.token_id.clone())
        });
        sorted_multiset(hidden.chain(s.ruins_tokens.draw.iter().cloned()))
    };
    assert_eq!(collect_ruins(det), collect_ruins(orig), "{ctx}: ruins multiset changed");
    assert_eq!(
        det.ruins_tokens.draw.len(),
        orig.ruins_tokens.draw.len(),
        "{ctx}: ruins draw len changed"
    );
    assert_eq!(
        det.ruins_tokens.discard, orig.ruins_tokens.discard,
        "{ctx}: ruins discard mutated"
    );

    // Dummy player conservation
    if let (Some(d_orig), Some(d_det)) = (&orig.dummy_player, &det.dummy_player) {
        assert_eq!(
            sorted_multiset(d_det.deck.iter().cloned()),
            sorted_multiset(d_orig.deck.iter().cloned()),
            "{ctx}: dummy deck multiset changed"
        );
        assert_eq!(d_det.discard, d_orig.discard, "{ctx}: dummy discard mutated");
        assert_eq!(d_det.crystals, d_orig.crystals, "{ctx}: dummy crystals mutated");
        assert_eq!(
            d_det.current_turn_index, d_orig.current_turn_index,
            "{ctx}: dummy current_turn_index mutated"
        );
    }

    // Volkare conservation
    if let (Some(v_orig), Some(v_det)) = (&orig.volkare, &det.volkare) {
        assert_eq!(
            sorted_multiset(v_det.deed_deck.iter().cloned()),
            sorted_multiset(v_orig.deed_deck.iter().cloned()),
            "{ctx}: volkare deed_deck multiset changed"
        );
        assert_eq!(
            sorted_multiset(v_det.extra_hero_skills.iter().cloned()),
            sorted_multiset(v_orig.extra_hero_skills.iter().cloned()),
            "{ctx}: volkare extra_hero_skills multiset changed"
        );
        assert_eq!(
            v_det.deed_discard, v_orig.deed_discard,
            "{ctx}: volkare deed_discard mutated"
        );
    }
}

fn step_random_rollout(mut state: GameState, seed: u32, max_steps: usize, ctx: &str) {
    let mut rng = RngState::new(seed);
    let mut undo = UndoStack::new();
    for step in 0..max_steps {
        if state.game_ended {
            break;
        }
        let Some(actor_id) = interactive_player_id(&state).cloned() else {
            break;
        };
        let Some(actor_idx) = state.players.iter().position(|p| p.id == actor_id) else {
            break;
        };
        let legal = enumerate_legal_actions(&state, actor_idx);
        if legal.actions.is_empty() {
            break;
        }
        let idx = rng.random_index(legal.actions.len()).unwrap();
        let action = legal.actions[idx].clone();
        apply_legal_action(&mut state, &mut undo, actor_idx, &action, legal.epoch)
            .unwrap_or_else(|e| panic!("{ctx}: rollout failed at step {step} on {action:?}: {e:?}"));
    }
}

#[test]
#[should_panic(expected = "observer_idx")]
fn determinize_panics_on_out_of_bounds_observer() {
    let state = create_solo_game(1, Hero::Arythea);
    let mut rng = RngState::new(99);
    let _ = determinize_state(&state, 1, &mut rng);
}

#[test]
fn solo_1000_states_client_state_legal_action_conservation_and_rollout_playability() {
    let scenario_specs: [(&str, Hero, &[u32]); 4] = [
        (SCENARIO_FIRST_RECONNAISSANCE, Hero::Arythea, &[11, 22, 33]),
        (SCENARIO_SOLO_CONQUEST, Hero::Tovak, &[44, 55, 66]),
        (SCENARIO_VOLKARES_RETURN_1P, Hero::Goldyx, &[77, 88]),
        (SCENARIO_LIFE_AND_DEATH_SOLO, Hero::Norowas, &[99, 101]),
    ];

    let mut total_states_checked = 0usize;
    let mut total_rollouts_run = 0usize;

    for &(scenario_id, hero, seeds) in &scenario_specs {
        let config = get_scenario(scenario_id).expect("valid scenario");
        for &game_seed in seeds {
            let mut state = create_solo_game_with_scenario(game_seed, hero, config.clone(), scenario_id);
            place_initial_tiles(&mut state);
            let mut playout_rng = RngState::new(game_seed.wrapping_mul(7919) ^ 0x5A5A);
            let mut undo = UndoStack::new();
            let observer_id = state.players[0].id.clone();

            for step in 0..130 {
                if state.game_ended {
                    break;
                }
                let orig_client = to_client_state(&state, &observer_id);
                let orig_legal = enumerate_legal_actions(&state, 0);

                for det_seed_offset in 0..2u32 {
                    let mut det_rng =
                        RngState::new(game_seed.wrapping_mul(31) ^ (step as u32 * 97 + det_seed_offset + 1));
                    let det = determinize_state(&state, 0, &mut det_rng);
                    let ctx = format!("{scenario_id} seed={game_seed} step={step} det={det_seed_offset}");

                    assert_eq!(
                        to_client_state(&det, &observer_id),
                        orig_client,
                        "{ctx}: client state diverged"
                    );
                    let det_legal = enumerate_legal_actions(&det, 0);
                    assert_eq!(det_legal.epoch, orig_legal.epoch, "{ctx}: epoch diverged");
                    assert_eq!(det_legal.player_idx, orig_legal.player_idx, "{ctx}: player_idx diverged");
                    assert_eq!(
                        det_legal.actions,
                        orig_legal.actions,
                        "{ctx}: legal actions diverged"
                    );
                    assert_component_conservation(&state, &det, 0, &ctx);

                    if det_seed_offset == 0 && step % 20 == 0 {
                        step_random_rollout(det, game_seed ^ (step as u32 + 17), 15, &ctx);
                        total_rollouts_run += 1;
                    }
                }
                total_states_checked += 1;

                if orig_legal.actions.is_empty() {
                    break;
                }
                let chosen = orig_legal.actions[playout_rng.random_index(orig_legal.actions.len()).unwrap()].clone();
                apply_legal_action(&mut state, &mut undo, 0, &chosen, orig_legal.epoch)
                    .unwrap_or_else(|e| panic!("{scenario_id} seed={game_seed} step={step} failed: {e:?}"));
            }
        }
    }

    assert!(
        total_states_checked >= 1000,
        "expected >= 1000 solo live-playout states, checked {total_states_checked}"
    );
    assert!(
        total_rollouts_run >= 40,
        "expected >= 40 forward rollout checks, ran {total_rollouts_run}"
    );
}

#[test]
fn solo_non_triviality_all_hidden_zones_permute() {
    let mut state = create_solo_game_with_scenario(
        77,
        Hero::Arythea,
        get_scenario(SCENARIO_VOLKARES_RETURN_1P).unwrap(),
        SCENARIO_VOLKARES_RETURN_1P,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;

    // Populate Sparing Power stash, artifact deck, faction token draw piles, city_colors,
    // dummy player, ghostly attacks, unrevealed hex enemy, and unrevealed ruins token so
    // every single solo hidden zone is simultaneously active.
    state.players[0].tactic_state.sparing_power_stored =
        vec![CardId::from(CARD_MARCH), CardId::from(CARD_SWIFTNESS)];
    state.decks.artifact_deck_initialized = true;
    state.decks.artifact_deck = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_RAGE),
        CardId::from(CARD_SWIFTNESS),
    ];
    state.faction_tokens.elementalist_draw = vec![
        mk_types::ids::FactionTokenId::from(FIRE_GEM),
        mk_types::ids::FactionTokenId::from(ICE_SHARD),
        mk_types::ids::FactionTokenId::from(HEALING_HERBS),
    ];
    state.faction_tokens.dark_crusaders_draw = vec![
        mk_types::ids::FactionTokenId::from(AMULET_OF_REAWAKENING),
        mk_types::ids::FactionTokenId::from(CLOAK_OF_SHIELDING),
        mk_types::ids::FactionTokenId::from(GHOSTLY_ELIXIR),
    ];
    state.map.tile_deck.core = vec![
        TileId::Core1,
        TileId::Core2,
        TileId::Core3,
        TileId::Core5GreenCity,
        TileId::Core6BlueCity,
    ];
    state.map.tile_deck.city_colors = vec![
        BasicManaColor::Green,
        BasicManaColor::Blue,
        BasicManaColor::White,
        BasicManaColor::Red,
    ];
    state.dummy_player = Some(mk_engine::dummy_player::create_dummy_player(
        Hero::Tovak,
        &mut RngState::new(12),
    ));

    let brown_tok = state.enemy_tokens.brown_draw.remove(0);
    let red_tok = state.enemy_tokens.red_draw.remove(0);
    state.ghostly_attacks = Some(GhostlyAttacksState {
        brown_token: Some(brown_tok),
        red_token: Some(red_tok),
        ..GhostlyAttacksState::default()
    });

    let keep_tok = state.enemy_tokens.gray_draw.remove(0);
    let ruins_ids = all_ruins_token_ids();
    let hidden_ruins = state
        .ruins_tokens
        .draw
        .pop()
        .unwrap_or_else(|| ruins_ids[0].clone());
    let test_coord = HexCoord::new(5, -5);
    let mut test_hex = HexState {
        coord: test_coord,
        terrain: Terrain::Plains,
        tile_id: TileId::Countryside1,
        site: Some(Site {
            site_type: SiteType::Keep,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        }),
        rampaging_enemies: Default::default(),
        enemies: Default::default(),
        ruins_token: Some(RuinsToken {
            token_id: hidden_ruins,
            is_revealed: false,
        }),
        shield_tokens: Vec::new(),
    };
    test_hex.enemies.push(HexEnemy {
        token_id: keep_tok,
        color: EnemyColor::Gray,
        is_revealed: false,
    });
    state.map.hexes.insert(test_coord.key(), test_hex);

    let mut rng_seeds = BTreeSet::new();
    let mut observer_decks = BTreeSet::new();
    let mut sparing_stashes = BTreeSet::new();
    let mut hero_skills = BTreeSet::new();
    let mut spell_decks = BTreeSet::new();
    let mut aa_decks = BTreeSet::new();
    let mut unit_decks = BTreeSet::new();
    let mut elite_decks = BTreeSet::new();
    let mut artifact_decks = BTreeSet::new();
    let mut elem_tokens = BTreeSet::new();
    let mut dc_tokens = BTreeSet::new();
    let mut cs_tiles = BTreeSet::new();
    let mut core_tiles = BTreeSet::new();
    let mut city_colors = BTreeSet::new();
    let mut map_enemies = BTreeSet::new();
    let mut volkare_army_tokens = BTreeSet::new();
    let mut ghostly_browns = BTreeSet::new();
    let mut ghostly_reds = BTreeSet::new();
    let mut hex_ruins = BTreeSet::new();
    let mut dummy_decks = BTreeSet::new();
    let mut dummy_turn_counts = BTreeSet::new();
    let mut volkare_deeds = BTreeSet::new();
    let mut volkare_skills = BTreeSet::new();

    for seed in 1..=30u32 {
        let mut rng = RngState::new(seed * 1009);
        let det = determinize_state(&state, 0, &mut rng);

        rng_seeds.insert(det.rng.seed);
        observer_decks.insert(det.players[0].deck.clone());
        sparing_stashes.insert(det.players[0].tactic_state.sparing_power_stored.clone());
        hero_skills.insert(det.players[0].remaining_hero_skills.clone());
        spell_decks.insert(det.decks.spell_deck.clone());
        aa_decks.insert(det.decks.advanced_action_deck.clone());
        unit_decks.insert(det.decks.unit_deck.clone());
        elite_decks.insert(det.decks.elite_unit_deck.clone());
        artifact_decks.insert(det.decks.artifact_deck.clone());
        elem_tokens.insert(det.faction_tokens.elementalist_draw.clone());
        dc_tokens.insert(det.faction_tokens.dark_crusaders_draw.clone());
        cs_tiles.insert(det.map.tile_deck.countryside.clone());
        core_tiles.insert(det.map.tile_deck.core.clone());
        city_colors.insert(det.map.tile_deck.city_colors.clone());
        map_enemies.insert(det.map.hexes[&test_coord.key()].enemies[0].token_id.clone());
        volkare_army_tokens.insert(
            det.volkare
                .as_ref()
                .unwrap()
                .army
                .as_ref()
                .unwrap()
                .tokens
                .iter()
                .map(|t| t.token_id.clone())
                .collect::<Vec<_>>(),
        );
        ghostly_browns.insert(det.ghostly_attacks.as_ref().unwrap().brown_token.clone());
        ghostly_reds.insert(det.ghostly_attacks.as_ref().unwrap().red_token.clone());
        hex_ruins.insert(
            det.map.hexes[&test_coord.key()]
                .ruins_token
                .as_ref()
                .unwrap()
                .token_id
                .clone(),
        );
        let d = det.dummy_player.as_ref().unwrap();
        dummy_decks.insert(d.deck.clone());
        dummy_turn_counts.insert(d.precomputed_turns.len());
        let v = det.volkare.as_ref().unwrap();
        volkare_deeds.insert(v.deed_deck.clone());
        volkare_skills.insert(v.extra_hero_skills.clone());
    }

    assert!(rng_seeds.len() > 1, "det.rng must vary across seeds");
    assert!(observer_decks.len() > 1, "observer.deck must permute");
    assert!(sparing_stashes.len() > 1, "sparing_power_stored must exchange cards with deck");
    assert!(hero_skills.len() > 1, "remaining_hero_skills must permute");
    assert!(spell_decks.len() > 1, "spell_deck must permute");
    assert!(aa_decks.len() > 1, "advanced_action_deck must permute");
    assert!(unit_decks.len() > 1, "unit_deck must permute");
    assert!(elite_decks.len() > 1, "elite_unit_deck must permute");
    assert!(artifact_decks.len() > 1, "artifact_deck must permute");
    assert!(elem_tokens.len() > 1, "elementalist_draw must permute");
    assert!(dc_tokens.len() > 1, "dark_crusaders_draw must permute");
    assert!(cs_tiles.len() > 1, "tile_deck.countryside must permute");
    assert!(core_tiles.len() > 1, "tile_deck.core must permute");
    assert!(city_colors.len() > 1, "tile_deck.city_colors must permute");
    assert!(map_enemies.len() > 1, "unrevealed map enemy must resample");
    assert!(volkare_army_tokens.len() > 1, "unrevealed Volkare army tokens must resample");
    assert!(ghostly_browns.len() > 1, "ghostly_attacks.brown_token must resample");
    assert!(ghostly_reds.len() > 1, "ghostly_attacks.red_token must resample");
    assert!(hex_ruins.len() > 1, "unrevealed ruins token must resample");
    assert!(dummy_decks.len() > 1, "dummy.deck must permute");
    assert!(dummy_turn_counts.len() > 1, "dummy.precomputed_turns must vary across seeds");
    assert!(volkare_deeds.len() > 1, "volkare.deed_deck must permute");
    assert!(volkare_skills.len() > 1, "volkare.extra_hero_skills must permute");
}

#[test]
fn dummy_precomputed_turns_resync_and_execute_cleanly() {
    let mut state = create_solo_game(42, Hero::Arythea);
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;

    // Advance dummy 1 turn so current_turn_index == 1 and discard is non-empty.
    let first_turn = execute_dummy_turn(state.dummy_player.as_mut().unwrap())
        .expect("dummy executes initial turn");
    let orig_discard = state.dummy_player.as_ref().unwrap().discard.clone();
    let orig_crystals = state.dummy_player.as_ref().unwrap().crystals.clone();
    assert_eq!(state.dummy_player.as_ref().unwrap().current_turn_index, 1);

    let mut remaining_turn_counts = BTreeSet::new();

    for seed in 1..=40u32 {
        let mut rng = RngState::new(seed * 257);
        let mut det = determinize_state(&state, 0, &mut rng);
        let dummy = det.dummy_player.as_mut().unwrap();

        assert_eq!(dummy.current_turn_index, 1);
        assert_eq!(dummy.discard, orig_discard);
        assert_eq!(dummy.crystals, orig_crystals);
        assert_eq!(dummy.precomputed_turns[0].cards_flipped, first_turn.cards_flipped);
        assert_eq!(dummy.precomputed_turns[0].bonus_flipped, first_turn.bonus_flipped);

        remaining_turn_counts.insert(dummy.precomputed_turns.len() - 1);

        // Step every remaining dummy turn and verify crystal-matched flips match the reshuffled deck.
        while !dummy.deck.is_empty() {
            let expected_base = 3.min(dummy.deck.len());
            let third_card = dummy.deck[expected_base - 1].clone();
            let expected_color = mk_data::cards::get_card_color(third_card.as_str());
            let expected_crystal_count = expected_color
                .and_then(|c| dummy.crystals.get(&c).copied())
                .unwrap_or(0);
            let expected_bonus = (expected_crystal_count as usize)
                .min(dummy.deck.len() - expected_base) as u32;
            let expected_remaining = dummy.deck.len() - expected_base - expected_bonus as usize;

            let turn = execute_dummy_turn(dummy).expect("remaining precomputed turn exists");
            assert_eq!(turn.cards_flipped, expected_base as u32);
            assert_eq!(turn.bonus_flipped, expected_bonus);
            assert_eq!(
                turn.matched_color,
                (expected_crystal_count > 0).then_some(expected_color).flatten()
            );
            assert_eq!(turn.deck_remaining_after, expected_remaining);
            assert_eq!(dummy.deck.len(), expected_remaining);
        }
        assert!(execute_dummy_turn(dummy).is_none());
    }

    assert!(
        remaining_turn_counts.len() > 1,
        "determinized dummy decks should produce different remaining turn counts across seeds"
    );
}

#[test]
fn substitute_brown_token_preserved_on_liberation_mine() {
    let mut state = create_multiplayer_game(
        55,
        &[Hero::Arythea, Hero::Tovak],
        get_scenario(SCENARIO_MINE_LIBERATION_2P).unwrap(),
        SCENARIO_MINE_LIBERATION_2P,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 0;

    // Exhaust all draw piles and clear other map enemies so only the mine sentinel exists,
    // making both EnterSite and ScoutPeek (ability_index 1) directly sensitive to the sentinel.
    state.enemy_tokens.clear();
    for hex in state.map.hexes.values_mut() {
        hex.enemies.clear();
    }

    let mine_coord = HexCoord::new(0, 0);
    state.players[0].position = Some(mine_coord);
    state.players[1].position = Some(HexCoord::new(1, -1));
    state.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from("unit_scouts_1"),
        unit_id: UnitId::from(UNIT_SCOUTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });

    let mut mine_hex = state.map.hexes.get(&mine_coord.key()).unwrap().clone();
    mine_hex.site = Some(Site {
        site_type: SiteType::Mine,
        owner: None,
        is_conquered: false,
        is_burned: false,
        is_secret: false,
        city_color: None,
        mine_color: Some(BasicManaColor::Red),
        deep_mine_colors: None,
    });
    mine_hex.enemies.clear();
    mine_hex.enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(SUBSTITUTE_BROWN_TOKEN_ID),
        color: EnemyColor::Brown,
        is_revealed: false,
    });
    state.map.hexes.insert(mine_coord.key(), mine_hex);

    let has_scout_peek = |actions: &[LegalAction]| {
        actions.iter().any(|a| {
            matches!(
                a,
                LegalAction::ActivateUnit { unit_instance_id, ability_index: 1, .. }
                if unit_instance_id.as_str() == "unit_scouts_1"
            )
        })
    };

    let orig_legal_empty = enumerate_legal_actions(&state, 0);
    assert!(
        !orig_legal_empty.actions.contains(&LegalAction::EnterSite),
        "EnterSite must not enumerate when brown pile is empty and only sentinel is present"
    );
    assert!(
        !has_scout_peek(&orig_legal_empty.actions),
        "ScoutPeek must not enumerate when only SUBSTITUTE_BROWN_TOKEN_ID is present"
    );

    let observer_id = state.players[0].id.clone();
    let orig_client_empty = to_client_state(&state, &observer_id);

    for seed in 1..=10u32 {
        let mut rng = RngState::new(seed);
        let det = determinize_state(&state, 0, &mut rng);
        assert_eq!(
            det.map.hexes[&mine_coord.key()].enemies[0].token_id.as_str(),
            SUBSTITUTE_BROWN_TOKEN_ID
        );
        assert_eq!(to_client_state(&det, &observer_id), orig_client_empty);
        assert_eq!(enumerate_legal_actions(&det, 0).actions, orig_legal_empty.actions);
    }

    // Even when brown_draw has real tokens, the sentinel on the mine must never be swapped out.
    state.enemy_tokens.brown_draw.push(EnemyTokenId::from(format_enemy_token_id(
        ENEMY_DIGGERS,
        1,
    )));
    let orig_legal_nonempty = enumerate_legal_actions(&state, 0);
    assert!(
        orig_legal_nonempty.actions.contains(&LegalAction::EnterSite),
        "EnterSite enumerates once brown draw pile has a real substitute"
    );
    assert!(
        has_scout_peek(&orig_legal_nonempty.actions),
        "ScoutPeek enumerates on brown draw pile top once populated"
    );
    for seed in 1..=15u32 {
        let mut rng = RngState::new(seed * 73);
        let det = determinize_state(&state, 0, &mut rng);
        assert_eq!(
            det.map.hexes[&mine_coord.key()].enemies[0].token_id.as_str(),
            SUBSTITUTE_BROWN_TOKEN_ID
        );
        assert_eq!(enumerate_legal_actions(&det, 0).actions, orig_legal_nonempty.actions);
    }
}

#[test]
fn shades_of_tezla_faction_purity_and_scout_fame_bonus_pinning() {
    let mut state = create_multiplayer_game(
        88,
        &[Hero::Arythea, Hero::Tovak],
        get_scenario(SCENARIO_LIFE_AND_DEATH_SOLO).unwrap(),
        SCENARIO_LIFE_AND_DEATH_SOLO,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    assert!(state.enemy_tokens.is_faction_sorted());

    let p0_id = state.players[0].id.clone();
    let p1_id = state.players[1].id.clone();

    // Place 4 unrevealed green tokens on map hexes:
    // 1. Observer-scouted standard green token (must stay pinned)
    // 2. Opponent-scouted standard green token (must remap when slot changes)
    // 3. Unrevealed Elementalist green token (must stay Elementalist)
    // 4. Unrevealed Dark Crusaders green token (must stay Dark Crusaders)
    let p0_hex_tok = state.enemy_tokens.green_draw.remove(0);
    let p1_hex_tok = state.enemy_tokens.green_draw.remove(0);
    let elem_hex_tok = state
        .enemy_tokens
        .faction_piles
        .get_mut(&Faction::Elementalist)
        .unwrap()
        .green_draw
        .remove(0);
    let dc_hex_tok = state
        .enemy_tokens
        .faction_piles
        .get_mut(&Faction::DarkCrusaders)
        .unwrap()
        .green_draw
        .remove(0);

    // Also pin draw[0] of gray_draw for observer, and peek draw[0] of violet_draw for opponent.
    let p0_pile_top = state.enemy_tokens.gray_draw[0].clone();
    let p1_pile_top = state.enemy_tokens.violet_draw[0].clone();

    let insert_unrevealed = |s: &mut GameState, coord: HexCoord, tok: EnemyTokenId| {
        let mut hex = HexState {
            coord,
            terrain: Terrain::Plains,
            tile_id: TileId::Countryside1,
            site: None,
            rampaging_enemies: Default::default(),
            enemies: Default::default(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        };
        hex.enemies.push(HexEnemy {
            token_id: tok,
            color: EnemyColor::Green,
            is_revealed: false,
        });
        s.map.hexes.insert(coord.key(), hex);
    };

    let c_p0 = HexCoord::new(6, -6);
    let c_p1 = HexCoord::new(7, -6);
    let c_elem = HexCoord::new(8, -6);
    let c_dc = HexCoord::new(9, -6);
    insert_unrevealed(&mut state, c_p0, p0_hex_tok.clone());
    insert_unrevealed(&mut state, c_p1, p1_hex_tok.clone());
    insert_unrevealed(&mut state, c_elem, elem_hex_tok.clone());
    insert_unrevealed(&mut state, c_dc, dc_hex_tok.clone());

    let push_scout_mod = |s: &mut GameState, id: &str, owner: &PlayerId, tok: EnemyTokenId| {
        s.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(id),
            source: ModifierSource::Unit {
                unit_index: 0,
                player_id: owner.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::ScoutFameBonus {
                token_id: tok,
                fame: 1,
            },
            created_at_round: s.round,
            created_by_player_id: owner.clone(),
        });
    };
    push_scout_mod(&mut state, "mod_p0_hex", &p0_id, p0_hex_tok.clone());
    push_scout_mod(&mut state, "mod_p0_pile", &p0_id, p0_pile_top.clone());
    push_scout_mod(&mut state, "mod_p1_hex", &p1_id, p1_hex_tok.clone());
    push_scout_mod(&mut state, "mod_p1_pile", &p1_id, p1_pile_top.clone());

    let mut gray_tail_variants = BTreeSet::new();
    let mut p1_hex_remapped_to_different = false;
    let mut p1_pile_remapped_to_different = false;
    let mut elem_hex_variants = BTreeSet::new();
    let mut dc_hex_variants = BTreeSet::new();

    for seed in 1..=50u32 {
        let mut rng = RngState::new(seed * 313);
        let det = determinize_state(&state, 0, &mut rng);

        assert_faction_pile_purity(&det, "faction purity");

        // Observer pins stay fixed in place.
        assert_eq!(det.map.hexes[&c_p0.key()].enemies[0].token_id, p0_hex_tok);
        assert_eq!(det.enemy_tokens.gray_draw[0], p0_pile_top);
        gray_tail_variants.insert(det.enemy_tokens.gray_draw[1..].to_vec());

        // Faction hex tokens stay within their printed faction.
        let det_elem = &det.map.hexes[&c_elem.key()].enemies[0].token_id;
        let det_dc = &det.map.hexes[&c_dc.key()].enemies[0].token_id;
        assert_eq!(token_faction(det_elem), Some(Faction::Elementalist));
        assert_eq!(token_faction(det_dc), Some(Faction::DarkCrusaders));
        elem_hex_variants.insert(det_elem.clone());
        dc_hex_variants.insert(det_dc.clone());

        // Opponent-owned ScoutFameBonus modifiers remap to the exact replacement token in each slot.
        let det_p1_hex = &det.map.hexes[&c_p1.key()].enemies[0].token_id;
        let det_p1_pile = &det.enemy_tokens.violet_draw[0];
        let mod_p1_hex = det
            .active_modifiers
            .iter()
            .find(|m| m.id.as_str() == "mod_p1_hex")
            .unwrap();
        let mod_p1_pile = det
            .active_modifiers
            .iter()
            .find(|m| m.id.as_str() == "mod_p1_pile")
            .unwrap();
        assert_eq!(
            mod_p1_hex.effect,
            ModifierEffect::ScoutFameBonus {
                token_id: det_p1_hex.clone(),
                fame: 1,
            }
        );
        assert_eq!(
            mod_p1_pile.effect,
            ModifierEffect::ScoutFameBonus {
                token_id: det_p1_pile.clone(),
                fame: 1,
            }
        );
        if det_p1_hex != &p1_hex_tok {
            p1_hex_remapped_to_different = true;
        }
        if det_p1_pile != &p1_pile_top {
            p1_pile_remapped_to_different = true;
        }
    }

    assert!(gray_tail_variants.len() > 1, "draw[1..] must still shuffle behind pinned draw[0]");
    assert!(p1_hex_remapped_to_different, "opponent-scouted hex slot should resample and remap");
    assert!(p1_pile_remapped_to_different, "opponent-scouted draw[0] should resample and remap");
    assert!(elem_hex_variants.len() > 1, "Elementalist hidden hex should resample within faction");
    assert!(dc_hex_variants.len() > 1, "Dark Crusaders hidden hex should resample within faction");

    // Verify sanity of constants used across module.
    assert_ne!(ENEMY_PROWLERS, ENEMY_CENTAUR_OUTRIDERS);
    assert_ne!(ENEMY_PROWLERS, ENEMY_SKELETAL_WARRIORS);
}

#[test]
fn tile_deck_core_respects_scenario_layering_and_pinning() {
    // 1. Standard scenario: non-city prefix and city suffix never cross.
    let solo = create_solo_game_with_scenario(
        7,
        Hero::Arythea,
        get_scenario(SCENARIO_SOLO_CONQUEST).unwrap(),
        SCENARIO_SOLO_CONQUEST,
    );
    let orig_split = solo
        .map
        .tile_deck
        .core
        .iter()
        .position(|&t| is_city_tile(t))
        .unwrap();
    let mut prefix_orders = BTreeSet::new();
    let mut suffix_orders = BTreeSet::new();
    for seed in 1..=25u32 {
        let mut rng = RngState::new(seed * 17);
        let det = determinize_state(&solo, 0, &mut rng);
        assert!(det.map.tile_deck.core[..orig_split].iter().all(|&t| !is_city_tile(t)));
        assert!(det.map.tile_deck.core[orig_split..].iter().all(|&t| is_city_tile(t)));
        prefix_orders.insert(det.map.tile_deck.core[..orig_split].to_vec());
        suffix_orders.insert(det.map.tile_deck.core[orig_split..].to_vec());
    }
    assert!(prefix_orders.len() > 1);
    assert!(suffix_orders.len() > 1);

    // 2. Fixed city tiles (`Excluded` / `RequiredInCoreDeck`): city suffix order remains fixed.
    let mut fixed = solo.clone();
    fixed.scenario_config.fixed_city_tiles = vec![TileId::Core5GreenCity, TileId::Core8RedCity];
    fixed.scenario_config.volkare_camp_tile = VolkareCampTileMode::Excluded;
    fixed.map.tile_deck.core = vec![
        TileId::Core1,
        TileId::Core2,
        TileId::Core3,
        TileId::Core5GreenCity,
        TileId::Core8RedCity,
    ];
    let mut fixed_prefix_orders = BTreeSet::new();
    for seed in 1..=20u32 {
        let mut rng = RngState::new(seed * 29);
        let det = determinize_state(&fixed, 0, &mut rng);
        assert_eq!(
            &det.map.tile_deck.core[3..],
            &[TileId::Core5GreenCity, TileId::Core8RedCity]
        );
        fixed_prefix_orders.insert(det.map.tile_deck.core[..3].to_vec());
    }
    assert!(fixed_prefix_orders.len() > 1);

    // 3. CityReplacementFinalChallenge: trailing CoreVolkare stays pinned last, earlier cities shuffle.
    let mut final_ch = solo.clone();
    final_ch.scenario_config.volkare_camp_tile = VolkareCampTileMode::CityReplacementFinalChallenge;
    final_ch.map.tile_deck.core = vec![
        TileId::Core1,
        TileId::Core2,
        TileId::Core5GreenCity,
        TileId::Core6BlueCity,
        TileId::Core7WhiteCity,
        TileId::CoreVolkare,
    ];
    let mut earlier_city_orders = BTreeSet::new();
    for seed in 1..=25u32 {
        let mut rng = RngState::new(seed * 41);
        let det = determinize_state(&final_ch, 0, &mut rng);
        assert_eq!(det.map.tile_deck.core.last(), Some(&TileId::CoreVolkare));
        assert!(det.map.tile_deck.core[..2].iter().all(|&t| !is_city_tile(t) && t != TileId::CoreVolkare));
        earlier_city_orders.insert(det.map.tile_deck.core[2..5].to_vec());
    }
    assert!(earlier_city_orders.len() > 1);

    // 4. Lost Relic 4p (`destroyed_cities: true`, `CityReplacementGuaranteed`): CoreVolkare stays in city suffix.
    let lost_relic = create_multiplayer_game(
        19,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas],
        get_scenario(SCENARIO_LOST_RELIC_COOP_4P).unwrap(),
        SCENARIO_LOST_RELIC_COOP_4P,
    );
    let lr_non_city_len = lost_relic.scenario_config.core_tile_count as usize;
    let mut volkare_positions = BTreeSet::new();
    for seed in 1..=30u32 {
        let mut rng = RngState::new(seed * 53);
        let det = determinize_state(&lost_relic, 0, &mut rng);
        assert!(
            det.map.tile_deck.core[..lr_non_city_len]
                .iter()
                .all(|&t| !is_city_tile(t) && t != TileId::CoreVolkare),
            "CoreVolkare must never shuffle into non-city prefix in Lost Relic"
        );
        let pos = det
            .map
            .tile_deck
            .core
            .iter()
            .position(|&t| t == TileId::CoreVolkare)
            .unwrap();
        assert!(pos >= lr_non_city_len);
        volkare_positions.insert(pos);
    }
    assert!(volkare_positions.len() > 1);

    // 5. Volkare's Quest and Predefined core tiles shuffle core flat as one slice.
    let quest = create_solo_game_with_scenario(
        23,
        Hero::Arythea,
        get_scenario(SCENARIO_VOLKARES_QUEST_1P).unwrap(),
        SCENARIO_VOLKARES_QUEST_1P,
    );
    let mut quest_first_is_city = BTreeSet::new();
    for seed in 1..=30u32 {
        let mut rng = RngState::new(seed * 61);
        let det = determinize_state(&quest, 0, &mut rng);
        quest_first_is_city.insert(is_city_tile(det.map.tile_deck.core[0]));
    }
    assert_eq!(
        quest_first_is_city.len(),
        2,
        "Volkare's Quest should shuffle cities and non-city core tiles together"
    );

    let conquer_hold = create_multiplayer_game(
        29,
        &[Hero::Arythea, Hero::Tovak],
        get_scenario(SCENARIO_CONQUER_AND_HOLD_2P).unwrap(),
        SCENARIO_CONQUER_AND_HOLD_2P,
    );
    let mut ch_city_positions = BTreeSet::new();
    for seed in 1..=30u32 {
        let mut rng = RngState::new(seed * 67);
        let det = determinize_state(&conquer_hold, 0, &mut rng);
        if let Some(pos) = det.map.tile_deck.core.iter().position(|&t| is_city_tile(t)) {
            ch_city_positions.insert(pos);
        }
    }
    assert!(
        ch_city_positions.len() > 1,
        "Conquer and Hold predefined core pool should shuffle flat across all positions"
    );
}
