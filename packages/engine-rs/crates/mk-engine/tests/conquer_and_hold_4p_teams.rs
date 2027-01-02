//! Integration tests for GitHub issue #1936: 4-player Conquer and Hold mandatory
//! 2v2 Team Game mode (`teams_enabled`) and early side concession (`allows_concede`).

use arrayvec::ArrayVec;
use mk_data::scenarios::{
    conquer_and_hold_2p, conquer_and_hold_2p_revealed, conquer_and_hold_3p,
    conquer_and_hold_3p_revealed, conquer_and_hold_4p, conquer_and_hold_4p_revealed,
    SCENARIO_CONQUER_AND_HOLD_2P, SCENARIO_CONQUER_AND_HOLD_2P_REVEALED,
    SCENARIO_CONQUER_AND_HOLD_3P, SCENARIO_CONQUER_AND_HOLD_3P_REVEALED,
    SCENARIO_CONQUER_AND_HOLD_4P, SCENARIO_CONQUER_AND_HOLD_4P_REVEALED,
};
use mk_engine::action_pipeline::apply_checked_action;
use mk_engine::client_state::to_client_state;
use mk_engine::end_turn::{can_concede, concede_game, resolve_concede_winner, ConcedeError};
use mk_engine::legal_actions::enumerate_legal_actions;
use mk_engine::setup::{place_initial_tiles, try_create_multiplayer_game_with_teams, SetupError};
use mk_engine::teams::{are_allies, are_teammates, can_pvp, DEFAULT_2V2_TEAMS};
use mk_engine::undo::UndoStack;
use mk_types::enums::{Hero, RoundPhase, SiteType, Team, Terrain, TileId};
use mk_types::events::{GameEvent, GAME_ENDED_REASON_CONCEDED};
use mk_types::hex::HexCoord;
use mk_types::ids::PlayerId;
use mk_types::legal_action::LegalAction;
use mk_types::scoring::{BaseScoreMode, ScoringModuleType};
use mk_types::state::{GameState, HexState, ScenarioConfig, Site};

const HEROES_2P: [Hero; 2] = [Hero::Arythea, Hero::Tovak];
const HEROES_3P: [Hero; 3] = [Hero::Arythea, Hero::Tovak, Hero::Goldyx];
const HEROES_4P: [Hero; 4] = [Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas];
const TEAMS_AABB: [Team; 4] = [Team::TeamA, Team::TeamA, Team::TeamB, Team::TeamB];
const TEAMS_UNBALANCED_3V1: [Team; 4] = [Team::TeamA, Team::TeamA, Team::TeamA, Team::TeamB];

fn conquer_and_hold_4p_variants() -> [(&'static str, ScenarioConfig); 2] {
    [
        (SCENARIO_CONQUER_AND_HOLD_4P, conquer_and_hold_4p()),
        (
            SCENARIO_CONQUER_AND_HOLD_4P_REVEALED,
            conquer_and_hold_4p_revealed(),
        ),
    ]
}

fn add_owned_site(state: &mut GameState, coord: HexCoord, site_type: SiteType, owner: &PlayerId) {
    let mut hex = HexState {
        coord,
        terrain: Terrain::Plains,
        tile_id: TileId::Countryside3,
        site: Some(Site {
            site_type,
            owner: Some(owner.clone()),
            is_conquered: true,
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
    };
    hex.shield_tokens.push(owner.clone());
    state.map.hexes.insert(coord.key(), hex);
}

fn complete_tactics_selection_legally(state: &mut GameState, undo: &mut UndoStack) {
    while state.round_phase == RoundPhase::TacticsSelection {
        let sel = state
            .current_tactic_selector
            .as_ref()
            .expect("tactic selector present");
        let idx = state
            .players
            .iter()
            .position(|p| &p.id == sel)
            .expect("selector in players");
        let action = enumerate_legal_actions(state, idx)
            .actions
            .into_iter()
            .find(|a| matches!(a, LegalAction::SelectTactic { .. }))
            .expect("SelectTactic must be legal");
        let epoch = state.action_epoch;
        apply_checked_action(state, undo, idx, &action, epoch).expect("SelectTactic must succeed");
    }
}

fn finish_multiplayer_game_legally(state: &mut GameState, undo: &mut UndoStack) {
    for step in 0..800 {
        if state.game_ended {
            return;
        }
        let active_idx = if state.round_phase == RoundPhase::TacticsSelection {
            let sel = state
                .current_tactic_selector
                .as_ref()
                .expect("tactic selector present");
            state
                .players
                .iter()
                .position(|p| &p.id == sel)
                .expect("selector in players")
        } else {
            let cur_id = &state.turn_order[state.current_player_index as usize];
            state
                .players
                .iter()
                .position(|p| &p.id == cur_id)
                .expect("current turn_order player")
        };

        let actions = enumerate_legal_actions(state, active_idx).actions;
        let pick = if state.round_phase == RoundPhase::TacticsSelection {
            actions
                .iter()
                .find(|a| matches!(a, LegalAction::SelectTactic { .. }))
                .cloned()
        } else {
            actions
                .iter()
                .find(|a| matches!(a, LegalAction::AnnounceEndOfRound))
                .or_else(|| {
                    actions
                        .iter()
                        .find(|a| matches!(a, LegalAction::ForfeitTurn))
                })
                .or_else(|| actions.iter().find(|a| matches!(a, LegalAction::EndTurn)))
                .or_else(|| {
                    actions.iter().find(|a| {
                        matches!(
                            a,
                            LegalAction::PlayCardSideways { .. }
                                | LegalAction::PlayCardBasic { .. }
                        )
                    })
                })
                .or_else(|| {
                    actions
                        .iter()
                        .find(|a| matches!(a, LegalAction::DeclareRest))
                })
                .or_else(|| {
                    actions
                        .iter()
                        .find(|a| matches!(a, LegalAction::CompleteRest { .. }))
                })
                .or_else(|| actions.first())
                .cloned()
        }
        .unwrap_or_else(|| panic!("no legal action for p{active_idx} at step {step}"));

        let epoch = state.action_epoch;
        apply_checked_action(state, undo, active_idx, &pick, epoch).unwrap_or_else(|err| {
            panic!("checked action {pick:?} for p{active_idx} failed: {err:?}")
        });
    }
    panic!("multiplayer game did not end within 800 steps");
}

#[test]
fn conquer_and_hold_4p_enables_mandatory_2v2_teams_vp_scoring_and_concede() {
    for (scenario_id, config) in conquer_and_hold_4p_variants() {
        let mut state = try_create_multiplayer_game_with_teams(
            503,
            &HEROES_4P,
            Some(&TEAMS_AABB),
            config,
            scenario_id,
        )
        .unwrap_or_else(|err| panic!("{scenario_id} must accept 2v2 team setup: {err:?}"));
        place_initial_tiles(&mut state);

        assert!(
            state.scenario_config.teams_enabled,
            "{scenario_id} must set teams_enabled"
        );
        assert!(
            state.scenario_config.allows_concede,
            "{scenario_id} must set allows_concede"
        );

        let mut undo = UndoStack::new();
        complete_tactics_selection_legally(&mut state, &mut undo);

        for (idx, player) in state.players.iter().enumerate() {
            assert!(
                can_concede(&state, idx).is_ok(),
                "{scenario_id}: player {idx} must be allowed to concede during active round"
            );
            assert!(
                to_client_state(&state, &player.id).concede_allowed,
                "{scenario_id}: client state for player {idx} must expose concede_allowed"
            );
        }

        // Team A: P0 has 2 Keeps (6 VP) + P1 has 2 Keeps (6 VP) = 12 VP.
        // Team B: P2 has 1 Keep (3 VP) + 3 Mage Towers (6 VP) = 9 VP, P3 has 0 VP = 9 VP.
        // Under individual FFA scoring, P2 (9 VP) would beat P0 (6 VP) and P1 (6 VP).
        let ids: Vec<PlayerId> = state.players.iter().map(|p| p.id.clone()).collect();
        add_owned_site(&mut state, HexCoord::new(10, 50), SiteType::Keep, &ids[0]);
        add_owned_site(&mut state, HexCoord::new(11, 50), SiteType::Keep, &ids[0]);
        add_owned_site(&mut state, HexCoord::new(12, 50), SiteType::Keep, &ids[1]);
        add_owned_site(&mut state, HexCoord::new(13, 50), SiteType::Keep, &ids[1]);
        add_owned_site(&mut state, HexCoord::new(14, 50), SiteType::Keep, &ids[2]);
        add_owned_site(
            &mut state,
            HexCoord::new(15, 50),
            SiteType::MageTower,
            &ids[2],
        );
        add_owned_site(
            &mut state,
            HexCoord::new(16, 50),
            SiteType::MageTower,
            &ids[2],
        );
        add_owned_site(
            &mut state,
            HexCoord::new(17, 50),
            SiteType::MageTower,
            &ids[2],
        );

        state.round = state.scenario_config.total_rounds;
        finish_multiplayer_game_legally(&mut state, &mut undo);
        assert!(state.game_ended);

        let final_res = state
            .final_score_result
            .as_ref()
            .expect("final_score_result populated");
        assert_eq!(
            final_res.config.base_score_mode,
            BaseScoreMode::VictoryPoints
        );
        let team_results = final_res
            .team_results
            .as_ref()
            .expect("team_results must be populated for 4P Conquer and Hold");
        assert_eq!(team_results.len(), 2);
        assert_eq!(team_results[0].team, Team::TeamA);
        assert_eq!(team_results[0].total_score, 12);
        assert_eq!(
            team_results[0].module_results[0].module_type,
            ScoringModuleType::VictoryPoints
        );
        assert_eq!(team_results[0].module_results[0].points, 12);
        assert_eq!(team_results[1].team, Team::TeamB);
        assert_eq!(team_results[1].total_score, 9);
        assert_eq!(team_results[1].module_results[0].points, 9);
        assert_eq!(final_res.winning_team, Some(Team::TeamA));
        assert!(!final_res.is_tied);
        assert_eq!(state.winning_player_id, Some(ids[0].clone()));

        // Player results mirror their team's score.
        assert_eq!(final_res.player_results[0].total_score, 12);
        assert_eq!(final_res.player_results[1].total_score, 12);
        assert_eq!(final_res.player_results[2].total_score, 9);
        assert_eq!(final_res.player_results[3].total_score, 9);

        let client_end = to_client_state(&state, &ids[0]);
        assert!(!client_end.concede_allowed);
        assert_eq!(
            client_end
                .final_score_result
                .as_ref()
                .and_then(|r| r.winning_team),
            Some(Team::TeamA)
        );
    }
}

#[test]
fn conquer_and_hold_4p_team_setup_defaults_validation_and_predicates() {
    for (scenario_id, config) in conquer_and_hold_4p_variants() {
        // Omitting explicit teams applies DEFAULT_2V2_TEAMS ([TeamA, TeamB, TeamA, TeamB]).
        let default_state = try_create_multiplayer_game_with_teams(
            504,
            &HEROES_4P,
            None,
            config.clone(),
            scenario_id,
        )
        .unwrap_or_else(|err| panic!("{scenario_id} default team setup failed: {err:?}"));
        let default_teams: Vec<Option<Team>> =
            default_state.players.iter().map(|p| p.team).collect();
        assert_eq!(
            default_teams,
            DEFAULT_2V2_TEAMS.into_iter().map(Some).collect::<Vec<_>>(),
            "{scenario_id} must default to alternating 2v2 teams"
        );

        // Unbalanced 3v1 teams must be rejected.
        let err = try_create_multiplayer_game_with_teams(
            505,
            &HEROES_4P,
            Some(&TEAMS_UNBALANCED_3V1),
            config.clone(),
            scenario_id,
        )
        .expect_err("3v1 team assignment must fail");
        assert!(
            matches!(err, SetupError::InvalidTeamAssignment(_)),
            "{scenario_id}: expected InvalidTeamAssignment, got {err:?}"
        );

        // Explicit [A, A, B, B] enforces teammate vs opponent PvP and ally predicates.
        let custom_state = try_create_multiplayer_game_with_teams(
            506,
            &HEROES_4P,
            Some(&TEAMS_AABB),
            config,
            scenario_id,
        )
        .expect("balanced [A, A, B, B] must succeed");
        let ids: Vec<PlayerId> = custom_state.players.iter().map(|p| p.id.clone()).collect();
        assert!(are_teammates(&custom_state, &ids[0], &ids[1]));
        assert!(are_allies(&custom_state, &ids[0], &ids[1]));
        assert!(!can_pvp(&custom_state, &ids[0], &ids[1]));
        assert!(!are_teammates(&custom_state, &ids[0], &ids[2]));
        assert!(!are_allies(&custom_state, &ids[0], &ids[2]));
        assert!(can_pvp(&custom_state, &ids[0], &ids[2]));
    }
}

#[test]
fn conquer_and_hold_4p_vp_tie_produces_no_winner() {
    for (scenario_id, config) in conquer_and_hold_4p_variants() {
        let mut state = try_create_multiplayer_game_with_teams(
            507,
            &HEROES_4P,
            Some(&TEAMS_AABB),
            config,
            scenario_id,
        )
        .expect("2v2 team setup");
        place_initial_tiles(&mut state);

        // Team A: P0 1 Keep (3) + P1 3 Mage Towers (6) = 9 VP.
        // Team B: P2 2 Keeps (6) + P3 1 Keep (3) = 9 VP.
        let ids: Vec<PlayerId> = state.players.iter().map(|p| p.id.clone()).collect();
        add_owned_site(&mut state, HexCoord::new(10, 50), SiteType::Keep, &ids[0]);
        add_owned_site(
            &mut state,
            HexCoord::new(11, 50),
            SiteType::MageTower,
            &ids[1],
        );
        add_owned_site(
            &mut state,
            HexCoord::new(12, 50),
            SiteType::MageTower,
            &ids[1],
        );
        add_owned_site(
            &mut state,
            HexCoord::new(13, 50),
            SiteType::MageTower,
            &ids[1],
        );
        add_owned_site(&mut state, HexCoord::new(14, 50), SiteType::Keep, &ids[2]);
        add_owned_site(&mut state, HexCoord::new(15, 50), SiteType::Keep, &ids[2]);
        add_owned_site(&mut state, HexCoord::new(16, 50), SiteType::Keep, &ids[3]);

        state.round = state.scenario_config.total_rounds;
        let mut undo = UndoStack::new();
        finish_multiplayer_game_legally(&mut state, &mut undo);

        assert!(state.game_ended);
        assert_eq!(
            state.winning_player_id, None,
            "{scenario_id}: tied teams must have no winner"
        );
        let final_res = state
            .final_score_result
            .as_ref()
            .expect("final_score_result present");
        assert!(final_res.is_tied);
        assert_eq!(final_res.winning_team, None);
        let teams = final_res.team_results.as_ref().expect("team_results");
        assert_eq!(teams[0].total_score, 9);
        assert_eq!(teams[1].total_score, 9);
    }
}

#[test]
fn conquer_and_hold_4p_concede_awards_opposing_team_overriding_vp_lead() {
    for (scenario_id, config) in conquer_and_hold_4p_variants() {
        // Case A: Team A concedes despite leading on VP -> Team B wins.
        let mut state_a = try_create_multiplayer_game_with_teams(
            508,
            &HEROES_4P,
            Some(&TEAMS_AABB),
            config.clone(),
            scenario_id,
        )
        .expect("2v2 team setup");
        place_initial_tiles(&mut state_a);
        let mut undo_a = UndoStack::new();
        complete_tactics_selection_legally(&mut state_a, &mut undo_a);

        let ids_a: Vec<PlayerId> = state_a.players.iter().map(|p| p.id.clone()).collect();
        add_owned_site(
            &mut state_a,
            HexCoord::new(10, 50),
            SiteType::Keep,
            &ids_a[0],
        );
        add_owned_site(
            &mut state_a,
            HexCoord::new(11, 50),
            SiteType::Keep,
            &ids_a[1],
        );

        assert_eq!(resolve_concede_winner(&state_a, 1).unwrap(), ids_a[2]);
        let events = concede_game(&mut state_a, &mut undo_a, 1)
            .unwrap_or_else(|err| panic!("{scenario_id}: Team A concede must succeed: {err:?}"));
        assert!(
            events.iter().any(|e| matches!(
                e,
                GameEvent::GameEnded { reason, .. } if reason == GAME_ENDED_REASON_CONCEDED
            )),
            "{scenario_id}: concede must emit GameEnded(player_conceded)"
        );
        assert!(state_a.game_ended);
        assert_eq!(state_a.winning_player_id, Some(ids_a[2].clone()));
        let res_a = state_a
            .final_score_result
            .as_ref()
            .expect("final_score_result");
        assert_eq!(res_a.winning_team, Some(Team::TeamB));
        assert!(!res_a.is_tied);
        assert_eq!(
            res_a.conceded_by_player_id.as_deref(),
            Some(ids_a[1].as_str())
        );
        assert!(!to_client_state(&state_a, &ids_a[0]).concede_allowed);
        assert_eq!(
            concede_game(&mut state_a, &mut undo_a, 2),
            Err(ConcedeError::GameAlreadyEnded)
        );

        // Case B: Team B concedes at 0-0 tie -> Team A wins and is_tied is cleared.
        let mut state_b = try_create_multiplayer_game_with_teams(
            509,
            &HEROES_4P,
            Some(&TEAMS_AABB),
            config,
            scenario_id,
        )
        .expect("2v2 team setup");
        place_initial_tiles(&mut state_b);
        let mut undo_b = UndoStack::new();
        complete_tactics_selection_legally(&mut state_b, &mut undo_b);

        let ids_b: Vec<PlayerId> = state_b.players.iter().map(|p| p.id.clone()).collect();
        concede_game(&mut state_b, &mut undo_b, 3).expect("Team B concede succeeds");
        assert_eq!(state_b.winning_player_id, Some(ids_b[0].clone()));
        let res_b = state_b
            .final_score_result
            .as_ref()
            .expect("final_score_result");
        assert_eq!(res_b.winning_team, Some(Team::TeamA));
        assert!(!res_b.is_tied);
        assert_eq!(
            res_b.conceded_by_player_id.as_deref(),
            Some(ids_b[3].as_str())
        );
    }
}

#[test]
fn control_conquer_and_hold_2p_and_3p_remain_non_team_with_expected_concede_rules() {
    // 2P standard & revealed: non-team 1v1, rejects team assignments, allows concede, individual VP.
    for (scenario_id, config) in [
        (SCENARIO_CONQUER_AND_HOLD_2P, conquer_and_hold_2p()),
        (
            SCENARIO_CONQUER_AND_HOLD_2P_REVEALED,
            conquer_and_hold_2p_revealed(),
        ),
    ] {
        assert!(!config.teams_enabled, "{scenario_id} must not enable teams");
        assert!(config.allows_concede, "{scenario_id} must allow concede");

        let team_err = try_create_multiplayer_game_with_teams(
            510,
            &HEROES_2P,
            Some(&[Team::TeamA, Team::TeamB]),
            config.clone(),
            scenario_id,
        )
        .expect_err("2P Conquer and Hold must reject explicit teams");
        assert!(matches!(team_err, SetupError::InvalidTeamAssignment(_)));

        let mut state =
            try_create_multiplayer_game_with_teams(511, &HEROES_2P, None, config, scenario_id)
                .expect("2P setup without teams");
        place_initial_tiles(&mut state);
        assert!(state.players.iter().all(|p| p.team.is_none()));

        let mut undo = UndoStack::new();
        complete_tactics_selection_legally(&mut state, &mut undo);
        let ids: Vec<PlayerId> = state.players.iter().map(|p| p.id.clone()).collect();
        assert!(can_concede(&state, 0).is_ok());
        assert!(to_client_state(&state, &ids[0]).concede_allowed);

        // Concede awards individual opponent without team_results / winning_team.
        concede_game(&mut state, &mut undo, 0).expect("2P concede succeeds");
        assert_eq!(state.winning_player_id, Some(ids[1].clone()));
        let res = state.final_score_result.as_ref().expect("final score");
        assert!(res.team_results.is_none());
        assert_eq!(res.winning_team, None);
        assert_eq!(res.conceded_by_player_id.as_deref(), Some(ids[0].as_str()));
    }

    // 3P standard & revealed: FFA variant, non-team, concede disabled.
    for (scenario_id, config) in [
        (SCENARIO_CONQUER_AND_HOLD_3P, conquer_and_hold_3p()),
        (
            SCENARIO_CONQUER_AND_HOLD_3P_REVEALED,
            conquer_and_hold_3p_revealed(),
        ),
    ] {
        assert!(!config.teams_enabled, "{scenario_id} must not enable teams");
        assert!(
            !config.allows_concede,
            "{scenario_id} must disallow concede"
        );

        let mut state =
            try_create_multiplayer_game_with_teams(512, &HEROES_3P, None, config, scenario_id)
                .expect("3P setup without teams");
        place_initial_tiles(&mut state);
        let mut undo = UndoStack::new();
        complete_tactics_selection_legally(&mut state, &mut undo);
        assert_eq!(
            can_concede(&state, 0),
            Err(ConcedeError::NotAllowedInScenario)
        );
        assert!(!to_client_state(&state, &state.players[0].id).concede_allowed);
    }
}
