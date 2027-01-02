//! Rotation 2 adversarial audit for topic `information`.
//!
//! Structure:
//! - Group 1 (`from_setup`): Braevalar Shapeshift Step 1 (passing control) vs Step 2
//!   `ShapeshiftTypeSelect` broadcast event leak (failing check).
//! - Group 2 (`injected` Red City commerce): 1-card `BuyArtifact` auto-grant (passing
//!   control) vs normal 2-card `BuyArtifact -> SelectArtifact` broadcast event leak
//!   (failing check).
//! - Group 3 (`injected` 2P City adjacency): `determinize_state` legal-action invariance
//!   and competitive action-menu privacy around `ProposeCooperativeAssault` when an
//!   adjacent ally holds all Wounds (paired with 1-variable passing control).
//! - Group 4 (clean controls): face-down Keep/City enemies, face-down Volkare army &
//!   Ghostly Attacks tokens, and reveal-vs-undo checkpoints (`MysticalMap` & `Scouts`).

use arrayvec::ArrayVec;
use mk_data::cards::{
    CARD_BANNER_OF_GLORY, CARD_GOLDEN_GRAIL, CARD_MARCH, CARD_RAGE, CARD_RUBY_RING, CARD_STAMINA,
    CARD_SWIFTNESS, CARD_WOUND,
};
use mk_data::enemies::{
    ENEMY_ALTEM_GUARDSMEN, ENEMY_CROSSBOWMEN, ENEMY_DIGGERS, ENEMY_FIRE_MAGES, ENEMY_GUARDSMEN,
    ENEMY_PROWLERS, ENEMY_SWORDSMEN,
};
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::faction_tokens::MYSTICAL_MAP;
use mk_data::scenarios::{
    apply_higher_level_variant, full_conquest_2p, volkares_return_2p, SCENARIO_FULL_CONQUEST_2P,
    SCENARIO_VOLKARES_RETURN_2P,
};
use mk_data::skills::SKILL_BRAEVALAR_SHAPESHIFT;
use mk_data::tactics::{TACTIC_EARLY_BIRD, TACTIC_GREAT_START};
use mk_data::units::UNIT_SCOUTS;
use mk_engine::{
    action_pipeline::{apply_checked_action, ApplyResult},
    client_state::to_client_state,
    determinize::determinize_state,
    legal_actions::enumerate_legal_actions_with_undo,
    setup::{create_multiplayer_game, place_initial_tiles},
    undo::UndoStack,
};
use mk_types::{
    enums::{
        BasicManaColor, EnemyColor, Hero, RoundPhase, SiteType, Terrain, TileId, UnitState,
    },
    events::GameEvent,
    hex::HexCoord,
    ids::{CardId, EnemyTokenId, FactionTokenId, SkillId, UnitId, UnitInstanceId},
    legal_action::{HigherLevelDraftAction, LegalAction},
    pending::{ActivePending, ChoiceResolution, PendingChoice},
    rng::RngState,
    state::{
        CityState, GameState, GhostlyAttacksState, HexEnemy, HexState, OwnedFactionToken,
        PlayerFlags, PlayerUnit, Site,
    },
};

fn exec_checked(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    action: &LegalAction,
) -> ApplyResult {
    let legal = enumerate_legal_actions_with_undo(state, player_idx, undo);
    assert!(
        legal.actions.contains(action),
        "expected action {action:?} to be legal for player {player_idx}; legal={:?}",
        legal.actions
    );
    apply_checked_action(state, undo, player_idx, action, legal.epoch)
        .expect("checked legal action should succeed")
}

// =============================================================================
// Group 1 (`from_setup`): Braevalar Shapeshift Step 1 vs Step 2 broadcast events
// =============================================================================

/// Pure `from_setup` trace (zero state injection): starts a 2P Level-2 Full Conquest
/// game with Braevalar (P0) vs Tovak (P1), completes both players' Level-2 setup
/// skill picks, Higher-Level Drafts, and Round 1 Tactics via `apply_checked_action`,
/// returning a turn-start state where Braevalar owns `SKILL_BRAEVALAR_SHAPESHIFT`
/// and holds both `CARD_SWIFTNESS` and `CARD_MARCH` privately in hand.
fn reach_braevalar_shapeshift_from_setup() -> (GameState, UndoStack, u32) {
    let mut cfg = full_conquest_2p();
    apply_higher_level_variant(&mut cfg, 2, None).expect("higher-level variant level 2");

    for seed in 1u32..=400 {
        let mut state = create_multiplayer_game(
            seed,
            &[Hero::Braevalar, Hero::Tovak],
            cfg.clone(),
            SCENARIO_FULL_CONQUEST_2P,
        );
        place_initial_tiles(&mut state);
        let mut undo = UndoStack::new();

        // Check P0's Level-2 setup skill pair contains Shapeshift.
        let shapeshift_idx = match &state.players[0].pending.active {
            Some(ActivePending::LevelUpReward(reward)) => reward
                .drawn_skills
                .iter()
                .position(|s| s.as_str() == SKILL_BRAEVALAR_SHAPESHIFT),
            _ => None,
        };
        let Some(skill_index) = shapeshift_idx else {
            continue;
        };

        // P0 picks Shapeshift (setup Level-2 pick does not award an offer AA).
        exec_checked(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ChooseLevelUpSkill {
                skill_index,
                from_common_pool: false,
            },
        );
        // P0 finishes Higher-Level Draft without purchases (reshuffles + draws 5-card hand).
        exec_checked(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveHigherLevelDraft {
                action: HigherLevelDraftAction::Finish,
            },
        );

        // P1 resolves Level-2 setup skill pick + finishes Higher-Level Draft.
        exec_checked(
            &mut state,
            &mut undo,
            1,
            &LegalAction::ChooseLevelUpSkill {
                skill_index: 0,
                from_common_pool: false,
            },
        );
        exec_checked(
            &mut state,
            &mut undo,
            1,
            &LegalAction::ResolveHigherLevelDraft {
                action: HigherLevelDraftAction::Finish,
            },
        );

        // Round 1 Tactics selection: give Braevalar (P0) Early Bird so P0 acts first.
        while state.round_phase == RoundPhase::TacticsSelection {
            let chooser_idx = state
                .players
                .iter()
                .position(|p| Some(&p.id) == state.current_tactic_selector.as_ref())
                .expect("tactic chooser exists");
            let tactic_id = if chooser_idx == 0 {
                TACTIC_EARLY_BIRD
            } else {
                TACTIC_GREAT_START
            };
            exec_checked(
                &mut state,
                &mut undo,
                chooser_idx,
                &LegalAction::SelectTactic {
                    tactic_id: tactic_id.into(),
                },
            );
        }

        assert_eq!(state.round_phase, RoundPhase::PlayerTurns);
        assert_eq!(
            state.turn_order[state.current_player_index as usize],
            state.players[0].id
        );

        let has_swiftness = state.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_SWIFTNESS);
        let has_march = state.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_MARCH);
        if has_swiftness && has_march {
            return (state, undo, seed);
        }
    }
    panic!("no seed in 1..=400 yielded Braevalar with Shapeshift + Swiftness + March from_setup");
}

fn find_shapeshift_card_option_index(state: &GameState, target_card: &str) -> usize {
    match &state.players[0].pending.active {
        Some(ActivePending::Choice(PendingChoice {
            resolution: ChoiceResolution::ShapeshiftCardSelect { options },
            ..
        })) => options
            .iter()
            .position(|o| o.card_id.as_str() == target_card)
            .unwrap_or_else(|| panic!("expected {target_card} in ShapeshiftCardSelect options")),
        other => panic!("expected ShapeshiftCardSelect pending, got {other:?}"),
    }
}

#[test]
fn control_shapeshift_card_select_event_invariant_from_setup() {
    let (mut base_state, mut base_undo, seed) = reach_braevalar_shapeshift_from_setup();
    let opp_id = base_state.players[1].id.clone();

    // Activate Shapeshift via checked legal action.
    exec_checked(
        &mut base_state,
        &mut base_undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_BRAEVALAR_SHAPESHIFT),
        },
    );

    let swiftness_idx = find_shapeshift_card_option_index(&base_state, CARD_SWIFTNESS);
    let march_idx = find_shapeshift_card_option_index(&base_state, CARD_MARCH);

    let mut branch_swift = base_state.clone();
    let mut undo_swift = base_undo.clone();
    let res_swift = exec_checked(
        &mut branch_swift,
        &mut undo_swift,
        0,
        &LegalAction::ResolveChoice {
            choice_index: swiftness_idx,
        },
    );

    let mut branch_march = base_state.clone();
    let mut undo_march = base_undo.clone();
    let res_march = exec_checked(
        &mut branch_march,
        &mut undo_march,
        0,
        &LegalAction::ResolveChoice {
            choice_index: march_idx,
        },
    );

    // Opponent client view is identical in both branches, and pending options are redacted.
    let opp_swift = to_client_state(&branch_swift, &opp_id);
    let opp_march = to_client_state(&branch_march, &opp_id);
    assert_eq!(opp_swift, opp_march, "seed {seed}: Step 1 opponent client view must match");
    assert!(opp_swift.players[0].pending.as_ref().unwrap().options.is_empty());

    // Step 1 broadcast ChoiceResolved descriptions must match (redacted) across both private cards.
    let desc = |res: &ApplyResult| {
        res.events.iter().find_map(|e| match e {
            GameEvent::ChoiceResolved {
                chosen_description, ..
            } => chosen_description.clone(),
            _ => None,
        })
    };
    assert_eq!(
        desc(&res_swift),
        desc(&res_march),
        "seed {seed}: Step 1 ShapeshiftCardSelect description should be redacted"
    );
    println!("from_setup seed={seed}: Step 1 control redacted description={:?}", desc(&res_swift));
}

#[test]
fn shapeshift_type_select_broadcast_event_leaks_unplayed_hand_card_from_setup() {
    let (mut base_state, mut base_undo, seed) = reach_braevalar_shapeshift_from_setup();
    let opp_id = base_state.players[1].id.clone();

    exec_checked(
        &mut base_state,
        &mut base_undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_BRAEVALAR_SHAPESHIFT),
        },
    );

    let swiftness_idx = find_shapeshift_card_option_index(&base_state, CARD_SWIFTNESS);
    let march_idx = find_shapeshift_card_option_index(&base_state, CARD_MARCH);

    // Reach Step 2 (ShapeshiftTypeSelect) in two branches that are 100% identical to opponent P1.
    let mut branch_swift = base_state.clone();
    let mut undo_swift = base_undo.clone();
    exec_checked(
        &mut branch_swift,
        &mut undo_swift,
        0,
        &LegalAction::ResolveChoice {
            choice_index: swiftness_idx,
        },
    );

    let mut branch_march = base_state.clone();
    let mut undo_march = base_undo.clone();
    exec_checked(
        &mut branch_march,
        &mut undo_march,
        0,
        &LegalAction::ResolveChoice {
            choice_index: march_idx,
        },
    );

    assert_eq!(
        to_client_state(&branch_swift, &opp_id),
        to_client_state(&branch_march, &opp_id),
        "precondition: opponent view before Step 2 must be identical"
    );

    // Execute the exact same Step 2 action (choice_index = 0 -> Attack) in both branches.
    let action = LegalAction::ResolveChoice { choice_index: 0 };
    let res_swift = exec_checked(&mut branch_swift, &mut undo_swift, 0, &action);
    let res_march = exec_checked(&mut branch_march, &mut undo_march, 0, &action);

    // Neither card has been played; both remain private in P0's hand, and opponent view still matches.
    assert!(branch_swift.players[0].play_area.is_empty());
    assert!(branch_march.players[0].play_area.is_empty());
    assert_eq!(
        to_client_state(&branch_swift, &opp_id),
        to_client_state(&branch_march, &opp_id),
        "postcondition: opponent client view after Step 2 is still identical"
    );

    // Room-wide broadcast events must also remain invariant to unplayed private hand card identity.
    assert_eq!(
        res_swift.events, res_march.events,
        "seed {seed}: ShapeshiftTypeSelect leaked unplayed hand card properties in broadcast ChoiceResolved: swiftness={:?} vs march={:?}",
        res_swift.events, res_march.events
    );
}

// =============================================================================
// Group 2 (`injected` Red City commerce): BuyArtifact 1-card control vs SelectArtifact
// =============================================================================

/// Injected fixture: 2P Full Conquest with P0 interacting on a conquered Red City
/// with 12 Influence and a controlled `decks.artifact_deck`.
fn make_red_city_buy_artifact_fixture(artifact_deck: Vec<CardId>) -> (GameState, UndoStack) {
    let mut state = create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak],
        full_conquest_2p(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 0;

    let city_coord = HexCoord::new(0, 0);
    let p0_id = state.players[0].id.clone();
    state.map.hexes.insert(
        city_coord.key(),
        HexState {
            coord: city_coord,
            terrain: Terrain::Plains,
            tile_id: TileId::Core8RedCity,
            site: Some(Site {
                site_type: SiteType::City,
                owner: Some(p0_id.clone()),
                is_conquered: true,
                is_burned: false,
                is_secret: false,
                city_color: Some(BasicManaColor::Red),
                mine_color: None,
                deep_mine_colors: None,
            }),
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            shield_tokens: vec![p0_id],
        },
    );
    state.cities.insert(
        city_coord.key(),
        CityState {
            color: BasicManaColor::Red,
            garrison: Vec::new(),
            level: 5,
            secondary_color: None,
            partner_coord: None,
        },
    );

    state.players[0].position = Some(city_coord);
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].influence_points = 12;
    state.decks.artifact_deck = artifact_deck;
    state.decks.artifact_deck_initialized = true;

    (state, UndoStack::new())
}

#[test]
fn control_buy_artifact_single_card_deck_hides_gained_artifact_id_in_events() {
    let (mut world_a, mut undo_a) =
        make_red_city_buy_artifact_fixture(vec![CardId::from(CARD_RUBY_RING)]);
    let (mut world_b, mut undo_b) =
        make_red_city_buy_artifact_fixture(vec![CardId::from(CARD_BANNER_OF_GLORY)]);
    let opp_id = world_a.players[1].id.clone();

    assert_eq!(to_client_state(&world_a, &opp_id), to_client_state(&world_b, &opp_id));

    let res_a = exec_checked(&mut world_a, &mut undo_a, 0, &LegalAction::BuyArtifact);
    let res_b = exec_checked(&mut world_b, &mut undo_b, 0, &LegalAction::BuyArtifact);

    // Gained artifact sits face-down on top of P0's deed deck.
    assert_eq!(world_a.players[0].deck[0].as_str(), CARD_RUBY_RING);
    assert_eq!(world_b.players[0].deck[0].as_str(), CARD_BANNER_OF_GLORY);
    assert_eq!(to_client_state(&world_a, &opp_id), to_client_state(&world_b, &opp_id));

    // Broadcast events are identical and omit the private artifact ID.
    assert_eq!(res_a.events, res_b.events);
    let json_a = serde_json::to_string(&res_a.events).unwrap();
    assert!(!json_a.contains(CARD_RUBY_RING), "unexpected artifact leak: {json_a}");
    println!("1-card BuyArtifact control events={:?}", res_a.events);
}

#[test]
fn select_artifact_broadcast_event_leaks_kept_artifact_card_id() {
    let (mut world_a, mut undo_a) = make_red_city_buy_artifact_fixture(vec![
        CardId::from(CARD_RUBY_RING),
        CardId::from(CARD_GOLDEN_GRAIL),
    ]);
    let (mut world_b, mut undo_b) = make_red_city_buy_artifact_fixture(vec![
        CardId::from(CARD_BANNER_OF_GLORY),
        CardId::from(CARD_GOLDEN_GRAIL),
    ]);
    let opp_id = world_a.players[1].id.clone();

    // BuyArtifact draws 2 choices into hidden ArtifactSelection pending.
    exec_checked(&mut world_a, &mut undo_a, 0, &LegalAction::BuyArtifact);
    exec_checked(&mut world_b, &mut undo_b, 0, &LegalAction::BuyArtifact);

    let opp_pending_a = to_client_state(&world_a, &opp_id);
    let opp_pending_b = to_client_state(&world_b, &opp_id);
    assert_eq!(opp_pending_a, opp_pending_b);
    assert!(
        opp_pending_a.players[0]
            .pending
            .as_ref()
            .unwrap()
            .card_ids
            .is_empty(),
        "precondition: ArtifactSelection choices are hidden from opponent in client_state"
    );

    // P0 keeps the drawn artifact (placed face down on top of P0's deed deck).
    let res_a = exec_checked(
        &mut world_a,
        &mut undo_a,
        0,
        &LegalAction::SelectArtifact {
            card_id: CardId::from(CARD_RUBY_RING),
        },
    );
    let res_b = exec_checked(
        &mut world_b,
        &mut undo_b,
        0,
        &LegalAction::SelectArtifact {
            card_id: CardId::from(CARD_BANNER_OF_GLORY),
        },
    );

    assert_eq!(world_a.players[0].deck[0].as_str(), CARD_RUBY_RING);
    assert_eq!(world_b.players[0].deck[0].as_str(), CARD_BANNER_OF_GLORY);
    assert_eq!(
        to_client_state(&world_a, &opp_id),
        to_client_state(&world_b, &opp_id),
        "postcondition: opponent client view after SelectArtifact is identical"
    );

    // Room-wide broadcast events must stay invariant and must not reveal the private artifact ID.
    assert_eq!(
        res_a.events, res_b.events,
        "SelectArtifact leaked kept artifact ID in room-wide broadcast events: world_a={:?} vs world_b={:?}",
        res_a.events, res_b.events
    );
}

// =============================================================================
// Group 3 (`injected` 2P City adjacency): Cooperative Assault & determinize_state
// =============================================================================

/// Injected fixture: 2P Full Conquest with P0 and P1 on distinct Plains hexes
/// adjacent to an unconquered revealed Blue City with 2 defenders.
fn make_coop_city_adjacency_fixture(
    p1_hand: Vec<CardId>,
    p1_deck: Vec<CardId>,
    p1_token_flipped: bool,
) -> (GameState, UndoStack) {
    let mut state = create_multiplayer_game(
        42,
        &[Hero::Tovak, Hero::Arythea],
        full_conquest_2p(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 0;

    let city_coord = HexCoord::new(1, 0);
    let p0_coord = HexCoord::new(0, 0);
    let p1_coord = HexCoord::new(1, -1);

    let mut defenders = ArrayVec::new();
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
        (p0_coord, None, ArrayVec::new()),
        (p1_coord, None, ArrayVec::new()),
    ] {
        state.map.hexes.insert(
            coord.key(),
            HexState {
                coord,
                terrain: Terrain::Plains,
                tile_id: TileId::Core6BlueCity,
                site,
                rampaging_enemies: ArrayVec::new(),
                enemies,
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
    }
    state.cities.insert(
        city_coord.key(),
        CityState {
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

    (state, UndoStack::new())
}

#[test]
fn control_determinize_state_preserves_legal_actions_when_ally_token_flipped() {
    let (state, undo) = make_coop_city_adjacency_fixture(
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
    let base_actions = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
    assert!(
        !base_actions
            .iter()
            .any(|a| matches!(a, LegalAction::ProposeCooperativeAssault { .. })),
        "flipped ally should not be eligible"
    );

    for seed in 1u32..=32 {
        let mut rng = RngState::new(seed);
        let det = determinize_state(&state, 0, &mut rng);
        assert_eq!(to_client_state(&det, &p0_id), base_client, "seed {seed}");
        let det_actions = enumerate_legal_actions_with_undo(&det, 0, &undo).actions;
        assert_eq!(det_actions, base_actions, "seed {seed}");
    }
    println!("32 determinizations preserved both client_state and legal_actions when ally token flipped");
}

#[test]
fn determinize_state_violates_legal_action_invariance_on_propose_cooperative_assault() {
    let (state, undo) = make_coop_city_adjacency_fixture(
        vec![CardId::from(CARD_WOUND), CardId::from(CARD_WOUND)],
        vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_RAGE),
            CardId::from(CARD_STAMINA),
            CardId::from(CARD_SWIFTNESS),
        ],
        false, // unflipped Round Order token
    );
    let p0_id = state.players[0].id.clone();
    let base_client = to_client_state(&state, &p0_id);
    let base_actions = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
    assert!(
        !base_actions
            .iter()
            .any(|a| matches!(a, LegalAction::ProposeCooperativeAssault { .. })),
        "precondition: real state omits ProposeCooperativeAssault because P1 holds all Wounds"
    );

    for seed in 1u32..=32 {
        let mut rng = RngState::new(seed);
        let det = determinize_state(&state, 0, &mut rng);
        assert_eq!(
            to_client_state(&det, &p0_id),
            base_client,
            "seed {seed}: client_state matches"
        );
        let det_actions = enumerate_legal_actions_with_undo(&det, 0, &undo).actions;
        assert_eq!(
            det_actions, base_actions,
            "seed {seed}: determinize_state violated legal-action invariance (det added ProposeCooperativeAssault after shuffling non-Wounds into P1 hand)"
        );
    }
}

#[test]
fn propose_cooperative_assault_menu_leaks_rival_all_wounds_hand() {
    let (world_all_wounds, undo_a) = make_coop_city_adjacency_fixture(
        vec![CardId::from(CARD_WOUND), CardId::from(CARD_WOUND)],
        vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)],
        false,
    );
    let (world_one_non_wound, undo_b) = make_coop_city_adjacency_fixture(
        vec![CardId::from(CARD_MARCH), CardId::from(CARD_WOUND)],
        vec![CardId::from(CARD_WOUND), CardId::from(CARD_RAGE)],
        false,
    );
    let p0_id = world_all_wounds.players[0].id.clone();

    // Observer P0 sees byte-identical client state in both worlds.
    assert_eq!(
        to_client_state(&world_all_wounds, &p0_id),
        to_client_state(&world_one_non_wound, &p0_id)
    );

    let actions_a = enumerate_legal_actions_with_undo(&world_all_wounds, 0, &undo_a).actions;
    let actions_b = enumerate_legal_actions_with_undo(&world_one_non_wound, 0, &undo_b).actions;
    assert_eq!(
        actions_a, actions_b,
        "observer P0 legal action menu leaks whether rival P1's hidden hand is all Wounds (all_wounds_coop={} vs one_non_wound_coop={})",
        actions_a.iter().any(|a| matches!(a, LegalAction::ProposeCooperativeAssault { .. })),
        actions_b.iter().any(|a| matches!(a, LegalAction::ProposeCooperativeAssault { .. })),
    );
}

// =============================================================================
// Group 4 (Clean Controls): Face-Down Map/Volkare/Ghostly Zones & Undo Checkpoints
// =============================================================================

#[test]
fn control_facedown_keep_and_city_enemies_hidden_and_determinize_invariant() {
    let mut world_a = create_multiplayer_game(
        77,
        &[Hero::Tovak, Hero::Arythea],
        full_conquest_2p(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    place_initial_tiles(&mut world_a);
    world_a.round_phase = RoundPhase::PlayerTurns;
    world_a.current_player_index = 0;

    let keep_coord = HexCoord::new(2, 0);
    let mut keep_enemies = ArrayVec::new();
    keep_enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_GUARDSMEN, 1)),
        color: EnemyColor::Gray,
        is_revealed: false,
    });
    world_a.map.hexes.insert(
        keep_coord.key(),
        HexState {
            coord: keep_coord,
            terrain: Terrain::Hills,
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
            rampaging_enemies: ArrayVec::new(),
            enemies: keep_enemies,
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );

    let mut world_b = world_a.clone();
    world_b.map.hexes.get_mut(&keep_coord.key()).unwrap().enemies[0].token_id =
        EnemyTokenId::from(format_enemy_token_id(ENEMY_SWORDSMEN, 1));

    let p0_id = world_a.players[0].id.clone();
    let undo = UndoStack::new();
    let client_a = to_client_state(&world_a, &p0_id);
    let client_b = to_client_state(&world_b, &p0_id);
    assert_eq!(client_a, client_b);
    assert!(client_a.map.hexes[&keep_coord.key()].enemies[0]
        .token_id
        .is_none());
    assert_eq!(
        enumerate_legal_actions_with_undo(&world_a, 0, &undo).actions,
        enumerate_legal_actions_with_undo(&world_b, 0, &undo).actions
    );

    let mut seen_tokens = std::collections::BTreeSet::new();
    for seed in 1u32..=16 {
        let mut rng = RngState::new(seed);
        let det = determinize_state(&world_a, 0, &mut rng);
        assert_eq!(to_client_state(&det, &p0_id), client_a);
        assert_eq!(
            enumerate_legal_actions_with_undo(&det, 0, &undo).actions,
            enumerate_legal_actions_with_undo(&world_a, 0, &undo).actions
        );
        seen_tokens.insert(det.map.hexes[&keep_coord.key()].enemies[0].token_id.clone());
    }
    assert!(seen_tokens.len() > 1, "determinize_state should resample face-down Keep enemy");
}

#[test]
fn control_facedown_volkare_army_and_ghostly_tokens_hidden_and_determinize_invariant() {
    let mut world_a = create_multiplayer_game(
        88,
        &[Hero::Tovak, Hero::Arythea],
        volkares_return_2p(),
        SCENARIO_VOLKARES_RETURN_2P,
    );
    place_initial_tiles(&mut world_a);
    world_a.round_phase = RoundPhase::PlayerTurns;
    world_a.current_player_index = 0;

    // Attach face-down Ghostly Attacks tokens alongside Volkare's unrevealed army tokens.
    world_a.ghostly_attacks = Some(GhostlyAttacksState {
        brown_token: Some(EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1))),
        red_token: Some(EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))),
        pending_turn_triggers: Default::default(),
        queued_attacks: Default::default(),
    });

    let mut world_b = world_a.clone();
    // Swap face-down Volkare token and Ghostly Attack tokens with different tokens.
    if let Some(ref mut v) = world_b.volkare {
        if let Some(ref mut army) = v.army {
            for tok in &mut army.tokens {
                if !tok.is_revealed {
                    tok.token_id = match tok.color {
                        EnemyColor::White => {
                            EnemyTokenId::from(format_enemy_token_id(ENEMY_ALTEM_GUARDSMEN, 2))
                        }
                        EnemyColor::Gray => {
                            EnemyTokenId::from(format_enemy_token_id(ENEMY_CROSSBOWMEN, 2))
                        }
                        _ => tok.token_id.clone(),
                    };
                }
            }
        }
    }
    if let Some(ref mut ga) = world_b.ghostly_attacks {
        ga.brown_token = Some(EnemyTokenId::from(format_enemy_token_id(ENEMY_SWORDSMEN, 2)));
        ga.red_token = Some(EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 2)));
    }

    let p0_id = world_a.players[0].id.clone();
    let undo = UndoStack::new();
    let client_a = to_client_state(&world_a, &p0_id);
    let client_b = to_client_state(&world_b, &p0_id);
    assert_eq!(client_a, client_b);
    assert_eq!(
        enumerate_legal_actions_with_undo(&world_a, 0, &undo).actions,
        enumerate_legal_actions_with_undo(&world_b, 0, &undo).actions
    );

    let mut rng = RngState::new(99);
    let det = determinize_state(&world_a, 0, &mut rng);
    assert_eq!(to_client_state(&det, &p0_id), client_a);
    assert_eq!(
        enumerate_legal_actions_with_undo(&det, 0, &undo).actions,
        enumerate_legal_actions_with_undo(&world_a, 0, &undo).actions
    );
}

#[test]
fn control_mystical_map_reveal_sets_undo_checkpoint() {
    let mut state = create_multiplayer_game(
        55,
        &[Hero::Tovak, Hero::Arythea],
        full_conquest_2p(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 0;
    // Place P0 on an explored hex within Mystical Map range of an unfilled tile slot.
    let unfilled_center = state
        .map
        .tile_slots
        .values()
        .find(|s| !s.filled)
        .expect("unfilled tile slot exists")
        .coord;
    let frontier_hex = state
        .map
        .hexes
        .values()
        .min_by_key(|h| h.coord.distance(unfilled_center))
        .expect("frontier hex exists")
        .coord;
    state.players[0].position = Some(frontier_hex);
    state.players[0]
        .faction_tokens
        .push(OwnedFactionToken {
            token_id: FactionTokenId::from(MYSTICAL_MAP),
            acquired_this_turn: false,
        });

    let mut undo = UndoStack::new();
    let side_action = enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .into_iter()
        .find(|a| matches!(a, LegalAction::PlayCardSideways { .. }))
        .expect("reversible sideways play");
    exec_checked(&mut state, &mut undo, 0, &side_action);
    assert!(undo.can_undo(), "precondition: undo available before Mystical Map");

    exec_checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseFactionToken {
            token_id: FactionTokenId::from(MYSTICAL_MAP),
        },
    );
    if matches!(
        state.players[0].pending.active,
        Some(ActivePending::Choice(PendingChoice {
            resolution: ChoiceResolution::MysticalMapSlot { .. },
            ..
        }))
    ) {
        exec_checked(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveChoice { choice_index: 0 },
        );
    }
    assert!(!undo.can_undo(), "Mystical Map tile reveal must set undo checkpoint");
}

#[test]
fn control_scouts_peek_sets_undo_checkpoint() {
    let mut scout_state = create_multiplayer_game(
        56,
        &[Hero::Tovak, Hero::Arythea],
        full_conquest_2p(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    place_initial_tiles(&mut scout_state);
    scout_state.round_phase = RoundPhase::PlayerTurns;
    scout_state.current_player_index = 0;
    let keep_coord = HexCoord::new(1, 0);
    let mut keep_enemies = ArrayVec::new();
    keep_enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_GUARDSMEN, 1)),
        color: EnemyColor::Gray,
        is_revealed: false,
    });
    scout_state.map.hexes.insert(
        keep_coord.key(),
        HexState {
            coord: keep_coord,
            terrain: Terrain::Hills,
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
            rampaging_enemies: ArrayVec::new(),
            enemies: keep_enemies,
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
    let scout_inst = UnitInstanceId::from(format!("{UNIT_SCOUTS}_1"));
    scout_state.players[0].units.push(PlayerUnit {
        instance_id: scout_inst.clone(),
        unit_id: UnitId::from(UNIT_SCOUTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });

    let mut scout_undo = UndoStack::new();
    let side_action = enumerate_legal_actions_with_undo(&scout_state, 0, &scout_undo)
        .actions
        .into_iter()
        .find(|a| matches!(a, LegalAction::PlayCardSideways { .. }))
        .expect("reversible sideways play");
    exec_checked(&mut scout_state, &mut scout_undo, 0, &side_action);
    assert!(scout_undo.can_undo(), "precondition: undo available before Scouts peek");

    let scout_activate = enumerate_legal_actions_with_undo(&scout_state, 0, &scout_undo)
        .actions
        .into_iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::ActivateUnit { unit_instance_id, ability_index: 1 }
                    if *unit_instance_id == scout_inst
            )
        })
        .expect("Scouts peek ability should be legal");
    exec_checked(&mut scout_state, &mut scout_undo, 0, &scout_activate);
    if matches!(
        scout_state.players[0].pending.active,
        Some(ActivePending::UnitAbilityChoice { .. })
    ) {
        exec_checked(
            &mut scout_state,
            &mut scout_undo,
            0,
            &LegalAction::ResolveChoice { choice_index: 0 },
        );
    }
    assert!(!scout_undo.can_undo(), "Scouts enemy peek must set undo checkpoint");
}
