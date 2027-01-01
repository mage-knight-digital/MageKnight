//! Integration tests for GitHub issue #466: Scenario — One to Return.

use mk_data::cards::CARD_MANA_MELTDOWN;
use mk_data::scenarios::{
    get_scenario, SCENARIO_ONE_TO_RETURN_2P, SCENARIO_ONE_TO_RETURN_3P, SCENARIO_ONE_TO_RETURN_4P,
    SCENARIO_ONE_TO_RETURN_EPIC_2P, SCENARIO_ONE_TO_RETURN_EPIC_3P,
    SCENARIO_ONE_TO_RETURN_EPIC_4P,
};
use mk_data::skills::SKILL_TOVAK_MOTIVATION;
use mk_data::tactics::TACTIC_EARLY_BIRD;
use mk_engine::action_pipeline::apply_legal_action;
use mk_engine::client_state::to_client_state;
use mk_engine::end_turn::{end_turn, EndTurnResult};
use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
use mk_engine::movement::{
    can_initiate_pvp, evaluate_move_entry, execute_move, is_multi_hero_space,
};
use mk_engine::setup::{create_multiplayer_game, place_initial_tiles};
use mk_engine::undo::UndoStack;
use mk_types::enums::*;
use mk_types::events::{
    GameEvent, GAME_ENDED_REASON_ALL_PLAYERS_ELIMINATED, GAME_ENDED_REASON_PORTAL_RETURN_NO_WINNER,
    GAME_ENDED_REASON_PORTAL_RETURN_VICTORY, PLAYER_ELIMINATED_REASON_PORTAL_CLOSED_DAY_1,
};
use mk_types::hex::HexCoord;
use mk_types::ids::{CardId, SkillId, TacticId};
use mk_types::legal_action::LegalAction;
use mk_types::scoring::BaseScoreMode;
use mk_types::state::*;

const PORTAL: HexCoord = HexCoord { q: 0, r: 0 };
const OFF_PORTAL: HexCoord = HexCoord { q: 1, r: 0 };

fn setup_otr(seed: u32, scenario_id: &str, heroes: &[Hero]) -> GameState {
    let config = get_scenario(scenario_id).expect("scenario must exist");
    let mut state = create_multiplayer_game(seed, heroes, config, scenario_id);
    place_initial_tiles(&mut state);
    state
}

fn enter_player_turns(state: &mut GameState) {
    state.round_phase = RoundPhase::PlayerTurns;
    state.tactics_selection_order.clear();
    state.current_tactic_selector = None;
    state.current_player_index = 0;
    for player in &mut state.players {
        player.selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
    }
    state.turn_order = state
        .players
        .iter()
        .filter(|p| !p.flags.contains(PlayerFlags::ELIMINATED))
        .map(|p| p.id.clone())
        .collect();
}

/// Complete the current round through `apply_legal_action` (capturing emitted events).
fn end_round_via_pipeline(state: &mut GameState) -> Vec<GameEvent> {
    let mut events = Vec::new();
    let mut undo = UndoStack::new();
    enter_player_turns(state);

    let active_indices: Vec<usize> = state
        .players
        .iter()
        .enumerate()
        .filter(|(_, p)| !p.flags.contains(PlayerFlags::ELIMINATED))
        .map(|(i, _)| i)
        .collect();

    for &idx in &active_indices {
        let p = &mut state.players[idx];
        p.hand.clear();
        p.deck.clear();
        p.discard.clear();
        if active_indices.len() > 1 {
            p.flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        }
    }

    // Seed explicit EoR announcement so the remaining active players finish the round via EndTurn
    // (or lone survivor finishes via start-of-turn ForfeitTurn).
    if active_indices.len() > 1 {
        let first_id = state.turn_order[state.current_player_index as usize].clone();
        state.end_of_round_announced_by = Some(first_id.clone());
        state.players_with_final_turn = active_indices
            .iter()
            .filter_map(|&idx| {
                let id = &state.players[idx].id;
                (id != &first_id).then(|| id.clone())
            })
            .collect();
    }

    let starting_round = state.round;
    for _ in 0..=active_indices.len() + 2 {
        if state.game_ended || state.round != starting_round {
            break;
        }
        let current_id = state.turn_order[state.current_player_index as usize].clone();
        let pidx = state
            .players
            .iter()
            .position(|p| p.id == current_id)
            .expect("active player in turn_order");
        let action = if state.players.iter().filter(|p| !p.flags.contains(PlayerFlags::ELIMINATED)).count() == 1 {
            LegalAction::ForfeitTurn
        } else {
            LegalAction::EndTurn
        };
        let epoch = state.action_epoch;
        let res = apply_legal_action(state, &mut undo, pidx, &action, epoch)
            .expect("end/forfeit turn should succeed");
        events.extend(res.events);
    }
    events
}

#[test]
fn setup_and_tile_deck_parity_for_all_six_scenarios() {
    let specs: [(&str, usize, u32, u32, u32, u32, u32, TacticRemovalMode); 6] = [
        (SCENARIO_ONE_TO_RETURN_2P, 2, 7, 1, 1, 4, 3, TacticRemovalMode::RemoveTwo),
        (SCENARIO_ONE_TO_RETURN_3P, 3, 8, 2, 2, 4, 3, TacticRemovalMode::RemoveOne),
        (SCENARIO_ONE_TO_RETURN_4P, 4, 10, 3, 3, 4, 3, TacticRemovalMode::None),
        (SCENARIO_ONE_TO_RETURN_EPIC_2P, 2, 8, 2, 2, 6, 4, TacticRemovalMode::RemoveTwo),
        (SCENARIO_ONE_TO_RETURN_EPIC_3P, 3, 9, 3, 3, 6, 4, TacticRemovalMode::RemoveOne),
        (SCENARIO_ONE_TO_RETURN_EPIC_4P, 4, 11, 4, 4, 6, 4, TacticRemovalMode::None),
    ];
    let all_heroes = [Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas];

    for (id, count, cs, core, city, rounds, city_level, removal) in specs {
        let state = setup_otr(42, id, &all_heroes[..count]);
        assert_eq!(state.scenario_config.map_shape, MapShape::Wedge, "{id}");
        assert_eq!(state.scenario_config.total_rounds, rounds, "{id}");
        assert_eq!(state.scenario_config.default_city_level, city_level, "{id}");
        assert_eq!(state.scenario_config.tactic_removal_mode, removal, "{id}");
        assert_eq!(state.scenario_config.end_trigger, ScenarioEndTrigger::PortalReturn, "{id}");
        assert!(state.scenario_config.pvp_enabled, "{id}");
        assert!(!state.portal_closed, "{id}");
        assert_eq!(state.scenario_config.countryside_tile_count, cs, "{id}");
        assert_eq!(state.scenario_config.core_tile_count, core, "{id}");
        assert_eq!(state.scenario_config.city_tile_count, city, "{id}");
        let placed_non_starting = state
            .map
            .tiles
            .iter()
            .filter(|t| !mk_data::tiles::is_starting_tile(t.tile_id))
            .count() as u32;
        let total_countryside_and_core =
            placed_non_starting + (state.map.tile_deck.countryside.len() + state.map.tile_deck.core.len()) as u32;
        assert_eq!(total_countryside_and_core, cs + core + city, "{id}");
        assert_eq!(state.map.tile_deck.core.len() as u32, core + city, "{id}");
        assert!(
            state.map.tile_slots.len() as u32 >= 1 + cs + core + city,
            "{id}: wedge slots must fit all tiles"
        );
        assert_eq!(state.city_level, city_level, "{id}");

        let scoring = state.scenario_config.scoring_config.as_ref().expect("scoring_config");
        assert_eq!(scoring.base_score_mode, BaseScoreMode::None, "{id}");
        assert!(!scoring.achievements.enabled, "{id}");
        assert!(scoring.modules.is_empty(), "{id}");
    }
}

#[test]
fn day_1_end_eliminates_portal_occupant_and_lone_survivor_finishes_game() {
    let mut state = setup_otr(
        10,
        SCENARIO_ONE_TO_RETURN_2P,
        &[Hero::Arythea, Hero::Tovak],
    );
    let p0_id = state.players[0].id.clone();
    let p1_id = state.players[1].id.clone();

    // Seed a stolen Mana Steal reservation on player 0 to verify elimination clears tactic_state.
    const TEST_STOLEN_DIE_ID: &str = "die_0";
    state.players[0].tactic_state.stored_mana_die = Some(StoredManaDie {
        die_id: mk_types::ids::SourceDieId::from(TEST_STOLEN_DIE_ID),
        color: ManaColor::Blue,
    });
    state.players[0].position = Some(PORTAL);
    state.players[1].position = Some(OFF_PORTAL);

    let events = end_round_via_pipeline(&mut state);
    assert!(state.portal_closed);
    assert_eq!(state.round, 2);
    assert_eq!(state.time_of_day, TimeOfDay::Night);
    assert_eq!(state.players.len(), 2, "slot indices must be preserved");
    assert!(state.players[0].flags.contains(PlayerFlags::ELIMINATED));
    assert_eq!(state.players[0].position, None);
    assert_eq!(state.players[0].selected_tactic, None);
    assert_eq!(state.players[0].tactic_state.stored_mana_die, None);
    assert!(!state.players[1].flags.contains(PlayerFlags::ELIMINATED));
    assert_eq!(state.turn_order, vec![p1_id.clone()]);
    assert_eq!(state.tactics_selection_order, vec![p1_id.clone()]);
    assert_eq!(state.current_tactic_selector, Some(p1_id.clone()));

    assert!(events.iter().any(|e| matches!(
        e,
        GameEvent::PlayerEliminated { player_id, reason }
            if *player_id == p0_id && reason == PLAYER_ELIMINATED_REASON_PORTAL_CLOSED_DAY_1
    )));

    // Client state exposes portal_closed and eliminated flag while keeping both seats.
    let client = to_client_state(&state, &p1_id);
    assert!(client.portal_closed);
    assert_eq!(client.players.len(), 2);
    assert!(client.players[0].eliminated);
    assert!(!client.players[1].eliminated);

    // Lone survivor gets ForfeitTurn (not AnnounceEndOfRound) when hand+deck are empty.
    enter_player_turns(&mut state);
    state.players[1].hand.clear();
    state.players[1].deck.clear();
    let undo = UndoStack::new();
    let actions = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(actions.actions.contains(&LegalAction::ForfeitTurn));
    assert!(!actions.actions.contains(&LegalAction::AnnounceEndOfRound));

    // Advance cleanly through Night 1 -> Day 2 -> Night 2 with survivor ending on Portal.
    state.players[1].position = Some(PORTAL);
    end_round_via_pipeline(&mut state); // Night 1 -> Day 2
    assert_eq!(state.round, 3);
    assert!(!state.game_ended);
    end_round_via_pipeline(&mut state); // Day 2 -> Night 2
    assert_eq!(state.round, 4);
    assert!(!state.game_ended);
    let end_events = end_round_via_pipeline(&mut state); // Night 2 -> End
    assert!(state.game_ended);
    assert_eq!(state.phase, GamePhase::End);
    assert_eq!(state.winning_player_id, Some(p1_id.clone()));
    assert!(state.final_score_result.is_none());
    assert!(end_events.iter().any(|e| matches!(
        e,
        GameEvent::GameEnded { reason, winning_player_id }
            if reason == GAME_ENDED_REASON_PORTAL_RETURN_VICTORY
                && *winning_player_id == Some(p1_id.clone())
    )));
}

#[test]
fn day_1_end_total_annihilation_ends_game_immediately_without_panic() {
    let mut state = setup_otr(
        11,
        SCENARIO_ONE_TO_RETURN_2P,
        &[Hero::Arythea, Hero::Tovak],
    );
    let p0_id = state.players[0].id.clone();
    let p1_id = state.players[1].id.clone();
    state.players[0].position = Some(PORTAL);
    state.players[1].position = Some(PORTAL);

    let events = end_round_via_pipeline(&mut state);
    assert!(state.portal_closed);
    assert!(state.game_ended);
    assert_eq!(state.phase, GamePhase::End);
    assert_eq!(state.winning_player_id, None);
    assert!(state.final_score_result.is_none());
    assert!(state.turn_order.is_empty());
    assert!(state.players[0].flags.contains(PlayerFlags::ELIMINATED));
    assert!(state.players[1].flags.contains(PlayerFlags::ELIMINATED));

    let elim_count = events
        .iter()
        .filter(|e| matches!(e, GameEvent::PlayerEliminated { .. }))
        .count();
    assert_eq!(elim_count, 2);
    assert!(events.iter().any(|e| matches!(
        e,
        GameEvent::PlayerEliminated { player_id, .. } if *player_id == p0_id
    )));
    assert!(events.iter().any(|e| matches!(
        e,
        GameEvent::PlayerEliminated { player_id, .. } if *player_id == p1_id
    )));
    assert!(events.iter().any(|e| matches!(
        e,
        GameEvent::GameEnded { reason, winning_player_id }
            if reason == GAME_ENDED_REASON_ALL_PLAYERS_ELIMINATED && winning_player_id.is_none()
    )));
}

#[test]
fn portal_occupancy_and_pvp_hook_respect_open_closed_and_eor_announcement() {
    let mut state = setup_otr(
        12,
        SCENARIO_ONE_TO_RETURN_3P,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
    );
    state.players[0].position = Some(PORTAL);
    state.players[1].position = Some(PORTAL);
    state.players[2].position = Some(OFF_PORTAL);

    // Day 1 (open portal): multi-hero space, no PvP, entry allowed.
    assert!(is_multi_hero_space(&state, PORTAL));
    assert!(!can_initiate_pvp(&state, 2, PORTAL));
    assert!(evaluate_move_entry(&state, 2, PORTAL).is_passable());

    // Close portal manually with nobody on it -> players B & C survive (separate hexes so PvP isn't forced).
    state.players[0].position = Some(OFF_PORTAL);
    state.players[1].position = Some(HexCoord::new(-1, 0));
    state.players[2].position = Some(HexCoord::new(0, 1));
    end_round_via_pipeline(&mut state);
    assert!(state.portal_closed);
    assert!(!is_multi_hero_space(&state, PORTAL));

    // Entering empty closed portal succeeds.
    state.players[1].move_points = 10;
    assert!(execute_move(&mut state, 1, PORTAL).is_ok());
    assert_eq!(state.players[1].position, Some(PORTAL));

    // Closed portal occupied by B: PvP is allowed for C until EoR is announced,
    // and moving onto the closed portal succeeds so C can pass through or InitiatePvp.
    assert!(can_initiate_pvp(&state, 2, PORTAL));
    assert!(evaluate_move_entry(&state, 2, PORTAL).is_passable());

    // Flipped round-order token prevents PvP initiation against that rival.
    state.players[1]
        .flags
        .insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);
    assert!(!can_initiate_pvp(&state, 2, PORTAL));
    state.players[1]
        .flags
        .remove(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);
    assert!(can_initiate_pvp(&state, 2, PORTAL));

    // Moving onto the occupied closed portal puts C on PORTAL with InitiatePvp required before EndTurn.
    state.players[2].move_points = 10;
    state.players[2]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    assert!(execute_move(&mut state, 2, PORTAL).is_ok());
    assert_eq!(state.players[2].position, Some(PORTAL));
    assert!(mk_engine::pvp::eligible_pvp_targets(&state, 2).contains(&1));
    assert_eq!(
        mk_engine::end_turn::end_turn(&mut state, 2).unwrap_err(),
        mk_engine::end_turn::EndTurnError::MustInitiatePvp
    );

    // Announcing End of Round locks PvP initiation even on a closed portal.
    state.end_of_round_announced_by = Some(state.players[0].id.clone());
    assert!(!can_initiate_pvp(&state, 2, PORTAL));
    assert!(mk_engine::pvp::eligible_pvp_targets(&state, 2).is_empty());
}

#[test]
fn victory_ignores_fame_and_resolves_no_winner_when_portal_vacant() {
    // Standard (Night 2 = round 4): lower-Fame occupant wins.
    let mut state = setup_otr(
        13,
        SCENARIO_ONE_TO_RETURN_2P,
        &[Hero::Arythea, Hero::Tovak],
    );
    let p0_id = state.players[0].id.clone();
    state.portal_closed = true;
    state.round = 4;
    state.time_of_day = TimeOfDay::Night;
    state.players[0].fame = 0;
    state.players[0].level = 1;
    state.players[1].fame = 25;
    state.players[1].level = mk_data::levels::get_level_from_fame(25);
    state.players[0].position = Some(PORTAL);
    state.players[1].position = Some(OFF_PORTAL);

    let events = end_round_via_pipeline(&mut state);
    assert!(state.game_ended);
    assert_eq!(state.winning_player_id, Some(p0_id.clone()));
    assert!(state.final_score_result.is_none());
    assert!(events.iter().any(|e| matches!(
        e,
        GameEvent::GameEnded { reason, winning_player_id }
            if reason == GAME_ENDED_REASON_PORTAL_RETURN_VICTORY
                && *winning_player_id == Some(p0_id.clone())
    )));

    // Epic (Night 3 = round 6): vacant Portal produces No Winner.
    let mut epic = setup_otr(
        14,
        SCENARIO_ONE_TO_RETURN_EPIC_2P,
        &[Hero::Arythea, Hero::Tovak],
    );
    epic.portal_closed = true;
    epic.round = 6;
    epic.time_of_day = TimeOfDay::Night;
    epic.players[0].fame = 30;
    epic.players[0].level = mk_data::levels::get_level_from_fame(30);
    epic.players[1].fame = 10;
    epic.players[1].level = mk_data::levels::get_level_from_fame(10);
    epic.players[0].position = Some(OFF_PORTAL);
    epic.players[1].position = Some(HexCoord::new(-1, 0));

    let epic_events = end_round_via_pipeline(&mut epic);
    assert!(epic.game_ended);
    assert_eq!(epic.winning_player_id, None);
    assert!(epic.final_score_result.is_none());
    assert!(epic_events.iter().any(|e| matches!(
        e,
        GameEvent::GameEnded { reason, winning_player_id }
            if reason == GAME_ENDED_REASON_PORTAL_RETURN_NO_WINNER
                && winning_player_id.is_none()
    )));
}

#[test]
fn multiplayer_effects_and_eor_announcement_ignore_eliminated_player() {
    let mut state = setup_otr(
        15,
        SCENARIO_ONE_TO_RETURN_3P,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
    );
    // Player 0 is eliminated at Day 1 end with 0 fame, a red crystal, and Motivation used.
    state.players[0].position = Some(PORTAL);
    state.players[0].fame = 0;
    state.players[0].crystals.red = 1;
    state.players[0]
        .skill_cooldowns
        .used_this_round
        .push(SkillId::from(SKILL_TOVAK_MOTIVATION));

    state.players[1].position = Some(OFF_PORTAL);
    state.players[1].fame = 5;
    state.players[1].level = mk_data::levels::get_level_from_fame(5);
    state.players[1].crystals.blue = 1;
    state.players[1].skills.push(SkillId::from(SKILL_TOVAK_MOTIVATION));

    state.players[2].position = Some(HexCoord::new(0, 1));
    state.players[2].fame = 10;
    state.players[2].level = mk_data::levels::get_level_from_fame(10);
    state.players[2].crystals.green = 1;

    end_round_via_pipeline(&mut state);
    assert!(state.players[0].flags.contains(PlayerFlags::ELIMINATED));
    // Set deterministic crystal inventories so player 0 uniquely holds Red and player 2 uniquely holds Green.
    state.players[0].crystals = Crystals { red: 1, blue: 0, green: 0, white: 0 };
    state.players[1].crystals = Crystals { red: 0, blue: 1, green: 0, white: 0 };
    state.players[2].crystals = Crystals { red: 0, blue: 0, green: 1, white: 0 };
    state.players[0]
        .skill_cooldowns
        .used_this_round
        .push(SkillId::from(SKILL_TOVAK_MOTIVATION));

    // AnnounceEndOfRound populates players_with_final_turn with active opponents only
    // and immediately forfeits player 1's turn, advancing directly to active player 2
    // (skipping eliminated player 0).
    enter_player_turns(&mut state);
    {
        let mut eor_state = state.clone();
        let mut eor_undo = UndoStack::new();
        let round_before = eor_state.round;
        let p2_id = eor_state.players[2].id.clone();
        eor_state.players[1].deck.clear();
        let epoch = eor_state.action_epoch;
        apply_legal_action(
            &mut eor_state,
            &mut eor_undo,
            1,
            &LegalAction::AnnounceEndOfRound,
            epoch,
        )
        .expect("announce EoR should succeed");
        assert_eq!(eor_state.players_with_final_turn, vec![p2_id.clone()]);
        assert_eq!(
            eor_state.turn_order.get(eor_state.current_player_index as usize),
            Some(&p2_id)
        );
        assert_eq!(eor_state.round, round_before);
    }

    let mut undo = UndoStack::new();

    // Mana Meltdown basic (cast by player 1, costs 1 red mana) steals green from player 2, NOT red from eliminated player 0.
    // Clear source dice so the single Red mana token auto-pays without pausing on a mana source choice.
    state.source.dice.clear();
    state.players[1].hand = vec![CardId::from(CARD_MANA_MELTDOWN)];
    state.players[1].pure_mana.clear();
    state.players[1].pure_mana.push(ManaToken {
        color: ManaColor::Red,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let before_p0_red = state.players[0].crystals.red;
    let before_p2_green = state.players[2].crystals.green;
    let play_meltdown = LegalAction::PlayCardBasic {
        hand_index: 0,
        card_id: CardId::from(CARD_MANA_MELTDOWN),
    };
    let legal_before = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(
        legal_before.actions.contains(&play_meltdown),
        "Mana Meltdown basic must be enumerated when active rivals remain"
    );
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &play_meltdown, epoch)
        .expect("Mana Meltdown basic should succeed");
    assert_eq!(state.players[0].crystals.red, before_p0_red);
    assert_eq!(state.players[1].crystals.red, 0);
    assert_eq!(state.players[2].crystals.green, before_p2_green - 1);
    assert_eq!(state.players[1].crystals.green, 1);

    // Restore cards in player 1's hand and deck so empty-hand/forfeit guards do not hide UseSkill.
    state.players[1].hand = vec![CardId::from(CARD_MANA_MELTDOWN)];
    state.players[1].deck = vec![
        CardId::from(CARD_MANA_MELTDOWN),
        CardId::from(CARD_MANA_MELTDOWN),
    ];
    // Player 1 has strictly lowest fame among active players (5 < 10) despite eliminated player 0 having 0.
    // Motivation cooldown used by eliminated player 0 must not block active player 1,
    // and activating it must grant the Blue mana token for EffectCondition::LowestFame.
    let mana_before = state.players[1].pure_mana.len();
    let legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    let motivation_action = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_TOVAK_MOTIVATION))
        .expect("Motivation must remain usable when only an eliminated player used it")
        .clone();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &motivation_action, epoch)
        .expect("activating Motivation should succeed");
    assert!(
        state.players[1]
            .pure_mana
            .iter()
            .skip(mana_before)
            .any(|t| t.color == ManaColor::Blue),
        "LowestFame must ignore eliminated player 0 and grant Blue mana to player 1"
    );

    // Verify regular end_turn also advances to active player 2 (preserving eliminated slot 0)
    // without prematurely advancing the round.
    let round_before = state.round;
    let p2_id = state.players[2].id.clone();
    state.players[1].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    assert!(matches!(
        end_turn(&mut state, 1),
        Ok(EndTurnResult::NextPlayer { next_player_idx: 2 })
    ));
    assert_eq!(
        state.turn_order.get(state.current_player_index as usize),
        Some(&p2_id)
    );
    assert_eq!(state.round, round_before);
}

#[test]
fn round_1_end_closes_portal_even_under_all_night_override() {
    let mut state = setup_otr(
        16,
        SCENARIO_ONE_TO_RETURN_2P,
        &[Hero::Arythea, Hero::Tovak],
    );
    state.scenario_config.day_night_sequence = DayNightSequence::AllNight;
    state.time_of_day = TimeOfDay::Night;
    state.players[0].position = Some(PORTAL);
    state.players[1].position = Some(OFF_PORTAL);

    let events = end_round_via_pipeline(&mut state);
    assert!(state.portal_closed, "Portal must close at end of Round 1 even under AllNight");
    assert!(state.players[0].flags.contains(PlayerFlags::ELIMINATED));
    assert!(!state.players[1].flags.contains(PlayerFlags::ELIMINATED));
    assert!(events.iter().any(|e| matches!(
        e,
        GameEvent::PlayerEliminated { player_id, reason }
            if *player_id == state.players[0].id
                && reason == PLAYER_ELIMINATED_REASON_PORTAL_CLOSED_DAY_1
    )));
}
