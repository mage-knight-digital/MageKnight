//! Integration tests for Variant: Drafting at the Start (`#493`).

use arrayvec::ArrayVec;
use mk_data::cards::{CARD_AGILITY, CARD_DIPLOMACY, CARD_WOUND};
use mk_data::offers::AA_OFFER_SIZE;
use mk_data::scenarios::{
    apply_draft_at_start_variant, apply_higher_level_variant, dungeon_lords_2p,
    first_reconnaissance, full_conquest_2p, full_conquest_3p, solo_conquest,
    SCENARIO_DUNGEON_LORDS_2P, SCENARIO_FIRST_RECONNAISSANCE, SCENARIO_FULL_CONQUEST_2P,
    SCENARIO_FULL_CONQUEST_3P, SCENARIO_SOLO_CONQUEST,
};
use mk_data::tiles::get_tile_hexes;
use mk_data::units::UNIT_MAGIC_FAMILIARS;
use mk_engine::action_pipeline::{apply_checked_action, apply_legal_action, ApplyError};
use mk_engine::client_state::{
    to_client_state, PENDING_KIND_DRAFTED_AA_DECK_INSERT, PENDING_KIND_INITIAL_AA_DRAFT,
};
use mk_engine::legal_actions::{
    active_player_id, enumerate_legal_actions, immediate_blocking_pending_player_idx,
    interactive_player_id,
};
use mk_engine::scoring::calculate_final_scores;
use mk_engine::setup::{
    create_multiplayer_auction_game, create_multiplayer_game, create_solo_game,
    create_solo_game_with_scenario, place_initial_tiles,
};
use mk_engine::undo::UndoStack;
use mk_types::enums::{
    EnvyAndPityVariant, GamePhase, Hero, ManaColor, RoundPhase, SiteType, Terrain, TileId,
    TimeOfDay, UnitState,
};
use mk_types::hex::HexCoord;
use mk_types::ids::{CardId, UnitId, UnitInstanceId};
use mk_types::legal_action::LegalAction;
use mk_types::pending::{
    ActivePending, LevelUpRewardPhase, PendingLevelUpReward, SiteReward,
};
use mk_types::state::{HexState, ManaToken, ManaTokenSource, PlayerUnit, Site};

const TEST_UNIT_INSTANCE: &str = "mf_test_1";
const MONASTERY_KEY: &str = "3,0";

fn make_monastery_hex(coord: HexCoord) -> HexState {
    HexState {
        coord,
        terrain: Terrain::Plains,
        tile_id: TileId::Countryside5,
        site: Some(Site {
            site_type: SiteType::Monastery,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        }),
        rampaging_enemies: ArrayVec::new(),
        enemies: ArrayVec::new(),
        ruins_token: None,
        shield_tokens: Vec::new(),
    }
}

fn apply_action(
    state: &mut mk_types::state::GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    action: &LegalAction,
) -> Result<mk_engine::action_pipeline::ApplyResult, ApplyError> {
    let epoch = state.action_epoch;
    apply_legal_action(state, undo, player_idx, action, epoch)
}

fn end_current_round(state: &mut mk_types::state::GameState, undo: &mut UndoStack) {
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 0;
    state.end_of_round_announced_by = Some(state.players[0].id.clone());
    state.players_with_final_turn = state.players.iter().map(|p| p.id.clone()).collect();
    if let Some(ref dummy) = state.dummy_player {
        let _ = dummy;
        state.players_with_final_turn = vec![state.players[0].id.clone()];
    }
    let last_idx = state.players.len() - 1;
    for idx in 0..=last_idx {
        state.current_player_index = idx as u32;
        if state.round_phase != RoundPhase::PlayerTurns || state.game_ended {
            break;
        }
        apply_action(state, undo, idx, &LegalAction::ForfeitTurn)
            .expect("ForfeitTurn ends turn/round");
    }
}

#[test]
fn three_player_clockwise_pass_redaction_and_deferred_reveal() {
    let mut cfg = full_conquest_3p();
    apply_draft_at_start_variant(&mut cfg);
    let mut state = create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
        cfg,
        SCENARIO_FULL_CONQUEST_3P,
    );
    place_initial_tiles(&mut state);

    // Deferred reveal: source, offers, and non-starting tiles stay empty during draft.
    assert!(state.initial_aa_draft.is_some());
    assert!(state.source.dice.is_empty());
    assert!(state.offers.advanced_actions.is_empty());
    assert!(state.offers.spells.is_empty());
    assert!(state.offers.units.is_empty());
    assert_eq!(state.map.tiles.len(), 1);
    assert_eq!(state.decks.advanced_action_deck.len(), 44 - 12);

    let p0_id = state.players[0].id.clone();
    let p1_id = state.players[1].id.clone();
    let p2_id = state.players[2].id.clone();

    let p0_initial_hand = state.initial_aa_draft.as_ref().unwrap().hands[0].clone();
    assert_eq!(p0_initial_hand.len(), 4);
    let p0_pick = p0_initial_hand[0].clone();

    // Active / interactive gating points at player 0 during round 0.
    assert_eq!(immediate_blocking_pending_player_idx(&state), Some(0));
    assert_eq!(active_player_id(&state), Some(&p0_id));
    assert_eq!(interactive_player_id(&state), Some(&p0_id));

    // Self sees draft hand; opponents see zero secret cards.
    let self_view = to_client_state(&state, &p0_id);
    assert!(self_view.draft_at_start);
    assert_eq!(
        self_view.players[0].pending.as_ref().unwrap().kind,
        PENDING_KIND_INITIAL_AA_DRAFT
    );
    assert_eq!(
        self_view.players[0].pending.as_ref().unwrap().card_ids,
        p0_initial_hand
    );

    let opp_view_before = to_client_state(&state, &p1_id);
    assert!(opp_view_before.players[0].pending.as_ref().unwrap().card_ids.is_empty());
    assert!(opp_view_before.players[0].drafted_aa_cards.is_empty());
    assert_eq!(opp_view_before.players[0].drafted_aa_count, 0);

    let mut undo = UndoStack::new();
    let res = apply_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveInitialAaDraft { selection_index: 0 },
    )
    .expect("player 0 pick succeeds");

    // Checkpoint cleared undo.
    assert!(!undo.can_undo());

    // Broadcast events contain zero occurrences of the picked card ID.
    let events_json = serde_json::to_string(&res.events).unwrap();
    assert!(
        !events_json.contains(p0_pick.as_str()),
        "secret drafted card {p0_pick} leaked in events: {events_json}"
    );

    // Opponents see count=1 but empty drafted_aa_cards and empty pending.card_ids.
    for opp_id in [&p1_id, &p2_id] {
        let view = to_client_state(&state, opp_id);
        assert!(view.players[0].drafted_aa_cards.is_empty());
        assert_eq!(view.players[0].drafted_aa_count, 1);
    }
    let p0_view_after = to_client_state(&state, &p0_id);
    assert_eq!(p0_view_after.players[0].drafted_aa_cards, vec![p0_pick.clone()]);
    assert_eq!(p0_view_after.players[0].drafted_aa_count, 1);

    // Complete round 0 for players 1 and 2.
    assert_eq!(interactive_player_id(&state), Some(&p1_id));
    apply_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolveInitialAaDraft { selection_index: 0 },
    )
    .unwrap();
    assert_eq!(interactive_player_id(&state), Some(&p2_id));
    apply_action(
        &mut state,
        &mut undo,
        2,
        &LegalAction::ResolveInitialAaDraft { selection_index: 0 },
    )
    .unwrap();

    // Clockwise pass: player 1 now holds player 0's remaining 3 cards.
    assert_eq!(
        state.initial_aa_draft.as_ref().unwrap().hands[1],
        p0_initial_hand[1..].to_vec()
    );
    assert_eq!(state.initial_aa_draft.as_ref().unwrap().round, 1);
    assert_eq!(interactive_player_id(&state), Some(&p0_id));

    // Finish rounds 1 and 2 (6 more picks).
    for _ in 0..6 {
        let pidx = immediate_blocking_pending_player_idx(&state).unwrap();
        let legal = enumerate_legal_actions(&state, pidx);
        assert!(!legal.actions.is_empty());
        apply_action(&mut state, &mut undo, pidx, &legal.actions[0]).unwrap();
    }

    assert!(state.initial_aa_draft.is_none());
    for p in &state.players {
        assert_eq!(p.drafted_aa_cards.len(), 3);
        assert!(p.pending.active.is_none());
    }
    assert_eq!(state.decks.advanced_action_deck.len(), 44 - 9 - 3);
    assert_eq!(state.offers.advanced_actions.len(), AA_OFFER_SIZE);
    assert_eq!(state.source.dice.len(), 5);
    assert_eq!(state.offers.spells.len(), 3);
    assert_eq!(state.offers.units.len(), 5);
    assert!(state.map.tiles.len() > 1);
}

#[test]
fn solo_draft_end_of_day_insert_magic_familiars_and_auto_insert() {
    let mut cfg = solo_conquest();
    apply_draft_at_start_variant(&mut cfg);
    let mut state = create_solo_game_with_scenario(99, Hero::Tovak, cfg, SCENARIO_SOLO_CONQUEST);
    place_initial_tiles(&mut state);
    assert!(state.dummy_player.is_some());

    let mut undo = UndoStack::new();
    let dealt = state.initial_aa_draft.as_ref().unwrap().hands[0].clone();
    assert_eq!(dealt.len(), 4);

    // 3 sequential self-pass picks.
    for expected_len in [4usize, 3, 2] {
        let legal = enumerate_legal_actions(&state, 0);
        assert_eq!(legal.actions.len(), expected_len);
        apply_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveInitialAaDraft { selection_index: 0 },
        )
        .unwrap();
    }

    assert!(state.initial_aa_draft.is_none());
    assert_eq!(state.players[0].drafted_aa_cards, dealt[..3].to_vec());
    assert_eq!(state.decks.advanced_action_deck.len(), 44 - 3 - AA_OFFER_SIZE);

    // Add Magic Familiars with a mana token and make it Spent to confirm readying + maintenance ordering.
    state.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from(TEST_UNIT_INSTANCE),
        unit_id: UnitId::from(UNIT_MAGIC_FAMILIARS),
        level: 2,
        state: UnitState::Spent,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: Some(ManaToken {
            color: ManaColor::Blue,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        }),
    });

    // End Round 1 (Day 1 -> Night 1): hand stays empty, DraftedAaDeckInsert blocks, unit already readied.
    assert_eq!(state.time_of_day, TimeOfDay::Day);
    end_current_round(&mut state, &mut undo);
    assert_eq!(state.time_of_day, TimeOfDay::Night);
    assert!(state.players[0].hand.is_empty());
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::DraftedAaDeckInsert)
    ));
    assert_eq!(state.players[0].units[0].state, UnitState::Ready);

    let p0_id = state.players[0].id.clone();
    let view = to_client_state(&state, &p0_id);
    assert_eq!(
        view.players[0].pending.as_ref().unwrap().kind,
        PENDING_KIND_DRAFTED_AA_DECK_INSERT
    );
    assert_eq!(
        view.players[0].pending.as_ref().unwrap().card_ids,
        state.players[0].drafted_aa_cards
    );

    let chosen_day1 = state.players[0].drafted_aa_cards[1].clone();
    apply_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveDraftedAaInsert { selection_index: 1 },
    )
    .unwrap();

    // After insert: card is in hand or deck, opening hand drawn, UnitMaintenance appears now.
    assert_eq!(state.players[0].drafted_aa_cards.len(), 2);
    assert!(
        state.players[0].hand.contains(&chosen_day1) || state.players[0].deck.contains(&chosen_day1)
    );
    assert!(!state.players[0].hand.is_empty());
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::UnitMaintenance(_))
    ));
    // Clear unit maintenance so subsequent round transitions are clean.
    state.players[0].pending.active = None;
    state.players[0].units[0].mana_token = None;

    // End Round 2 (Night 1 -> Day 2): NO insertion triggers.
    end_current_round(&mut state, &mut undo);
    assert_eq!(state.time_of_day, TimeOfDay::Day);
    assert_eq!(state.players[0].drafted_aa_cards.len(), 2);
    assert!(state.players[0].pending.active.is_none());

    // End Round 3 (Day 2 -> Night 2): prompt with 2 choices.
    end_current_round(&mut state, &mut undo);
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::DraftedAaDeckInsert)
    ));
    apply_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveDraftedAaInsert { selection_index: 0 },
    )
    .unwrap();
    assert_eq!(state.players[0].drafted_aa_cards.len(), 1);
    let last_card = state.players[0].drafted_aa_cards[0].clone();

    // End Round 4 (Night 2 -> Day 3): NO insertion triggers.
    end_current_round(&mut state, &mut undo);
    assert_eq!(state.players[0].drafted_aa_cards.len(), 1);

    // End Round 5 (Day 3 -> Night 3): sole remaining card auto-inserts with no modal.
    end_current_round(&mut state, &mut undo);
    assert_eq!(state.time_of_day, TimeOfDay::Night);
    assert!(state.players[0].drafted_aa_cards.is_empty());
    assert!(state.players[0].pending.active.is_none());
    assert!(!state.players[0].hand.is_empty());
    assert!(state.players[0].hand.contains(&last_card) || state.players[0].deck.contains(&last_card));
}

#[test]
fn shorter_scenario_excludes_unused_drafted_cards_from_greatest_knowledge() {
    let mut cfg = first_reconnaissance();
    apply_draft_at_start_variant(&mut cfg);
    let mut state =
        create_solo_game_with_scenario(7, Hero::Arythea, cfg, SCENARIO_FIRST_RECONNAISSANCE);

    let mut undo = UndoStack::new();
    for _ in 0..3 {
        apply_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveInitialAaDraft { selection_index: 0 },
        )
        .unwrap();
    }

    // Play through Round 1 (Day -> Night) and Round 3 (Day -> Night) inserts.
    end_current_round(&mut state, &mut undo);
    apply_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveDraftedAaInsert { selection_index: 0 },
    )
    .unwrap();
    end_current_round(&mut state, &mut undo); // Night 1 -> Day 2
    end_current_round(&mut state, &mut undo); // Day 2 -> Night 2
    apply_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveDraftedAaInsert { selection_index: 0 },
    )
    .unwrap();
    assert_eq!(state.players[0].drafted_aa_cards.len(), 1);

    // End Round 4 (4-round scenario ends) with 1 unused drafted AA still set aside.
    end_current_round(&mut state, &mut undo);
    assert!(state.game_ended);
    assert_eq!(state.players[0].drafted_aa_cards.len(), 1);

    let with_unused = calculate_final_scores(&state);
    state.players[0].drafted_aa_cards.clear();
    let without_unused = calculate_final_scores(&state);

    let gk_with = with_unused.player_results[0]
        .achievements
        .as_ref()
        .unwrap()
        .category_scores
        .iter()
        .find(|a| a.category == mk_types::scoring::AchievementCategory::GreatestKnowledge)
        .unwrap()
        .base_points;
    let gk_without = without_unused.player_results[0]
        .achievements
        .as_ref()
        .unwrap()
        .category_scores
        .iter()
        .find(|a| a.category == mk_types::scoring::AchievementCategory::GreatestKnowledge)
        .unwrap()
        .base_points;
    assert_eq!(gk_with, gk_without);
}

#[test]
fn end_round_aa_shortage_starves_monastery_before_main_offer() {
    let mut state = create_multiplayer_game(
        11,
        &[Hero::Arythea, Hero::Tovak],
        mk_data::scenarios::first_reconnaissance_2p(),
        mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE_2P,
    );
    state
        .map
        .hexes
        .insert(MONASTERY_KEY.to_string(), make_monastery_hex(HexCoord::new(3, 0)));
    state.offers.advanced_actions = vec![CardId::from(CARD_AGILITY)];
    state.offers.monastery_advanced_actions = vec![CardId::from(CARD_DIPLOMACY)];
    state.decks.advanced_action_deck.clear();

    let mut undo = UndoStack::new();
    end_current_round(&mut state, &mut undo);

    assert_eq!(state.offers.advanced_actions.len(), 2);
    assert!(state.offers.monastery_advanced_actions.is_empty());
    assert!(state.decks.advanced_action_deck.is_empty());
}

#[test]
fn empty_aa_offer_does_not_deadlock_level_up_or_site_reward() {
    // 1. Even-level-up drawn skill with empty AA offer finishes cleanly.
    let mut state = create_solo_game(19, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.offers.advanced_actions.clear();
    state.decks.advanced_action_deck.clear();
    let mut drawn = ArrayVec::new();
    drawn.push(state.players[0].remaining_hero_skills.remove(0));
    state.players[0].pending.active = Some(ActivePending::LevelUpReward(PendingLevelUpReward {
        level: 2,
        drawn_skills: drawn,
        phase: LevelUpRewardPhase::SelectSkill,
    }));

    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ChooseLevelUpSkill {
            skill_index: 0,
            from_common_pool: false,
        },
    )
    .expect("drawn skill with empty AA offer must not error");
    assert!(state.players[0].pending.active.is_none());

    // 2. SiteReward::AdvancedAction with empty AA offer auto-skips cleanly.
    let mut reward_state = create_solo_game(23, Hero::Goldyx);
    reward_state.round_phase = RoundPhase::PlayerTurns;
    reward_state.offers.advanced_actions.clear();
    reward_state.decks.advanced_action_deck.clear();
    reward_state.players[0].pending.deferred.push(
        mk_types::pending::DeferredPending::Rewards(std::collections::VecDeque::from([
            SiteReward::AdvancedAction { count: 1 },
        ])),
    );
    reward_state.players[0].pending.active = Some(ActivePending::Choice(
        mk_types::pending::PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![
                mk_types::effect::CardEffect::Noop,
                mk_types::effect::CardEffect::Noop,
            ],
            continuation: Vec::new(),
            movement_bonus_applied: false,
            resolution: mk_types::pending::ChoiceResolution::Standard,
        },
    ));
    let mut undo2 = UndoStack::new();
    apply_action(
        &mut reward_state,
        &mut undo2,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
    )
    .expect("resolving choice promotes and auto-skips empty AA reward");
    assert!(reward_state.players[0].pending.active.is_none());
    let after_legal = enumerate_legal_actions(&reward_state, 0);
    assert!(!after_legal.actions.is_empty());
}

#[test]
fn composes_with_higher_level_start_and_validates_errors() {
    let mut cfg = solo_conquest();
    apply_higher_level_variant(&mut cfg, 2, None).unwrap();
    apply_draft_at_start_variant(&mut cfg);
    let mut state = create_solo_game_with_scenario(55, Hero::Arythea, cfg, SCENARIO_SOLO_CONQUEST);
    place_initial_tiles(&mut state);

    // InitialAaDraft runs FIRST before HigherLevelDraft / LevelUpReward.
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::InitialAaDraft)
    ));
    assert!(state.source.dice.is_empty());

    // Out-of-bounds selection errors cleanly without mutating state.
    let mut undo = UndoStack::new();
    let err = apply_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveInitialAaDraft { selection_index: 99 },
    );
    assert!(matches!(err, Err(ApplyError::InternalError(_))));
    assert_eq!(state.players[0].drafted_aa_cards.len(), 0);
    assert_eq!(state.initial_aa_draft.as_ref().unwrap().hands[0].len(), 4);

    for _ in 0..3 {
        apply_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveInitialAaDraft { selection_index: 0 },
        )
        .unwrap();
    }

    assert!(state.initial_aa_draft.is_none());
    assert!(!state.source.dice.is_empty());
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::LevelUpReward(_))
    ));
}

#[test]
fn composes_with_intense_envy_and_pity_on_day_end() {
    let mut cfg = full_conquest_3p();
    cfg.variants.envy_and_pity = Some(EnvyAndPityVariant::Intense);
    apply_draft_at_start_variant(&mut cfg);
    let mut state = create_multiplayer_game(
        33,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
        cfg,
        SCENARIO_FULL_CONQUEST_3P,
    );
    let mut undo = UndoStack::new();
    for _ in 0..9 {
        let pidx = immediate_blocking_pending_player_idx(&state).unwrap();
        apply_action(
            &mut state,
            &mut undo,
            pidx,
            &LegalAction::ResolveInitialAaDraft { selection_index: 0 },
        )
        .unwrap();
    }

    // Player 0 trails in fame and holds a Wound in deck.
    state.players[0].fame = 0;
    state.players[1].fame = 10;
    state.players[2].fame = 10;
    state.players[0].discard.push(CardId::from(CARD_WOUND));

    // End Day 1 -> Night 1: player 0 gets PityWoundChoice first, then DraftedAaDeckInsert.
    end_current_round(&mut state, &mut undo);
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::PityWoundChoice)
    ));
    assert!(state.players[0].pending_drafted_aa_insert);
    assert!(state.players[0].hand.is_empty());

    apply_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolvePityWound { remove_wound: true },
    )
    .unwrap();
    assert!(!state.players[0].pending_drafted_aa_insert);
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::DraftedAaDeckInsert)
    ));
    assert!(state.players[0].hand.is_empty());

    apply_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveDraftedAaInsert { selection_index: 0 },
    )
    .unwrap();
    assert!(state.players[0].pending.active.is_none());
    assert!(!state.players[0].hand.is_empty());
    assert_eq!(state.players[0].drafted_aa_cards.len(), 2);
}

#[test]
fn draft_at_start_false_leaves_setup_rng_unchanged() {
    let a = create_solo_game(12345, Hero::Arythea);
    let mut cfg = first_reconnaissance();
    cfg.draft_at_start = false;
    let b = create_solo_game_with_scenario(12345, Hero::Arythea, cfg, SCENARIO_FIRST_RECONNAISSANCE);
    assert_eq!(a.rng.seed, b.rng.seed);
    assert_eq!(a.rng.counter, b.rng.counter);
    assert_eq!(a.offers.advanced_actions, b.offers.advanced_actions);
    assert_eq!(a.players[0].hand, b.players[0].hand);
    assert!(a.initial_aa_draft.is_none());
    assert!(a.players[0].drafted_aa_cards.is_empty());
}

fn tile_has_site(tile_id: TileId, site_type: SiteType) -> bool {
    get_tile_hexes(tile_id).is_some_and(|hexes| hexes.iter().any(|h| h.site_type == Some(site_type)))
}

fn complete_hero_auction(state: &mut mk_types::state::GameState, undo: &mut UndoStack) {
    let mut steps = 0usize;
    while state.phase == GamePhase::Setup {
        let actor_id = active_player_id(state)
            .expect("auction must have an active actor during Setup")
            .clone();
        let pidx = state
            .players
            .iter()
            .position(|p| p.id == actor_id)
            .expect("actor must exist in players");
        let actions = enumerate_legal_actions(state, pidx).actions;
        let action = actions
            .iter()
            .find(|a| matches!(a, LegalAction::PickAuctionHero { .. }))
            .or_else(|| actions.iter().find(|a| matches!(a, LegalAction::PassHeroAuction)))
            .cloned()
            .expect("actor must have a PickAuctionHero or PassHeroAuction action");
        let epoch = state.action_epoch;
        apply_checked_action(state, undo, pidx, &action, epoch)
            .expect("auction action must succeed");
        steps += 1;
        assert!(steps < 30, "hero auction loop must terminate");
    }
}

#[test]
fn hero_auction_with_draft_at_start_defers_initial_tiles_and_monastery_aas() {
    let mut state = (1..=100)
        .find_map(|seed| {
            let mut cfg = full_conquest_2p();
            cfg.enabled_expansions
                .push(mk_types::scoring::ExpansionId::LostLegion);
            apply_draft_at_start_variant(&mut cfg);
            let candidate =
                create_multiplayer_auction_game(seed, 2, cfg, SCENARIO_FULL_CONQUEST_2P);
            let initial_two = &candidate.map.tile_deck.countryside[..2];
            initial_two
                .iter()
                .any(|&tid| tile_has_site(tid, SiteType::Monastery))
                .then_some(candidate)
        })
        .expect("expected a deterministic Full Conquest 2p (Lost Legion) seed with an initial Monastery tile");

    place_initial_tiles(&mut state);

    // During hero auction: initial countryside tiles, source dice, and offers stay hidden.
    assert_eq!(state.phase, GamePhase::Setup);
    assert!(state.hero_auction.is_some());
    assert!(state.initial_aa_draft.is_none());
    assert_eq!(state.map.tiles.len(), 1);
    assert_eq!(state.map.hexes.len(), 7);
    assert!(state.source.dice.is_empty());
    assert!(state.offers.advanced_actions.is_empty());
    assert!(state.offers.monastery_advanced_actions.is_empty());
    assert!(state.offers.spells.is_empty());
    assert!(state.offers.units.is_empty());

    let p0_id = state.players[0].id.clone();
    let auction_view = to_client_state(&state, &p0_id);
    assert_eq!(auction_view.map.tiles.len(), 1);
    assert_eq!(auction_view.map.hexes.len(), 7);
    assert!(auction_view.source.dice.is_empty());

    let mut undo = UndoStack::new();
    complete_hero_auction(&mut state, &mut undo);

    // During initial AA draft: tiles, source dice, and offers MUST still stay hidden.
    assert_eq!(state.phase, GamePhase::Round);
    assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
    assert!(state.hero_auction.is_none());
    assert!(state.initial_aa_draft.is_some());
    assert_eq!(state.map.tiles.len(), 1);
    assert_eq!(state.map.hexes.len(), 7);
    assert!(state.source.dice.is_empty());
    assert!(state.offers.advanced_actions.is_empty());
    assert!(state.offers.monastery_advanced_actions.is_empty());
    assert!(state.offers.spells.is_empty());
    assert!(state.offers.units.is_empty());

    let draft_view = to_client_state(&state, &p0_id);
    assert_eq!(draft_view.map.tiles.len(), 1);
    assert_eq!(draft_view.map.hexes.len(), 7);
    assert!(draft_view.source.dice.is_empty());

    // Complete all 6 draft picks (2 players * 3 rounds).
    for _ in 0..6 {
        let pidx = immediate_blocking_pending_player_idx(&state)
            .expect("draft must have an active drafter");
        let legal = enumerate_legal_actions(&state, pidx);
        assert!(
            matches!(
                legal.actions.first(),
                Some(LegalAction::ResolveInitialAaDraft { .. })
            ),
            "expected ResolveInitialAaDraft during draft, got {:?}",
            legal.actions
        );
        let epoch = state.action_epoch;
        apply_checked_action(&mut state, &mut undo, pidx, &legal.actions[0], epoch)
            .expect("draft pick must succeed");
    }

    // After final draft pick: 3 tiles (21 hexes), populated source/offers, and Monastery AA drawn.
    assert!(state.initial_aa_draft.is_none());
    assert_eq!(state.map.tiles.len(), 3);
    assert_eq!(state.map.hexes.len(), 21);
    assert_eq!(state.source.dice.len(), 4);
    assert_eq!(state.offers.advanced_actions.len(), AA_OFFER_SIZE);
    assert_eq!(state.offers.spells.len(), 3);
    assert_eq!(state.offers.units.len(), 4);

    let monastery_count = state
        .map
        .hexes
        .values()
        .filter(|h| h.site.as_ref().is_some_and(|s| s.site_type == SiteType::Monastery))
        .count();
    assert!(
        monastery_count >= 1,
        "selected seed must place at least one initial Monastery"
    );
    assert_eq!(
        state.offers.monastery_advanced_actions.len(),
        monastery_count,
        "each initial Monastery must draw 1 Monastery AA card after drafting finishes"
    );
    assert_eq!(
        state.decks.advanced_action_deck.len(),
        44 - 6 - AA_OFFER_SIZE - monastery_count
    );

    let post_draft_view = to_client_state(&state, &p0_id);
    assert_eq!(post_draft_view.map.tiles.len(), 3);
    assert_eq!(post_draft_view.map.hexes.len(), 21);
    assert_eq!(post_draft_view.source.dice.len(), 4);
    assert_eq!(
        post_draft_view.offers.monastery_advanced_actions.len(),
        monastery_count
    );
}

#[test]
fn dungeon_lords_auction_with_draft_at_start_and_higher_level_preserves_secret_site_choices() {
    let mut state = (1..=50)
        .find_map(|seed| {
            let mut cfg = dungeon_lords_2p();
            apply_draft_at_start_variant(&mut cfg);
            apply_higher_level_variant(&mut cfg, 2, None).unwrap();
            let candidate =
                create_multiplayer_auction_game(seed, 2, cfg, SCENARIO_DUNGEON_LORDS_2P);
            let initial_two = &candidate.map.tile_deck.countryside[..2];
            initial_two
                .iter()
                .any(|&tid| {
                    tile_has_site(tid, SiteType::Village)
                        || tile_has_site(tid, SiteType::Monastery)
                })
                .then_some(candidate)
        })
        .expect("expected a Dungeon Lords 2p seed with an initial Village or Monastery");

    place_initial_tiles(&mut state);

    // During auction: tiles stay hidden and no SelectSecretSiteHex or LevelUpReward exists yet.
    assert_eq!(state.map.tiles.len(), 1);
    assert_eq!(state.map.hexes.len(), 7);
    assert!(state.players.iter().all(|p| p.pending.active.is_none()));

    let mut undo = UndoStack::new();
    complete_hero_auction(&mut state, &mut undo);

    // During draft: tiles still hidden, InitialAaDraft is active, no SelectSecretSiteHex yet.
    assert_eq!(state.map.tiles.len(), 1);
    assert!(state.initial_aa_draft.is_some());
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::InitialAaDraft)
    ));
    assert!(state.players.iter().all(|p| !matches!(
        p.pending.active,
        Some(ActivePending::SelectSecretSiteHex(_))
    )));

    // Complete all 6 draft picks.
    for _ in 0..6 {
        let pidx = immediate_blocking_pending_player_idx(&state)
            .expect("draft must have an active drafter");
        let legal = enumerate_legal_actions(&state, pidx);
        let epoch = state.action_epoch;
        apply_checked_action(&mut state, &mut undo, pidx, &legal.actions[0], epoch)
            .expect("draft pick must succeed");
    }

    // Immediately after draft finishes: initial tiles placed and SelectSecretSiteHex appears
    // (NOT erased by init_initial_aa_draft and NOT clobbered by Higher-Level Start).
    assert!(state.initial_aa_draft.is_none());
    assert_eq!(state.map.tiles.len(), 3);
    assert_eq!(state.map.hexes.len(), 21);
    assert!(!state.source.dice.is_empty());
    assert!(
        matches!(
            state.players[0].pending.active,
            Some(ActivePending::SelectSecretSiteHex(_))
        ),
        "SelectSecretSiteHex must appear after draft completes, got {:?}",
        state.players[0].pending.active
    );

    // Resolve every legal SelectSecretSiteHex choice.
    let mut resolved_secret_sites = 0usize;
    while let Some(holder_idx) = state.players.iter().position(|p| {
        matches!(p.pending.active, Some(ActivePending::SelectSecretSiteHex(_)))
    }) {
        let actions = enumerate_legal_actions(&state, holder_idx).actions;
        let choice = actions
            .into_iter()
            .find(|a| matches!(a, LegalAction::SelectSecretSiteHex { .. }))
            .expect("holder of SelectSecretSiteHex must have a legal hex choice");
        let epoch = state.action_epoch;
        apply_checked_action(&mut state, &mut undo, holder_idx, &choice, epoch)
            .expect("SelectSecretSiteHex must apply cleanly");
        resolved_secret_sites += 1;
        assert!(resolved_secret_sites < 20, "secret site loop must terminate");
    }
    assert!(resolved_secret_sites >= 1);

    // Once all secret sites are placed, Higher-Level Start reward promotes cleanly.
    assert!(
        state.players.iter().any(|p| matches!(
            p.pending.active,
            Some(ActivePending::LevelUpReward(_) | ActivePending::HigherLevelDraft(_))
        )),
        "starting level-up reward must promote after secret site placement resolves"
    );

    // Resolve all Higher-Level Start setup rewards until normal tactics selection begins.
    let mut reward_steps = 0usize;
    while let Some(holder_idx) = immediate_blocking_pending_player_idx(&state) {
        let actions = enumerate_legal_actions(&state, holder_idx).actions;
        assert!(
            !actions.is_empty(),
            "blocking setup pending holder must have legal actions"
        );
        let epoch = state.action_epoch;
        apply_checked_action(&mut state, &mut undo, holder_idx, &actions[0], epoch)
            .expect("setup reward action must apply cleanly");
        reward_steps += 1;
        assert!(reward_steps < 30, "setup reward loop must terminate");
    }

    let first_selector = state
        .current_tactic_selector
        .clone()
        .expect("tactics selector must be set");
    let selector_idx = state
        .players
        .iter()
        .position(|p| p.id == first_selector)
        .unwrap();
    let tactic_actions = enumerate_legal_actions(&state, selector_idx).actions;
    assert!(
        tactic_actions
            .iter()
            .any(|a| matches!(a, LegalAction::SelectTactic { .. })),
        "game must transition cleanly into normal tactics selection, got {tactic_actions:?}"
    );
}
