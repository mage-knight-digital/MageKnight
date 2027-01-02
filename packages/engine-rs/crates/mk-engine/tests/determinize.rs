//! Integration, property, non-triviality, and edge-case tests for `determinize_state()`.

use std::collections::{BTreeMap, BTreeSet};

use mk_data::cards::{
    CARD_CONCENTRATION, CARD_FIREBALL, CARD_IMPROVISATION, CARD_MARCH, CARD_RAGE, CARD_STAMINA,
    CARD_SWIFTNESS, CARD_WOUND,
};
use mk_data::enemies::{
    get_enemy, ENEMY_CENTAUR_OUTRIDERS, ENEMY_DIGGERS, ENEMY_FIRE_MAGES, ENEMY_GUARDSMEN,
    ENEMY_PROWLERS, ENEMY_SKELETAL_WARRIORS,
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
    SCENARIO_FIRST_RECONNAISSANCE_2P, SCENARIO_FULL_CONQUEST_2P, SCENARIO_FULL_COOPERATION_3P,
    SCENARIO_FULL_COOPERATION_4P, SCENARIO_LIFE_AND_DEATH_COMPETITIVE_2P,
    SCENARIO_LIFE_AND_DEATH_SOLO, SCENARIO_LOST_RELIC_COOP_4P, SCENARIO_MINE_LIBERATION_2P,
    SCENARIO_SOLO_CONQUEST, SCENARIO_VOLKARES_QUEST_1P, SCENARIO_VOLKARES_RETURN_1P,
    SCENARIO_VOLKARES_RETURN_2P,
};
use mk_data::tactics::TACTIC_PREPARATION;
use mk_data::tiles::is_city_tile;
use mk_data::units::UNIT_SCOUTS;
use mk_engine::action_pipeline::apply_legal_action;
use mk_engine::client_state::to_client_state;
use mk_engine::combat::{execute_enter_combat_entries, CombatEnemyEntry, EnterCombatOptions};
use mk_engine::determinize::determinize_state;
use mk_engine::dummy_player::execute_dummy_turn;
use mk_engine::legal_actions::{enumerate_legal_actions, interactive_player_id};
use mk_engine::setup::{
    create_multiplayer_game, create_solo_game, create_solo_game_with_scenario, place_initial_tiles,
};
use mk_engine::undo::UndoStack;
use mk_types::effect::CardEffect;
use mk_types::enums::{
    BasicManaColor, CombatPhase, EnemyColor, Faction, Hero, ManaColor, RoundPhase, SiteType,
    Terrain, TileId, UnitState, VolkareCampTileMode, ALL_ENEMY_COLORS,
};
use mk_types::hex::HexCoord;
use mk_types::ids::{CardId, EnemyTokenId, ModifierId, PlayerId, TacticId, UnitId, UnitInstanceId};
use mk_types::legal_action::{LegalAction, TacticDecisionData};
use mk_types::modifier::{
    ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
};
use mk_types::pending::{
    ActivePending, BookOfWisdomPhase, ChoiceResolution, DeferredPending, EffectMode,
    LevelUpRewardPhase, PendingArtifactSelection, PendingBookOfWisdom, PendingChoice,
    PendingDecompose, PendingDiscardForBonus, PendingHigherLevelDraft, PendingLevelUpReward,
    PendingMaximalEffect, PendingTacticDecision, SubsetSelectionKind, SubsetSelectionState,
};
use mk_types::rng::RngState;
use mk_types::state::{
    FactionEnemyPiles, GameState, GhostlyAttackPhase, GhostlyAttacksState, HexEnemy, HexState,
    InteractiveCombatRevealStatus, InteractiveCombatState, ManaToken, ManaTokenSource,
    PendingGhostlyAttack, PlayerFlags, PlayerUnit, RuinsToken, Site, VolkareFleeConsequence,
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

    // Opponent zones
    for (j, (p_orig, p_det)) in orig.players.iter().zip(&det.players).enumerate() {
        if j == observer_idx {
            continue;
        }
        assert_eq!(p_det.discard, p_orig.discard, "{ctx}: opp[{j}] discard mutated");
        assert_eq!(p_det.play_area, p_orig.play_area, "{ctx}: opp[{j}] play_area mutated");
        assert_eq!(
            p_det.removed_cards, p_orig.removed_cards,
            "{ctx}: opp[{j}] removed_cards mutated"
        );
        assert_eq!(
            p_det.time_bending_set_aside_cards, p_orig.time_bending_set_aside_cards,
            "{ctx}: opp[{j}] time_bending_set_aside_cards mutated"
        );
        assert_eq!(p_det.hand.len(), p_orig.hand.len(), "{ctx}: opp[{j}] hand len changed");
        assert_eq!(p_det.deck.len(), p_orig.deck.len(), "{ctx}: opp[{j}] deck len changed");
        assert_eq!(
            p_det.tactic_state.sparing_power_stored.len(),
            p_orig.tactic_state.sparing_power_stored.len(),
            "{ctx}: opp[{j}] sparing_power_stored len changed"
        );
        assert_eq!(
            p_det.drafted_aa_cards.len(),
            p_orig.drafted_aa_cards.len(),
            "{ctx}: opp[{j}] drafted_aa_cards len changed"
        );
        assert_eq!(
            sorted_multiset(
                p_det
                    .hand
                    .iter()
                    .chain(&p_det.deck)
                    .chain(&p_det.tactic_state.sparing_power_stored)
                    .cloned()
            ),
            sorted_multiset(
                p_orig
                    .hand
                    .iter()
                    .chain(&p_orig.deck)
                    .chain(&p_orig.tactic_state.sparing_power_stored)
                    .cloned()
            ),
            "{ctx}: opp[{j}] hand + deck + sparing_power multiset changed"
        );
        assert_eq!(
            sorted_multiset(p_det.remaining_hero_skills.iter().cloned()),
            sorted_multiset(p_orig.remaining_hero_skills.iter().cloned()),
            "{ctx}: opp[{j}] remaining_hero_skills multiset changed"
        );
    }

    // Initial AA draft observer preservation + exact lengths
    if let (Some(d_orig), Some(d_det)) = (&orig.initial_aa_draft, &det.initial_aa_draft) {
        assert_eq!(
            d_det.hands.get(observer_idx),
            d_orig.hands.get(observer_idx),
            "{ctx}: observer initial_aa_draft hand mutated"
        );
        for (j, (h_orig, h_det)) in d_orig.hands.iter().zip(&d_det.hands).enumerate() {
            assert_eq!(
                h_det.len(),
                h_orig.len(),
                "{ctx}: initial_aa_draft.hands[{j}] len changed"
            );
        }
    }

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
        det.decks.advanced_action_deck.len(),
        orig.decks.advanced_action_deck.len(),
        "{ctx}: advanced_action_deck len changed"
    );
    let collect_aa_pool = |s: &GameState| {
        let opp_drafted = s
            .players
            .iter()
            .enumerate()
            .filter(|&(j, _)| j != observer_idx)
            .flat_map(|(_, p)| p.drafted_aa_cards.iter().cloned());
        let opp_hands = s.initial_aa_draft.as_ref().into_iter().flat_map(|d| {
            d.hands
                .iter()
                .enumerate()
                .filter(|&(j, _)| j != observer_idx)
                .flat_map(|(_, h)| h.iter().cloned())
        });
        sorted_multiset(
            s.decks
                .advanced_action_deck
                .iter()
                .cloned()
                .chain(opp_drafted)
                .chain(opp_hands),
        )
    };
    assert_eq!(
        collect_aa_pool(det),
        collect_aa_pool(orig),
        "{ctx}: advanced_action_deck + opponent drafted/initial_draft multiset changed"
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
        assert!(
            !legal.actions.is_empty(),
            "{ctx}: rollout deadlocked with 0 legal actions for active human player {actor_idx} at step {step}"
        );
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
        sparing_stashes.insert(sorted_multiset(
            det.players[0].tactic_state.sparing_power_stored.iter().cloned(),
        ));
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

#[test]
fn multiplayer_1000_states_2p_to_4p_invariance_conservation_and_rollout_playability() {
    let scenario_specs: [(&str, &[Hero], bool, &[u32]); 6] = [
        (
            SCENARIO_FIRST_RECONNAISSANCE_2P,
            &[Hero::Arythea, Hero::Tovak],
            false,
            &[101, 102],
        ),
        (
            SCENARIO_FULL_CONQUEST_2P,
            &[Hero::Goldyx, Hero::Norowas],
            true,
            &[201, 202],
        ),
        (
            SCENARIO_FULL_COOPERATION_3P,
            &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
            false,
            &[301],
        ),
        (
            SCENARIO_FULL_COOPERATION_4P,
            &[Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas],
            false,
            &[401],
        ),
        (
            SCENARIO_LIFE_AND_DEATH_COMPETITIVE_2P,
            &[Hero::Arythea, Hero::Wolfhawk],
            false,
            &[501],
        ),
        (
            SCENARIO_VOLKARES_RETURN_2P,
            &[Hero::Tovak, Hero::Krang],
            false,
            &[601],
        ),
    ];

    let mut total_observations_checked = 0usize;
    let mut total_rollouts_run = 0usize;

    for &(scenario_id, heroes, enable_draft_at_start, seeds) in &scenario_specs {
        let mut config = get_scenario(scenario_id).expect("valid scenario");
        if enable_draft_at_start {
            config.draft_at_start = true;
        }
        for &game_seed in seeds {
            let mut state = create_multiplayer_game(game_seed, heroes, config.clone(), scenario_id);
            place_initial_tiles(&mut state);
            let mut playout_rng = RngState::new(game_seed.wrapping_mul(65537) ^ 0xA5A5);
            let mut undo = UndoStack::new();

            for step in 0..80 {
                if state.game_ended {
                    break;
                }
                let player_count = state.players.len();
                for observer_idx in 0..player_count {
                    let obs_id = state.players[observer_idx].id.clone();
                    let orig_client = to_client_state(&state, &obs_id);
                    let orig_legal = enumerate_legal_actions(&state, observer_idx);

                    let mut det_rng = RngState::new(
                        game_seed
                            .wrapping_mul(97)
                            .wrapping_add((step as u32) * 13 + observer_idx as u32 + 1),
                    );
                    let det = determinize_state(&state, observer_idx, &mut det_rng);
                    let ctx = format!("{scenario_id} seed={game_seed} step={step} obs={observer_idx}");

                    assert_eq!(
                        to_client_state(&det, &obs_id),
                        orig_client,
                        "{ctx}: client state diverged"
                    );
                    let det_legal = enumerate_legal_actions(&det, observer_idx);
                    assert_eq!(
                        det_legal.actions, orig_legal.actions,
                        "{ctx}: legal actions diverged"
                    );
                    assert_component_conservation(&state, &det, observer_idx, &ctx);

                    if observer_idx == 0 && step % 15 == 0 {
                        step_random_rollout(det, game_seed ^ (step as u32 + 31), 15, &ctx);
                        total_rollouts_run += 1;
                    }
                    total_observations_checked += 1;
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
                    .unwrap_or_else(|e| {
                        panic!("{scenario_id} seed={game_seed} step={step} failed on {chosen:?}: {e:?}")
                    });
            }
        }
    }

    assert!(
        total_observations_checked >= 1000,
        "expected >= 1000 multiplayer observations, checked {total_observations_checked}"
    );
    assert!(
        total_rollouts_run >= 30,
        "expected >= 30 multiplayer forward rollouts, ran {total_rollouts_run}"
    );
}

#[test]
fn multiplayer_non_triviality_opponent_hand_draft_and_interactive_combat() {
    let mut config = get_scenario(SCENARIO_FIRST_RECONNAISSANCE_2P).unwrap();
    config.draft_at_start = true;
    let mut state = create_multiplayer_game(
        303,
        &[Hero::Arythea, Hero::Tovak],
        config,
        SCENARIO_FIRST_RECONNAISSANCE_2P,
    );
    let p0_orig_draft_hand = state.initial_aa_draft.as_ref().unwrap().hands[0].clone();
    state.players[0].drafted_aa_cards = vec![CardId::from(CARD_CONCENTRATION)];
    state.players[1].drafted_aa_cards = vec![CardId::from(CARD_IMPROVISATION)];
    state.players[1].tactic_state.sparing_power_stored = vec![CardId::from(CARD_STAMINA)];

    let mut opp_hands = BTreeSet::new();
    let mut opp_decks = BTreeSet::new();
    let mut opp_drafted = BTreeSet::new();
    let mut opp_initial_hands = BTreeSet::new();
    let mut opp_skills = BTreeSet::new();

    for seed in 1..=30u32 {
        let mut rng = RngState::new(seed * 751);
        let det = determinize_state(&state, 0, &mut rng);

        // Observer's drafted AAs and initial draft hand must remain untouched.
        assert_eq!(det.players[0].drafted_aa_cards, state.players[0].drafted_aa_cards);
        assert_eq!(det.initial_aa_draft.as_ref().unwrap().hands[0], p0_orig_draft_hand);

        opp_hands.insert(det.players[1].hand.clone());
        opp_decks.insert(det.players[1].deck.clone());
        opp_drafted.insert(det.players[1].drafted_aa_cards.clone());
        opp_initial_hands.insert(det.initial_aa_draft.as_ref().unwrap().hands[1].clone());
        opp_skills.insert(det.players[1].remaining_hero_skills.clone());
    }

    assert!(opp_hands.len() > 1, "opponent hand must permute with deck");
    assert!(opp_decks.len() > 1, "opponent deck must permute");
    assert!(opp_drafted.len() > 1, "opponent drafted_aa_cards must pool with AA deck");
    assert!(opp_initial_hands.len() > 1, "opponent initial_aa_draft hand must pool with AA deck");
    assert!(opp_skills.len() > 1, "opponent remaining_hero_skills must permute");
}

#[test]
fn opponent_deferred_and_stashed_preparation_resyncs_and_resolves_cleanly() {
    let mut state = create_multiplayer_game(
        404,
        &[Hero::Arythea, Hero::Tovak],
        get_scenario(SCENARIO_FIRST_RECONNAISSANCE_2P).unwrap(),
        SCENARIO_FIRST_RECONNAISSANCE_2P,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
    state.current_player_index = 0;

    // P1 holds deferred Preparation in `pending.active` while it is P0's turn.
    state.players[1].selected_tactic = Some(TacticId::from(TACTIC_PREPARATION));
    state.players[1].pending.active = Some(ActivePending::TacticDecision(
        PendingTacticDecision::Preparation {
            deck_snapshot: state.players[1].deck.clone(),
        },
    ));
    // Mark P0 as having played a card so P0 can immediately EndTurn into P1's turn.
    state.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);

    let p0_id = state.players[0].id.clone();
    let orig_p0_client = to_client_state(&state, &p0_id);

    let mut observed_p1_decks = BTreeSet::new();
    for seed in 1..=20u32 {
        let mut rng = RngState::new(seed * 907);
        let mut det = determinize_state(&state, 0, &mut rng);

        assert_eq!(to_client_state(&det, &p0_id), orig_p0_client);
        match &det.players[1].pending.active {
            Some(ActivePending::TacticDecision(PendingTacticDecision::Preparation {
                deck_snapshot,
            })) => {
                assert_eq!(
                    deck_snapshot, &det.players[1].deck,
                    "Preparation deck_snapshot must resync to determinized opponent deck"
                );
            }
            other => panic!("Expected Preparation pending on P1, got {other:?}"),
        }
        observed_p1_decks.insert(det.players[1].deck.clone());

        // Advance from P0's turn to P1's turn and resolve Preparation cleanly.
        let mut undo = UndoStack::new();
        let p0_legal = enumerate_legal_actions(&det, 0);
        assert!(p0_legal.actions.contains(&LegalAction::EndTurn));
        apply_legal_action(&mut det, &mut undo, 0, &LegalAction::EndTurn, p0_legal.epoch)
            .expect("P0 EndTurn succeeds");

        let p1_legal = enumerate_legal_actions(&det, 1);
        let prep_action = p1_legal
            .actions
            .iter()
            .find(|a| {
                matches!(
                    a,
                    LegalAction::ResolveTacticDecision {
                        data: TacticDecisionData::Preparation { .. }
                    }
                )
            })
            .expect("P1 Preparation choice should be legal")
            .clone();
        let prev_hand_len = det.players[1].hand.len();
        let prev_deck_len = det.players[1].deck.len();
        apply_legal_action(&mut det, &mut undo, 1, &prep_action, p1_legal.epoch)
            .expect("P1 Preparation resolution must succeed cleanly");
        assert_eq!(det.players[1].hand.len(), prev_hand_len + 1);
        assert_eq!(det.players[1].deck.len(), prev_deck_len - 1);
        assert!(det.players[1].pending.active.is_none());
    }
    assert!(observed_p1_decks.len() > 1, "P1 deck should permute across seeds");

    // Also verify `stashed_turn_start_pending` and `pending_ghostly_attack.stashed_turn_start_pending`.
    let mut stashed_state = state.clone();
    stashed_state.players[1].pending.active = None;
    stashed_state.players[1].pending.stashed_turn_start_pending = Some(Box::new(
        ActivePending::TacticDecision(PendingTacticDecision::Preparation {
            deck_snapshot: stashed_state.players[1].deck.clone(),
        }),
    ));
    let mut rng = RngState::new(1337);
    let det_stashed = determinize_state(&stashed_state, 0, &mut rng);
    match det_stashed.players[1].pending.stashed_turn_start_pending.as_deref() {
        Some(ActivePending::TacticDecision(PendingTacticDecision::Preparation {
            deck_snapshot,
        })) => assert_eq!(deck_snapshot, &det_stashed.players[1].deck),
        other => panic!("Expected stashed Preparation, got {other:?}"),
    }

    let mut ghostly_state = state.clone();
    ghostly_state.players[1].pending.active = None;
    ghostly_state.pending_ghostly_attack = Some(PendingGhostlyAttack {
        target_player_idx: 1,
        token_ids: Vec::new(),
        phase: GhostlyAttackPhase::AwaitingResponse,
        turn_slot_initialized: true,
        stashed_turn_start_pending: Some(ActivePending::TacticDecision(
            PendingTacticDecision::Preparation {
                deck_snapshot: ghostly_state.players[1].deck.clone(),
            },
        )),
    });
    let mut rng2 = RngState::new(2027);
    let det_ghostly = determinize_state(&ghostly_state, 0, &mut rng2);
    match det_ghostly
        .pending_ghostly_attack
        .as_ref()
        .and_then(|p| p.stashed_turn_start_pending.as_ref())
    {
        Some(ActivePending::TacticDecision(PendingTacticDecision::Preparation {
            deck_snapshot,
        })) => assert_eq!(deck_snapshot, &det_ghostly.players[1].deck),
        other => panic!("Expected ghostly-stashed Preparation, got {other:?}"),
    }
}

#[test]
fn opponent_hand_constrained_pendings_keep_hand_fixed_while_shuffling_deck() {
    let base = create_multiplayer_game(
        505,
        &[Hero::Arythea, Hero::Tovak],
        get_scenario(SCENARIO_FIRST_RECONNAISSANCE_2P).unwrap(),
        SCENARIO_FIRST_RECONNAISSANCE_2P,
    );

    let hand_constrained_pendings: Vec<(&str, ActivePending)> = vec![
        (
            "DiscardThenContinue",
            ActivePending::Choice(PendingChoice {
                card_id: Some(CardId::from(CARD_IMPROVISATION)),
                skill_id: None,
                unit_instance_id: None,
                options: vec![CardEffect::Noop],
                continuation: Vec::new(),
                movement_bonus_applied: false,
                resolution: ChoiceResolution::DiscardThenContinue {
                    eligible_indices: vec![0],
                    destination: mk_types::enums::HandCardDestination::Discard,
                },
            }),
        ),
        (
            "BoostTarget",
            ActivePending::Choice(PendingChoice {
                card_id: Some(CardId::from(CARD_CONCENTRATION)),
                skill_id: None,
                unit_instance_id: None,
                options: vec![CardEffect::Noop],
                continuation: Vec::new(),
                movement_bonus_applied: false,
                resolution: ChoiceResolution::BoostTarget {
                    eligible_hand_indices: vec![0],
                },
            }),
        ),
        (
            "RestWoundDiscard",
            ActivePending::SubsetSelection(SubsetSelectionState {
                kind: SubsetSelectionKind::RestWoundDiscard {
                    wound_hand_indices: vec![0],
                },
                pool_size: 1,
                max_selections: 1,
                min_selections: 0,
                selected: Vec::new(),
            }),
        ),
        (
            "RethinkWithSelection",
            ActivePending::SubsetSelection(SubsetSelectionState {
                kind: SubsetSelectionKind::Rethink,
                pool_size: 5,
                max_selections: 3,
                min_selections: 0,
                selected: vec![0],
            }),
        ),
        (
            "DiscardForBonus",
            ActivePending::DiscardForBonus(PendingDiscardForBonus {
                source_card_id: CardId::from(CARD_STAMINA),
                choice_options: vec![CardEffect::Noop],
                bonus_per_card: 1,
                max_discards: 1,
                discard_filter: mk_types::enums::DiscardForBonusFilter::AnyMaxOneWound,
            }),
        ),
        (
            "Decompose",
            ActivePending::Decompose(PendingDecompose {
                source_card_id: CardId::from(CARD_MARCH),
                mode: EffectMode::Basic,
            }),
        ),
        (
            "MaximalEffect",
            ActivePending::MaximalEffect(PendingMaximalEffect {
                source_card_id: CardId::from(CARD_MARCH),
                multiplier: 2,
                effect_kind: EffectMode::Basic,
            }),
        ),
        (
            "BookOfWisdomSelectCard",
            ActivePending::BookOfWisdom(PendingBookOfWisdom {
                source_card_id: CardId::from(CARD_MARCH),
                mode: EffectMode::Basic,
                phase: BookOfWisdomPhase::SelectCard,
                thrown_card_color: None,
                available_offer_cards: Default::default(),
            }),
        ),
        ("GladeWoundChoice", ActivePending::GladeWoundChoice),
    ];

    for (label, pending) in hand_constrained_pendings {
        let mut state = base.clone();
        state.players[1].hand = vec![
            CardId::from(CARD_WOUND),
            CardId::from(CARD_MARCH),
            CardId::from(CARD_RAGE),
            CardId::from(CARD_SWIFTNESS),
            CardId::from(CARD_STAMINA),
        ];
        state.players[1].pending.active = Some(pending);
        let orig_hand = state.players[1].hand.clone();

        let mut seen_decks = BTreeSet::new();
        for seed in 1..=20u32 {
            let mut rng = RngState::new(seed * 419);
            let det = determinize_state(&state, 0, &mut rng);
            assert_eq!(
                det.players[1].hand, orig_hand,
                "{label}: opponent hand must stay fixed under hand-constrained pending"
            );
            seen_decks.insert(det.players[1].deck.clone());
        }
        assert!(
            seen_decks.len() > 1,
            "{label}: opponent deck must still shuffle while hand is fixed"
        );
    }
}

#[test]
fn interactive_combat_partial_reveals_and_overseer_invariance() {
    let mut config = get_scenario(SCENARIO_FIRST_RECONNAISSANCE_2P).unwrap();
    config.interactive_combat_enabled = true;
    let mut state = create_multiplayer_game(
        606,
        &[Hero::Arythea, Hero::Tovak],
        config,
        SCENARIO_FIRST_RECONNAISSANCE_2P,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 0;

    let tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1));
    execute_enter_combat_entries(
        &mut state,
        0,
        &[CombatEnemyEntry::encounter_only(tok, false)],
        false,
        None,
        EnterCombatOptions::default(),
    )
    .unwrap();
    let enemy_inst = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    let p0_id = state.players[0].id.clone();
    let p1_id = state.players[1].id.clone();

    // 1. RuledOutWhite: observer P0 (not overseer P1) resamples uniformly over [Red, Blue, Green, Gold, Black].
    state.combat.as_deref_mut().unwrap().phase = CombatPhase::RangedSiege;
    state.combat.as_deref_mut().unwrap().interactive_combat = Some(InteractiveCombatState {
        overseer_id: p1_id.clone(),
        target_enemy_instance_id: enemy_inst.clone(),
        selected_color: Some(ManaColor::Green),
        reveal_status: InteractiveCombatRevealStatus::RuledOutWhite,
        bonus_fame_settled: false,
    });
    let orig_p0_client = to_client_state(&state, &p0_id);
    let orig_p0_legal = enumerate_legal_actions(&state, 0);
    let mut seen_rw = BTreeSet::new();
    for seed in 1..=80u32 {
        let mut rng = RngState::new(seed * 199);
        let det = determinize_state(&state, 0, &mut rng);
        let color = det
            .combat
            .as_ref()
            .unwrap()
            .interactive_combat
            .as_ref()
            .unwrap()
            .selected_color
            .unwrap();
        assert_ne!(color, ManaColor::White, "RuledOutWhite must never resample White");
        assert_eq!(to_client_state(&det, &p0_id), orig_p0_client);
        assert_eq!(enumerate_legal_actions(&det, 0).actions, orig_p0_legal.actions);
        seen_rw.insert(color);
    }
    assert_eq!(seen_rw.len(), 5, "RuledOutWhite must cover all 5 non-White colors");

    // 2. Observer == overseer (P1): selected_color must NEVER change under RuledOutWhite.
    for seed in 1..=25u32 {
        let mut rng = RngState::new(seed * 211);
        let det = determinize_state(&state, 1, &mut rng);
        assert_eq!(
            det.combat.as_ref().unwrap().interactive_combat.as_ref().unwrap().selected_color,
            Some(ManaColor::Green),
            "overseer must see their exact chosen die color unchanged"
        );
    }

    // 3. RuledOutRed: observer P0 resamples uniformly over [Blue, Green, Gold, Black], never White or Red.
    state.combat.as_deref_mut().unwrap().phase = CombatPhase::Block;
    state.combat.as_deref_mut().unwrap().interactive_combat = Some(InteractiveCombatState {
        overseer_id: p1_id.clone(),
        target_enemy_instance_id: enemy_inst.clone(),
        selected_color: Some(ManaColor::Blue),
        reveal_status: InteractiveCombatRevealStatus::RuledOutRed,
        bonus_fame_settled: false,
    });
    let orig_p0_block_client = to_client_state(&state, &p0_id);
    let orig_p0_block_legal = enumerate_legal_actions(&state, 0);
    let mut seen_rr = BTreeSet::new();
    for seed in 1..=80u32 {
        let mut rng = RngState::new(seed * 223);
        let det = determinize_state(&state, 0, &mut rng);
        let color = det
            .combat
            .as_ref()
            .unwrap()
            .interactive_combat
            .as_ref()
            .unwrap()
            .selected_color
            .unwrap();
        assert!(!matches!(color, ManaColor::White | ManaColor::Red));
        assert_eq!(to_client_state(&det, &p0_id), orig_p0_block_client);
        assert_eq!(enumerate_legal_actions(&det, 0).actions, orig_p0_block_legal.actions);
        seen_rr.insert(color);
    }
    assert_eq!(seen_rr.len(), 4, "RuledOutRed must cover all 4 non-White/non-Red colors");

    // 4. Revealed: observer P0 must NEVER resample selected_color.
    state.combat.as_deref_mut().unwrap().phase = CombatPhase::Attack;
    state.combat.as_deref_mut().unwrap().interactive_combat = Some(InteractiveCombatState {
        overseer_id: p1_id.clone(),
        target_enemy_instance_id: enemy_inst.clone(),
        selected_color: Some(ManaColor::Blue),
        reveal_status: InteractiveCombatRevealStatus::Revealed,
        bonus_fame_settled: false,
    });
    for seed in 1..=25u32 {
        let mut rng = RngState::new(seed * 229);
        let det = determinize_state(&state, 0, &mut rng);
        assert_eq!(
            det.combat.as_ref().unwrap().interactive_combat.as_ref().unwrap().selected_color,
            Some(ManaColor::Blue),
            "Revealed interactive combat die must never resample"
        );
    }

    // 5. AwaitingSelection (selected_color == None): stays None.
    state.combat.as_deref_mut().unwrap().interactive_combat = Some(InteractiveCombatState {
        overseer_id: p1_id,
        target_enemy_instance_id: enemy_inst,
        selected_color: None,
        reveal_status: InteractiveCombatRevealStatus::AwaitingSelection,
        bonus_fame_settled: false,
    });
    let mut rng = RngState::new(777);
    let det = determinize_state(&state, 0, &mut rng);
    assert_eq!(
        det.combat.as_ref().unwrap().interactive_combat.as_ref().unwrap().selected_color,
        None
    );
}

#[test]
fn pending_volkare_attack_remaps_unrevealed_troop_ids_for_rollout() {
    let mut state = create_solo_game_with_scenario(
        707,
        Hero::Arythea,
        get_scenario(SCENARIO_VOLKARES_RETURN_1P).unwrap(),
        SCENARIO_VOLKARES_RETURN_1P,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    let volkare_pos = state.volkare.as_ref().unwrap().position.unwrap();
    state.players[0].position = Some(volkare_pos);

    let opts = mk_engine::volkare::VolkareAttackOptions::standard(
        &state,
        0,
        VolkareFleeConsequence::None,
    )
    .expect("standard Volkare attack options");
    mk_engine::volkare::initiate_volkare_attack(&mut state, opts).expect("initiate Volkare attack");

    let orig_troops = state.pending_volkare_attack.as_ref().unwrap().troop_token_ids.clone();
    let mut remapped_seen = false;
    for seed in 1..=20u32 {
        let mut rng = RngState::new(seed * 331);
        let mut det = determinize_state(&state, 0, &mut rng);
        let det_troops = det.pending_volkare_attack.as_ref().unwrap().troop_token_ids.clone();
        let army_ids: Vec<EnemyTokenId> = det
            .volkare
            .as_ref()
            .unwrap()
            .army
            .as_ref()
            .unwrap()
            .tokens
            .iter()
            .map(|t| t.token_id.clone())
            .collect();
        assert_eq!(det_troops, army_ids, "pending_volkare_attack troop_token_ids must match resampled army");
        if det_troops != orig_troops {
            remapped_seen = true;
        }

        // Resolving into combat must succeed cleanly with zero troop-validation errors.
        let mut undo = UndoStack::new();
        let legal = enumerate_legal_actions(&det, 0);
        let fight = LegalAction::ResolveVolkareAttack {
            decision: mk_types::legal_action::VolkareAttackDecision::FaceVolkareLimited,
        };
        assert!(legal.actions.contains(&fight));
        apply_legal_action(&mut det, &mut undo, 0, &fight, legal.epoch)
            .expect("entering Volkare combat after determinization must succeed");
        assert!(det.combat.is_some());
    }
    assert!(remapped_seen, "unrevealed Volkare army troops should resample across seeds");
}

#[test]
fn cooperative_assault_remaps_unrevealed_assigned_garrison_tokens_for_city_entry() {
    let mut state = create_multiplayer_game(
        808,
        &[Hero::Arythea, Hero::Tovak],
        get_scenario(SCENARIO_FULL_CONQUEST_2P).unwrap(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
    state.current_player_index = 0;

    let city_coord = HexCoord::new(2, 0);
    let p0_origin = HexCoord::new(1, 0);
    let p1_origin = HexCoord::new(2, -1);
    state.players[0].position = Some(p0_origin);
    state.players[1].position = Some(p1_origin);

    let g1 = state.enemy_tokens.white_draw.remove(0);
    let g2 = state.enemy_tokens.white_draw.remove(0);
    let mut city_hex = HexState {
        coord: city_coord,
        terrain: Terrain::Plains,
        tile_id: TileId::Core7WhiteCity,
        site: Some(Site {
            site_type: SiteType::City,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: Some(BasicManaColor::White),
            mine_color: None,
            deep_mine_colors: None,
        }),
        rampaging_enemies: Default::default(),
        enemies: Default::default(),
        ruins_token: None,
        shield_tokens: Vec::new(),
    };
    city_hex.enemies.push(HexEnemy {
        token_id: g1.clone(),
        color: EnemyColor::White,
        is_revealed: false,
    });
    city_hex.enemies.push(HexEnemy {
        token_id: g2.clone(),
        color: EnemyColor::White,
        is_revealed: false,
    });
    state.map.hexes.insert(city_coord.key(), city_hex);
    state.cities.insert(
        city_coord.key(),
        mk_types::state::CityState {
            color: BasicManaColor::White,
            garrison: Vec::new(),
            level: 5,
            secondary_color: None,
            partner_coord: None,
        },
    );

    mk_engine::cooperative_assault::apply_propose(&mut state, 0, city_coord, &[1], &[(0, 1), (1, 1)])
        .expect("propose coop assault");
    mk_engine::cooperative_assault::apply_respond(&mut state, 1, true).expect("accept coop assault");

    let orig_assigned: Vec<EnemyTokenId> = state
        .cooperative_assault
        .as_ref()
        .unwrap()
        .participants
        .iter()
        .flat_map(|p| p.assigned_garrison_tokens.iter().cloned())
        .collect();

    let mut remapped_seen = false;
    for seed in 1..=20u32 {
        let mut rng = RngState::new(seed * 521);
        let mut det = determinize_state(&state, 0, &mut rng);

        let det_assigned: Vec<EnemyTokenId> = det
            .cooperative_assault
            .as_ref()
            .unwrap()
            .participants
            .iter()
            .flat_map(|p| p.assigned_garrison_tokens.iter().cloned())
            .collect();
        let hex_ids: BTreeSet<EnemyTokenId> = det.map.hexes[&city_coord.key()]
            .enemies
            .iter()
            .map(|e| e.token_id.clone())
            .collect();
        assert_eq!(
            det_assigned.iter().cloned().collect::<BTreeSet<_>>(),
            hex_ids,
            "cooperative_assault assigned_garrison_tokens must match resampled city hex tokens"
        );
        if det_assigned != orig_assigned {
            remapped_seen = true;
        }

        // P0 entering the city must reveal their exact assigned garrison token and enter combat.
        det.players[0].move_points = 4;
        let mut undo = UndoStack::new();
        let legal = enumerate_legal_actions(&det, 0);
        let enter_city = legal
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::Move { target, .. } if *target == city_coord))
            .expect("coop city entry move must be legal")
            .clone();
        apply_legal_action(&mut det, &mut undo, 0, &enter_city, legal.epoch)
            .expect("coop city entry after determinization must succeed");
        let p0_assigned = &det.cooperative_assault.as_ref().unwrap().participants[0].assigned_garrison_tokens[0];
        let revealed_on_hex = det.map.hexes[&city_coord.key()]
            .enemies
            .iter()
            .any(|e| &e.token_id == p0_assigned && e.is_revealed);
        assert!(
            revealed_on_hex,
            "entering city must reveal P0's remapped assigned garrison token on the city hex"
        );
    }
    assert!(remapped_seen, "unrevealed city garrison tokens should resample across seeds");
}

#[test]
fn cooperative_assault_reshuffles_unentered_garrisons_in_daytime_and_multicolor_night() {
    let mut state = create_multiplayer_game(
        909,
        &[Hero::Arythea, Hero::Tovak],
        get_scenario(SCENARIO_FULL_CONQUEST_2P).unwrap(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
    state.current_player_index = 0;

    let city_coord = HexCoord::new(2, 0);
    state.players[0].position = Some(HexCoord::new(1, 0));
    state.players[1].position = Some(HexCoord::new(2, -1));

    let g_white = state.enemy_tokens.white_draw.remove(0);
    let g_violet = state.enemy_tokens.violet_draw.remove(0);
    let mut city_hex = HexState {
        coord: city_coord,
        terrain: Terrain::Plains,
        tile_id: TileId::Core7WhiteCity,
        site: Some(Site {
            site_type: SiteType::City,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: Some(BasicManaColor::White),
            mine_color: None,
            deep_mine_colors: None,
        }),
        rampaging_enemies: Default::default(),
        enemies: Default::default(),
        ruins_token: None,
        shield_tokens: Vec::new(),
    };
    // 1. Daytime: city garrison tokens are revealed (is_revealed == true), yet which
    //    participant faces which token is secret until entry.
    city_hex.enemies.push(HexEnemy {
        token_id: g_white.clone(),
        color: EnemyColor::White,
        is_revealed: true,
    });
    city_hex.enemies.push(HexEnemy {
        token_id: g_violet.clone(),
        color: EnemyColor::Violet,
        is_revealed: true,
    });
    state.map.hexes.insert(city_coord.key(), city_hex);
    state.cities.insert(
        city_coord.key(),
        mk_types::state::CityState {
            color: BasicManaColor::White,
            garrison: Vec::new(),
            level: 5,
            secondary_color: None,
            partner_coord: None,
        },
    );

    mk_engine::cooperative_assault::apply_propose(&mut state, 0, city_coord, &[1], &[(0, 1), (1, 1)])
        .expect("propose daytime coop assault");
    mk_engine::cooperative_assault::apply_respond(&mut state, 1, true).expect("accept");

    let p0_id = state.players[0].id.clone();
    let orig_client = to_client_state(&state, &p0_id);
    let mut daytime_p0_tokens = BTreeSet::new();
    for seed in 1..=30u32 {
        let mut rng = RngState::new(seed * 617);
        let det = determinize_state(&state, 0, &mut rng);
        assert_eq!(to_client_state(&det, &p0_id), orig_client);
        let p0_tok = det.cooperative_assault.as_ref().unwrap().participants[0]
            .assigned_garrison_tokens[0]
            .clone();
        daytime_p0_tokens.insert(p0_tok);
    }
    assert_eq!(
        daytime_p0_tokens.len(),
        2,
        "Daytime revealed garrison tokens must permute across unentered participants"
    );

    // 2. Nighttime multi-color city: unrevealed White + Violet garrison tokens must swap colors
    //    between unentered participants across seeds (not stay locked to each participant's color).
    for enemy in &mut state.map.hexes.get_mut(&city_coord.key()).unwrap().enemies {
        enemy.is_revealed = false;
    }
    let mut night_p0_colors = BTreeSet::new();
    for seed in 1..=30u32 {
        let mut rng = RngState::new(seed * 641);
        let det = determinize_state(&state, 0, &mut rng);
        let p0_tok = &det.cooperative_assault.as_ref().unwrap().participants[0]
            .assigned_garrison_tokens[0];
        let color = get_enemy(&enemy_id_from_token(p0_tok)).unwrap().color;
        night_p0_colors.insert(color_index(color));
    }
    assert_eq!(
        night_p0_colors.len(),
        2,
        "Nighttime multi-color garrison assignments must permute colors across unentered participants"
    );
    assert_ne!(ENEMY_FIRE_MAGES, ENEMY_PROWLERS);
}

#[test]
fn opponent_immediate_spend_mana_keeps_hand_fixed_and_prevents_rollout_deadlock() {
    let mut state = create_multiplayer_game(
        1010,
        &[Hero::Arythea, Hero::Tovak],
        get_scenario(SCENARIO_FIRST_RECONNAISSANCE_2P).unwrap(),
        SCENARIO_FIRST_RECONNAISSANCE_2P,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
    state.current_player_index = 1;

    // Give opponent P1 an Immediate Red mana token (as produced by Arythea's Invocation)
    // and only a single Red-consuming non-combat card (Improvisation) in hand alongside a
    // discardable card; deck has only non-Red cards.
    state.players[1].pure_mana = vec![ManaToken {
        color: ManaColor::Red,
        source: ManaTokenSource::Immediate,
        cannot_power_spells: false,
    }];
    state.players[1].hand = vec![CardId::from(CARD_IMPROVISATION), CardId::from(CARD_WOUND)];
    state.players[1].deck = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_SWIFTNESS),
        CardId::from(CARD_STAMINA),
        CardId::from(CARD_WOUND),
    ];
    let orig_legal_p1 = enumerate_legal_actions(&state, 1);
    assert!(
        !orig_legal_p1.actions.is_empty(),
        "fixture must have at least one legal Red immediate-spend play before determinization"
    );
    let orig_hand = state.players[1].hand.clone();

    let mut seen_decks = BTreeSet::new();
    for seed in 1..=30u32 {
        let mut rng = RngState::new(seed * 709);
        let mut det = determinize_state(&state, 0, &mut rng);

        assert_eq!(
            det.players[1].hand, orig_hand,
            "opponent hand must stay fixed while holding immediate-spend mana"
        );
        seen_decks.insert(det.players[1].deck.clone());

        let legal_p1 = enumerate_legal_actions(&det, 1);
        assert_eq!(
            legal_p1.actions, orig_legal_p1.actions,
            "opponent must retain exact legal immediate-spend actions with zero deadlock"
        );
        let mut undo = UndoStack::new();
        apply_legal_action(&mut det, &mut undo, 1, &legal_p1.actions[0], legal_p1.epoch)
            .expect("executing opponent immediate-spend action after determinization must succeed");
    }
    assert!(seen_decks.len() > 1, "opponent deck must still shuffle");
}

#[test]
fn hidden_drawn_pending_pools_resample_with_source_decks_and_skills() {
    let mut state = create_multiplayer_game(
        1111,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
        get_scenario(SCENARIO_FULL_CONQUEST_2P).unwrap(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;

    // 1. Observer (P0) has an unpromoted DeferredPending::LevelUpRewards (hidden even from self).
    let p0_s1 = state.players[0].remaining_hero_skills.remove(0);
    let p0_s2 = state.players[0].remaining_hero_skills.remove(0);
    let mut p0_drawn = arrayvec::ArrayVec::new();
    p0_drawn.push(p0_s1);
    p0_drawn.push(p0_s2);
    state.players[0]
        .pending
        .deferred
        .push(DeferredPending::LevelUpRewards(vec![PendingLevelUpReward {
            level: 2,
            drawn_skills: p0_drawn,
            phase: LevelUpRewardPhase::SelectSkill,
        }]));

    // 2. Opponent P1 has active LevelUpReward (hidden from P0) and active ArtifactSelection.
    let p1_s1 = state.players[1].remaining_hero_skills.remove(0);
    let p1_s2 = state.players[1].remaining_hero_skills.remove(0);
    let mut p1_drawn = arrayvec::ArrayVec::new();
    p1_drawn.push(p1_s1);
    p1_drawn.push(p1_s2);
    state.players[1].pending.active = Some(ActivePending::LevelUpReward(PendingLevelUpReward {
        level: 2,
        drawn_skills: p1_drawn,
        phase: LevelUpRewardPhase::SelectSkill,
    }));

    // 3. Opponent P2 has active HigherLevelDraft with all 4 hidden drawn pools + legacy
    //    non-empty artifact_deck with artifact_deck_initialized == false.
    state.decks.artifact_deck_initialized = false;
    state.decks.artifact_deck = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_RAGE),
        CardId::from(CARD_SWIFTNESS),
        CardId::from(CARD_STAMINA),
    ];
    let hld_aa = state.decks.advanced_action_deck.remove(0);
    let hld_unit = state.decks.unit_deck.remove(0);
    let hld_spell = state.decks.spell_deck.remove(0);
    let hld_art = state.decks.artifact_deck.remove(0);
    state.players[2].pending.active = Some(ActivePending::HigherLevelDraft(PendingHigherLevelDraft {
        starting_level: 3,
        influence_remaining: 18,
        free_aas_remaining: 1,
        drawn_aas: vec![hld_aa],
        drawn_units: vec![hld_unit],
        drawn_spells: vec![hld_spell],
        drawn_artifacts: vec![hld_art],
        purchased_cards: vec![CardId::from(CARD_FIREBALL)],
    }));

    let p0_id = state.players[0].id.clone();
    let orig_client = to_client_state(&state, &p0_id);

    let mut p0_deferred_skills = BTreeSet::new();
    let mut p1_active_skills = BTreeSet::new();
    let mut p2_hld_aas = BTreeSet::new();
    let mut p2_hld_units = BTreeSet::new();
    let mut p2_hld_spells = BTreeSet::new();
    let mut p2_hld_artifacts = BTreeSet::new();

    for seed in 1..=30u32 {
        let mut rng = RngState::new(seed * 823);
        let det = determinize_state(&state, 0, &mut rng);
        assert_eq!(to_client_state(&det, &p0_id), orig_client);

        if let DeferredPending::LevelUpRewards(rewards) = &det.players[0].pending.deferred[0] {
            p0_deferred_skills.insert(rewards[0].drawn_skills.to_vec());
        }
        if let Some(ActivePending::LevelUpReward(r)) = &det.players[1].pending.active {
            p1_active_skills.insert(r.drawn_skills.to_vec());
        }
        if let Some(ActivePending::HigherLevelDraft(d)) = &det.players[2].pending.active {
            p2_hld_aas.insert(d.drawn_aas.clone());
            p2_hld_units.insert(d.drawn_units.clone());
            p2_hld_spells.insert(d.drawn_spells.clone());
            p2_hld_artifacts.insert(d.drawn_artifacts.clone());
            assert_eq!(
                d.purchased_cards,
                vec![CardId::from(CARD_FIREBALL)],
                "HigherLevelDraft purchased_cards must stay untouched"
            );
        }
    }

    assert!(p0_deferred_skills.len() > 1, "observer deferred LevelUpRewards must resample");
    assert!(p1_active_skills.len() > 1, "opponent active LevelUpReward must resample");
    assert!(p2_hld_aas.len() > 1, "opponent HigherLevelDraft drawn_aas must resample");
    assert!(p2_hld_units.len() > 1, "opponent HigherLevelDraft drawn_units must resample");
    assert!(p2_hld_spells.len() > 1, "opponent HigherLevelDraft drawn_spells must resample");
    assert!(p2_hld_artifacts.len() > 1, "opponent HigherLevelDraft drawn_artifacts must resample");

    // Also test opponent ArtifactSelection.choices pooling with artifact_deck.
    let mut art_choices = arrayvec::ArrayVec::new();
    art_choices.push(state.decks.artifact_deck.remove(0));
    art_choices.push(state.decks.artifact_deck.remove(0));
    state.players[1].pending.active = Some(ActivePending::ArtifactSelection(
        PendingArtifactSelection {
            choices: art_choices,
            keep_count: 1,
        },
    ));
    let mut seen_art_choices = BTreeSet::new();
    for seed in 1..=25u32 {
        let mut rng = RngState::new(seed * 857);
        let det = determinize_state(&state, 0, &mut rng);
        if let Some(ActivePending::ArtifactSelection(sel)) = &det.players[1].pending.active {
            seen_art_choices.insert(sel.choices.to_vec());
        }
    }
    assert!(seen_art_choices.len() > 1, "opponent ArtifactSelection.choices must resample");
}

#[test]
fn determinize_state_is_pointwise_invariant_to_hidden_input_order() {
    let state_a = create_solo_game(42, Hero::Arythea);
    let mut state_b = state_a.clone();

    // Radically scramble every hidden zone while keeping observable state + multisets identical.
    state_b.rng = RngState::new(999_999);
    state_b.players[0].deck.reverse();
    state_b.players[0].remaining_hero_skills.reverse();
    state_b.decks.spell_deck.reverse();
    state_b.decks.advanced_action_deck.reverse();
    state_b.decks.unit_deck.reverse();
    state_b.decks.elite_unit_deck.reverse();
    state_b.decks.artifact_deck.reverse();
    state_b.map.tile_deck.countryside.reverse();
    state_b.map.tile_deck.city_colors.reverse();
    if let Some(ref mut dummy) = state_b.dummy_player {
        dummy.deck.reverse();
    }
    state_b.enemy_tokens.green_draw.reverse();
    state_b.enemy_tokens.brown_draw.reverse();
    state_b.enemy_tokens.red_draw.reverse();
    state_b.enemy_tokens.violet_draw.reverse();
    state_b.enemy_tokens.gray_draw.reverse();
    state_b.enemy_tokens.white_draw.reverse();
    state_b.ruins_tokens.draw.reverse();

    let p0_id = state_a.players[0].id.clone();
    assert_eq!(to_client_state(&state_a, &p0_id), to_client_state(&state_b, &p0_id));

    for seed in [1u32, 7, 1337, 0xDEAD_BEEF] {
        let mut rng_a = RngState::new(seed);
        let mut rng_b = RngState::new(seed);
        let det_a = determinize_state(&state_a, 0, &mut rng_a);
        let det_b = determinize_state(&state_b, 0, &mut rng_b);
        assert_eq!(
            serde_json::to_value(&det_a).unwrap(),
            serde_json::to_value(&det_b).unwrap(),
            "determinize_state must be pointwise identical for seed {seed}"
        );
    }

    // Solo Conquest core tile deck: reversing non-city prefix and city suffix separately
    // must produce identical determinized tile stacks for any matching seed, while
    // preserving fixed-city order and pinned trailing CoreVolkare in scenario-specific modes.
    let solo_a = create_solo_game_with_scenario(
        7,
        Hero::Arythea,
        get_scenario(SCENARIO_SOLO_CONQUEST).unwrap(),
        SCENARIO_SOLO_CONQUEST,
    );
    let split = solo_a
        .map
        .tile_deck
        .core
        .iter()
        .position(|&t| is_city_tile(t))
        .expect("Solo Conquest core deck must contain city tiles");
    assert!(split >= 2 && solo_a.map.tile_deck.core.len() - split >= 2);
    let mut solo_b = solo_a.clone();
    solo_b.map.tile_deck.core[..split].reverse();
    solo_b.map.tile_deck.core[split..].reverse();
    assert_ne!(solo_a.map.tile_deck.core, solo_b.map.tile_deck.core);

    for seed in [11u32, 42, 999] {
        let det_a = determinize_state(&solo_a, 0, &mut RngState::new(seed));
        let det_b = determinize_state(&solo_b, 0, &mut RngState::new(seed));
        assert_eq!(det_a.map.tile_deck.core, det_b.map.tile_deck.core);
    }

    // Fixed city suffix order stays pinned while reversed non-city prefix canonicalizes.
    let mut fixed_a = solo_a.clone();
    fixed_a.scenario_config.fixed_city_tiles = vec![TileId::Core5GreenCity, TileId::Core8RedCity];
    fixed_a.scenario_config.volkare_camp_tile = VolkareCampTileMode::Excluded;
    fixed_a.map.tile_deck.core = vec![
        TileId::Core1,
        TileId::Core2,
        TileId::Core3,
        TileId::Core5GreenCity,
        TileId::Core8RedCity,
    ];
    let mut fixed_b = fixed_a.clone();
    fixed_b.map.tile_deck.core[..3].reverse();
    let det_fa = determinize_state(&fixed_a, 0, &mut RngState::new(77));
    let det_fb = determinize_state(&fixed_b, 0, &mut RngState::new(77));
    assert_eq!(det_fa.map.tile_deck.core, det_fb.map.tile_deck.core);
    assert_eq!(
        &det_fa.map.tile_deck.core[3..],
        &[TileId::Core5GreenCity, TileId::Core8RedCity]
    );

    // CityReplacementFinalChallenge keeps trailing CoreVolkare pinned while canonicalizing
    // non-city prefix and unpinned cities.
    let mut final_a = solo_a;
    final_a.scenario_config.fixed_city_tiles.clear();
    final_a.scenario_config.volkare_camp_tile = VolkareCampTileMode::CityReplacementFinalChallenge;
    final_a.map.tile_deck.core = vec![
        TileId::Core1,
        TileId::Core2,
        TileId::Core5GreenCity,
        TileId::Core8RedCity,
        TileId::CoreVolkare,
    ];
    let mut final_b = final_a.clone();
    final_b.map.tile_deck.core[..2].reverse();
    final_b.map.tile_deck.core[2..4].reverse();
    let det_ca = determinize_state(&final_a, 0, &mut RngState::new(88));
    let det_cb = determinize_state(&final_b, 0, &mut RngState::new(88));
    assert_eq!(det_ca.map.tile_deck.core, det_cb.map.tile_deck.core);
    assert_eq!(det_ca.map.tile_deck.core.last(), Some(&TileId::CoreVolkare));
}

fn make_coop_city_adjacency_state(
    p1_hand: Vec<CardId>,
    p1_deck: Vec<CardId>,
    p1_token_flipped: bool,
) -> GameState {
    let mut state = create_multiplayer_game(
        42,
        &[Hero::Tovak, Hero::Arythea],
        get_scenario(SCENARIO_FULL_CONQUEST_2P).unwrap(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
    state.current_player_index = 0;

    let city_coord = HexCoord::new(1, 0);
    let p0_coord = HexCoord::new(0, 0);
    let p1_coord = HexCoord::new(1, -1);

    let mut defenders = arrayvec::ArrayVec::new();
    defenders.push(HexEnemy {
        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_GUARDSMEN, 1)),
        color: EnemyColor::Gray,
        is_revealed: true,
    });
    defenders.push(HexEnemy {
        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_FIRE_MAGES, 1)),
        color: EnemyColor::Violet,
        is_revealed: true,
    });

    for (coord, site, enemies) in [
        (
            city_coord,
            Some(Site {
                site_type: SiteType::City,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: Some(BasicManaColor::Blue),
                mine_color: None,
                deep_mine_colors: None,
            }),
            defenders,
        ),
        (p0_coord, None, arrayvec::ArrayVec::new()),
        (p1_coord, None, arrayvec::ArrayVec::new()),
    ] {
        state.map.hexes.insert(
            coord.key(),
            HexState {
                coord,
                terrain: Terrain::Plains,
                tile_id: TileId::Core6BlueCity,
                site,
                rampaging_enemies: arrayvec::ArrayVec::new(),
                enemies,
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
    }
    state.cities.insert(
        city_coord.key(),
        mk_types::state::CityState {
            color: BasicManaColor::Blue,
            garrison: Vec::new(),
            level: 5,
            secondary_color: None,
            partner_coord: None,
        },
    );

    state.players[0].position = Some(p0_coord);
    state.players[1].position = Some(p1_coord);
    state.players[1].hand = p1_hand;
    state.players[1].deck = p1_deck;
    state.players[1].discard.clear();
    if p1_token_flipped {
        state.players[1]
            .flags
            .insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);
    } else {
        state.players[1]
            .flags
            .remove(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);
    }
    state
}

#[test]
fn coop_city_assault_all_wounds_opponent_does_not_inject_proposal() {
    let mut all_wounds_state = make_coop_city_adjacency_state(
        vec![CardId::from(CARD_WOUND), CardId::from(CARD_WOUND)],
        vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_WOUND),
            CardId::from(CARD_RAGE),
            CardId::from(CARD_STAMINA),
        ],
        false,
    );
    all_wounds_state.players[1].tactic_state.sparing_power_stored =
        vec![CardId::from(CARD_SWIFTNESS)];

    let p0_id = all_wounds_state.players[0].id.clone();
    let base_client = to_client_state(&all_wounds_state, &p0_id);
    let base_legal = enumerate_legal_actions(&all_wounds_state, 0).actions;
    assert!(
        !base_legal
            .iter()
            .any(|a| matches!(a, LegalAction::ProposeCooperativeAssault { .. })),
        "precondition: all-Wounds ally omits ProposeCooperativeAssault"
    );

    // Pointwise-invariant twin with scrambled deck + sparing_power_stored order.
    let mut scrambled_state = all_wounds_state.clone();
    scrambled_state.players[1].deck = vec![
        CardId::from(CARD_SWIFTNESS),
        CardId::from(CARD_STAMINA),
        CardId::from(CARD_RAGE),
        CardId::from(CARD_MARCH),
    ];
    scrambled_state.players[1].tactic_state.sparing_power_stored = vec![CardId::from(CARD_WOUND)];
    assert_eq!(to_client_state(&scrambled_state, &p0_id), base_client);

    let mut seen_decks = BTreeSet::new();
    let mut seen_sparing = BTreeSet::new();
    for seed in 1u32..=32 {
        let det = determinize_state(&all_wounds_state, 0, &mut RngState::new(seed));
        let det_scrambled = determinize_state(&scrambled_state, 0, &mut RngState::new(seed));
        assert_eq!(to_client_state(&det, &p0_id), base_client, "seed {seed}");
        assert_eq!(
            enumerate_legal_actions(&det, 0).actions,
            base_legal,
            "all-Wounds direction seed {seed}: must not inject ProposeCooperativeAssault"
        );
        assert_component_conservation(&all_wounds_state, &det, 0, "all-Wounds direction");
        assert_eq!(
            serde_json::to_value(&det).unwrap(),
            serde_json::to_value(&det_scrambled).unwrap(),
            "all-Wounds direction seed {seed}: must be pointwise invariant to deck/sparing order"
        );
        seen_decks.insert(det.players[1].deck.clone());
        seen_sparing.insert(det.players[1].tactic_state.sparing_power_stored.clone());
    }
    assert!(
        seen_decks.len() > 1,
        "opponent deck must still shuffle while all-Wounds hand stays Wound-only"
    );
    assert!(
        seen_sparing.len() > 1,
        "opponent sparing_power_stored must still resample with deck"
    );
}

#[test]
fn coop_city_assault_non_wound_opponent_does_not_drop_proposal() {
    let mut non_wound_state = make_coop_city_adjacency_state(
        vec![CardId::from(CARD_MARCH), CardId::from(CARD_WOUND)],
        vec![
            CardId::from(CARD_WOUND),
            CardId::from(CARD_WOUND),
            CardId::from(CARD_WOUND),
            CardId::from(CARD_RAGE),
        ],
        false,
    );
    non_wound_state.players[1].tactic_state.sparing_power_stored = vec![CardId::from(CARD_WOUND)];

    let p0_id = non_wound_state.players[0].id.clone();
    let base_client = to_client_state(&non_wound_state, &p0_id);
    let base_legal = enumerate_legal_actions(&non_wound_state, 0).actions;
    let proposal_action = base_legal
        .iter()
        .find(|a| matches!(a, LegalAction::ProposeCooperativeAssault { .. }))
        .expect("precondition: ally with non-Wound enables ProposeCooperativeAssault")
        .clone();

    // Pointwise-invariant twin: identical hidden multiset and has_non_wound == true,
    // but completely different initial split across hand / deck / sparing_power_stored.
    let mut reordered_state = non_wound_state.clone();
    reordered_state.players[1].hand = vec![CardId::from(CARD_RAGE), CardId::from(CARD_MARCH)];
    reordered_state.players[1].deck = vec![
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
    ];
    reordered_state.players[1].tactic_state.sparing_power_stored = vec![CardId::from(CARD_WOUND)];
    assert_eq!(to_client_state(&reordered_state, &p0_id), base_client);
    assert_eq!(enumerate_legal_actions(&reordered_state, 0).actions, base_legal);

    let mut seen_hands = BTreeSet::new();
    let mut seen_decks = BTreeSet::new();
    let mut seen_sparing = BTreeSet::new();
    let mut saw_two_non_wounds_in_hand = false;
    let mut saw_rage_in_hand = false;
    for seed in 1u32..=96 {
        let mut det = determinize_state(&non_wound_state, 0, &mut RngState::new(seed));
        let det_reordered = determinize_state(&reordered_state, 0, &mut RngState::new(seed));
        assert_eq!(to_client_state(&det, &p0_id), base_client, "seed {seed}");
        let det_legal = enumerate_legal_actions(&det, 0);
        assert_eq!(
            det_legal.actions, base_legal,
            "non-Wound direction seed {seed}: must not drop ProposeCooperativeAssault"
        );
        assert_component_conservation(&non_wound_state, &det, 0, "non-Wound direction");
        assert_eq!(
            serde_json::to_value(&det).unwrap(),
            serde_json::to_value(&det_reordered).unwrap(),
            "non-Wound direction seed {seed}: must be pointwise invariant to hidden card partition"
        );

        let non_wound_in_hand = det.players[1]
            .hand
            .iter()
            .filter(|c| c.as_str() != CARD_WOUND)
            .count();
        assert!(non_wound_in_hand >= 1, "seed {seed}: hand must keep >= 1 non-Wound");
        if non_wound_in_hand == 2 {
            saw_two_non_wounds_in_hand = true;
        }
        if det.players[1].hand.iter().any(|c| c.as_str() == CARD_RAGE) {
            saw_rage_in_hand = true;
        }
        seen_hands.insert(det.players[1].hand.clone());
        seen_decks.insert(det.players[1].deck.clone());
        seen_sparing.insert(det.players[1].tactic_state.sparing_power_stored.clone());

        // Root ProposeCooperativeAssault action must execute cleanly on the determinized world.
        let mut undo = UndoStack::new();
        apply_legal_action(&mut det, &mut undo, 0, &proposal_action, det_legal.epoch)
            .unwrap_or_else(|e| {
                panic!("seed {seed}: ProposeCooperativeAssault failed on determinized world: {e:?}")
            });
        assert!(det.pending_cooperative_assault.is_some());
    }
    assert!(
        seen_hands.len() > 2,
        "opponent hand must still resample across multiple valid non-Wound hands"
    );
    assert!(saw_rage_in_hand, "deck non-Wounds must be able to resample into hand");
    assert!(
        saw_two_non_wounds_in_hand,
        "conditioned hypergeometric sampling should still sample 0-Wound hands when possible"
    );
    assert!(seen_decks.len() > 1, "opponent deck must still resample");
    assert!(seen_sparing.len() > 1, "opponent sparing_power_stored must still resample");
}

fn make_volkare_coop_adjacency_state(
    p1_hand: Vec<CardId>,
    p1_deck: Vec<CardId>,
    p1_token_flipped: bool,
) -> GameState {
    let mut state = create_multiplayer_game(
        42,
        &[Hero::Tovak, Hero::Arythea],
        get_scenario(SCENARIO_VOLKARES_RETURN_2P).unwrap(),
        SCENARIO_VOLKARES_RETURN_2P,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
    state.current_player_index = 0;

    let volkare_coord = state.volkare.as_ref().unwrap().position.unwrap();
    let neighbors = volkare_coord.neighbors();
    let p0_coord = neighbors[0];
    let p1_coord = neighbors[1];
    for coord in [p0_coord, p1_coord] {
        state.map.hexes.entry(coord.key()).or_insert(HexState {
            coord,
            terrain: Terrain::Plains,
            tile_id: TileId::Countryside1,
            site: None,
            rampaging_enemies: arrayvec::ArrayVec::new(),
            enemies: arrayvec::ArrayVec::new(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        });
    }

    state.players[0].position = Some(p0_coord);
    state.players[1].position = Some(p1_coord);
    state.players[1].hand = p1_hand;
    state.players[1].deck = p1_deck;
    state.players[1].discard.clear();
    if p1_token_flipped {
        state.players[1]
            .flags
            .insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);
    } else {
        state.players[1]
            .flags
            .remove(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);
    }
    state
}

#[test]
fn coop_volkare_assault_preserves_opponent_has_non_wound_both_directions() {
    let all_wounds_state = make_volkare_coop_adjacency_state(
        vec![CardId::from(CARD_WOUND), CardId::from(CARD_WOUND)],
        vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_RAGE),
            CardId::from(CARD_STAMINA),
            CardId::from(CARD_SWIFTNESS),
        ],
        false,
    );
    let p0_id = all_wounds_state.players[0].id.clone();
    let base_client_wounds = to_client_state(&all_wounds_state, &p0_id);
    let base_legal_wounds = enumerate_legal_actions(&all_wounds_state, 0).actions;
    assert!(
        !base_legal_wounds
            .iter()
            .any(|a| matches!(a, LegalAction::ProposeVolkareCoop { .. })),
        "precondition: all-Wounds ally omits ProposeVolkareCoop"
    );

    let mut wounds_decks = BTreeSet::new();
    for seed in 1u32..=32 {
        let det = determinize_state(&all_wounds_state, 0, &mut RngState::new(seed));
        assert_eq!(to_client_state(&det, &p0_id), base_client_wounds, "seed {seed}");
        assert_eq!(
            enumerate_legal_actions(&det, 0).actions,
            base_legal_wounds,
            "Volkare all-Wounds seed {seed}: must not inject ProposeVolkareCoop"
        );
        assert_component_conservation(&all_wounds_state, &det, 0, "Volkare all-Wounds");
        wounds_decks.insert(det.players[1].deck.clone());
    }
    assert!(wounds_decks.len() > 1, "Volkare all-Wounds opponent deck must still shuffle");

    let non_wound_state = make_volkare_coop_adjacency_state(
        vec![CardId::from(CARD_MARCH), CardId::from(CARD_WOUND)],
        vec![
            CardId::from(CARD_WOUND),
            CardId::from(CARD_WOUND),
            CardId::from(CARD_WOUND),
            CardId::from(CARD_RAGE),
        ],
        false,
    );
    let base_client_non_wound = to_client_state(&non_wound_state, &p0_id);
    let base_legal_non_wound = enumerate_legal_actions(&non_wound_state, 0).actions;
    assert!(
        base_legal_non_wound
            .iter()
            .any(|a| matches!(a, LegalAction::ProposeVolkareCoop { .. })),
        "precondition: ally with non-Wound enables ProposeVolkareCoop"
    );

    let mut non_wound_hands = BTreeSet::new();
    for seed in 1u32..=32 {
        let det = determinize_state(&non_wound_state, 0, &mut RngState::new(seed));
        assert_eq!(to_client_state(&det, &p0_id), base_client_non_wound, "seed {seed}");
        assert_eq!(
            enumerate_legal_actions(&det, 0).actions,
            base_legal_non_wound,
            "Volkare non-Wound seed {seed}: must not drop ProposeVolkareCoop"
        );
        assert_component_conservation(&non_wound_state, &det, 0, "Volkare non-Wound");
        non_wound_hands.insert(det.players[1].hand.clone());
    }
    assert!(non_wound_hands.len() > 1, "Volkare non-Wound opponent hand must still resample");
}

#[test]
fn coop_faction_leader_assault_preserves_opponent_has_non_wound_with_zero_escorts() {
    let mut state = create_multiplayer_game(
        42,
        &[Hero::Tovak, Hero::Arythea],
        get_scenario(SCENARIO_LIFE_AND_DEATH_COMPETITIVE_2P).unwrap(),
        SCENARIO_LIFE_AND_DEATH_COMPETITIVE_2P,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
    state.current_player_index = 0;

    let leader_coord = HexCoord::new(1, 0);
    let p0_coord = HexCoord::new(0, 0);
    let p1_coord = HexCoord::new(1, -1);
    for coord in [leader_coord, p0_coord, p1_coord] {
        state.map.hexes.insert(
            coord.key(),
            HexState {
                coord,
                terrain: Terrain::Plains,
                tile_id: TileId::Countryside1,
                site: None,
                rampaging_enemies: arrayvec::ArrayVec::new(),
                enemies: arrayvec::ArrayVec::new(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
    }
    // Active Faction Leader on a hex with zero escort enemy tokens (min_share == 0).
    state.faction_leaders.insert(
        Faction::DarkCrusaders,
        mk_types::state::FactionLeaderState {
            faction: Faction::DarkCrusaders,
            initial_level: 3,
            current_level: 3,
            marked_levels: BTreeMap::new(),
            position: Some(leader_coord),
            defeated: false,
        },
    );
    state.players[0].position = Some(p0_coord);
    state.players[1].position = Some(p1_coord);
    state.players[1].discard.clear();
    let p0_id = state.players[0].id.clone();

    // Direction 1: all-Wounds ally omits ProposeCooperativeAssault on 0-escort Faction Leader.
    let mut all_wounds = state.clone();
    all_wounds.players[1].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_WOUND)];
    all_wounds.players[1].deck = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_RAGE),
        CardId::from(CARD_STAMINA),
    ];
    let base_wounds_legal = enumerate_legal_actions(&all_wounds, 0).actions;
    assert!(!base_wounds_legal
        .iter()
        .any(|a| matches!(a, LegalAction::ProposeCooperativeAssault { .. })));

    for seed in 1u32..=24 {
        let det = determinize_state(&all_wounds, 0, &mut RngState::new(seed));
        assert_eq!(to_client_state(&det, &p0_id), to_client_state(&all_wounds, &p0_id));
        assert_eq!(enumerate_legal_actions(&det, 0).actions, base_wounds_legal);
    }

    // Direction 2: non-Wound ally retains ProposeCooperativeAssault on 0-escort Faction Leader.
    let mut non_wound = state;
    non_wound.players[1].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_WOUND)];
    non_wound.players[1].deck = vec![
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_RAGE),
    ];
    let base_non_wound_legal = enumerate_legal_actions(&non_wound, 0).actions;
    assert!(base_non_wound_legal
        .iter()
        .any(|a| matches!(a, LegalAction::ProposeCooperativeAssault { .. })));

    for seed in 1u32..=24 {
        let det = determinize_state(&non_wound, 0, &mut RngState::new(seed));
        assert_eq!(to_client_state(&det, &p0_id), to_client_state(&non_wound, &p0_id));
        assert_eq!(enumerate_legal_actions(&det, 0).actions, base_non_wound_legal);
    }
}

#[test]
fn control_coop_determinize_resamples_freely_when_ally_token_flipped() {
    let state = make_coop_city_adjacency_state(
        vec![CardId::from(CARD_WOUND), CardId::from(CARD_WOUND)],
        vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_RAGE),
            CardId::from(CARD_STAMINA),
            CardId::from(CARD_SWIFTNESS),
        ],
        true, // ONE variable changed: public Round Order token is flipped
    );
    let p0_id = state.players[0].id.clone();
    let base_client = to_client_state(&state, &p0_id);
    let base_legal = enumerate_legal_actions(&state, 0).actions;
    assert!(
        !base_legal
            .iter()
            .any(|a| matches!(a, LegalAction::ProposeCooperativeAssault { .. })),
        "flipped ally should not be eligible"
    );

    let mut sampled_non_wound_hand = false;
    for seed in 1u32..=32 {
        let det = determinize_state(&state, 0, &mut RngState::new(seed));
        assert_eq!(to_client_state(&det, &p0_id), base_client, "seed {seed}");
        assert_eq!(enumerate_legal_actions(&det, 0).actions, base_legal, "seed {seed}");
        assert_component_conservation(&state, &det, 0, "flipped control");
        if det.players[1].hand.iter().any(|c| c.as_str() != CARD_WOUND) {
            sampled_non_wound_hand = true;
        }
    }
    assert!(
        sampled_non_wound_hand,
        "flipped ally's hidden has_non_wound is unobservable and must NOT be over-constrained"
    );
}

#[test]
fn control_coop_determinize_does_not_over_constrain_unrelated_or_single_defender_city() {
    // 1. 3P Full Cooperation: P1 is adjacent (all Wounds -> constrained),
    //    P2 is not adjacent (all Wounds -> NOT constrained).
    let mut state_3p = create_multiplayer_game(
        42,
        &[Hero::Tovak, Hero::Arythea, Hero::Goldyx],
        get_scenario(SCENARIO_FULL_COOPERATION_3P).unwrap(),
        SCENARIO_FULL_COOPERATION_3P,
    );
    place_initial_tiles(&mut state_3p);
    state_3p.round_phase = RoundPhase::PlayerTurns;
    state_3p.turn_order = vec![
        state_3p.players[0].id.clone(),
        state_3p.players[1].id.clone(),
        state_3p.players[2].id.clone(),
    ];
    state_3p.current_player_index = 0;

    let city_coord = HexCoord::new(1, 0);
    let p0_coord = HexCoord::new(0, 0);
    let p1_coord = HexCoord::new(1, -1);
    let p2_far_coord = HexCoord::new(-2, 0);

    let mut defenders = arrayvec::ArrayVec::new();
    defenders.push(HexEnemy {
        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_GUARDSMEN, 1)),
        color: EnemyColor::Gray,
        is_revealed: true,
    });
    defenders.push(HexEnemy {
        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_FIRE_MAGES, 1)),
        color: EnemyColor::Violet,
        is_revealed: true,
    });
    for (coord, site, enemies) in [
        (
            city_coord,
            Some(Site {
                site_type: SiteType::City,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: Some(BasicManaColor::Blue),
                mine_color: None,
                deep_mine_colors: None,
            }),
            defenders,
        ),
        (p0_coord, None, arrayvec::ArrayVec::new()),
        (p1_coord, None, arrayvec::ArrayVec::new()),
        (p2_far_coord, None, arrayvec::ArrayVec::new()),
    ] {
        state_3p.map.hexes.insert(
            coord.key(),
            HexState {
                coord,
                terrain: Terrain::Plains,
                tile_id: TileId::Core6BlueCity,
                site,
                rampaging_enemies: arrayvec::ArrayVec::new(),
                enemies,
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
    }
    state_3p.cities.insert(
        city_coord.key(),
        mk_types::state::CityState {
            color: BasicManaColor::Blue,
            garrison: Vec::new(),
            level: 5,
            secondary_color: None,
            partner_coord: None,
        },
    );
    state_3p.players[0].position = Some(p0_coord);
    state_3p.players[1].position = Some(p1_coord);
    state_3p.players[2].position = Some(p2_far_coord);
    for idx in [1, 2] {
        state_3p.players[idx].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_WOUND)];
        state_3p.players[idx].deck = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_RAGE),
            CardId::from(CARD_STAMINA),
            CardId::from(CARD_SWIFTNESS),
        ];
        state_3p.players[idx].discard.clear();
    }

    let p0_id = state_3p.players[0].id.clone();
    let base_legal_3p = enumerate_legal_actions(&state_3p, 0).actions;
    let mut p2_sampled_non_wound = false;
    for seed in 1u32..=32 {
        let det = determinize_state(&state_3p, 0, &mut RngState::new(seed));
        assert_eq!(to_client_state(&det, &p0_id), to_client_state(&state_3p, &p0_id));
        assert_eq!(enumerate_legal_actions(&det, 0).actions, base_legal_3p);
        assert!(
            det.players[1].hand.iter().all(|c| c.as_str() == CARD_WOUND),
            "adjacent P1 must remain all-Wounds"
        );
        if det.players[2].hand.iter().any(|c| c.as_str() != CARD_WOUND) {
            p2_sampled_non_wound = true;
        }
    }
    assert!(
        p2_sampled_non_wound,
        "non-adjacent P2 must resample freely without leaking has_non_wound"
    );

    // 2. Single-defender City: cannot be cooperatively assaulted (min_share = 1, garrison = 1 < 2),
    //    so adjacent unflipped P1's has_non_wound is unobservable and must resample freely.
    let mut single_defender = make_coop_city_adjacency_state(
        vec![CardId::from(CARD_WOUND), CardId::from(CARD_WOUND)],
        vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_RAGE),
            CardId::from(CARD_STAMINA),
            CardId::from(CARD_SWIFTNESS),
        ],
        false,
    );
    single_defender
        .map
        .hexes
        .get_mut(&city_coord.key())
        .unwrap()
        .enemies
        .truncate(1);
    let base_single_legal = enumerate_legal_actions(&single_defender, 0).actions;
    assert!(!base_single_legal
        .iter()
        .any(|a| matches!(a, LegalAction::ProposeCooperativeAssault { .. })));

    let mut single_sampled_non_wound = false;
    for seed in 1u32..=32 {
        let det = determinize_state(&single_defender, 0, &mut RngState::new(seed));
        assert_eq!(enumerate_legal_actions(&det, 0).actions, base_single_legal);
        if det.players[1].hand.iter().any(|c| c.as_str() != CARD_WOUND) {
            single_sampled_non_wound = true;
        }
    }
    assert!(
        single_sampled_non_wound,
        "single-defender City cannot be cooperatively assaulted; ally hand must resample freely"
    );
}
