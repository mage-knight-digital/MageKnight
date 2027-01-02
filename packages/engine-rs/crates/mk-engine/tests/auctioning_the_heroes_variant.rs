//! Integration tests for the Auctioning the Heroes variant (`#475`).

use mk_data::enemies::ENEMY_CURSED_HAGS;
use mk_data::scenarios::{
    blitz_conquest_2p, dungeon_lords_2p, first_reconnaissance_2p, full_conquest_2p,
    full_conquest_3p, full_conquest_4p, full_conquest_5p, SCENARIO_BLITZ_CONQUEST_2P,
    SCENARIO_DUNGEON_LORDS_2P, SCENARIO_FIRST_RECONNAISSANCE_2P, SCENARIO_FULL_CONQUEST_2P,
    SCENARIO_FULL_CONQUEST_3P, SCENARIO_FULL_CONQUEST_4P, SCENARIO_FULL_CONQUEST_5P,
};
use mk_engine::action_pipeline::{apply_checked_action, apply_legal_action};
use mk_engine::client_state::to_client_state;
use mk_engine::end_turn::end_turn;
use mk_engine::fame::award_fame;
use mk_engine::hero_auction::{MAX_AUCTION_BID, MAX_AUCTION_RAISE_WINDOW};
use mk_engine::legal_actions::{
    active_player_id, enumerate_legal_actions_with_undo, interactive_player_id,
};
use mk_engine::scoring::calculate_final_scores;
use mk_engine::setup::{
    create_multiplayer_auction_game, create_multiplayer_game, place_initial_tiles,
    try_create_multiplayer_auction_game,
};
use mk_engine::undo::UndoStack;
use mk_types::enums::{
    CombatContext, CombatPhase, CombatType, GamePhase, Hero, RoundPhase, SiteType, Terrain, TileId,
};
use mk_types::events::GameEvent;
use mk_types::hex::HexCoord;
use mk_types::ids::{CombatInstanceId, EnemyId, EnemyTokenId, PlayerId};
use mk_types::legal_action::LegalAction;
use mk_types::scoring::{
    AchievementMode, AchievementsConfig, BaseScoreMode, ExpansionId, ScenarioScoringConfig,
};
use mk_types::state::{
    CombatEnemy, CombatEnemyOrigin, CombatState, GameState, HeroAuctionSubPhase, HexState,
    PlayerFlags, Site,
};

fn player_idx(state: &GameState, id: &PlayerId) -> usize {
    state
        .players
        .iter()
        .position(|p| &p.id == id)
        .expect("player must exist")
}

fn act(state: &mut GameState, undo: &mut UndoStack, pid: &PlayerId, action: LegalAction) -> Vec<GameEvent> {
    let idx = player_idx(state, pid);
    let epoch = state.action_epoch;
    let res = apply_checked_action(state, undo, idx, &action, epoch)
        .unwrap_or_else(|e| panic!("expected {action:?} by {pid:?} to succeed, got {e:?}"));
    assert!(!undo.can_undo(), "auction action {action:?} must be irreversible");
    res.events
}

fn assert_only_actor_has_legal_actions(state: &GameState, undo: &UndoStack, expected_actor: &PlayerId) {
    assert_eq!(active_player_id(state), Some(expected_actor));
    assert_eq!(interactive_player_id(state), Some(expected_actor));
    for (idx, p) in state.players.iter().enumerate() {
        let actions = enumerate_legal_actions_with_undo(state, idx, undo).actions;
        if &p.id == expected_actor {
            assert!(!actions.is_empty(), "actor {expected_actor:?} must have legal actions");
        } else {
            assert!(
                actions.is_empty(),
                "non-actor {:?} must have no legal actions during Setup, got {actions:?}",
                p.id
            );
        }
    }
}

#[test]
fn rejects_solo_and_insufficient_hero_pool_for_5p() {
    let solo_err = try_create_multiplayer_auction_game(
        1,
        1,
        full_conquest_2p(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    assert!(solo_err.is_err(), "1-player auction must be rejected");

    let mut base_5p_cfg = full_conquest_5p();
    base_5p_cfg.enabled_expansions.clear();
    let base_5p_err = try_create_multiplayer_auction_game(
        1,
        5,
        base_5p_cfg,
        SCENARIO_FULL_CONQUEST_5P,
    );
    assert!(base_5p_err.is_err(), "5P auction without expansions (only 4 heroes) must be rejected");

    let mut exp_5p_cfg = full_conquest_5p();
    exp_5p_cfg.enabled_expansions.push(ExpansionId::LostLegion);
    let ok = try_create_multiplayer_auction_game(
        1,
        5,
        exp_5p_cfg,
        SCENARIO_FULL_CONQUEST_5P,
    );
    assert!(ok.is_ok(), "5P auction with Lost Legion (5 heroes) must succeed");
}

#[test]
fn two_player_all_agree_and_single_remaining_auto_win() {
    let mut state = create_multiplayer_auction_game(
        42,
        2,
        full_conquest_2p(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    let mut undo = UndoStack::new();
    let order = state.hero_auction.as_ref().unwrap().selection_order.clone();
    assert_eq!(state.phase, GamePhase::Setup);
    assert_eq!(order.len(), 2);

    let p0 = &order[0];
    let p1 = &order[1];
    assert_only_actor_has_legal_actions(&state, &undo, p0);

    // P0 picks Arythea -> ChallengeCheck for P1
    let pick_events = act(&mut state, &mut undo, p0, LegalAction::PickAuctionHero { hero: Hero::Arythea });
    assert!(pick_events.iter().any(|e| matches!(e, GameEvent::HeroAuctionPicked { player_id, hero: Hero::Arythea } if player_id == p0)));
    assert_only_actor_has_legal_actions(&state, &undo, p1);

    // P1 agrees -> P0 wins Arythea for 0 Fame, P1 is now the sole remaining player
    let pass_events = act(&mut state, &mut undo, p1, LegalAction::PassHeroAuction);
    assert!(pass_events.iter().any(|e| matches!(e, GameEvent::HeroAuctionWon { player_id, hero: Hero::Arythea, fame_paid: 0 } if player_id == p0)));
    assert_eq!(state.players[player_idx(&state, p0)].hero, Hero::Arythea);
    assert_eq!(state.players[player_idx(&state, p0)].hand.len(), 5);
    assert_eq!(state.players[player_idx(&state, p0)].deck.len(), 11);
    assert_eq!(state.players[player_idx(&state, p0)].fame, 0);

    // P1 picks Tovak -> immediate auto-win (0 Fame) and transition to Round 1 TacticsSelection
    let last_events = act(&mut state, &mut undo, p1, LegalAction::PickAuctionHero { hero: Hero::Tovak });
    assert!(last_events.iter().any(|e| matches!(e, GameEvent::HeroAuctionWon { player_id, hero: Hero::Tovak, fame_paid: 0 } if player_id == p1)));
    assert!(last_events.iter().any(|e| matches!(e, GameEvent::TurnStarted { player_id, round: 1, .. } if player_id == p1)));
    assert_eq!(state.phase, GamePhase::Round);
    assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
    assert!(state.hero_auction.is_none());
    assert_eq!(state.tactics_selection_order, vec![p1.clone(), p0.clone()]);
    assert_eq!(state.current_tactic_selector.as_ref(), Some(p1));
}

#[test]
fn three_player_picker_loses_and_picks_again_and_tiebreaker_flips_mid_auction() {
    let mut state = create_multiplayer_auction_game(
        7,
        3,
        full_conquest_3p(),
        SCENARIO_FULL_CONQUEST_3P,
    );
    let mut undo = UndoStack::new();
    let order = state.hero_auction.as_ref().unwrap().selection_order.clone();
    let p_a = order[0].clone();
    let p_b = order[1].clone();
    let p_c = order[2].clone();

    // P_A picks Arythea -> ChallengeCheck: [P_B, P_C]
    act(&mut state, &mut undo, &p_a, LegalAction::PickAuctionHero { hero: Hero::Arythea });
    // P_B agrees -> ChallengeCheck: [P_C]
    act(&mut state, &mut undo, &p_b, LegalAction::PassHeroAuction);
    // P_C bids 2 -> Bidding: [P_A, P_B] (picker responds first!)
    act(&mut state, &mut undo, &p_c, LegalAction::BidHeroAuction { fame: 2 });

    let view_a = to_client_state(&state, &p_a);
    let auc_a = view_a.hero_auction.expect("auction visible");
    assert_eq!(auc_a.sub_phase, HeroAuctionSubPhase::Bidding);
    assert_eq!(auc_a.current_actor_id.as_ref(), Some(&p_a));
    assert_eq!(auc_a.min_bid, Some(2));
    assert!(auc_a.can_match, "P_A (rank 0) may match P_C (rank 2)");

    // P_A raises to 3 (not match) -> awaiting [P_B, P_C]; neither may match P_A (rank 0)
    act(&mut state, &mut undo, &p_a, LegalAction::BidHeroAuction { fame: 3 });
    let view_b = to_client_state(&state, &p_b);
    let auc_b = view_b.hero_auction.expect("auction visible");
    assert_eq!(auc_b.current_actor_id.as_ref(), Some(&p_b));
    assert_eq!(auc_b.min_bid, Some(4));
    assert!(!auc_b.can_match, "P_B (rank 1) cannot match P_A (rank 0)");
    let b_actions = enumerate_legal_actions_with_undo(&state, player_idx(&state, &p_b), &undo).actions;
    assert!(!b_actions.contains(&LegalAction::BidHeroAuction { fame: 3 }));
    assert!(b_actions.contains(&LegalAction::BidHeroAuction { fame: 4 }));

    // P_B raises to 4 -> awaiting [P_C, P_A]
    act(&mut state, &mut undo, &p_b, LegalAction::BidHeroAuction { fame: 4 });
    // P_C (rank 2 > rank 1) cannot match 4, must bid >= 5
    let c_actions = enumerate_legal_actions_with_undo(&state, player_idx(&state, &p_c), &undo).actions;
    assert!(!c_actions.contains(&LegalAction::BidHeroAuction { fame: 4 }));
    assert!(c_actions.contains(&LegalAction::BidHeroAuction { fame: 5 }));
    act(&mut state, &mut undo, &p_c, LegalAction::BidHeroAuction { fame: 5 });

    // P_A (rank 0 < rank 2) CAN match 5!
    let view_a2 = to_client_state(&state, &p_a);
    let auc_a2 = view_a2.hero_auction.expect("auction visible");
    assert_eq!(auc_a2.min_bid, Some(5));
    assert!(auc_a2.can_match);
    act(&mut state, &mut undo, &p_a, LegalAction::BidHeroAuction { fame: 5 });

    // Now P_A holds 5; P_B passes (folds), P_C raises to 6 (must beat 5!)
    act(&mut state, &mut undo, &p_b, LegalAction::PassHeroAuction);
    let c_actions2 = enumerate_legal_actions_with_undo(&state, player_idx(&state, &p_c), &undo).actions;
    assert!(!c_actions2.contains(&LegalAction::BidHeroAuction { fame: 5 }));
    assert!(c_actions2.contains(&LegalAction::BidHeroAuction { fame: 6 }));
    act(&mut state, &mut undo, &p_c, LegalAction::BidHeroAuction { fame: 6 });

    // P_A gives up -> P_C wins Arythea for 6 Fame! P_A loses 0 Fame and MUST pick again next!
    let won_events = act(&mut state, &mut undo, &p_a, LegalAction::PassHeroAuction);
    assert!(won_events.iter().any(|e| matches!(e, GameEvent::HeroAuctionWon { player_id, hero: Hero::Arythea, fame_paid: 6 } if player_id == &p_c)));
    assert_eq!(state.players[player_idx(&state, &p_c)].fame, -6);
    assert_eq!(state.players[player_idx(&state, &p_a)].fame, 0);
    assert_eq!(state.players[player_idx(&state, &p_b)].fame, 0);

    let auc_next = state.hero_auction.as_ref().unwrap();
    assert_eq!(auc_next.sub_phase, HeroAuctionSubPhase::Picking);
    assert_eq!(auc_next.picker_id, p_a, "losing picker P_A must pick again next");

    // Finish remaining picks cleanly: P_A picks Tovak (P_B agrees -> 0 Fame), P_B auto-wins Goldyx
    act(&mut state, &mut undo, &p_a, LegalAction::PickAuctionHero { hero: Hero::Tovak });
    act(&mut state, &mut undo, &p_b, LegalAction::PassHeroAuction);
    act(&mut state, &mut undo, &p_b, LegalAction::PickAuctionHero { hero: Hero::Goldyx });

    assert_eq!(state.phase, GamePhase::Round);
    assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
    // Reverse of selection_order [P_A, P_B, P_C] ignoring P_C's -6 Fame!
    assert_eq!(state.tactics_selection_order, vec![p_c, p_b, p_a]);
}

#[test]
fn four_and_five_player_auction_complete_cleanly() {
    let mut s4 = create_multiplayer_auction_game(
        11,
        4,
        full_conquest_4p(),
        SCENARIO_FULL_CONQUEST_4P,
    );
    let mut u4 = UndoStack::new();
    let o4 = s4.hero_auction.as_ref().unwrap().selection_order.clone();
    for (i, hero) in [Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas].into_iter().enumerate() {
        act(&mut s4, &mut u4, &o4[i], LegalAction::PickAuctionHero { hero });
        for responder in &o4[i + 1..] {
            act(&mut s4, &mut u4, responder, LegalAction::PassHeroAuction);
        }
    }
    assert_eq!(s4.phase, GamePhase::Round);
    assert_eq!(s4.tactics_selection_order, o4.iter().rev().cloned().collect::<Vec<_>>());

    let mut cfg5 = full_conquest_5p();
    cfg5.enabled_expansions.push(ExpansionId::LostLegion);
    let mut s5 = create_multiplayer_auction_game(12, 5, cfg5, SCENARIO_FULL_CONQUEST_5P);
    let mut u5 = UndoStack::new();
    let o5 = s5.hero_auction.as_ref().unwrap().selection_order.clone();
    for (i, hero) in [Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas, Hero::Wolfhawk].into_iter().enumerate() {
        act(&mut s5, &mut u5, &o5[i], LegalAction::PickAuctionHero { hero });
        for responder in &o5[i + 1..] {
            act(&mut s5, &mut u5, responder, LegalAction::PassHeroAuction);
        }
    }
    assert_eq!(s5.phase, GamePhase::Round);
    assert_eq!(s5.tactics_selection_order, o5.iter().rev().cloned().collect::<Vec<_>>());
}

#[test]
fn max_bid_cap_prevents_bidding_above_119() {
    let mut state = create_multiplayer_auction_game(
        99,
        2,
        full_conquest_2p(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    let mut undo = UndoStack::new();
    let order = state.hero_auction.as_ref().unwrap().selection_order.clone();
    let p0 = order[0].clone();
    let p1 = order[1].clone();

    act(&mut state, &mut undo, &p0, LegalAction::PickAuctionHero { hero: Hero::Arythea });

    // Confirm raise window bound (1..=15 on opening challenge)
    let opening = enumerate_legal_actions_with_undo(&state, player_idx(&state, &p1), &undo).actions;
    assert!(opening.contains(&LegalAction::BidHeroAuction { fame: 1 }));
    assert!(opening.contains(&LegalAction::BidHeroAuction { fame: MAX_AUCTION_RAISE_WINDOW }));
    assert!(!opening.contains(&LegalAction::BidHeroAuction { fame: MAX_AUCTION_RAISE_WINDOW + 1 }));

    // Walk up to MAX_AUCTION_BID (119) via legal jumps
    let mut current_bid = 0;
    let mut actor = p1.clone();
    let mut other = p0.clone();
    while current_bid < MAX_AUCTION_BID {
        let next = (current_bid + MAX_AUCTION_RAISE_WINDOW).min(MAX_AUCTION_BID);
        act(&mut state, &mut undo, &actor, LegalAction::BidHeroAuction { fame: next });
        current_bid = next;
        std::mem::swap(&mut actor, &mut other);
    }

    // Wait: if actor is p0 (earlier rank), p0 can match 119; if actor is p1 (later rank), p1 cannot bid 120.
    if actor == p0 {
        let view = to_client_state(&state, &p0).hero_auction.unwrap();
        assert_eq!(view.min_bid, Some(MAX_AUCTION_BID));
        assert!(view.can_match);
        act(&mut state, &mut undo, &p0, LegalAction::BidHeroAuction { fame: MAX_AUCTION_BID });
        let p1_actions = enumerate_legal_actions_with_undo(&state, player_idx(&state, &p1), &undo).actions;
        assert_eq!(p1_actions, vec![LegalAction::PassHeroAuction]);
        let view_p1 = to_client_state(&state, &p1).hero_auction.unwrap();
        assert_eq!(view_p1.min_bid, None);
    } else {
        let p1_actions = enumerate_legal_actions_with_undo(&state, player_idx(&state, &p1), &undo).actions;
        assert_eq!(p1_actions, vec![LegalAction::PassHeroAuction]);
    }
}

#[test]
fn negative_fame_crossing_zero_grants_no_level_up_or_blitz_bonus() {
    let mut blitz_cfg = blitz_conquest_2p();
    blitz_cfg.fame_per_level_crossed = 4;
    let mut state = create_multiplayer_game(
        1,
        &[Hero::Arythea, Hero::Tovak],
        blitz_cfg,
        SCENARIO_BLITZ_CONQUEST_2P,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].fame = -4;
    state.players[0].level = 1;
    state.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);

    // Gain 5 Fame: -4 -> +1 (crosses 0, still below Level 2 threshold of 3)
    let gained = award_fame(&mut state, 0, 5);
    assert_eq!(gained, 5);
    assert_eq!(state.players[0].fame, 1);

    end_turn(&mut state, 0).expect("end_turn must succeed and reach level-up processing");
    assert_eq!(state.players[0].level, 1, "crossing 0 must not trigger level-up");
    assert_eq!(state.players[0].fame, 1, "Blitz bonus must not fire when crossing 0");
    assert!(state.players[0].skills.is_empty());
    assert!(state.players[0].pending.active.is_none());
}

#[test]
fn keep_half_fame_subtraction_goes_below_zero_and_scoring_uses_signed_fame() {
    let mut state = create_multiplayer_game(
        5,
        &[Hero::Arythea, Hero::Tovak],
        first_reconnaissance_2p(),
        SCENARIO_FIRST_RECONNAISSANCE_2P,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].fame = -5;
    state.players[1].fame = 2;

    let keep_coord = HexCoord::new(1, 0);
    state.map.hexes.insert(
        keep_coord.key(),
        HexState {
            coord: keep_coord,
            terrain: Terrain::Hills,
            tile_id: TileId::Countryside1,
            site: Some(Site {
                site_type: SiteType::Keep,
                owner: Some(state.players[1].id.clone()),
                is_conquered: true,
                is_burned: false,
                is_secret: false,
                city_color: None,
                mine_color: None,
                deep_mine_colors: None,
            }),
            rampaging_enemies: Default::default(),
            enemies: Default::default(),
            ruins_token: None,
            shield_tokens: vec![state.players[1].id.clone()],
        },
    );
    state.players[0].position = Some(keep_coord);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        enemies: vec![CombatEnemy {
            instance_id: CombatInstanceId::from("e0"),
            enemy_id: EnemyId::from(ENEMY_CURSED_HAGS),
            is_blocked: false,
            is_defeated: false,
            damage_assigned: false,
            attacks_blocked: vec![false],
            attacks_damage_assigned: vec![false],
            attacks_cancelled: vec![false],
            is_required_for_conquest: true,
            summoned_by_instance_id: None,
            is_summoner_hidden: false,
            origin: CombatEnemyOrigin::MapToken {
                hex_coord: keep_coord,
                token_id: EnemyTokenId::from("cursed_hags_1"),
            },
        }],
        is_at_fortified_site: true,
        combat_context: CombatContext::OtherPlayerFortifiedSite,
        combat_hex_coord: Some(keep_coord),
        assault_origin: None,
        wounds_this_combat: 0,
        fame_gained: 0,
        declared_attack_targets: Some(vec![CombatInstanceId::from("e0")]),
        declared_attack_type: Some(CombatType::Melee),
        ..CombatState::default()
    }));
    // Starting at -5, defeating a 3-Fame garrison awards 3.div_ceil(2) = 2 -> -3.
    state.players[0].fame = -5;
    state.players[0].combat_accumulator.attack.normal = 20;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 20;

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    let _ = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack, epoch)
        .expect("resolve attack must succeed");
    assert_eq!(state.players[0].fame, -3, "Keep half-fame delta must stay signed below zero");

    let epoch = state.action_epoch;
    let _ = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch)
        .expect("end combat must succeed");
    assert_eq!(state.players[0].fame, -3, "Keep half-fame settlement must stay signed below zero");

    state.scenario_config.scoring_config = Some(ScenarioScoringConfig {
        base_score_mode: BaseScoreMode::IndividualFame,
        achievements: AchievementsConfig {
            enabled: false,
            mode: AchievementMode::Competitive,
            overrides: Default::default(),
        },
        modules: Vec::new(),
    });
    let indiv = calculate_final_scores(&state);
    assert_eq!(indiv.player_results[0].base_score, -3);
    assert_eq!(indiv.player_results[1].base_score, 2);

    state.scenario_config.scoring_config = Some(ScenarioScoringConfig {
        base_score_mode: BaseScoreMode::LowestFame,
        achievements: AchievementsConfig {
            enabled: false,
            mode: AchievementMode::CoopLowestOnly,
            overrides: Default::default(),
        },
        modules: Vec::new(),
    });
    let lowest = calculate_final_scores(&state);
    assert_eq!(lowest.player_results[0].base_score, -3);
    assert_eq!(lowest.player_results[1].base_score, -3);
}

#[test]
fn dungeon_lords_with_higher_level_start_preserves_secret_site_choices_after_auction() {
    use mk_types::pending::ActivePending;

    let mut chosen = None;
    for seed in 1..=50 {
        let mut cfg = dungeon_lords_2p();
        cfg.starting_level = 2;
        cfg.auction_heroes = true;
        let mut state = create_multiplayer_auction_game(seed, 2, cfg, SCENARIO_DUNGEON_LORDS_2P);
        place_initial_tiles(&mut state);
        if matches!(
            state.players[0].pending.active,
            Some(ActivePending::SelectSecretSiteHex(_))
        ) {
            chosen = Some(state);
            break;
        }
    }
    let mut state =
        chosen.expect("expected a Dungeon Lords seed with initial SelectSecretSiteHex choice");
    let mut undo = UndoStack::new();

    // Complete the hero auction by picking and agreeing (passing) for each player.
    while state.phase == GamePhase::Setup {
        let actor_id = active_player_id(&state)
            .expect("auction must have an active actor during Setup")
            .clone();
        let idx = player_idx(&state, &actor_id);
        let actions = enumerate_legal_actions_with_undo(&state, idx, &undo).actions;
        let action = actions
            .iter()
            .find(|a| matches!(a, LegalAction::PickAuctionHero { .. }))
            .or_else(|| actions.iter().find(|a| matches!(a, LegalAction::PassHeroAuction)))
            .cloned()
            .expect("actor must have a pick or pass action during auction");
        act(&mut state, &mut undo, &actor_id, action);
    }

    assert_eq!(state.phase, GamePhase::Round);
    assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
    assert!(
        matches!(
            state.players[0].pending.active,
            Some(ActivePending::SelectSecretSiteHex(_))
        ),
        "auction completion must preserve initial SelectSecretSiteHex instead of overwriting it with LevelUpReward"
    );

    // Resolve every queued SelectSecretSiteHex choice.
    let mut resolved_secret_sites = 0usize;
    loop {
        let holder_idx = state.players.iter().position(|p| {
            matches!(p.pending.active, Some(ActivePending::SelectSecretSiteHex(_)))
        });
        let Some(idx) = holder_idx else {
            break;
        };
        let actions = enumerate_legal_actions_with_undo(&state, idx, &undo).actions;
        let choice = actions
            .into_iter()
            .find(|a| matches!(a, LegalAction::SelectSecretSiteHex { .. }))
            .expect("holder of SelectSecretSiteHex must have a legal hex choice");
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, idx, &choice, epoch)
            .expect("SelectSecretSiteHex must apply cleanly");
        resolved_secret_sites += 1;
        assert!(resolved_secret_sites < 20, "secret site loop must terminate");
    }
    assert!(
        resolved_secret_sites >= 1,
        "at least one secret site placement must resolve before starting rewards"
    );

    assert!(
        state.players.iter().any(|p| matches!(
            p.pending.active,
            Some(ActivePending::LevelUpReward(_) | ActivePending::HigherLevelDraft(_))
        )),
        "starting level-up reward must be promoted once all secret site choices resolve"
    );
}

